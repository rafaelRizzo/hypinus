//! Topics (forum posts and Kanban cards), columns and tags.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use protocol::*;
use sqlx::Row;

use crate::auth::Auth;
use crate::{App, Error, Result, access, access::Role, audit::audit, internal};

const INVALID_NAME: Error = Error(StatusCode::BAD_REQUEST, "nome vazio ou longo demais");

pub async fn board(
    State(app): State<App>,
    Auth(member): Auth,
    Path(channel_id): Path<i64>,
) -> Result<Json<Board>> {
    access::channel(&app.db, channel_id, member.id).await?;
    let json: String = sqlx::query_scalar(
        "SELECT json_build_object(
            'columns', (SELECT COALESCE(json_agg(json_build_object('id', id, 'name', name) ORDER BY id), '[]')
                        FROM board_columns WHERE channel_id = $1),
            'topics', (SELECT COALESCE(json_agg(json_build_object(
                            'id', t.id, 'channel_id', t.channel_id, 'title', t.title,
                            'description', t.description, 'column_id', t.column_id,
                            'assignee', a.username, 'author', u.username,
                            'tags', (SELECT COALESCE(json_agg(tag_id ORDER BY tag_id), '[]')
                                     FROM topic_tags WHERE topic_id = t.id)) ORDER BY t.id DESC), '[]')
                       FROM topics t JOIN members u ON u.id = t.created_by
                       LEFT JOIN members a ON a.id = t.assignee_id
                       WHERE t.channel_id = $1 AND t.archived_at IS NULL),
            'tags', (SELECT COALESCE(json_agg(json_build_object('id', id, 'name', name, 'color', color)
                                              ORDER BY name), '[]') FROM tags
                     WHERE company_id = (SELECT company_id FROM channels WHERE id = $1)),
            'members', (SELECT COALESCE(json_agg(m.username ORDER BY m.username), '[]')
                        FROM channels c
                        JOIN company_members cm ON cm.company_id = c.company_id
                        JOIN members m ON m.id = cm.member_id
                        WHERE c.id = $1 AND can_see(c.id, m.id))
         )::TEXT",
    )
    .bind(channel_id)
    .fetch_one(&app.db)
    .await?;
    serde_json::from_str(&json).map(Json).map_err(internal)
}

pub async fn create_topic(
    State(app): State<App>,
    Auth(member): Auth,
    Path(channel_id): Path<i64>,
    Json(req): Json<NewTopic>,
) -> Result<Json<i64>> {
    access::channel(&app.db, channel_id, member.id).await?;
    let title = req.title.trim();
    if !valid_text(title, MAX_TITLE_CHARS) {
        return Err(INVALID_NAME);
    }
    // A forum topic has no column, a Kanban card needs one of its channel.
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO topics (channel_id, title, column_id, created_by)
         SELECT c.id, $2, $3, $4 FROM channels c
         WHERE c.id = $1 AND CASE c.kind
             WHEN 'forum' THEN $3::BIGINT IS NULL
             WHEN 'kanban' THEN EXISTS (
                 SELECT 1 FROM board_columns b WHERE b.id = $3 AND b.channel_id = c.id)
             ELSE FALSE END
         RETURNING id",
    )
    .bind(channel_id)
    .bind(title)
    .bind(req.column_id)
    .bind(member.id)
    .fetch_optional(&app.db)
    .await?
    .ok_or(access::NOT_FOUND)?;
    app.publish_in(channel_id, Event::BoardChanged).await?;
    Ok(Json(id))
}

pub async fn edit_topic(
    State(app): State<App>,
    Auth(member): Auth,
    Path(id): Path<i64>,
    Json(req): Json<EditTopic>,
) -> Result<Json<()>> {
    let (channel, role) = access::topic(&app.db, id, member.id).await?;
    let title = req.title.trim();
    if !valid_text(title, MAX_TITLE_CHARS)
        || req.description.chars().count() > MAX_MESSAGE_CHARS
        || req.description.contains('\0')
    {
        return Err(Error(
            StatusCode::BAD_REQUEST,
            "título ou descrição inválidos",
        ));
    }
    let mut tx = app.db.begin().await?;
    // Only someone who can see the channel may be responsible for a card.
    sqlx::query(
        "UPDATE topics SET title = $2, description = $3,
             assignee_id = (SELECT id FROM members WHERE username = $4 AND can_see($5, id))
         WHERE id = $1",
    )
    .bind(id)
    .bind(title)
    .bind(&req.description)
    .bind(&req.assignee)
    .bind(channel)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM topic_tags WHERE topic_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO topic_tags SELECT $1, id FROM tags WHERE id = ANY($2) AND company_id = $3",
    )
    .bind(id)
    .bind(&req.tags)
    .bind(role.company_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    app.publish_in(channel, Event::BoardChanged).await?;
    Ok(Json(()))
}

pub async fn move_topic(
    State(app): State<App>,
    Auth(member): Auth,
    Path(id): Path<i64>,
    Json(req): Json<MoveTopic>,
) -> Result<Json<()>> {
    let (channel, _) = access::topic(&app.db, id, member.id).await?;
    let moved = sqlx::query(
        "UPDATE topics t SET column_id = b.id FROM board_columns b
         WHERE t.id = $1 AND b.id = $2 AND b.channel_id = t.channel_id",
    )
    .bind(id)
    .bind(req.column_id)
    .execute(&app.db)
    .await?
    .rows_affected();
    if moved == 0 {
        return Err(access::NOT_FOUND);
    }
    app.publish_in(channel, Event::BoardChanged).await?;
    Ok(Json(()))
}

/// Its creator or an admin deletes a topic or card. Hidden, not erased.
pub async fn archive_topic(
    State(app): State<App>,
    Auth(member): Auth,
    Path(id): Path<i64>,
) -> Result<Json<()>> {
    let (channel, role) = access::topic(&app.db, id, member.id).await?;
    // Leaving the column lets an emptied column be deleted.
    let title: String = sqlx::query_scalar(
        "UPDATE topics SET archived_at = now(), column_id = NULL
         WHERE id = $1 AND (created_by = $2 OR $3) RETURNING title",
    )
    .bind(id)
    .bind(member.id)
    .bind(role.is_admin)
    .fetch_optional(&app.db)
    .await?
    .ok_or(Error(
        StatusCode::FORBIDDEN,
        "só quem criou ou um administrador exclui",
    ))?;
    audit(
        &app.db,
        Some(role.company_id),
        &member.username,
        "topic_deleted",
        &title,
    )
    .await?;
    app.publish_in(channel, Event::BoardChanged).await?;
    Ok(Json(()))
}

pub async fn create_column(
    State(app): State<App>,
    Auth(member): Auth,
    Path(channel_id): Path<i64>,
    Json(req): Json<NewColumn>,
) -> Result<Json<()>> {
    access::channel(&app.db, channel_id, member.id)
        .await?
        .require_admin()?;
    if !valid_text(req.name.trim(), MAX_NAME_CHARS) {
        return Err(INVALID_NAME);
    }
    let created = sqlx::query(
        "INSERT INTO board_columns (channel_id, name)
         SELECT id, $2 FROM channels WHERE id = $1 AND kind = 'kanban'",
    )
    .bind(channel_id)
    .bind(req.name.trim())
    .execute(&app.db)
    .await?
    .rows_affected();
    if created == 0 {
        return Err(access::NOT_FOUND);
    }
    app.publish_in(channel_id, Event::BoardChanged).await?;
    Ok(Json(()))
}

/// The channel of a column, if the member is an admin who can see it.
async fn column(app: &App, id: i64, member: i64) -> Result<i64> {
    let channel: i64 = sqlx::query_scalar("SELECT channel_id FROM board_columns WHERE id = $1")
        .bind(id)
        .fetch_optional(&app.db)
        .await?
        .ok_or(access::NOT_FOUND)?;
    access::channel(&app.db, channel, member)
        .await?
        .require_admin()?;
    Ok(channel)
}

pub async fn rename_column(
    State(app): State<App>,
    Auth(member): Auth,
    Path(id): Path<i64>,
    Json(req): Json<NewColumn>,
) -> Result<Json<()>> {
    let channel = column(&app, id, member.id).await?;
    if !valid_text(req.name.trim(), MAX_NAME_CHARS) {
        return Err(INVALID_NAME);
    }
    sqlx::query("UPDATE board_columns SET name = $2 WHERE id = $1")
        .bind(id)
        .bind(req.name.trim())
        .execute(&app.db)
        .await?;
    app.publish_in(channel, Event::BoardChanged).await?;
    Ok(Json(()))
}

pub async fn delete_column(
    State(app): State<App>,
    Auth(member): Auth,
    Path(id): Path<i64>,
) -> Result<Json<()>> {
    let channel = column(&app, id, member.id).await?;
    let deleted = sqlx::query(
        "DELETE FROM board_columns b WHERE b.id = $1
         AND NOT EXISTS (SELECT 1 FROM topics WHERE column_id = b.id)",
    )
    .bind(id)
    .execute(&app.db)
    .await?
    .rows_affected();
    if deleted == 0 {
        return Err(Error(
            StatusCode::CONFLICT,
            "mova os cartões antes de excluir",
        ));
    }
    app.publish_in(channel, Event::BoardChanged).await?;
    Ok(Json(()))
}

pub async fn create_tag(
    State(app): State<App>,
    Auth(member): Auth,
    Path(company): Path<i64>,
    Json(req): Json<NewTag>,
) -> Result<Json<()>> {
    access::company(&app.db, company, member.id)
        .await?
        .require_admin()?;
    if !valid_text(req.name.trim(), MAX_TAG_CHARS) || !TAG_COLORS.contains(&req.color.as_str()) {
        return Err(INVALID_NAME);
    }
    sqlx::query(
        "INSERT INTO tags (company_id, name, color) VALUES ($1, $2, $3)
         ON CONFLICT (company_id, name) DO UPDATE SET color = EXCLUDED.color",
    )
    .bind(company)
    .bind(req.name.trim())
    .bind(&req.color)
    .execute(&app.db)
    .await?;
    app.publish_company(company, Event::BoardChanged).await?;
    Ok(Json(()))
}

/// The company of a tag, if the member administers it.
async fn tag(app: &App, id: i64, member: i64) -> Result<Role> {
    let company: i64 = sqlx::query_scalar("SELECT company_id FROM tags WHERE id = $1")
        .bind(id)
        .fetch_optional(&app.db)
        .await?
        .ok_or(access::NOT_FOUND)?;
    access::company(&app.db, company, member)
        .await?
        .require_admin()
}

pub async fn rename_tag(
    State(app): State<App>,
    Auth(member): Auth,
    Path(id): Path<i64>,
    Json(req): Json<Rename>,
) -> Result<Json<()>> {
    let role = tag(&app, id, member.id).await?;
    if !valid_text(req.name.trim(), MAX_TAG_CHARS) {
        return Err(INVALID_NAME);
    }
    let renamed = sqlx::query(
        "UPDATE tags SET name = $2 WHERE id = $1 AND NOT EXISTS (
             SELECT 1 FROM tags WHERE company_id = $3 AND name = $2 AND id <> $1)",
    )
    .bind(id)
    .bind(req.name.trim())
    .bind(role.company_id)
    .execute(&app.db)
    .await?
    .rows_affected();
    if renamed == 0 {
        return Err(Error(
            StatusCode::CONFLICT,
            "já existe uma tag com esse nome",
        ));
    }
    app.publish_company(role.company_id, Event::BoardChanged)
        .await?;
    Ok(Json(()))
}

pub async fn delete_tag(
    State(app): State<App>,
    Auth(member): Auth,
    Path(id): Path<i64>,
) -> Result<Json<()>> {
    let role = tag(&app, id, member.id).await?;
    sqlx::query("DELETE FROM tags WHERE id = $1")
        .bind(id)
        .execute(&app.db)
        .await?;
    app.publish_company(role.company_id, Event::BoardChanged)
        .await?;
    Ok(Json(()))
}

pub async fn tags(
    State(app): State<App>,
    Auth(member): Auth,
    Path(company): Path<i64>,
) -> Result<Json<Vec<Tag>>> {
    access::company(&app.db, company, member.id).await?;
    let rows = sqlx::query("SELECT id, name, color FROM tags WHERE company_id = $1 ORDER BY name")
        .bind(company)
        .fetch_all(&app.db)
        .await?;
    let tags = rows.iter().map(|r| Tag {
        id: r.get("id"),
        name: r.get("name"),
        color: r.get("color"),
    });
    Ok(Json(tags.collect()))
}
