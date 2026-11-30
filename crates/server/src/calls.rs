//! Rooms on LiveKit. This server only decides who may enter, tells who is inside and
//! throws out whoever lost access: audio and video never pass through it.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as BASE64};
use hmac::{Hmac, KeyInit, Mac};
use protocol::*;
use serde_json::{Value, json};
use sha2::Sha256;

use crate::{App, Error, Result, access, audit::audit, auth::Auth, internal};

/// Long enough to connect: LiveKit renews the token of who is connected.
const TOKEN_SECONDS: u64 = 600;
/// How often the rooms are looked at.
const WATCH_EVERY: Duration = Duration::from_secs(2);
const ROOM_PREFIX: &str = "channel-";

#[derive(Clone)]
pub struct Livekit {
    /// How clients reach it (`ws://` or `wss://`).
    url: String,
    /// How this server reaches its API.
    api: String,
    key: String,
    secret: String,
}

/// Who is inside each room, by channel.
pub type Rooms = Arc<Mutex<HashMap<i64, Vec<String>>>>;

impl Livekit {
    /// A room server that is never reached: tokens are still signed.
    #[cfg(test)]
    pub fn fake() -> Self {
        Self {
            url: "ws://127.0.0.1:9".into(),
            api: "http://127.0.0.1:9".into(),
            key: "chave".into(),
            secret: "segredo-com-bastante-tamanho-aqui".into(),
        }
    }

    /// `None` when `LIVEKIT_API_KEY` is unset: the instance runs without rooms.
    pub fn from_env() -> std::result::Result<Option<Self>, Box<dyn std::error::Error>> {
        let Some(key) = std::env::var("LIVEKIT_API_KEY")
            .ok()
            .filter(|key| !key.is_empty())
        else {
            return Ok(None);
        };
        let var = |name: &str| std::env::var(name).map_err(|_| format!("{name} is not set"));
        let url = var("LIVEKIT_URL")?;
        let api =
            std::env::var("LIVEKIT_API_URL").unwrap_or_else(|_| url.replacen("ws", "http", 1));
        Ok(Some(Self {
            url,
            api,
            key,
            secret: var("LIVEKIT_API_SECRET")?,
        }))
    }

    /// A signed JWT granting `video` to `identity`. Others in the room read
    /// `metadata`, which a participant cannot change.
    fn token(&self, identity: &str, metadata: &str, video: Value) -> Result<String> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(internal)?
            .as_secs();
        let header = BASE64.encode(br#"{"alg":"HS256","typ":"JWT"}"#);
        let claims = json!({
            "iss": self.key,
            "sub": identity,
            "name": identity,
            "metadata": metadata,
            "nbf": now.saturating_sub(10),
            "exp": now + TOKEN_SECONDS,
            "video": video,
        });
        let body = format!("{header}.{}", BASE64.encode(claims.to_string()));
        let mut mac = Hmac::<Sha256>::new_from_slice(self.secret.as_bytes()).map_err(internal)?;
        mac.update(body.as_bytes());
        Ok(format!(
            "{body}.{}",
            BASE64.encode(mac.finalize().into_bytes())
        ))
    }

    /// One call to the room service.
    async fn call(&self, method: &str, grant: Value, request: Value) -> Result<Value> {
        let url = format!("{}/twirp/livekit.RoomService/{method}", self.api);
        let bearer = format!("Bearer {}", self.token("hypinu-server", "", grant)?);
        tokio::task::spawn_blocking(move || {
            let agent: ureq::Agent = ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(5)))
                .build()
                .into();
            agent
                .post(&url)
                .header("Authorization", bearer)
                .send_json(request)
                .and_then(|mut response| response.body_mut().read_json())
                .map_err(internal)
        })
        .await
        .map_err(internal)?
    }

    /// Who is inside each room right now.
    async fn occupancy(&self) -> Result<HashMap<i64, Vec<String>>> {
        let rooms = self
            .call("ListRooms", json!({ "roomList": true }), json!({}))
            .await?;
        let mut occupancy = HashMap::new();
        for room in rooms["rooms"].as_array().into_iter().flatten() {
            let Some(name) = room["name"].as_str() else {
                continue;
            };
            let Some(channel) = name
                .strip_prefix(ROOM_PREFIX)
                .and_then(|id| id.parse::<i64>().ok())
            else {
                continue;
            };
            let grant = json!({ "roomAdmin": true, "room": name });
            let inside = self
                .call("ListParticipants", grant, json!({ "room": name }))
                .await?;
            let mut names: Vec<String> = inside["participants"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| p["identity"].as_str().map(str::to_string))
                .collect();
            names.sort();
            if !names.is_empty() {
                occupancy.insert(channel, names);
            }
        }
        Ok(occupancy)
    }

    /// Creates the room with its limit, which the room server then enforces even
    /// when two people enter at once. Does nothing to a room that already exists.
    async fn create(&self, channel: i64, limit: u32) -> Result<()> {
        let request = json!({
            "name": format!("{ROOM_PREFIX}{channel}"),
            "maxParticipants": limit,
        });
        self.call("CreateRoom", json!({ "roomCreate": true }), request)
            .await?;
        Ok(())
    }

    #[cfg(test)]
    pub async fn delete(&self, channel: i64) -> Result<()> {
        let request = json!({ "room": format!("{ROOM_PREFIX}{channel}") });
        self.call("DeleteRoom", json!({ "roomCreate": true }), request)
            .await?;
        Ok(())
    }

    /// The limit the room server holds for a room, if the room exists.
    #[cfg(test)]
    pub async fn limit_of(&self, channel: i64) -> Result<Option<u64>> {
        let rooms = self
            .call("ListRooms", json!({ "roomList": true }), json!({}))
            .await?;
        let name = format!("{ROOM_PREFIX}{channel}");
        Ok(rooms["rooms"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|room| room["name"] == name)
            .and_then(|room| room["max_participants"].as_u64()))
    }

    async fn remove(&self, channel: i64, identity: &str) -> Result<()> {
        let room = format!("{ROOM_PREFIX}{channel}");
        let grant = json!({ "roomAdmin": true, "room": room });
        let request = json!({ "room": room, "identity": identity });
        self.call("RemoveParticipant", grant, request).await?;
        Ok(())
    }
}

fn livekit(app: &App) -> Result<&Livekit> {
    app.livekit.as_ref().ok_or(Error(
        StatusCode::SERVICE_UNAVAILABLE,
        "salas não configuradas no servidor",
    ))
}

/// A token to enter a room or call a direct message, for who can see the channel.
pub async fn join(
    State(app): State<App>,
    Auth(member): Auth,
    Path(channel): Path<i64>,
) -> Result<Json<CallToken>> {
    let role = access::channel(&app.db, channel, member.id).await?;
    let livekit = livekit(&app)?;
    let (name, limit): (String, Option<i32>) = sqlx::query_as(
        "SELECT name, user_limit FROM channels
             WHERE id = $1 AND (kind = 'voice' OR dm_key IS NOT NULL)",
    )
    .bind(channel)
    .fetch_optional(&app.db)
    .await?
    .ok_or(Error(StatusCode::NOT_FOUND, "sala não existe"))?;
    if let Some(limit) = limit {
        let limit = limit as u32;
        // Said here in words: the room server would only refuse the connection.
        let full = app
            .rooms
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&channel)
            .is_some_and(|inside| {
                inside.len() >= limit as usize && !inside.contains(&member.username)
            });
        if full {
            return Err(Error(StatusCode::CONFLICT, "a sala está cheia"));
        }
        livekit.create(channel, limit).await?;
    }
    let grant = json!({
        "roomJoin": true,
        "room": format!("{ROOM_PREFIX}{channel}"),
        "canPublish": true,
        "canSubscribe": true,
        "canPublishData": false,
    });
    // The id stays the same when the name changes.
    let token = livekit.token(&member.username, &member.id.to_string(), grant)?;
    audit(
        &app.db,
        Some(role.company_id),
        &member.username,
        "room_joined",
        &name,
    )
    .await?;
    Ok(Json(CallToken {
        url: livekit.url.clone(),
        token,
    }))
}

/// Who is in the rooms of the company the member can see.
pub async fn list(
    State(app): State<App>,
    Auth(member): Auth,
    Path(company): Path<i64>,
) -> Result<Json<Vec<CallState>>> {
    access::company(&app.db, company, member.id).await?;
    let visible: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM channels
         WHERE company_id = $1 AND (kind = 'voice' OR dm_key IS NOT NULL) AND can_see(id, $2)",
    )
    .bind(company)
    .bind(member.id)
    .fetch_all(&app.db)
    .await?;
    let rooms = app.rooms.lock().unwrap_or_else(|e| e.into_inner());
    Ok(Json(
        visible
            .into_iter()
            .filter_map(|channel_id| {
                rooms.get(&channel_id).map(|participants| CallState {
                    channel_id,
                    participants: participants.clone(),
                })
            })
            .collect(),
    ))
}

/// Removes from the room whoever may no longer see its channel, and returns the rest.
async fn enforce(
    app: &App,
    livekit: &Livekit,
    channel: i64,
    names: Vec<String>,
) -> Result<Vec<String>> {
    let allowed: Vec<String> = sqlx::query_scalar(
        "SELECT username FROM members WHERE username = ANY($2) AND can_see($1, id)",
    )
    .bind(channel)
    .bind(&names)
    .fetch_all(&app.db)
    .await?;
    for name in &names {
        if !allowed.contains(name) {
            livekit.remove(channel, name).await?;
        }
    }
    Ok(names.into_iter().filter(|n| allowed.contains(n)).collect())
}

async fn look(app: &App, livekit: &Livekit) -> Result<()> {
    let mut seen = HashMap::new();
    for (channel, names) in livekit.occupancy().await? {
        let names = enforce(app, livekit, channel, names).await?;
        if !names.is_empty() {
            seen.insert(channel, names);
        }
    }
    let changed: Vec<CallState> = {
        let mut rooms = app.rooms.lock().unwrap_or_else(|e| e.into_inner());
        let mut changed: Vec<CallState> = seen
            .iter()
            .filter(|(channel, names)| rooms.get(channel) != Some(names))
            .map(|(channel, names)| CallState {
                channel_id: *channel,
                participants: names.clone(),
            })
            .collect();
        changed.extend(
            rooms
                .keys()
                .filter(|channel| !seen.contains_key(channel))
                .map(|channel| CallState {
                    channel_id: *channel,
                    participants: Vec::new(),
                }),
        );
        *rooms = seen;
        changed
    };
    for state in changed {
        app.publish_in(state.channel_id, Event::VoiceChanged(state))
            .await?;
    }
    Ok(())
}

/// Keeps the picture of the rooms up to date for as long as the server runs.
// shortcut: one poll per server process: use LiveKit webhooks when running replicas.
pub async fn watch(app: App) {
    let Some(livekit) = app.livekit.clone() else {
        return;
    };
    let mut interval = tokio::time::interval(WATCH_EVERY);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut failing = false;
    loop {
        interval.tick().await;
        // Said once, not every two seconds, while the room server is away.
        match look(&app, &livekit).await {
            Ok(()) => failing = false,
            Err(error) if !failing => {
                failing = true;
                eprintln!("salas indisponíveis: {}", error.1);
            }
            Err(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_signed_and_scoped() {
        let livekit = Livekit {
            url: "ws://x".into(),
            api: "http://x".into(),
            key: "chave".into(),
            secret: "segredo-com-bastante-tamanho-aqui".into(),
        };
        let token = livekit
            .token("ana", "7", json!({ "room": "channel-1", "roomJoin": true }))
            .unwrap();
        let parts: Vec<&str> = token.split('.').collect();
        assert_eq!(parts.len(), 3);
        let claims: Value = serde_json::from_slice(&BASE64.decode(parts[1]).unwrap()).unwrap();
        assert_eq!(claims["sub"], "ana");
        assert_eq!(claims["metadata"], "7");
        assert_eq!(claims["iss"], "chave");
        assert_eq!(claims["video"]["room"], "channel-1");
        let mut mac = Hmac::<Sha256>::new_from_slice(livekit.secret.as_bytes()).unwrap();
        mac.update(format!("{}.{}", parts[0], parts[1]).as_bytes());
        assert!(mac.verify_slice(&BASE64.decode(parts[2]).unwrap()).is_ok());
    }
}
