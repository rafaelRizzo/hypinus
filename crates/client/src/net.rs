//! Blocking HTTP and WebSocket access. Call it only from background threads.

use std::{
    fs::{self, File},
    io::{self, Read},
    net::TcpStream,
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use futures::channel::mpsc::UnboundedSender;
use protocol::*;

use crate::session;
use serde::{Serialize, de::DeserializeOwned};
use tungstenite::{client::IntoClientRequest, stream::MaybeTlsStream};
use ureq::{
    Agent, Body, http,
    tls::{RootCerts, TlsConfig},
};

const TRANSFER_TIMEOUT: Duration = Duration::from_secs(1800);

#[expect(
    clippy::large_enum_variant,
    reason = "almost every value is an Event: boxing would only add an allocation"
)]
pub enum Net {
    /// The socket is (re)established: history may have gaps and must be reloaded.
    Connected,
    Disconnected,
    Event(Event),
}

#[derive(Clone)]
pub struct Api {
    agent: Agent,
    base: String,
    token: String,
    /// Sent when the event stream opens.
    status: Arc<Mutex<Status>>,
}

/// How every failure to reach the server starts.
const NO_CONNECTION: &str = "sem conexão";

/// Accepts HTTPS anywhere and plain HTTP only on this machine, so that
/// passwords never cross the network in clear text.
pub fn server_url(input: &str) -> Result<String, String> {
    let url = input.trim().trim_end_matches('/');
    let local = url.strip_prefix("http://").is_some_and(|rest| {
        let host = rest.split([':', '/']).next().unwrap_or_default();
        !rest.contains('@') && (host == "localhost" || host == "127.0.0.1")
    });
    if local {
        // Windows tries ::1 first for "localhost" and waits ~200 ms per connection
        // when only IPv4 listens, as with Docker.
        Ok(url.replacen("//localhost", "//127.0.0.1", 1))
    } else if url.starts_with("https://") {
        Ok(url.to_string())
    } else {
        Err("use https:// (http:// só em localhost)".into())
    }
}

fn read<T: DeserializeOwned>(
    result: Result<http::Response<Body>, ureq::Error>,
) -> Result<T, String> {
    let mut response = result.map_err(|e| format!("{NO_CONNECTION}: {e}"))?;
    let status = response.status();
    let body = response.body_mut();
    if status.is_success() {
        body.read_json()
            .map_err(|e| format!("resposta inválida: {e}"))
    } else {
        Err(body
            .read_to_string()
            .ok()
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| status.to_string()))
    }
}

impl Api {
    pub fn new(base: String) -> Self {
        // Trust the OS store, which is where companies install their internal CA.
        let tls = TlsConfig::builder()
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        let agent = Agent::config_builder()
            .tls_config(tls)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(15)))
            .build()
            .into();
        Self {
            agent,
            base,
            token: String::new(),
            status: Arc::default(),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}/api/{path}", self.base)
    }

    fn bearer(&self) -> String {
        format!("Bearer {}", self.token)
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        let request = self.agent.get(self.url(path));
        read(request.header("Authorization", self.bearer()).call())
    }

    pub fn post<T: DeserializeOwned>(&self, path: &str, body: impl Serialize) -> Result<T, String> {
        let request = self.agent.post(self.url(path));
        read(
            request
                .header("Authorization", self.bearer())
                .send_json(body),
        )
    }

    pub fn put<T: DeserializeOwned>(&self, path: &str, body: impl Serialize) -> Result<T, String> {
        let request = self.agent.put(self.url(path));
        read(
            request
                .header("Authorization", self.bearer())
                .send_json(body),
        )
    }

    pub fn delete<T: DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        let request = self.agent.delete(self.url(path));
        read(request.header("Authorization", self.bearer()).call())
    }

    /// Continues a session saved by an earlier run, if the server still accepts it.
    pub fn resume(base: String, token: String) -> Result<(Self, Member), String> {
        let mut api = Self::new(server_url(&base)?);
        api.token = token;
        let member = api.get("me")?;
        Ok((api, member))
    }

    pub fn saved(&self) -> session::Saved {
        session::Saved {
            url: self.base.clone(),
            token: self.token.clone(),
        }
    }

    pub fn search(
        &self,
        company: i64,
        channel: Option<i64>,
        term: &str,
    ) -> Result<Vec<Message>, String> {
        let url = self.url(&format!("companies/{company}/search"));
        let mut request = self.agent.get(url).query("q", term);
        if let Some(channel) = channel {
            request = request.query("channel", channel.to_string());
        }
        read(request.header("Authorization", self.bearer()).call())
    }

    /// Uploads a file straight to storage and returns its attachment id.
    pub fn upload(&self, channel: i64, path: &Path) -> Result<i64, String> {
        let failed = |error: &dyn std::fmt::Display| format!("falha ao enviar o anexo: {error}");
        let file = File::open(path).map_err(|e| failed(&e))?;
        let size = file.metadata().map_err(|e| failed(&e))?.len();
        if size == 0 || size > MAX_ATTACHMENT_BYTES {
            return Err("anexo vazio ou acima de 100 MB".into());
        }
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mime = mime_guess::from_path(path).first_or_octet_stream();
        let request = NewAttachment {
            file_name,
            mime: mime.essence_str().to_string(),
            size,
        };
        let slot: UploadSlot = self.post(&format!("channels/{channel}/attachments"), request)?;
        server_url(&slot.url)?;
        let response = self
            .agent
            .put(&slot.url)
            .config()
            .timeout_global(Some(TRANSFER_TIMEOUT))
            .build()
            .send(file)
            .map_err(|e| failed(&e))?;
        if response.status().is_success() {
            Ok(slot.id)
        } else {
            Err(failed(&response.status()))
        }
    }

    pub fn send_bytes(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        let request = self.agent.post(self.url(path));
        read(
            request
                .header("Authorization", self.bearer())
                .header("Content-Type", "application/octet-stream")
                .send(bytes),
        )
    }

    /// Downloads an attachment. `target` only appears once the file is complete.
    pub fn download(&self, id: i64, target: &Path) -> Result<(), String> {
        self.fetch(&format!("attachments/{id}"), target)
    }

    /// Downloads what the presigned link answered by `path` points to.
    pub fn fetch(&self, path: &str, target: &Path) -> Result<(), String> {
        let failed = |error: &dyn std::fmt::Display| format!("falha ao baixar: {error}");
        let download: Download = self.get(path)?;
        server_url(&download.url)?;
        let mut response = self
            .agent
            .get(&download.url)
            .config()
            .timeout_global(Some(TRANSFER_TIMEOUT))
            .build()
            .call()
            .map_err(|e| failed(&e))?;
        if !response.status().is_success() {
            return Err(failed(&response.status()));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| failed(&e))?;
        }
        let partial = target.with_extension("part");
        let mut file = File::create(&partial).map_err(|e| failed(&e))?;
        let mut body = response.body_mut().as_reader().take(MAX_ATTACHMENT_BYTES);
        io::copy(&mut body, &mut file).map_err(|e| failed(&e))?;
        drop(file);
        fs::rename(&partial, target).map_err(|e| failed(&e))
    }

    /// Registers when an invite is given, logs in otherwise.
    pub fn authenticate(
        &mut self,
        invite: String,
        username: String,
        password: String,
    ) -> Result<Member, String> {
        let session: Session = if invite.is_empty() {
            self.post("login", LoginRequest { username, password })?
        } else {
            let request = RegisterRequest {
                invite,
                username,
                password,
            };
            self.post("register", request)?
        };
        self.token = session.token;
        Ok(session.member)
    }

    pub fn wear(&self, status: Status) {
        *self.status.lock().unwrap_or_else(|e| e.into_inner()) = status;
    }

    fn stream_path(&self) -> String {
        let status = *self.status.lock().unwrap_or_else(|e| e.into_inner());
        let status = serde_json::to_string(&status).unwrap_or_default();
        format!("ws?status={}", status.trim_matches('"'))
    }

    /// Forwards server events from a dedicated thread, reconnecting forever.
    /// The thread ends once the receiver is dropped.
    pub fn listen(&self, sender: UnboundedSender<Net>) {
        let api = self.clone();
        thread::spawn(move || {
            while !sender.is_closed() {
                if let Err(error) = api.stream(&sender) {
                    eprintln!("websocket: {error}");
                }
                if sender.unbounded_send(Net::Disconnected).is_err() {
                    break;
                }
                thread::sleep(Duration::from_secs(3));
            }
        });
    }

    fn stream(&self, sender: &UnboundedSender<Net>) -> Result<(), Box<dyn std::error::Error>> {
        // http -> ws and https -> wss
        let mut request = self
            .url(&self.stream_path())
            .replacen("http", "ws", 1)
            .into_client_request()?;
        request
            .headers_mut()
            .insert("Authorization", self.bearer().parse()?);
        let (mut socket, _) = tungstenite::connect(request)?;

        // The server pings every 30s: silence means a dead connection (e.g. after sleep).
        let tcp: Option<&TcpStream> = match socket.get_ref() {
            MaybeTlsStream::Plain(tcp) => Some(tcp),
            MaybeTlsStream::Rustls(tls) => Some(&tls.sock),
            _ => None,
        };
        if let Some(tcp) = tcp {
            tcp.set_read_timeout(Some(Duration::from_secs(75)))?;
        }

        sender.unbounded_send(Net::Connected)?;
        loop {
            let message = socket.read()?;
            // The pings of the server make this notice that nobody listens anymore.
            if sender.is_closed() {
                return Ok(());
            }
            if let tungstenite::Message::Text(text) = message {
                sender.unbounded_send(Net::Event(serde_json::from_str(&text)?))?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::server_url;

    #[test]
    fn plain_http_only_on_this_machine() {
        assert_eq!(
            server_url(" https://chat.acme.com/ ").unwrap(),
            "https://chat.acme.com"
        );
        assert_eq!(
            server_url("http://localhost:3333").unwrap(),
            "http://127.0.0.1:3333"
        );
        assert!(server_url("http://127.0.0.1:3333").is_ok());
        assert!(server_url("http://chat.acme.com").is_err());
        assert!(server_url("http://localhost.evil.com").is_err());
        assert!(server_url("http://localhost:80@evil.com").is_err());
        assert!(server_url("chat.acme.com").is_err());
    }
}
