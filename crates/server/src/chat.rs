//! Messages, replies, reactions and read marks.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use protocol::*;
use sqlx::{PgPool, Row, postgres::PgRow};

use crate::auth::Auth;
use crate::{App, Error, Result, access, audit::audit, files, internal};

/// Builds each message as one JSON document, quote, reactions and files included.
macro_rules! select_messages {
    ($tail:literal) => {
        concat!(
            "SELECT json_build_object(
                'id', m.id, 'channel_id', m.channel_id, 'topic_id', m.topic_id,
                'author', COALESCE(u.username, m.bot_name), 'bot', m.author_id IS NULL,
                'body', CASE WHEN m.deleted_at IS NULL THEN m.body ELSE '' END,
                'edited', m.edited_at IS NOT NULL, 'pinned', m.pinned_at IS NOT NULL, 'deleted', m.deleted_at IS NOT NULL, 'created_at', (EXTRACT(EPOCH FROM m.created_at) * 1000)::BIGINT,
                'reply_to', (
                    SELECT json_build_object('id', q.id, 'author', COALESCE(qu.username, q.bot_name),
                                             'preview', left(q.body, 120))
                    FROM messages q LEFT JOIN members qu ON qu.id = q.author_id
                    WHERE q.id = m.reply_to AND q.deleted_at IS NULL),
                'reactions', (
                    SELECT COALESCE(json_agg(json_build_object('emoji', g.emoji, 'members', g.names) ORDER BY g.emoji), '[]')
                    FROM (SELECT r.emoji, json_agg(ru.username ORDER BY ru.username) AS names
                          FROM reactions r JOIN members ru ON ru.id = r.member_id
                          WHERE r.message_id = m.id AND m.deleted_at IS NULL GROUP BY r.emoji) g),
                'attachments', (
                    SELECT COALESCE(json_agg(json_build_object('id', a.id, 'file_name', a.file_name,
                                    'mime', a.mime, 'size', a.size) ORDER BY a.id), '[]')
                    FROM attachments a WHERE a.message_id = m.id AND m.deleted_at IS NULL)
             )::TEXT AS json
             FROM messages m LEFT JOIN members u ON u.id = m.author_id ",
            $tail
        )
    };
}

fn parse(json: &str) -> Result<Message> {
    serde_json::from_str(json).map_err(internal)
}

fn parse_all(rows: &[PgRow]) -> Result<Vec<Message>> {
    rows.iter().map(|row| parse(row.get("json"))).collect()
}

/// Reads a message again after changing it, tells its audience and returns it.
async fn changed(app: &App, channel: i64, id: i64) -> Result<Json<Message>> {
    let message = find(&app.db, id).await?;
    app.publish_in(channel, Event::MessageChanged(message.clone()))
        .await?;
    Ok(Json(message))
}

pub async fn find(db: &PgPool, id: i64) -> Result<Message> {
    let row = sqlx::query(select_messages!("WHERE m.id = $1"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(Error(StatusCode::NOT_FOUND, "mensagem não existe"))?;
    parse(row.get("json"))
}

#[derive(serde::Deserialize)]
pub struct Stream {
    topic: Option<i64>,
    /// Page backwards: only messages older than this id.
    before: Option<i64>,
}

/// The newest page of a channel or topic, or the one before `before`.
pub async fn history(
    State(app): State<App>,
    Auth(member): Auth,
    Path(channel_id): Path<i64>,
    Query(stream): Query<Stream>,
) -> Result<Json<History>> {
    access::channel(&app.db, channel_id, member.id).await?;
    if let Some(topic) = stream.topic
        && access::topic(&app.db, topic, member.id).await?.0 != channel_id
    {
        return Err(access::NOT_FOUND);
    }
    // Two queries so that each one can use its index: `IS NOT DISTINCT FROM` cannot.
    let query = match stream.topic {
        None => sqlx::query(select_messages!(
            "WHERE m.id IN (SELECT id FROM messages
                            WHERE channel_id = $1 AND $2::BIGINT IS NULL AND topic_id IS NULL AND id < $3
                              AND deleted_at IS NULL
                            ORDER BY id DESC LIMIT $4)
             ORDER BY m.id"
        )),
        Some(_) => sqlx::query(select_messages!(
            "WHERE m.id IN (SELECT id FROM messages
                            WHERE channel_id = $1 AND topic_id = $2 AND id < $3
                              AND deleted_at IS NULL
                            ORDER BY id DESC LIMIT $4)
             ORDER BY m.id"
        )),
    };
    let rows = query
        .bind(channel_id)
        .bind(stream.topic)
        .bind(stream.before.unwrap_or(i64::MAX))
        .bind(HISTORY_PAGE as i64)
        .fetch_all(&app.db)
        .await?;
    let messages = parse_all(&rows)?;
    let reads = sqlx::query(
        "SELECT u.username, r.last_read_id FROM reads r
         JOIN members u ON u.id = r.member_id WHERE r.channel_id = $1",
    )
    .bind(channel_id)
    .fetch_all(&app.db)
    .await?
    .iter()
    .map(|r| ReadReceipt {
        channel_id,
        username: r.get("username"),
        last_read_id: r.get("last_read_id"),
    })
    .collect();
    // The audience of the channel, for "read by X of Y".
    let member_count = access::channel_audience(&app.db, channel_id).await?.len() as i64;
    Ok(Json(History {
        messages,
        reads,
        member_count,
    }))
}

/// Clients announce once every few seconds, with room for switching channels.
const TYPING_PER_MINUTE: u32 = 60;

/// Tells who can see the channel that the member is writing. Nothing is stored.
pub async fn typing(
    State(app): State<App>,
    Auth(member): Auth,
    Path(channel_id): Path<i64>,
    Json(req): Json<StartTyping>,
) -> Result<Json<()>> {
    access::channel(&app.db, channel_id, member.id).await?;
    app.limiter.check("typing", member.id, TYPING_PER_MINUTE)?;
    // Invisible looks offline, and nobody offline is writing.
    if !app.invisible(member.id) {
        let typing = Typing {
            channel_id,
            topic_id: req.topic_id,
            username: member.username,
        };
        app.publish_in(channel_id, Event::Typing(typing)).await?;
    }
    Ok(Json(()))
}

/// Refuses a message sent too soon in a channel in slow mode. The lock makes two
/// sends of the same member take turns, so that neither slips past the other.
async fn hold_if_slow(tx: &mut sqlx::PgConnection, channel: i64, member: i64) -> Result<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::TEXT || ':' || $2::TEXT, 0))")
        .bind(channel)
        .bind(member)
        .execute(&mut *tx)
        .await?;
    let early: bool = sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM channels c JOIN messages m ON m.channel_id = c.id
             WHERE c.id = $1 AND c.slow_seconds > 0 AND m.author_id = $2
               AND m.created_at > now() - make_interval(secs => c.slow_seconds))",
    )
    .bind(channel)
    .bind(member)
    .fetch_one(tx)
    .await?;
    if early {
        return Err(Error(
            StatusCode::TOO_MANY_REQUESTS,
            "modo lento: aguarde antes de enviar outra mensagem",
        ));
    }
    Ok(())
}

pub async fn send(
    State(app): State<App>,
    Auth(member): Auth,
    Path(channel_id): Path<i64>,
    Json(req): Json<SendMessage>,
) -> Result<Json<Message>> {
    let empty = req.body.is_empty() && !req.attachments.is_empty();
    if !empty && !valid_body(&req.body) {
        return Err(Error(
            StatusCode::BAD_REQUEST,
            "mensagem vazia ou longa demais",
        ));
    }
    if req.attachments.len() > MAX_ATTACHMENTS_PER_MESSAGE {
        return Err(Error(StatusCode::BAD_REQUEST, "anexos demais"));
    }
    if !(1..=64).contains(&req.client_id.len()) {
        return Err(Error(StatusCode::BAD_REQUEST, "client_id inválido"));
    }
    let role = access::channel(&app.db, channel_id, member.id).await?;
    // A retry: answer with the message already stored, without a second event.
    let stored: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM messages WHERE author_id = $1 AND client_id = $2 AND channel_id = $3",
    )
    .bind(member.id)
    .bind(&req.client_id)
    .bind(channel_id)
    .fetch_optional(&app.db)
    .await?;
    if let Some(id) = stored {
        return Ok(Json(find(&app.db, id).await?));
    }
    files::check_uploads(&app, member.id, channel_id, &req.attachments).await?;

    let mut tx = app.db.begin().await?;
    if role.require_admin().is_err() {
        hold_if_slow(&mut tx, channel_id, member.id).await?;
    }
    // Chat channels take loose messages, the others only inside one of their topics.
    // A quoted message must be in the same stream.
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO messages (channel_id, topic_id, author_id, body, reply_to, client_id)
         SELECT c.id, $6, $2, $3, $4, $5 FROM channels c
         WHERE c.id = $1
           AND CASE WHEN $6::BIGINT IS NULL THEN c.kind = 'chat'
               ELSE EXISTS (SELECT 1 FROM topics t
                            WHERE t.id = $6 AND t.channel_id = c.id AND t.archived_at IS NULL) END
           AND ($4::BIGINT IS NULL OR EXISTS (
               SELECT 1 FROM messages q WHERE q.id = $4 AND q.channel_id = c.id
                  AND q.topic_id IS NOT DISTINCT FROM $6))
         RETURNING id",
    )
    .bind(channel_id)
    .bind(member.id)
    .bind(&req.body)
    .bind(req.reply_to)
    .bind(&req.client_id)
    .bind(req.topic_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Error(
        StatusCode::NOT_FOUND,
        "canal, tópico ou mensagem citada não existe",
    ))?;
    for attachment in &req.attachments {
        let linked = sqlx::query(
            "UPDATE attachments SET message_id = $1
             WHERE id = $2 AND uploader_id = $3 AND message_id IS NULL",
        )
        .bind(id)
        .bind(attachment)
        .bind(member.id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if linked != 1 {
            return Err(Error(StatusCode::BAD_REQUEST, "anexo inválido"));
        }
    }
    tx.commit().await?;

    let message = find(&app.db, id).await?;
    app.publish_in(channel_id, Event::MessageCreated(message.clone()))
        .await?;
    Ok(Json(message))
}

/// One reaction per member: another emoji replaces it, the same one removes it.
pub async fn react(
    State(app): State<App>,
    Auth(member): Auth,
    Path(message_id): Path<i64>,
    Json(req): Json<React>,
) -> Result<Json<Message>> {
    if !REACTIONS.contains(&req.emoji.as_str()) {
        return Err(Error(StatusCode::BAD_REQUEST, "reação não aceita"));
    }
    let (channel, _) = access::message(&app.db, message_id, member.id).await?;
    if find(&app.db, message_id).await?.deleted {
        return Err(Error(StatusCode::CONFLICT, "mensagem apagada"));
    }
    let removed = sqlx::query(
        "DELETE FROM reactions WHERE message_id = $1 AND member_id = $2 AND emoji = $3",
    )
    .bind(message_id)
    .bind(member.id)
    .bind(&req.emoji)
    .execute(&app.db)
    .await?
    .rows_affected();
    if removed == 0 {
        sqlx::query(
            "INSERT INTO reactions (message_id, member_id, emoji) VALUES ($1, $2, $3)
             ON CONFLICT (message_id, member_id) DO UPDATE SET emoji = EXCLUDED.emoji",
        )
        .bind(message_id)
        .bind(member.id)
        .bind(&req.emoji)
        .execute(&app.db)
        .await?;
    }
    changed(&app, channel, message_id).await
}

/// The read mark only moves forward. Kept per chat channel, not per topic.
pub async fn mark_read(
    State(app): State<App>,
    Auth(member): Auth,
    Path(channel_id): Path<i64>,
    Json(req): Json<MarkRead>,
) -> Result<Json<()>> {
    access::channel(&app.db, channel_id, member.id).await?;
    let moved = sqlx::query(
        "INSERT INTO reads (channel_id, member_id, last_read_id)
         SELECT channel_id, $2, id FROM messages
         WHERE id = $3 AND channel_id = $1 AND topic_id IS NULL
         ON CONFLICT (channel_id, member_id) DO UPDATE SET last_read_id = EXCLUDED.last_read_id
         WHERE reads.last_read_id < EXCLUDED.last_read_id",
    )
    .bind(channel_id)
    .bind(member.id)
    .bind(req.message_id)
    .execute(&app.db)
    .await?
    .rows_affected();
    // An invisible member reads without telling: the mark is kept, not announced.
    if moved > 0 && !app.invisible(member.id) {
        let receipt = ReadReceipt {
            channel_id,
            username: member.username,
            last_read_id: req.message_id,
        };
        app.publish_in(channel_id, Event::Read(receipt)).await?;
    }
    Ok(Json(()))
}

/// Author, current text and whether it is already deleted.
async fn original(db: &PgPool, id: i64) -> Result<(Option<i64>, String)> {
    let row =
        sqlx::query("SELECT author_id, body FROM messages WHERE id = $1 AND deleted_at IS NULL")
            .bind(id)
            .fetch_optional(db)
            .await?
            .ok_or(Error(StatusCode::NOT_FOUND, "mensagem não existe"))?;
    Ok((row.get("author_id"), row.get("body")))
}

/// Only the author edits. The previous text goes to the audit log.
pub async fn edit(
    State(app): State<App>,
    Auth(member): Auth,
    Path(id): Path<i64>,
    Json(req): Json<EditMessage>,
) -> Result<Json<Message>> {
    if !valid_body(&req.body) {
        return Err(Error(
            StatusCode::BAD_REQUEST,
            "mensagem vazia ou longa demais",
        ));
    }
    let (channel, role) = access::message(&app.db, id, member.id).await?;
    let (author, body) = original(&app.db, id).await?;
    if author != Some(member.id) {
        return Err(Error(StatusCode::FORBIDDEN, "só o autor edita"));
    }
    audit(
        &app.db,
        Some(role.company_id),
        &member.username,
        "message_edited",
        &format!("#{id}: {body}"),
    )
    .await?;
    sqlx::query("UPDATE messages SET body = $2, edited_at = now() WHERE id = $1")
        .bind(id)
        .bind(&req.body)
        .execute(&app.db)
        .await?;
    changed(&app, channel, id).await
}

/// The author or an admin deletes. It leaves every screen, the text stays for auditing.
pub async fn remove(
    State(app): State<App>,
    Auth(member): Auth,
    Path(id): Path<i64>,
) -> Result<Json<Message>> {
    // An admin deletes only in channels they can see.
    let (channel, role) = access::message(&app.db, id, member.id).await?;
    let (author, body) = original(&app.db, id).await?;
    if author != Some(member.id) && !role.is_admin {
        return Err(Error(
            StatusCode::FORBIDDEN,
            "só o autor ou um administrador apaga",
        ));
    }
    audit(
        &app.db,
        Some(role.company_id),
        &member.username,
        "message_deleted",
        &format!("#{id}: {body}"),
    )
    .await?;
    sqlx::query("UPDATE messages SET deleted_at = now() WHERE id = $1")
        .bind(id)
        .execute(&app.db)
        .await?;
    changed(&app, channel, id).await
}

#[derive(serde::Deserialize)]
pub struct Search {
    q: String,
    /// Only this conversation, instead of the whole company.
    channel: Option<i64>,
}

/// Newest matches in every channel of the company the member can see (trigram index).
pub async fn search(
    State(app): State<App>,
    Auth(member): Auth,
    Path(company): Path<i64>,
    Query(search): Query<Search>,
) -> Result<Json<Vec<Message>>> {
    access::company(&app.db, company, member.id).await?;
    if search.q.chars().count() < 2 || !valid_text(&search.q, 100) {
        return Err(Error(
            StatusCode::BAD_REQUEST,
            "busque de 2 a 100 caracteres",
        ));
    }
    // The term is text, not a pattern.
    let term = search
        .q
        .replace('\\', r"\\")
        .replace('%', r"\%")
        .replace('_', r"\_");
    let rows = sqlx::query(select_messages!(
        "WHERE m.deleted_at IS NULL AND m.body ILIKE '%' || $1 || '%' AND can_see(m.channel_id, $2)
           AND m.channel_id IN (SELECT id FROM channels WHERE company_id = $3)
           AND ($4::BIGINT IS NULL OR m.channel_id = $4)
           AND NOT EXISTS (SELECT 1 FROM topics t WHERE t.id = m.topic_id AND t.archived_at IS NOT NULL)
         ORDER BY m.id DESC LIMIT 50"
    ))
    .bind(term)
    .bind(member.id)
    .bind(company)
    .bind(search.channel)
    .fetch_all(&app.db)
    .await?;
    parse_all(&rows).map(Json)
}

/// Pins per conversation: a list nobody reads past this stops being useful.
const MAX_PINS: i64 = 50;

/// Anyone who sees the conversation pins and unpins in it.
async fn set_pin(app: &App, member: &Member, id: i64, pinned: bool) -> Result<Json<Message>> {
    let (channel, role) = access::message(&app.db, id, member.id).await?;
    if pinned {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM messages
             WHERE channel_id = $1 AND pinned_at IS NOT NULL AND deleted_at IS NULL",
        )
        .bind(channel)
        .fetch_one(&app.db)
        .await?;
        if count >= MAX_PINS {
            return Err(Error(
                StatusCode::BAD_REQUEST,
                "limite de 50 mensagens fixadas",
            ));
        }
    }
    sqlx::query(
        "UPDATE messages SET pinned_at = CASE WHEN $2 THEN now() END
         WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(id)
    .bind(pinned)
    .execute(&app.db)
    .await?;
    audit(
        &app.db,
        Some(role.company_id),
        &member.username,
        if pinned {
            "message_pinned"
        } else {
            "message_unpinned"
        },
        &format!("#{id}"),
    )
    .await?;
    changed(app, channel, id).await
}

pub async fn pin(
    State(app): State<App>,
    Auth(member): Auth,
    Path(id): Path<i64>,
) -> Result<Json<Message>> {
    set_pin(&app, &member, id, true).await
}

pub async fn unpin(
    State(app): State<App>,
    Auth(member): Auth,
    Path(id): Path<i64>,
) -> Result<Json<Message>> {
    set_pin(&app, &member, id, false).await
}

/// The pinned messages of a conversation, latest pin first.
pub async fn pins(
    State(app): State<App>,
    Auth(member): Auth,
    Path(channel): Path<i64>,
) -> Result<Json<Vec<Message>>> {
    access::channel(&app.db, channel, member.id).await?;
    let rows = sqlx::query(select_messages!(
        "WHERE m.channel_id = $1 AND m.pinned_at IS NOT NULL AND m.deleted_at IS NULL
         ORDER BY m.pinned_at DESC"
    ))
    .bind(channel)
    .fetch_all(&app.db)
    .await?;
    parse_all(&rows).map(Json)
}
