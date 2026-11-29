//! Server pictures: small images that pass through the server to be checked.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
};
use protocol::*;

use crate::{
    App, Error, Result, access,
    access::Role,
    audit::audit,
    auth::{Auth, random_hex},
    files::{self, storage},
};

const CHANGES_PER_MINUTE: u32 = 10;

/// The type comes from the first bytes of the file, never from what the client says.
pub(crate) fn extension(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("jpg"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("webp"),
        _ => None,
    }
}

async fn current(app: &App, server: i64) -> Result<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT icon_key FROM servers WHERE id = $1")
            .bind(server)
            .fetch_one(&app.db)
            .await?,
    )
}

/// Points the server to another picture (or none) and drops the previous one.
async fn replace(app: &App, server: i64, role: Role, actor: &str, key: Option<&str>) -> Result<()> {
    let old = current(app, server).await?;
    sqlx::query("UPDATE servers SET icon_key = $2 WHERE id = $1")
        .bind(server)
        .bind(key)
        .execute(&app.db)
        .await?;
    if let Some(old) = old {
        // A leftover object only wastes space: not worth failing the change.
        let _ = storage(app)?.delete(&old).await;
    }
    audit(
        &app.db,
        Some(role.company_id),
        actor,
        "server_icon_changed",
        &server.to_string(),
    )
    .await?;
    app.publish_company(role.company_id, Event::ChannelsChanged)
        .await
}

/// An admin who belongs to the server. The body is the image, 2 MB at most.
pub async fn set(
    State(app): State<App>,
    Auth(member): Auth,
    Path(server): Path<i64>,
    body: Bytes,
) -> Result<Json<()>> {
    let role = access::server(&app.db, server, member.id)
        .await?
        .require_admin()?;
    let extension = extension(&body).ok_or(Error(
        StatusCode::BAD_REQUEST,
        "envie uma imagem PNG, JPEG, GIF ou WebP",
    ))?;
    app.limiter.check("icon", member.id, CHANGES_PER_MINUTE)?;
    let key = format!("icon-{}.{extension}", random_hex::<16>()?);
    storage(&app)?.put(&key, body).await?;
    replace(&app, server, role, &member.username, Some(&key)).await?;
    Ok(Json(()))
}

pub async fn remove(
    State(app): State<App>,
    Auth(member): Auth,
    Path(server): Path<i64>,
) -> Result<Json<()>> {
    let role = access::server(&app.db, server, member.id)
        .await?
        .require_admin()?;
    replace(&app, server, role, &member.username, None).await?;
    Ok(Json(()))
}

/// Only who belongs to the server gets a link to its picture.
pub async fn get(
    State(app): State<App>,
    Auth(member): Auth,
    Path(server): Path<i64>,
) -> Result<Json<Download>> {
    access::server(&app.db, server, member.id).await?;
    let key = current(&app, server).await?.ok_or(access::NOT_FOUND)?;
    Ok(Json(Download {
        url: files::storage(&app)?.download_url(&key),
    }))
}

#[cfg(test)]
mod tests {
    use super::extension;

    #[test]
    fn only_real_images() {
        assert_eq!(extension(b"\x89PNG\r\n\x1a\n"), Some("png"));
        assert_eq!(extension(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(extension(b"<svg onload=x>"), None);
        assert_eq!(extension(b""), None);
    }
}
