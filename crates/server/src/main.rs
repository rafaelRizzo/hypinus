use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    Router,
    routing::{get, post, put},
};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tokio::sync::broadcast;

mod access;
mod account;
mod announcements;
mod audit;
mod auth;
mod avatars;
mod board;
mod calls;
mod channels;
mod chat;
mod companies;
mod error;
mod files;
mod icons;
mod limit;
mod realtime;
mod webhooks;

use error::{Error, Result, internal};

#[derive(Clone)]
struct App {
    db: PgPool,
    events: broadcast::Sender<realtime::Envelope>,
    storage: Option<files::Storage>,
    lockout: auth::Lockout,
    limiter: limit::Limiter,
    livekit: Option<calls::Livekit>,
    rooms: calls::Rooms,
    /// Open sockets and chosen status by member id.
    // shortcut: in memory, per process: share it when running replicas.
    online: Arc<Mutex<HashMap<i64, realtime::Connected>>>,
}

fn router(db: PgPool, storage: Option<files::Storage>, livekit: Option<calls::Livekit>) -> Router {
    let app = App {
        db,
        storage,
        events: broadcast::channel(1024).0,
        lockout: auth::Lockout::default(),
        limiter: limit::Limiter::default(),
        livekit,
        rooms: calls::Rooms::default(),
        online: Arc::default(),
    };
    let accounts = Router::new()
        .route("/api/me", get(auth::me))
        .route("/api/register", post(auth::register))
        .route("/api/login", post(auth::login))
        .route("/api/logout", post(auth::logout))
        .route("/api/password", post(account::change_password))
        .route("/api/me/username", post(account::rename))
        .route("/api/status", post(realtime::set_status))
        .route("/api/join", post(companies::join));
    let companies = Router::new()
        .route(
            "/api/companies",
            get(companies::list).post(companies::create),
        )
        .route(
            "/api/companies/{id}/servers",
            post(companies::create_server),
        )
        .route(
            "/api/companies/{id}/members",
            get(channels::company_members),
        )
        .route("/api/companies/{id}/roles", get(channels::company_roles))
        .route(
            "/api/companies/{id}/members/{username}/disable",
            post(companies::disable_member),
        )
        .route(
            "/api/companies/{id}/members/{username}/enable",
            post(companies::enable_member),
        )
        .route(
            "/api/servers/{id}",
            put(companies::rename_server).delete(companies::archive_server),
        )
        .route("/api/servers/{id}/about", put(companies::describe_server))
        .route("/api/servers/{id}/invites", post(companies::invite))
        .route(
            "/api/servers/{id}/icon",
            get(icons::get).post(icons::set).delete(icons::remove),
        )
        .route("/api/servers/{id}/members", get(companies::server_members))
        .route(
            "/api/servers/{id}/members/{username}",
            post(companies::add_server_member).delete(companies::remove_server_member),
        );
    let channels = Router::new()
        .route("/api/companies/{id}/channels", get(channels::list))
        .route("/api/servers/{id}/channels", post(channels::create))
        .route(
            "/api/channels/{id}",
            put(channels::rename).delete(channels::archive),
        )
        .route("/api/channels/{id}/slow", put(channels::slow))
        .route("/api/channels/{id}/members", get(channels::members))
        .route(
            "/api/channels/{id}/members/{username}",
            post(channels::add_member).delete(channels::remove_member),
        )
        .route("/api/companies/{id}/dms/{username}", post(channels::direct));
    let messages = Router::new()
        .route(
            "/api/channels/{id}/messages",
            get(chat::history).post(chat::send),
        )
        .route("/api/channels/{id}/typing", post(chat::typing))
        .route("/api/channels/{id}/read", post(chat::mark_read))
        .route("/api/messages/{id}", put(chat::edit).delete(chat::remove))
        .route("/api/messages/{id}/reactions", post(chat::react))
        .route(
            "/api/messages/{id}/pin",
            post(chat::pin).delete(chat::unpin),
        )
        .route("/api/channels/{id}/pins", get(chat::pins))
        .route("/api/me/avatar", post(avatars::set).delete(avatars::remove))
        .route("/api/companies/{id}/avatars", get(avatars::list))
        .route("/api/companies/{id}/avatars/{username}", get(avatars::get))
        .route("/api/companies/{id}/search", get(chat::search))
        .route("/api/channels/{id}/attachments", post(files::create_upload))
        .route("/api/attachments/{id}", get(files::download));
    let boards = Router::new()
        .route("/api/channels/{id}/board", get(board::board))
        .route("/api/channels/{id}/topics", post(board::create_topic))
        .route("/api/topics/{id}", put(board::edit_topic))
        .route("/api/topics/{id}/move", post(board::move_topic))
        .route("/api/topics/{id}/archive", post(board::archive_topic))
        .route("/api/channels/{id}/columns", post(board::create_column))
        .route(
            "/api/columns/{id}",
            put(board::rename_column).delete(board::delete_column),
        )
        .route(
            "/api/companies/{id}/tags",
            get(board::tags).post(board::create_tag),
        )
        .route(
            "/api/tags/{id}",
            put(board::rename_tag).delete(board::delete_tag),
        );
    // The watcher lives as long as the process.
    tokio::spawn(calls::watch(app.clone()));
    let extras = Router::new()
        .route("/api/channels/{id}/call", post(calls::join))
        .route("/api/companies/{id}/calls", get(calls::list))
        .route(
            "/api/companies/{id}/announcements",
            get(announcements::list).post(announcements::publish),
        )
        .route(
            "/api/announcements/{id}/ack",
            post(announcements::acknowledge),
        )
        .route(
            "/api/channels/{id}/webhook",
            post(webhooks::create).delete(webhooks::delete),
        )
        .route("/api/hooks/{token}", post(webhooks::receive))
        .route("/api/companies/{id}/audit", get(audit::export));
    accounts
        .merge(companies)
        .merge(channels)
        .merge(messages)
        .merge(boards)
        .merge(extras)
        .route("/api/ws", get(realtime::events))
        .with_state(app)
}

#[tokio::main]
async fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    // Development reads .env; a missing file is normal in the container.
    match dotenvy::dotenv() {
        Err(error) if !error.not_found() => return Err(error.into()),
        _ => {}
    }
    let url = std::env::var("DATABASE_URL").map_err(|_| "DATABASE_URL is not set")?;
    let addr = std::env::var("HYPINU_ADDR").unwrap_or_else(|_| "127.0.0.1:3333".into());
    let storage = files::Storage::from_env()?;
    if storage.is_none() {
        println!("S3_ENDPOINT não definido: anexos desativados");
    }

    let db = PgPoolOptions::new()
        .max_connections(20)
        .connect(&url)
        .await?;
    sqlx::migrate!().run(&db).await?;
    if let Some(code) = auth::bootstrap_invite(&db).await.map_err(|e| e.1)? {
        println!("Convite do primeiro administrador (uso único, 7 dias): {code}");
    }

    if let Some(storage) = &storage {
        tokio::spawn(files::purge_forever(db.clone(), storage.clone()));
    }

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    println!("hypinu-server em http://{addr}");
    let livekit = calls::Livekit::from_env()?;
    if livekit.is_none() {
        println!("LIVEKIT_API_KEY não definido: salas desativadas");
    }
    axum::serve(listener, router(db, storage, livekit))
        .with_graceful_shutdown(shutdown())
        .await?;
    Ok(())
}

// shortcut: open WebSockets delay the graceful stop until Docker kills the process.
async fn shutdown() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = term.recv() => {} }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

#[cfg(test)]
mod tests;
