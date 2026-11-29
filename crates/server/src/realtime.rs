//! Server push: who receives each event, who is online and the WebSocket itself.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use axum::{
    Json,
    extract::{
        Query, State,
        ws::{self, Utf8Bytes, WebSocket, WebSocketUpgrade},
    },
    http::HeaderMap,
    response::Response,
};
use protocol::{Event, Presence, SetStatus, Status};
use sqlx::PgPool;
use tokio::sync::broadcast;

use crate::{
    App, Result, access,
    auth::{Auth, bearer, digest},
};

/// An event already serialized, so that a thousand sockets do not encode it a
/// thousand times, and the member ids allowed to receive it. Nothing goes to everyone.
#[derive(Clone)]
pub struct Envelope {
    audience: Arc<HashSet<i64>>,
    json: Utf8Bytes,
}

impl App {
    fn broadcast(&self, audience: HashSet<i64>, event: &Event) {
        match serde_json::to_string(event) {
            // Errors only when nobody is connected.
            Ok(json) => {
                let _ = self.events.send(Envelope {
                    audience: Arc::new(audience),
                    json: json.into(),
                });
            }
            Err(error) => eprintln!("internal error: {error}"),
        }
    }

    /// For events carrying channel content: they reach only who can see the channel.
    pub async fn publish_in(&self, channel: i64, event: Event) -> Result<()> {
        let audience = access::channel_audience(&self.db, channel).await?;
        self.broadcast(audience, &event);
        Ok(())
    }

    /// For "something changed" signals of a company, without content.
    pub async fn publish_company(&self, company: i64, event: Event) -> Result<()> {
        let audience = access::company_audience(&self.db, company).await?;
        self.broadcast(audience, &event);
        Ok(())
    }

    /// Counts a socket in or out and tells who needs to know.
    async fn presence(&self, member: i64, joined: bool, status: Status) -> Result<()> {
        let rows = self.colleagues(member).await?;
        let mut online = self.online.lock().unwrap_or_else(|e| e.into_inner());
        let entry = online.entry(member).or_default();
        if joined {
            entry.sockets += 1;
            entry.status = status;
        } else {
            entry.sockets = entry.sockets.saturating_sub(1);
        }
        // Arriving or leaving unseen must not even send an unchanged list to others.
        let only = (entry.status == Status::Invisible).then_some(member);
        if entry.sockets == 0 {
            online.remove(&member);
        }
        self.announce(&rows, &online, only);
        Ok(())
    }

    /// Sends the new name of a member to everyone who lists them.
    pub async fn renamed(&self, member: i64) -> Result<()> {
        let rows = self.colleagues(member).await?;
        {
            let only = self.invisible(member).then_some(member);
            let online = self.online.lock().unwrap_or_else(|e| e.into_inner());
            self.announce(&rows, &online, only);
        }
        for company in rows.chunk_by(|a, b| a.0 == b.0) {
            self.publish_company(company[0].0, Event::ChannelsChanged)
                .await?;
        }
        Ok(())
    }

    /// Everyone of each company of the member: (company, member id, username).
    async fn colleagues(&self, member: i64) -> Result<Vec<(i64, i64, String)>> {
        Ok(sqlx::query_as(
            "SELECT cm.company_id, m.id, m.username FROM company_members mine
             JOIN company_members cm ON cm.company_id = mine.company_id AND cm.disabled_at IS NULL
             JOIN members m ON m.id = cm.member_id
             WHERE mine.member_id = $1 AND mine.disabled_at IS NULL
             ORDER BY cm.company_id, m.username",
        )
        .bind(member)
        .fetch_all(&self.db)
        .await?)
    }

    /// Tells each company who of theirs is online. `only` restricts who receives it.
    // shortcut: someone who joins a company while connected shows up on reconnect.
    // Called with the lock held, so that lists arrive in order.
    fn announce(
        &self,
        rows: &[(i64, i64, String)],
        online: &HashMap<i64, Connected>,
        only: Option<i64>,
    ) {
        for company in rows.chunk_by(|a, b| a.0 == b.0) {
            let audience = match only {
                Some(member) => HashSet::from([member]),
                None => company.iter().map(|(_, id, _)| *id).collect(),
            };
            let visible: Vec<_> = company
                .iter()
                .filter_map(|(_, id, name)| Some((name, online.get(id)?.status)))
                .filter(|(_, status)| *status != Status::Invisible)
                .collect();
            let event = Event::Presence(Presence {
                company_id: company[0].0,
                online: visible.iter().map(|(name, _)| (*name).clone()).collect(),
                statuses: visible
                    .iter()
                    .filter(|(_, status)| *status != Status::Online)
                    .map(|(name, status)| ((*name).clone(), *status))
                    .collect(),
            });
            self.broadcast(audience, &event);
        }
    }

    pub fn invisible(&self, member: i64) -> bool {
        let online = self.online.lock().unwrap_or_else(|e| e.into_inner());
        online
            .get(&member)
            .is_some_and(|c| c.status == Status::Invisible)
    }
}

/// A member with at least one open socket.
#[derive(Default)]
pub struct Connected {
    sockets: usize,
    status: Status,
}

pub async fn set_status(
    State(app): State<App>,
    Auth(member): Auth,
    Json(req): Json<SetStatus>,
) -> Result<Json<()>> {
    let rows = app.colleagues(member.id).await?;
    let mut online = app.online.lock().unwrap_or_else(|e| e.into_inner());
    // Not connected: the socket brings the status when it opens.
    if let Some(connected) = online.get_mut(&member.id) {
        connected.status = req.status;
        app.announce(&rows, &online, None);
    }
    Ok(Json(()))
}

pub async fn events(
    State(app): State<App>,
    Auth(member): Auth,
    // In the address, so that an invisible member is never seen arriving.
    Query(connect): Query<SetStatus>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    let session = digest(bearer(&headers).unwrap_or_default());
    upgrade.on_upgrade(move |socket| async move {
        // Subscribe first: the new socket also receives the list that includes it.
        let events = app.events.subscribe();
        // A failure only leaves the online list stale: it is already logged.
        let _ = app.presence(member.id, true, connect.status).await;
        forward(socket, events, app.db.clone(), session, member.id).await;
        let left = if app.invisible(member.id) {
            Status::Invisible
        } else {
            Status::Online
        };
        let _ = app.presence(member.id, false, left).await;
    })
}

async fn session_alive(db: &PgPool, session: &[u8]) -> bool {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sessions WHERE token_hash = $1 AND expires_at > now())",
    )
    .bind(session)
    .fetch_one(db)
    .await
    .unwrap_or(false)
}

// Closing on any problem (including a lagging client) is safe: the client
// reconnects and reloads history.
async fn forward(
    mut socket: WebSocket,
    mut events: broadcast::Receiver<Envelope>,
    db: PgPool,
    session: Vec<u8>,
    member: i64,
) {
    let mut ping = tokio::time::interval(Duration::from_secs(30));
    loop {
        let outgoing = tokio::select! {
            received = events.recv() => {
                let Ok(envelope) = received else { break };
                if !envelope.audience.contains(&member) {
                    continue;
                }
                // Shared bytes: cloning does not copy the text.
                ws::Message::Text(envelope.json)
            }
            // Logout or expiry also ends the stream, within one ping.
            _ = ping.tick() => {
                if !session_alive(&db, &session).await {
                    break;
                }
                ws::Message::Ping(Default::default())
            }
            incoming = socket.recv() => match incoming {
                Some(Ok(_)) => continue,
                _ => break,
            },
        };
        if socket.send(outgoing).await.is_err() {
            break;
        }
    }
}
