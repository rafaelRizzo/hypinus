//! Public, private and direct message channels.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use protocol::*;

use crate::auth::Auth;
use crate::{App, Error, Result, access, access::Role, audit::audit, internal};

pub async fn members(
    State(app): State<App>,
    Auth(member): Auth,
    Path(id): Path<i64>,
) -> Result<Json<Vec<String>>> {
    access::channel(&app.db, id, member.id).await?;
    let names = sqlx::query_scalar(
        "SELECT m.username FROM channels c
         JOIN company_members cm ON cm.company_id = c.company_id
         JOIN members m ON m.id = cm.member_id
         WHERE c.id = $1 AND can_see(c.id, m.id) ORDER BY m.username",
    )
    .bind(id)
    .fetch_all(&app.db)
    .await?;
    Ok(Json(names))
}

/// `:` is reserved for the internal names of direct messages and deleted channels.
fn channel_name(raw: &str) -> Result<String> {
    let name = raw.trim();
    if valid_channel_name(name) {
        Ok(name.into())
    } else {
        Err(Error(
            StatusCode::BAD_REQUEST,
            "nome vazio, longo demais ou com ':'",
        ))
    }
}

const TAKEN: Error = Error(StatusCode::CONFLICT, "já existe um canal com esse nome");

/// Everyone active in the company, to start a direct message or add to a server.
pub async fn company_members(
    State(app): State<App>,
    Auth(member): Auth,
    Path(company): Path<i64>,
) -> Result<Json<Vec<String>>> {
    access::company(&app.db, company, member.id).await?;
    let names = sqlx::query_scalar(
        "SELECT m.username FROM company_members cm JOIN members m ON m.id = cm.member_id
         WHERE cm.company_id = $1 AND cm.disabled_at IS NULL ORDER BY m.username",
    )
    .bind(company)
    .fetch_all(&app.db)
    .await?;
    Ok(Json(names))
}

/// Visible to the whole company, so that everyone knows who runs it.
pub async fn company_roles(
    State(app): State<App>,
    Auth(member): Auth,
    Path(company): Path<i64>,
) -> Result<Json<Roles>> {
    access::company(&app.db, company, member.id).await?;
    let admins: Vec<(String, bool)> = sqlx::query_as(
        "SELECT m.username, m.is_owner FROM company_members cm
         JOIN members m ON m.id = cm.member_id
         WHERE cm.company_id = $1 AND cm.is_admin AND cm.disabled_at IS NULL",
    )
    .bind(company)
    .fetch_all(&app.db)
    .await?;
    let (owners, admins): (Vec<_>, Vec<_>) = admins.into_iter().partition(|(_, owner)| *owner);
    let names = |list: Vec<(String, bool)>| list.into_iter().map(|(name, _)| name).collect();
    Ok(Json(Roles {
        owners: names(owners),
        admins: names(admins),
    }))
}

/// Only what the member can see in the company, with their unread count (capped at 100).
pub async fn list(
    State(app): State<App>,
    Auth(member): Auth,
    Path(company): Path<i64>,
) -> Result<Json<Vec<Channel>>> {
    access::company(&app.db, company, member.id).await?;
    let json: String = sqlx::query_scalar(
        "SELECT COALESCE(json_agg(item ORDER BY item->>'name'), '[]')::TEXT FROM (
            SELECT json_build_object(
                'id', c.id, 'server_id', c.server_id, 'kind', c.kind, 'private', c.private,
                'dm', c.dm_key IS NOT NULL, 'user_limit', c.user_limit,
                'slow_seconds', c.slow_seconds,
                'name', CASE WHEN c.dm_key IS NULL THEN c.name ELSE (
                    SELECT u.username FROM channel_members cm JOIN members u ON u.id = cm.member_id
                    WHERE cm.channel_id = c.id AND cm.member_id <> $1) END,
                'unread', (SELECT count(*) FROM (
                    SELECT 1 FROM messages m
                    WHERE m.channel_id = c.id AND m.topic_id IS NULL AND m.deleted_at IS NULL
                      AND m.author_id IS DISTINCT FROM $1 AND m.created_at >= me.joined_at
                      AND m.id > COALESCE((SELECT last_read_id FROM reads r
                                           WHERE r.channel_id = c.id AND r.member_id = $1), 0)
                    LIMIT 100) unread)) AS item
            FROM channels c
            JOIN company_members me ON me.company_id = c.company_id AND me.member_id = $1
            WHERE c.company_id = $2 AND can_see(c.id, $1)) visible",
    )
    .bind(member.id)
    .bind(company)
    .fetch_one(&app.db)
    .await?;
    serde_json::from_str(&json).map(Json).map_err(internal)
}

pub async fn create(
    State(app): State<App>,
    Auth(member): Auth,
    Path(server): Path<i64>,
    Json(req): Json<NewChannel>,
) -> Result<Json<Channel>> {
    let role = access::server(&app.db, server, member.id)
        .await?
        .require_admin()?;
    let name = channel_name(&req.name)?;
    if req.user_limit.is_some_and(|limit| {
        req.kind != ChannelKind::Voice || !(2..=MAX_ROOM_USERS).contains(&limit)
    }) {
        return Err(Error(
            StatusCode::BAD_REQUEST,
            "limite de 2 a 25 pessoas, só em salas",
        ));
    }
    let mut tx = app.db.begin().await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO channels (company_id, server_id, name, kind, private, user_limit)
         VALUES ($4, $5, $1, $2, $3, $6)
         ON CONFLICT (server_id, name) DO NOTHING RETURNING id",
    )
    .bind(&name)
    .bind(req.kind.as_str())
    .bind(req.private)
    .bind(role.company_id)
    .bind(server)
    .bind(req.user_limit.map(|limit| limit as i32))
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(TAKEN)?;
    if req.private {
        sqlx::query("INSERT INTO channel_members (channel_id, member_id) VALUES ($1, $2)")
            .bind(id)
            .bind(member.id)
            .execute(&mut *tx)
            .await?;
    }
    if req.kind == ChannelKind::Kanban {
        for column in ["A fazer", "Fazendo", "Feito"] {
            sqlx::query("INSERT INTO board_columns (channel_id, name) VALUES ($1, $2)")
                .bind(id)
                .bind(column)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    audit(
        &app.db,
        Some(role.company_id),
        &member.username,
        "channel_created",
        &name,
    )
    .await?;
    app.publish_company(role.company_id, Event::ChannelsChanged)
        .await?;
    Ok(Json(Channel {
        id,
        server_id: Some(server),
        name,
        kind: req.kind,
        private: req.private,
        dm: false,
        unread: 0,
        user_limit: req.user_limit,
        slow_seconds: 0,
    }))
}

/// Direct messages and invisible channels cannot be managed. Returns the name too.
async fn managed(app: &App, channel: i64, member: i64) -> Result<(Role, String)> {
    let role = access::channel(&app.db, channel, member).await?;
    let name = sqlx::query_scalar("SELECT name FROM channels WHERE id = $1 AND dm_key IS NULL")
        .bind(channel)
        .fetch_optional(&app.db)
        .await?
        .ok_or(access::NOT_FOUND)?;
    Ok((role, name))
}

pub async fn rename(
    State(app): State<App>,
    Auth(member): Auth,
    Path(id): Path<i64>,
    Json(req): Json<Rename>,
) -> Result<Json<()>> {
    let (role, old) = managed(&app, id, member.id).await?;
    role.require_admin()?;
    let name = channel_name(&req.name)?;
    let renamed = sqlx::query(
        "UPDATE channels c SET name = $2 WHERE id = $1 AND NOT EXISTS (
             SELECT 1 FROM channels o WHERE o.server_id = c.server_id AND o.name = $2 AND o.id <> $1)",
    )
    .bind(id)
    .bind(&name)
    .execute(&app.db)
    .await?
    .rows_affected();
    if renamed == 0 {
        return Err(TAKEN);
    }
    audit(
        &app.db,
        Some(role.company_id),
        &member.username,
        "channel_renamed",
        &format!("{old} -> {name}"),
    )
    .await?;
    app.publish_company(role.company_id, Event::ChannelsChanged)
        .await?;
    Ok(Json(()))
}

/// Hides the channel. Its messages are kept and the name becomes free again.
pub async fn archive(
    State(app): State<App>,
    Auth(member): Auth,
    Path(id): Path<i64>,
) -> Result<Json<()>> {
    let (role, name) = managed(&app, id, member.id).await?;
    role.require_admin()?;
    sqlx::query("UPDATE channels SET archived_at = now(), name = name || ':' || id WHERE id = $1")
        .bind(id)
        .execute(&app.db)
        .await?;
    sqlx::query("DELETE FROM webhooks WHERE channel_id = $1")
        .bind(id)
        .execute(&app.db)
        .await?;
    audit(
        &app.db,
        Some(role.company_id),
        &member.username,
        "channel_deleted",
        &name,
    )
    .await?;
    app.publish_company(role.company_id, Event::ChannelsChanged)
        .await?;
    Ok(Json(()))
}

pub async fn slow(
    State(app): State<App>,
    Auth(member): Auth,
    Path(channel): Path<i64>,
    Json(req): Json<SlowMode>,
) -> Result<Json<()>> {
    let (role, name) = managed(&app, channel, member.id).await?;
    let role = role.require_admin()?;
    if req.seconds > MAX_SLOW_SECONDS {
        return Err(Error(StatusCode::BAD_REQUEST, "modo lento: até 1 hora"));
    }
    sqlx::query("UPDATE channels SET slow_seconds = $2 WHERE id = $1")
        .bind(channel)
        .bind(req.seconds as i32)
        .execute(&app.db)
        .await?;
    let detail = format!("{name}: {} s", req.seconds);
    audit(
        &app.db,
        Some(role.company_id),
        &member.username,
        "channel_slow_mode",
        &detail,
    )
    .await?;
    app.publish_company(role.company_id, Event::ChannelsChanged)
        .await?;
    Ok(Json(()))
}

/// Opens the direct message with another member of the company, creating it on first use.
pub async fn direct(
    State(app): State<App>,
    Auth(member): Auth,
    Path((company, username)): Path<(i64, String)>,
) -> Result<Json<i64>> {
    access::company(&app.db, company, member.id).await?;
    let other: i64 = sqlx::query_scalar(
        "SELECT m.id FROM members m JOIN company_members cm ON cm.member_id = m.id
         WHERE m.username = $1 AND m.id <> $2 AND cm.company_id = $3 AND cm.disabled_at IS NULL",
    )
    .bind(&username)
    .bind(member.id)
    .bind(company)
    .fetch_optional(&app.db)
    .await?
    .ok_or(Error(StatusCode::NOT_FOUND, "membro não encontrado"))?;
    let (low, high) = (member.id.min(other), member.id.max(other));
    let key = format!("{low}:{high}");
    let mut tx = app.db.begin().await?;
    // The no-op update makes the existing row come back too, even under a race.
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO channels (company_id, name, kind, private, dm_key)
         VALUES ($2, 'dm:' || $1, 'chat', TRUE, $1)
         ON CONFLICT (company_id, dm_key) DO UPDATE SET dm_key = EXCLUDED.dm_key RETURNING id",
    )
    .bind(&key)
    .bind(company)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO channel_members (channel_id, member_id) VALUES ($1, $2), ($1, $3)
         ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(member.id)
    .bind(other)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    app.publish_company(company, Event::ChannelsChanged).await?;
    Ok(Json(id))
}

async fn private_channel(app: &App, channel: i64, member: i64) -> Result<(Role, String)> {
    let (role, name) = managed(app, channel, member).await?;
    let private: bool = sqlx::query_scalar("SELECT private FROM channels WHERE id = $1")
        .bind(channel)
        .fetch_one(&app.db)
        .await?;
    if private {
        Ok((role, name))
    } else {
        Err(Error(StatusCode::BAD_REQUEST, "o canal é público"))
    }
}

/// An admin who belongs to a private channel adds members to it.
pub async fn add_member(
    State(app): State<App>,
    Auth(member): Auth,
    Path((id, username)): Path<(i64, String)>,
) -> Result<Json<()>> {
    let (role, name) = private_channel(&app, id, member.id).await?;
    role.require_admin()?;
    // Only someone already in the server of the channel.
    let added = sqlx::query(
        "INSERT INTO channel_members (channel_id, member_id)
         SELECT c.id, m.id FROM channels c
         JOIN server_members sm ON sm.server_id = c.server_id
         JOIN members m ON m.id = sm.member_id
         WHERE c.id = $1 AND m.username = $2
         ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(&username)
    .execute(&app.db)
    .await?
    .rows_affected();
    if added == 0 {
        return Err(Error(
            StatusCode::NOT_FOUND,
            "membro não encontrado no servidor ou já no canal",
        ));
    }
    let detail = format!("{username} em {name}");
    audit(
        &app.db,
        Some(role.company_id),
        &member.username,
        "channel_member_added",
        &detail,
    )
    .await?;
    app.publish_company(role.company_id, Event::ChannelsChanged)
        .await?;
    Ok(Json(()))
}

/// Anyone leaves. Removing someone else takes an admin who belongs to the channel.
pub async fn remove_member(
    State(app): State<App>,
    Auth(member): Auth,
    Path((id, username)): Path<(i64, String)>,
) -> Result<Json<()>> {
    let (role, name) = private_channel(&app, id, member.id).await?;
    if username != member.username {
        role.require_admin()?;
    }
    sqlx::query(
        "DELETE FROM channel_members WHERE channel_id = $1
         AND member_id = (SELECT id FROM members WHERE username = $2)",
    )
    .bind(id)
    .bind(&username)
    .execute(&app.db)
    .await?;
    let detail = format!("{username} de {name}");
    audit(
        &app.db,
        Some(role.company_id),
        &member.username,
        "channel_member_removed",
        &detail,
    )
    .await?;
    app.publish_company(role.company_id, Event::ChannelsChanged)
        .await?;
    Ok(Json(()))
}
