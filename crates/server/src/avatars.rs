//! Member pictures: checked like server pictures, chosen by each member.

use std::collections::HashMap;

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
};
use protocol::*;

use crate::{
    App, Error, Result, access,
    auth::{Auth, random_hex},
    files::storage,
    icons::extension,
};

const CHANGES_PER_MINUTE: u32 = 10;

/// Points the member to another picture (or none), drops the previous one and tells
/// the companies they belong to.
async fn replace(app: &App, member: i64, key: Option<&str>) -> Result<()> {
    let old: Option<String> = sqlx::query_scalar("SELECT avatar_key FROM members WHERE id = $1")
        .bind(member)
        .fetch_one(&app.db)
        .await?;
    sqlx::query("UPDATE members SET avatar_key = $2 WHERE id = $1")
        .bind(member)
        .bind(key)
        .execute(&app.db)
        .await?;
    if let Some(old) = old {
        // A leftover object only wastes space: not worth failing the change.
        let _ = storage(app)?.delete(&old).await;
    }
    let companies: Vec<i64> =
        sqlx::query_scalar("SELECT company_id FROM company_members WHERE member_id = $1")
            .bind(member)
            .fetch_all(&app.db)
            .await?;
    for company in companies {
        app.publish_company(company, Event::ChannelsChanged).await?;
    }
    Ok(())
}

/// The body is the image, 2 MB at most.
pub async fn set(State(app): State<App>, Auth(member): Auth, body: Bytes) -> Result<Json<()>> {
    let extension = extension(&body).ok_or(Error(
        StatusCode::BAD_REQUEST,
        "envie uma imagem PNG, JPEG, GIF ou WebP",
    ))?;
    app.limiter.check("avatar", member.id, CHANGES_PER_MINUTE)?;
    let key = format!("avatar-{}.{extension}", random_hex::<16>()?);
    storage(&app)?.put(&key, body).await?;
    replace(&app, member.id, Some(&key)).await?;
    Ok(Json(()))
}

pub async fn remove(State(app): State<App>, Auth(member): Auth) -> Result<Json<()>> {
    replace(&app, member.id, None).await?;
    Ok(Json(()))
}

/// Which members of a company have a picture, and its key.
pub async fn list(
    State(app): State<App>,
    Auth(member): Auth,
    Path(company): Path<i64>,
) -> Result<Json<HashMap<String, String>>> {
    access::company(&app.db, company, member.id).await?;
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT m.username, m.avatar_key FROM company_members cm
         JOIN members m ON m.id = cm.member_id
         WHERE cm.company_id = $1 AND m.avatar_key IS NOT NULL",
    )
    .bind(company)
    .fetch_all(&app.db)
    .await?;
    Ok(Json(rows.into_iter().collect()))
}

/// A link to the picture, only for who shares the company.
pub async fn get(
    State(app): State<App>,
    Auth(member): Auth,
    Path((company, username)): Path<(i64, String)>,
) -> Result<Json<Download>> {
    access::company(&app.db, company, member.id).await?;
    let key: Option<String> = sqlx::query_scalar(
        "SELECT m.avatar_key FROM company_members cm JOIN members m ON m.id = cm.member_id
         WHERE cm.company_id = $1 AND m.username = $2",
    )
    .bind(company)
    .bind(username)
    .fetch_optional(&app.db)
    .await?
    .flatten();
    let key = key.ok_or(access::NOT_FOUND)?;
    Ok(Json(Download {
        url: storage(&app)?.download_url(&key),
    }))
}
