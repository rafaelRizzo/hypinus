//! Incoming webhooks: how outside systems post into a channel.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use protocol::*;

use crate::{
    App, Error, Result, access,
    audit::audit,
    auth::{Auth, digest, random_hex},
    chat,
};

const WEBHOOK_PER_MINUTE: u32 = 60;

/// Creates the webhook of a chat channel, replacing (and revoking) a previous one.
pub async fn create(
    State(app): State<App>,
    Auth(member): Auth,
    Path(channel_id): Path<i64>,
) -> Result<Json<Webhook>> {
    let role = access::channel(&app.db, channel_id, member.id)
        .await?
        .require_admin()?;
    let token = random_hex::<32>()?;
    let created = sqlx::query(
        "INSERT INTO webhooks (channel_id, token_hash)
         SELECT id, $2 FROM channels WHERE id = $1 AND kind = 'chat' AND dm_key IS NULL
         ON CONFLICT (channel_id) DO UPDATE SET token_hash = EXCLUDED.token_hash",
    )
    .bind(channel_id)
    .bind(digest(&token))
    .execute(&app.db)
    .await?
    .rows_affected();
    if created == 0 {
        return Err(Error(StatusCode::NOT_FOUND, "canal de conversa não existe"));
    }
    audit(
        &app.db,
        Some(role.company_id),
        &member.username,
        "webhook_created",
        &channel_id.to_string(),
    )
    .await?;
    Ok(Json(Webhook {
        path: format!("/api/hooks/{token}"),
    }))
}

pub async fn delete(
    State(app): State<App>,
    Auth(member): Auth,
    Path(channel_id): Path<i64>,
) -> Result<Json<()>> {
    let role = access::channel(&app.db, channel_id, member.id)
        .await?
        .require_admin()?;
    sqlx::query("DELETE FROM webhooks WHERE channel_id = $1")
        .bind(channel_id)
        .execute(&app.db)
        .await?;
    audit(
        &app.db,
        Some(role.company_id),
        &member.username,
        "webhook_deleted",
        &channel_id.to_string(),
    )
    .await?;
    Ok(Json(()))
}

/// Public endpoint: the secret in the path is the credential.
pub async fn receive(
    State(app): State<App>,
    Path(token): Path<String>,
    Json(post): Json<WebhookPost>,
) -> Result<Json<()>> {
    if !valid_body(&post.text) {
        return Err(Error(
            StatusCode::BAD_REQUEST,
            "texto vazio ou longo demais",
        ));
    }
    let channel: i64 = sqlx::query_scalar("SELECT channel_id FROM webhooks WHERE token_hash = $1")
        .bind(digest(&token))
        .fetch_optional(&app.db)
        .await?
        .ok_or(Error(StatusCode::NOT_FOUND, "webhook não existe"))?;
    app.limiter.check("webhook", channel, WEBHOOK_PER_MINUTE)?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO messages (channel_id, bot_name, body) VALUES ($1, 'webhook', $2)
         RETURNING id",
    )
    .bind(channel)
    .bind(&post.text)
    .fetch_one(&app.db)
    .await?;
    app.publish_in(
        channel,
        Event::MessageCreated(chat::find(&app.db, id).await?),
    )
    .await?;
    Ok(Json(()))
}
