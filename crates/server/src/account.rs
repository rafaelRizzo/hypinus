//! What a member changes about their own account.

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
};
use protocol::*;

use crate::{
    App, Error, Result,
    audit::audit,
    auth::{Auth, bearer, digest, hash_password, verify_password},
};

/// Needs the current password and ends every other session of the member.
pub async fn change_password(
    State(app): State<App>,
    Auth(member): Auth,
    headers: HeaderMap,
    Json(req): Json<ChangePassword>,
) -> Result<Json<()>> {
    if !valid_password(&req.new) {
        return Err(Error(StatusCode::BAD_REQUEST, "senha: 8 a 128 caracteres"));
    }
    // A stolen session must not allow unlimited guessing.
    if app.lockout.locked(&member.username) {
        return Err(Error(
            StatusCode::TOO_MANY_REQUESTS,
            "muitas tentativas: aguarde 5 minutos",
        ));
    }
    let current: String = sqlx::query_scalar("SELECT password_hash FROM members WHERE id = $1")
        .bind(member.id)
        .fetch_one(&app.db)
        .await?;
    if !valid_password(&req.current) || !verify_password(req.current, current).await? {
        app.lockout.record_failure(&member.username);
        // Not 401: the session itself is fine.
        return Err(Error(StatusCode::FORBIDDEN, "senha atual incorreta"));
    }
    let hash = hash_password(req.new).await?;
    let mut tx = app.db.begin().await?;
    sqlx::query("UPDATE members SET password_hash = $2 WHERE id = $1")
        .bind(member.id)
        .bind(hash)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM sessions WHERE member_id = $1 AND token_hash <> $2")
        .bind(member.id)
        .bind(digest(bearer(&headers).unwrap_or_default()))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    audit(&app.db, None, &member.username, "password_changed", "").await?;
    Ok(Json(()))
}

/// The name is also the login, unique in the whole instance, so that nobody is ever
/// mistaken for another in a company.
pub async fn rename(
    State(app): State<App>,
    Auth(member): Auth,
    Json(req): Json<Username>,
) -> Result<Json<()>> {
    if !valid_username(&req.username) {
        return Err(Error(
            StatusCode::BAD_REQUEST,
            "usuário: 3 a 32 caracteres entre a-z, 0-9, _ . -",
        ));
    }
    let renamed = sqlx::query(
        "UPDATE members SET username = $2
         WHERE id = $1 AND NOT EXISTS (SELECT 1 FROM members WHERE username = $2)",
    )
    .bind(member.id)
    .bind(&req.username)
    .execute(&app.db)
    .await?
    .rows_affected();
    if renamed == 0 {
        return Err(Error(StatusCode::CONFLICT, "esse nome já está em uso"));
    }
    // History keeps the old name: the entry links it to the new one.
    let change = format!("{} -> {}", member.username, req.username);
    audit(&app.db, None, &req.username, "username_changed", &change).await?;
    app.renamed(member.id).await?;
    Ok(Json(()))
}
