//! Attachments in S3 compatible storage. Bytes go straight between client and storage
//! through short lived presigned URLs.

use std::time::Duration;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use protocol::*;
use rusty_s3::{Bucket, Credentials, S3Action, UrlStyle};
use sqlx::{PgPool, Row};

use crate::auth::{Auth, random_hex};
use crate::{App, Error, Result, access, audit::audit, internal};

const URL_TTL: Duration = Duration::from_secs(900);
const UPLOADS_PER_MINUTE: u32 = 30;
const PURGE_EVERY: Duration = Duration::from_secs(3600);

#[derive(Clone)]
pub struct Storage {
    /// How this server reaches the storage.
    internal: Bucket,
    /// How clients reach it: signatures include the host.
    public: Bucket,
    credentials: Credentials,
}

impl Storage {
    /// `None` when `S3_ENDPOINT` is unset: the instance runs without attachments.
    pub fn from_env() -> std::result::Result<Option<Self>, Box<dyn std::error::Error>> {
        let Ok(endpoint) = std::env::var("S3_ENDPOINT") else {
            return Ok(None);
        };
        let var = |name: &str| std::env::var(name).map_err(|_| format!("{name} is not set"));
        let public = std::env::var("S3_PUBLIC_URL").unwrap_or_else(|_| endpoint.clone());
        let region = std::env::var("S3_REGION").unwrap_or_else(|_| "us-east-1".into());
        let name = var("S3_BUCKET")?;
        let bucket = |url: &str| -> std::result::Result<Bucket, Box<dyn std::error::Error>> {
            Ok(Bucket::new(
                url.parse()?,
                UrlStyle::Path,
                name.clone(),
                region.clone(),
            )?)
        };
        Ok(Some(Self {
            internal: bucket(&endpoint)?,
            public: bucket(&public)?,
            credentials: Credentials::new(var("S3_ACCESS_KEY")?, var("S3_SECRET_KEY")?),
        }))
    }

    /// Size of the stored object, `None` if it was never uploaded.
    pub async fn size_of(&self, key: &str) -> Result<Option<u64>> {
        let url = self
            .internal
            .head_object(Some(&self.credentials), key)
            .sign(URL_TTL);
        tokio::task::spawn_blocking(move || match ureq::head(url.as_str()).call() {
            Ok(response) => Ok(response
                .headers()
                .get("content-length")
                .and_then(|v| v.to_str().ok()?.parse().ok())),
            Err(ureq::Error::StatusCode(404)) => Ok(None),
            Err(error) => Err(internal(error)),
        })
        .await
        .map_err(internal)?
    }

    /// Stores bytes that went through the server.
    pub async fn put(&self, key: &str, bytes: axum::body::Bytes) -> Result<()> {
        let url = self
            .internal
            .put_object(Some(&self.credentials), key)
            .sign(URL_TTL);
        tokio::task::spawn_blocking(move || {
            ureq::put(url.as_str())
                .send(&bytes[..])
                .map(|_| ())
                .map_err(internal)
        })
        .await
        .map_err(internal)?
    }

    /// A short lived link that clients use to fetch the object.
    pub fn download_url(&self, key: &str) -> String {
        self.public
            .get_object(Some(&self.credentials), key)
            .sign(URL_TTL)
            .into()
    }

    /// Removes the object. Removing a missing one is not an error.
    pub async fn delete(&self, key: &str) -> Result<()> {
        let url = self
            .internal
            .delete_object(Some(&self.credentials), key)
            .sign(URL_TTL);
        tokio::task::spawn_blocking(move || match ureq::delete(url.as_str()).call() {
            Ok(_) | Err(ureq::Error::StatusCode(404)) => Ok(()),
            Err(error) => Err(internal(error)),
        })
        .await
        .map_err(internal)?
    }
}

/// Drops uploads that never became part of a message in a day.
pub async fn purge_orphans(db: &PgPool, storage: &Storage) -> Result<usize> {
    // Rows go only if every object went: a storage failure keeps them for the next round.
    let mut tx = db.begin().await?;
    let keys: Vec<String> = sqlx::query_scalar(
        "DELETE FROM attachments WHERE id IN (
             SELECT id FROM attachments
             WHERE message_id IS NULL AND created_at < now() - INTERVAL '1 day'
             LIMIT 200 FOR UPDATE SKIP LOCKED)
         RETURNING storage_key",
    )
    .fetch_all(&mut *tx)
    .await?;
    for key in &keys {
        storage.delete(key).await?;
    }
    tx.commit().await?;
    Ok(keys.len())
}

pub async fn purge_forever(db: PgPool, storage: Storage) {
    let mut interval = tokio::time::interval(PURGE_EVERY);
    loop {
        interval.tick().await;
        if let Err(error) = purge_orphans(&db, &storage).await {
            eprintln!("limpeza de anexos falhou: {}", error.1);
        }
    }
}

pub fn storage(app: &App) -> Result<&Storage> {
    app.storage.as_ref().ok_or(Error(
        StatusCode::SERVICE_UNAVAILABLE,
        "anexos não configurados no servidor",
    ))
}

pub async fn create_upload(
    State(app): State<App>,
    Auth(member): Auth,
    Path(channel_id): Path<i64>,
    Json(req): Json<NewAttachment>,
) -> Result<Json<UploadSlot>> {
    let role = access::channel(&app.db, channel_id, member.id).await?;
    let storage = storage(&app)?;
    if !valid_text(&req.file_name, 255) {
        return Err(Error(StatusCode::BAD_REQUEST, "nome inválido"));
    }
    // The type comes from this list, never from what the client says.
    let mime = attachment_mime(&req.file_name).ok_or(Error(
        StatusCode::BAD_REQUEST,
        "tipo de arquivo não permitido",
    ))?;
    if req.size == 0 || req.size > MAX_ATTACHMENT_BYTES {
        return Err(Error(
            StatusCode::BAD_REQUEST,
            "anexo vazio ou acima de 100 MB",
        ));
    }
    app.limiter.check("upload", member.id, UPLOADS_PER_MINUTE)?;
    // The key never contains anything chosen by the client.
    let key = random_hex::<16>()?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO attachments (uploader_id, storage_key, file_name, mime, size, channel_id)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(member.id)
    .bind(&key)
    .bind(&req.file_name)
    .bind(mime)
    .bind(req.size as i64)
    .bind(channel_id)
    .fetch_one(&app.db)
    .await?;
    audit(
        &app.db,
        Some(role.company_id),
        &member.username,
        "attachment_created",
        &req.file_name,
    )
    .await?;
    let url = storage
        .public
        .put_object(Some(&storage.credentials), &key)
        .sign(URL_TTL);
    Ok(Json(UploadSlot {
        id,
        url: url.into(),
    }))
}

pub async fn download(
    State(app): State<App>,
    Auth(member): Auth,
    Path(id): Path<i64>,
) -> Result<Json<Download>> {
    let storage = storage(&app)?;
    // Until it is part of a message, only its uploader sees a file. After that,
    // whoever can see the channel.
    let row = sqlx::query(
        "SELECT storage_key FROM attachments
         WHERE id = $1 AND CASE WHEN message_id IS NULL THEN uploader_id = $2
             ELSE EXISTS (SELECT 1 FROM messages m WHERE m.id = message_id AND m.deleted_at IS NULL
                             AND can_see(m.channel_id, $2)) END",
    )
    .bind(id)
    .bind(member.id)
    .fetch_optional(&app.db)
    .await?
    .ok_or(Error(StatusCode::NOT_FOUND, "anexo não existe"))?;
    let key: String = row.get("storage_key");
    Ok(Json(Download {
        url: storage.download_url(&key),
    }))
}

/// Confirms that each upload belongs to the sender and the channel, is unused and has
/// the declared size.
pub async fn check_uploads(app: &App, member_id: i64, channel: i64, ids: &[i64]) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let storage = storage(app)?;
    for id in ids {
        let row = sqlx::query(
            "SELECT storage_key, size FROM attachments
             WHERE id = $1 AND uploader_id = $2 AND message_id IS NULL AND channel_id = $3",
        )
        .bind(id)
        .bind(member_id)
        .bind(channel)
        .fetch_optional(&app.db)
        .await?
        .ok_or(Error(StatusCode::BAD_REQUEST, "anexo inválido"))?;
        let declared: i64 = row.get("size");
        if storage.size_of(row.get("storage_key")).await? != Some(declared as u64) {
            return Err(Error(StatusCode::BAD_REQUEST, "envio do anexo incompleto"));
        }
    }
    Ok(())
}
