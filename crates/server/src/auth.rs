//! Who is calling: passwords, sessions, invites and the login lockout.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use argon2::{Argon2, PasswordHasher, PasswordVerifier, password_hash::phc::PasswordHash};
use axum::{
    Json,
    extract::{FromRequestParts, State},
    http::{HeaderMap, StatusCode, header, request::Parts},
};
use protocol::*;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool, Row};

use crate::{App, Error, Result, audit::audit, companies, internal};

const MAX_LOGIN_FAILURES: u32 = 5;
const LOCKOUT: Duration = Duration::from_secs(300);

/// Recent failed logins by username.
// shortcut: in memory, per process: move to the database when running replicas.
#[derive(Clone, Default)]
pub struct Lockout(Arc<Mutex<HashMap<String, (u32, Instant)>>>);

impl Lockout {
    pub fn locked(&self, username: &str) -> bool {
        let failures = self.0.lock().unwrap_or_else(|e| e.into_inner());
        failures
            .get(username)
            .is_some_and(|(n, at)| *n >= MAX_LOGIN_FAILURES && at.elapsed() < LOCKOUT)
    }

    pub fn record_failure(&self, username: &str) {
        let mut failures = self.0.lock().unwrap_or_else(|e| e.into_inner());
        failures.retain(|_, (_, at)| at.elapsed() < LOCKOUT);
        let (count, at) = failures
            .entry(username.to_string())
            .or_insert((0, Instant::now()));
        *count += 1;
        *at = Instant::now();
    }
}

pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

/// The authenticated member, taken from the `Authorization: Bearer` header.
pub struct Auth(pub Member);

impl FromRequestParts<App> for Auth {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Self> {
        let denied = || Error(StatusCode::UNAUTHORIZED, "sessão inválida");
        let token = bearer(&parts.headers).ok_or_else(denied)?;
        let row = sqlx::query(
            "SELECT m.id, m.username, m.is_owner FROM sessions s
             JOIN members m ON m.id = s.member_id
             WHERE s.token_hash = $1 AND s.expires_at > now()",
        )
        .bind(digest(token))
        .fetch_optional(&app.db)
        .await?
        .ok_or_else(denied)?;
        Ok(Auth(Member {
            id: row.get("id"),
            username: row.get("username"),
            is_owner: row.get("is_owner"),
        }))
    }
}

pub fn digest(secret: &str) -> Vec<u8> {
    Sha256::digest(secret.as_bytes()).to_vec()
}

pub fn random_hex<const N: usize>() -> Result<String> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(internal)?;
    Ok(hex::encode(bytes))
}

// Argon2 is CPU bound: keep it off the async workers.
pub async fn hash_password(password: String) -> Result<String> {
    tokio::task::spawn_blocking(move || {
        Argon2::default()
            .hash_password(password.as_bytes())
            .map(|hash| hash.to_string())
    })
    .await
    .map_err(internal)?
    .map_err(internal)
}

pub async fn verify_password(password: String, hash: String) -> Result<bool> {
    tokio::task::spawn_blocking(move || {
        PasswordHash::new(&hash).is_ok_and(|hash| {
            Argon2::default()
                .verify_password(password.as_bytes(), &hash)
                .is_ok()
        })
    })
    .await
    .map_err(internal)
}

pub async fn create_session(db: &PgPool, member: Member) -> Result<Json<Session>> {
    let token = random_hex::<32>()?;
    sqlx::query("DELETE FROM sessions WHERE expires_at <= now()")
        .execute(db)
        .await?;
    sqlx::query("INSERT INTO sessions (token_hash, member_id) VALUES ($1, $2)")
        .bind(digest(&token))
        .bind(member.id)
        .execute(db)
        .await?;
    Ok(Json(Session { token, member }))
}

/// `target` is the company and the server being joined, `None` for the instance owner.
pub async fn create_invite(
    db: &mut PgConnection,
    target: Option<(i64, Option<i64>)>,
    is_admin: bool,
) -> Result<String> {
    let code = random_hex::<16>()?;
    sqlx::query(
        "INSERT INTO invites (code_hash, company_id, server_id, is_admin)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(digest(&code))
    .bind(target.map(|(company, _)| company))
    .bind(target.and_then(|(_, server)| server))
    .bind(is_admin)
    .execute(db)
    .await?;
    Ok(code)
}

/// On an instance without members, replaces any pending invite with a fresh owner one.
pub async fn bootstrap_invite(db: &PgPool) -> Result<Option<String>> {
    let has_members: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM members)")
        .fetch_one(db)
        .await?;
    if has_members {
        return Ok(None);
    }
    sqlx::query("DELETE FROM invites").execute(db).await?;
    create_invite(&mut *db.acquire().await?, None, true)
        .await
        .map(Some)
}

pub async fn register(
    State(app): State<App>,
    Json(req): Json<RegisterRequest>,
) -> Result<Json<Session>> {
    if !valid_username(&req.username) {
        return Err(Error(
            StatusCode::BAD_REQUEST,
            "usuário: 3 a 32 caracteres entre a-z, 0-9, _ . -",
        ));
    }
    if !valid_password(&req.password) {
        return Err(Error(StatusCode::BAD_REQUEST, "senha: 8 a 128 caracteres"));
    }
    let hash = hash_password(req.password).await?;

    // A single transaction: a taken username must not burn the invite.
    let mut tx = app.db.begin().await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO members (username, password_hash, is_owner) VALUES ($1, $2, FALSE)
         ON CONFLICT (username) DO NOTHING RETURNING id",
    )
    .bind(&req.username)
    .bind(hash)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Error(StatusCode::CONFLICT, "usuário já existe"))?;
    // The invite of the instance, without a company, makes the owner.
    let company = companies::redeem(&mut tx, &req.invite, id).await?;
    if company.is_none() {
        sqlx::query("UPDATE members SET is_owner = TRUE WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;

    let member = Member {
        id,
        username: req.username,
        is_owner: company.is_none(),
    };
    audit(&app.db, company, &member.username, "member_registered", "").await?;
    if let Some(company) = company {
        app.publish_company(company, Event::ChannelsChanged).await?;
    }
    create_session(&app.db, member).await
}

pub async fn login(State(app): State<App>, Json(req): Json<LoginRequest>) -> Result<Json<Session>> {
    let denied = || Error(StatusCode::UNAUTHORIZED, "usuário ou senha incorretos");
    // Only well formed names reach the failure table and the audit log.
    if !valid_username(&req.username) || !valid_password(&req.password) {
        return Err(denied());
    }
    if app.lockout.locked(&req.username) {
        return Err(Error(
            StatusCode::TOO_MANY_REQUESTS,
            "muitas tentativas: aguarde 5 minutos",
        ));
    }
    let row = sqlx::query("SELECT id, password_hash, is_owner FROM members WHERE username = $1")
        .bind(&req.username)
        .fetch_optional(&app.db)
        .await?;
    let Some(row) = row else {
        // Same cost as a real check, so response time does not reveal usernames.
        hash_password(req.password).await?;
        app.lockout.record_failure(&req.username);
        return Err(denied());
    };
    if !verify_password(req.password, row.get("password_hash")).await? {
        app.lockout.record_failure(&req.username);
        audit(&app.db, None, &req.username, "login_failed", "").await?;
        return Err(denied());
    }
    let member = Member {
        id: row.get("id"),
        username: req.username,
        is_owner: row.get("is_owner"),
    };
    audit(&app.db, None, &member.username, "login", "").await?;
    create_session(&app.db, member).await
}

pub async fn logout(
    State(app): State<App>,
    Auth(member): Auth,
    headers: HeaderMap,
) -> Result<Json<()>> {
    sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
        .bind(digest(bearer(&headers).unwrap_or_default()))
        .execute(&app.db)
        .await?;
    audit(&app.db, None, &member.username, "logout", "").await?;
    Ok(Json(()))
}

/// Lets a client check a stored session.
pub async fn me(Auth(member): Auth) -> Json<Member> {
    Json(member)
}
