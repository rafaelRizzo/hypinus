//! Types and validation rules shared by server and client.

use serde::{Deserialize, Serialize};

pub const MAX_MESSAGE_CHARS: usize = 4000;
/// Messages per history request.
pub const HISTORY_PAGE: usize = 100;
pub const MAX_ATTACHMENT_BYTES: u64 = 100 * 1024 * 1024;
pub const MAX_ATTACHMENTS_PER_MESSAGE: usize = 10;

/// The only files that can be attached, by extension, with the type each one is
/// stored as. Nothing that runs: no programs, scripts, HTML or SVG.
const ATTACHMENT_TYPES: [(&str, &str); 27] = [
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("pdf", "application/pdf"),
    ("doc", "application/msword"),
    (
        "docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    ),
    ("xls", "application/vnd.ms-excel"),
    (
        "xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    ),
    ("ppt", "application/vnd.ms-powerpoint"),
    (
        "pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    ),
    ("odt", "application/vnd.oasis.opendocument.text"),
    ("ods", "application/vnd.oasis.opendocument.spreadsheet"),
    ("odp", "application/vnd.oasis.opendocument.presentation"),
    ("txt", "text/plain"),
    ("csv", "text/csv"),
    ("md", "text/markdown"),
    ("zip", "application/zip"),
    ("mp4", "video/mp4"),
    ("webm", "video/webm"),
    ("mov", "video/quicktime"),
    ("mkv", "video/x-matroska"),
    ("wav", "audio/wav"),
    ("mp3", "audio/mpeg"),
    ("ogg", "audio/ogg"),
    ("m4a", "audio/mp4"),
];

/// The type of a file that may be attached, or `None` when it may not.
pub fn attachment_mime(file_name: &str) -> Option<&'static str> {
    // Characters that reorder the text can disguise the real ending of a name.
    let disguised = file_name
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'));
    let (_, extension) = file_name.rsplit_once('.')?;
    ATTACHMENT_TYPES
        .iter()
        .find(|(allowed, _)| !disguised && extension.eq_ignore_ascii_case(allowed))
        .map(|(_, mime)| *mime)
}

/// The emojis accepted as reactions.
pub const REACTIONS: [&str; 10] = ["👍", "❤️", "😂", "😮", "😢", "🙏", "✅", "👏", "🔥", "🎉"];

pub const TAG_COLORS: [&str; 6] = ["red", "orange", "yellow", "green", "blue", "purple"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Member {
    pub id: i64,
    pub username: String,
    /// Created the instance: may create companies.
    pub is_owner: bool,
}

/// Who runs a company. The owner of the instance counts as owner where they administer.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Roles {
    pub owners: Vec<String>,
    pub admins: Vec<String>,
}

/// An organization isolated from the others of the instance.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Company {
    pub id: i64,
    pub name: String,
    /// The member administers this company.
    pub is_admin: bool,
    /// Only the ones the member was added to.
    pub servers: Vec<Server>,
}

/// A group of channels inside a company.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Server {
    pub id: i64,
    pub name: String,
    /// Changes with the picture, so clients can cache it by this name.
    pub icon: Option<String>,
    #[serde(default)]
    pub description: String,
    /// Markdown.
    #[serde(default)]
    pub rules: String,
}

/// What a server is for and how to behave in it. Either may be empty.
#[derive(Serialize, Deserialize)]
pub struct ServerAbout {
    pub description: String,
    pub rules: String,
}

#[derive(Serialize, Deserialize)]
pub struct NewCompany {
    pub name: String,
    /// The owner takes part as its administrator. Otherwise they get an invite for one.
    pub join: bool,
}

#[derive(Serialize, Deserialize)]
pub struct CreatedCompany {
    pub id: i64,
    pub invite: Option<String>,
}

/// How a member wants to be seen. `Invisible` never leaves the server for anyone else:
/// the member is simply listed as offline.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Online,
    Away,
    /// No sounds and no notifications.
    Dnd,
    Invisible,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SetStatus {
    #[serde(default)]
    pub status: Status,
}

/// Who of a company has a client connected, sorted.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Presence {
    pub company_id: i64,
    pub online: Vec<String>,
    /// Of the online ones, those who are not simply `Online`.
    #[serde(default)]
    pub statuses: std::collections::HashMap<String, Status>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelKind {
    Chat,
    Forum,
    Kanban,
    /// A room: members talk and share their screen while inside.
    Voice,
}

impl ChannelKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Forum => "forum",
            Self::Kanban => "kanban",
            Self::Voice => "voice",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Channel {
    pub id: i64,
    /// `None` for direct messages, which belong to the company.
    pub server_id: Option<i64>,
    pub name: String,
    pub kind: ChannelKind,
    pub private: bool,
    /// A direct message: `name` is the other member.
    pub dm: bool,
    /// Unread messages, counted up to 100.
    pub unread: u32,
    /// How many people fit, for rooms that have a limit.
    pub user_limit: Option<u32>,
    /// Seconds each member waits between messages. Zero: no slow mode.
    #[serde(default)]
    pub slow_seconds: u32,
}

/// The most people a room can hold.
pub const MAX_ROOM_USERS: u32 = 25;

#[derive(Serialize, Deserialize)]
pub struct NewChannel {
    pub name: String,
    pub kind: ChannelKind,
    pub private: bool,
    /// Only for rooms.
    #[serde(default)]
    pub user_limit: Option<u32>,
}

/// The choices offered. Administrators are never held back.
pub const SLOW_CHOICES: [u32; 6] = [0, 5, 10, 30, 60, 300];
pub const MAX_SLOW_SECONDS: u32 = 3600;

#[derive(Serialize, Deserialize)]
pub struct SlowMode {
    pub seconds: u32,
}

#[derive(Serialize, Deserialize)]
pub struct Rename {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub id: i64,
    pub channel_id: i64,
    pub topic_id: Option<i64>,
    pub author: String,
    pub edited: bool,
    #[serde(default)]
    pub pinned: bool,
    /// Only in the event that tells clients to drop it: history leaves it out.
    pub deleted: bool,
    /// Posted by a webhook, not by a member.
    pub bot: bool,
    pub body: String,
    /// Unix time in milliseconds.
    pub created_at: i64,
    pub reply_to: Option<Quote>,
    pub reactions: Vec<Reaction>,
    pub attachments: Vec<Attachment>,
}

/// The message being replied to, as shown above the reply.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Quote {
    pub id: i64,
    pub author: String,
    pub preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reaction {
    pub emoji: String,
    /// Usernames, sorted.
    pub members: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attachment {
    pub id: i64,
    pub file_name: String,
    pub mime: String,
    pub size: u64,
}

#[derive(Serialize, Deserialize)]
pub struct NewAttachment {
    pub file_name: String,
    pub mime: String,
    pub size: u64,
}

#[derive(Serialize, Deserialize)]
pub struct UploadSlot {
    pub id: i64,
    /// Presigned PUT URL.
    pub url: String,
}

#[derive(Serialize, Deserialize)]
pub struct Download {
    /// Presigned GET URL.
    pub url: String,
}

/// How far a member has read a channel.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadReceipt {
    pub channel_id: i64,
    pub username: String,
    pub last_read_id: i64,
}

#[derive(Serialize, Deserialize)]
pub struct History {
    pub messages: Vec<Message>,
    pub reads: Vec<ReadReceipt>,
    /// Who can see the channel.
    pub member_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Column {
    pub id: i64,
    pub name: String,
}

#[derive(Serialize, Deserialize)]
pub struct NewColumn {
    pub name: String,
}

/// A titled subject inside a forum or Kanban channel, with its own messages.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Topic {
    pub id: i64,
    pub channel_id: i64,
    pub title: String,
    pub description: String,
    /// Set for Kanban cards.
    pub column_id: Option<i64>,
    pub assignee: Option<String>,
    pub tags: Vec<i64>,
    pub author: String,
}

#[derive(Serialize, Deserialize)]
pub struct NewTopic {
    pub title: String,
    pub column_id: Option<i64>,
}

#[derive(Serialize, Deserialize)]
pub struct EditTopic {
    pub title: String,
    pub description: String,
    pub assignee: Option<String>,
    pub tags: Vec<i64>,
}

#[derive(Serialize, Deserialize)]
pub struct MoveTopic {
    pub column_id: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tag {
    pub id: i64,
    pub name: String,
    pub color: String,
}

#[derive(Serialize, Deserialize)]
pub struct NewTag {
    pub name: String,
    pub color: String,
}

/// Everything a forum or Kanban channel shows.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Board {
    pub columns: Vec<Column>,
    pub topics: Vec<Topic>,
    pub tags: Vec<Tag>,
    pub members: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Announcement {
    pub id: i64,
    pub author: String,
    pub body: String,
    pub acked: bool,
    /// Who confirmed, filled only for admins.
    pub acked_by: Vec<String>,
}

#[derive(Serialize, Deserialize)]
pub struct NewAnnouncement {
    pub body: String,
}

#[derive(Serialize, Deserialize)]
pub struct Webhook {
    /// Shown only once: the server keeps a hash.
    pub path: String,
}

#[derive(Serialize, Deserialize)]
pub struct WebhookPost {
    pub text: String,
}

#[derive(Serialize, Deserialize)]
pub struct RegisterRequest {
    pub invite: String,
    pub username: String,
    pub password: String,
}

#[derive(Serialize, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Serialize, Deserialize)]
pub struct Session {
    pub token: String,
    pub member: Member,
}

#[derive(Serialize, Deserialize)]
pub struct Invite {
    pub code: String,
}

#[derive(Serialize, Deserialize)]
pub struct SendMessage {
    pub body: String,
    pub topic_id: Option<i64>,
    pub reply_to: Option<i64>,
    pub attachments: Vec<i64>,
    /// Chosen by the client: resending the same id does not duplicate the message.
    pub client_id: String,
}

#[derive(Serialize, Deserialize)]
pub struct React {
    pub emoji: String,
}

#[derive(Serialize, Deserialize)]
pub struct MarkRead {
    pub message_id: i64,
}

#[derive(Serialize, Deserialize)]
pub struct EditMessage {
    pub body: String,
}

#[derive(Serialize, Deserialize)]
pub struct Username {
    pub username: String,
}

#[derive(Serialize, Deserialize)]
pub struct ChangePassword {
    pub current: String,
    pub new: String,
}

/// What it takes to enter a room.
#[derive(Serialize, Deserialize)]
pub struct CallToken {
    /// Address of the room server.
    pub url: String,
    pub token: String,
}

/// Who is inside a room. Empty when everyone left.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallState {
    pub channel_id: i64,
    pub participants: Vec<String>,
}

/// Someone writing in a conversation. Nothing says they stopped: it expires.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Typing {
    pub channel_id: i64,
    pub topic_id: Option<i64>,
    pub username: String,
}

#[derive(Serialize, Deserialize)]
pub struct StartTyping {
    pub topic_id: Option<i64>,
}

/// Pushed from server to client over the WebSocket.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum Event {
    MessageCreated(Message),
    /// Edited, deleted or reacted to.
    MessageChanged(Message),
    Read(ReadReceipt),
    ChannelsChanged,
    /// Topics, columns or tags changed.
    BoardChanged,
    AnnouncementsChanged,
    Presence(Presence),
    VoiceChanged(CallState),
    Typing(Typing),
}

/// Companies, servers, channels and columns.
pub const MAX_NAME_CHARS: usize = 40;
pub const MAX_TAG_CHARS: usize = 24;
/// Topics and cards.
pub const MAX_TITLE_CHARS: usize = 120;

pub const MAX_DESCRIPTION_CHARS: usize = 200;

/// Text that may be left blank.
pub fn valid_optional(text: &str, max: usize) -> bool {
    text.chars().count() <= max && !text.contains('\0')
}

/// `:` is what separates the people of a direct message.
pub fn valid_channel_name(name: &str) -> bool {
    valid_text(name, MAX_NAME_CHARS) && !name.contains(':')
}

pub fn valid_username(name: &str) -> bool {
    (3..=32).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b))
}

pub fn valid_password(password: &str) -> bool {
    (8..=128).contains(&password.chars().count())
}

/// Non blank text of at most `max` characters that PostgreSQL can store.
pub fn valid_text(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= max && !text.contains('\0')
}

pub fn valid_body(body: &str) -> bool {
    valid_text(body, MAX_MESSAGE_CHARS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_listed_files_can_be_attached() {
        assert_eq!(attachment_mime("a.PDF"), Some("application/pdf"));
        assert_eq!(attachment_mime("foto.final.jpeg"), Some("image/jpeg"));
        for refused in [
            "a.exe",
            "a.msi",
            "a.bat",
            "a.ps1",
            "a.js",
            "a.html",
            "a.svg",
            "a.pdf.exe",
            "a.exe.",
            "a.pdf ",
            "sem-extensao",
            "a\u{202e}fdp.pdf",
        ] {
            assert_eq!(attachment_mime(refused), None, "{refused}");
        }
    }

    #[test]
    fn validation() {
        assert!(valid_username("ana.silva_1"));
        assert!(!valid_username("ab"));
        assert!(!valid_username("Ana"));
        assert!(!valid_username("a b c"));
        assert!(valid_password("12345678"));
        assert!(!valid_password("1234567"));
        assert!(valid_body("oi"));
        assert!(!valid_body("  \n"));
        assert!(!valid_body("a\0"));
        assert!(!valid_body(&"é".repeat(MAX_MESSAGE_CHARS + 1)));
    }
}
