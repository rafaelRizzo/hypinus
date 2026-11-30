//! What a signed in client knows. The message list and its virtualized view
//! only change through the methods here, so they never disagree.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    time::Instant,
};

use gpui_kit::{ListAlignment, ListState, Task, px};
use protocol::*;

use crate::{
    actions::{
        calls::InCall,
        outbox::{Outgoing, is_local},
    },
    media,
    net::Api,
    settings::{self, Device, Devices, Muted},
    ui::ShareChoice,
};

/// What is being fetched, to show placeholders instead of an empty screen.
#[derive(Default)]
pub struct Loading {
    pub workspace: bool,
    pub history: bool,
    pub board: bool,
}

pub struct Chat {
    pub api: Api,
    pub member: Member,
    pub companies: Vec<Company>,
    /// Current company, zero while the member has none.
    pub company: i64,
    /// Current server of the company.
    pub server: Option<i64>,
    /// The direct messages are open instead of a server.
    pub direct: bool,
    /// Channels and direct messages of the current company.
    pub channels: Vec<Channel>,
    pub current: i64,
    pub loading: Loading,
    /// Open topic or card of the current channel.
    pub topic: Option<i64>,
    pub messages: Vec<Message>,
    /// Newest page of the streams already seen, to show them at once on return.
    /// Memory only: company messages are never written to this computer.
    pub cache: HashMap<(i64, Option<i64>), Vec<Message>>,
    /// Message just jumped to, marked for a moment.
    pub highlight: Option<i64>,
    /// One item per message: only the visible ones are laid out.
    pub list: ListState,
    pub online: bool,
    pub replying: Option<Quote>,
    /// Message whose reaction bar is open.
    pub picking: Option<i64>,
    /// Own message being rewritten in the composer.
    pub editing: Option<i64>,
    /// Search results on screen.
    pub results: Option<Vec<Message>>,
    /// Showing the page that ends at this old message instead of the newest one.
    pub anchor: Option<i64>,
    /// Topic whose title and description are loaded into the edit fields.
    pub loaded_topic: Option<i64>,
    /// Admins: column and tag controls are showing on the board.
    pub admin_open: bool,
    /// Whether there are messages older than the first one. `None` until loaded.
    pub has_older: Option<bool>,
    /// Who is connected, by company.
    pub presence: HashMap<i64, Vec<String>>,
    /// Everyone of the current company, loaded when a dialog needs it.
    pub people: Vec<String>,
    /// Members of the current server, loaded when a dialog needs it.
    pub server_people: Vec<String>,
    /// Who can see the current channel.
    pub members: Vec<String>,
    /// Owners and administrators of the company.
    pub roles: Roles,
    /// Kind and visibility chosen for the next channel.
    pub new_kind: ChannelKind,
    pub new_private: bool,
    /// Picture chosen for the next server.
    pub new_icon: Option<PathBuf>,
    pub emojis_open: bool,
    pub board: Board,
    pub announcements: Vec<Announcement>,
    pub announcements_open: bool,
    /// Files chosen or recorded, sent with the next message.
    pub pending: Vec<PathBuf>,
    /// Images already on disk, by attachment id.
    pub images: HashMap<i64, PathBuf>,
    /// Pixel size of those images, to lay them out in their own proportion.
    pub dimensions: HashMap<i64, (u32, u32)>,
    /// Files saved since the app opened, by attachment id.
    pub saved: HashMap<i64, PathBuf>,
    /// Shapes of the voice messages already downloaded, by attachment id.
    pub waveforms: HashMap<i64, media::Waveform>,
    /// Shapes of the audios being written or sent, by file.
    pub draft_waves: HashMap<PathBuf, media::Waveform>,
    /// Server pictures on disk, by their key.
    pub icons: HashMap<String, PathBuf>,
    /// Who is inside each room, by channel.
    pub rooms: HashMap<i64, Vec<String>>,
    /// The room this client is in.
    pub call: Option<InCall>,
    /// What the next screen share will send.
    pub share: ShareChoice,
    /// Chosen microphone and speaker.
    pub devices: Devices,
    pub sounds: bool,
    /// Pinned messages of the conversation, while their dialog is open.
    pub pins: Vec<Message>,
    pub muted: Muted,
    /// How this member wants to be seen.
    pub status: Status,
    /// By company, of those online who are not simply online.
    pub statuses: HashMap<i64, HashMap<String, Status>>,
    /// Silenced channels where someone called this member by name.
    pub mentioned: HashSet<i64>,
    pub sidebar_width: f32,
    pub members_width: f32,
    /// The list of who is in the channel, on the right.
    pub members_open: bool,
    /// Limit of the next room, None for no limit.
    pub new_limit: Option<u32>,
    /// Slow mode chosen in the channel settings, saved with them.
    pub new_slow: u32,
    /// When each channel in slow mode takes the next message.
    pub slow_until: std::collections::HashMap<i64, Instant>,
    /// Until when each (channel, topic, username) is shown as writing.
    pub typing: std::collections::HashMap<(i64, Option<i64>, String), Instant>,
    /// Where and when this member last announced to be writing.
    pub typing_sent: Option<((i64, Option<i64>), Instant)>,
    /// When the last message sound played, so that a burst sounds once.
    pub last_sound: Option<Instant>,
    /// Microphones and speakers found, loaded when the account dialog opens.
    pub audio_devices: (Vec<Device>, Vec<Device>),
    /// Picture open in the large view, with its zoom.
    pub viewing: Option<(Attachment, f32)>,
    /// The picture whose destination is being chosen.
    pub forwarding: Option<Attachment>,
    pub requested: HashSet<i64>,
    pub recorder: Option<media::Recorder>,
    pub player: Option<media::Player>,
    /// Last message this client reported as read.
    pub read_sent: i64,
    /// Messages not yet accepted by the server, oldest first.
    pub outbox: Vec<Outgoing>,
    /// The one being sent right now.
    pub sending: Option<i64>,
    /// How many were queued, to number the local ones.
    pub sent: i64,
    pub _events: Task<()>,
}

impl Chat {
    pub fn new(api: Api, member: Member, events: Task<()>) -> Self {
        let muted = settings::load()
            .muted_per_server
            .remove(api.base())
            .unwrap_or_default();
        Self {
            api,
            member,
            companies: Vec::new(),
            company: 0,
            server: None,
            channels: Vec::new(),
            current: 0,
            loading: Loading {
                workspace: true,
                ..Loading::default()
            },
            topic: None,
            messages: Vec::new(),
            cache: HashMap::new(),
            highlight: None,
            list: ListState::new(0, ListAlignment::Bottom, px(400.)),
            online: false,
            replying: None,
            picking: None,
            editing: None,
            results: None,
            anchor: None,
            loaded_topic: None,
            admin_open: false,
            has_older: None,
            presence: HashMap::new(),
            people: Vec::new(),
            server_people: Vec::new(),
            members: Vec::new(),
            roles: Roles::default(),
            new_kind: ChannelKind::Chat,
            new_private: false,
            new_icon: None,
            emojis_open: false,
            board: Board::default(),
            announcements: Vec::new(),
            announcements_open: false,
            pending: Vec::new(),
            images: HashMap::new(),
            dimensions: HashMap::new(),
            saved: HashMap::new(),
            waveforms: HashMap::new(),
            draft_waves: HashMap::new(),
            icons: HashMap::new(),
            rooms: HashMap::new(),
            direct: false,
            call: None,
            share: ShareChoice::default(),
            devices: settings::load().devices,
            sounds: settings::load().sounds,
            pins: Vec::new(),
            muted,
            status: settings::load().status,
            statuses: HashMap::new(),
            mentioned: HashSet::new(),
            sidebar_width: settings::load().sidebar_width,
            members_width: settings::load().members_width,
            members_open: settings::load().members_open,
            new_limit: None,
            new_slow: 0,
            slow_until: Default::default(),
            typing: Default::default(),
            typing_sent: None,
            last_sound: None,
            audio_devices: (Vec::new(), Vec::new()),
            viewing: None,
            forwarding: None,
            requested: HashSet::new(),
            recorder: None,
            player: None,
            read_sent: 0,
            outbox: Vec::new(),
            sending: None,
            sent: 0,
            _events: events,
        }
    }

    pub fn company(&self) -> Option<&Company> {
        self.companies.iter().find(|c| c.id == self.company)
    }

    /// Whether the member administers the current company.
    pub fn is_admin(&self) -> bool {
        self.company().is_some_and(|c| c.is_admin)
    }

    pub fn server(&self) -> Option<&Server> {
        let id = self.server?;
        self.company()?.servers.iter().find(|s| s.id == id)
    }

    /// `None` is offline. Only the member sees their own invisibility.
    pub fn status_of(&self, username: &str) -> Option<Status> {
        if username == self.member.username {
            return self.online.then_some(self.status);
        }
        self.online_in_company(username).then(|| {
            self.statuses
                .get(&self.company)
                .and_then(|names| names.get(username))
                .copied()
                .unwrap_or_default()
        })
    }

    pub fn online_in_company(&self, username: &str) -> bool {
        if username == self.member.username {
            return self.online;
        }
        self.presence
            .get(&self.company)
            .is_some_and(|names| names.iter().any(|n| n == username))
    }

    /// The channel to open on a server: a plain chat one when there is any.
    pub fn first_channel(&self, server: Option<i64>) -> Option<i64> {
        let mut here = self.channels.iter().filter(|c| c.server_id == server);
        let first = here.clone().find(|c| c.kind == ChannelKind::Chat);
        first.or_else(|| here.next()).map(|c| c.id)
    }

    pub fn channel(&self) -> Option<&Channel> {
        self.channels.iter().find(|c| c.id == self.current)
    }

    pub fn channel_mut(&mut self, id: i64) -> Option<&mut Channel> {
        self.channels.iter_mut().find(|c| c.id == id)
    }

    pub fn kind(&self) -> ChannelKind {
        self.channel().map_or(ChannelKind::Chat, |c| c.kind)
    }

    /// Whether a stream of messages is on screen (not a forum list or a board).
    pub fn showing_messages(&self) -> bool {
        self.kind() == ChannelKind::Chat || self.topic.is_some()
    }

    pub fn belongs_here(&self, message: &Message) -> bool {
        message.channel_id == self.current && message.topic_id == self.topic
    }

    fn position(&self, id: i64) -> Result<usize, usize> {
        self.messages.binary_search_by_key(&id, |m| m.id)
    }

    /// Keeps messages ordered and unique: they arrive from history and events.
    pub fn insert(&mut self, message: Message) {
        if !self.belongs_here(&message) {
            return;
        }
        match self.position(message.id) {
            Ok(index) => {
                self.messages[index] = message;
                self.list.splice(index..index + 1, 1);
            }
            Err(index) => {
                self.messages.insert(index, message);
                self.list.splice(index..index, 1);
                self.remeasure(index + 1);
            }
        }
    }

    /// Measures a row again after something about it changed.
    pub fn touch(&self, id: i64) {
        if let Ok(index) = self.position(id) {
            self.remeasure(index);
        }
    }

    /// Takes one row off the screen, if it is there.
    pub fn drop_row(&mut self, id: i64) {
        if let Ok(index) = self.position(id) {
            self.messages.remove(index);
            self.list.splice(index..index + 1, 0);
            self.remeasure(index);
        }
    }

    /// Takes a deleted message off the screen, and the quotes that point to it.
    fn remove(&mut self, id: i64) {
        if let Ok(index) = self.position(id) {
            self.messages.remove(index);
            self.list.splice(index..index + 1, 0);
            self.remeasure(index);
        }
        for (index, message) in self.messages.iter_mut().enumerate() {
            if message.reply_to.as_ref().is_some_and(|q| q.id == id) {
                message.reply_to = None;
                self.list.splice(index..index + 1, 1);
            }
        }
        if let Some(results) = &mut self.results {
            results.retain(|m| m.id != id);
        }
        if self.replying.as_ref().is_some_and(|q| q.id == id) {
            self.replying = None;
        }
    }

    /// Replaces a message already on screen, or drops it if it was deleted.
    pub fn update(&mut self, message: Message) {
        if message.deleted {
            return self.remove(message.id);
        }
        if let Ok(index) = self.position(message.id) {
            self.messages[index] = message;
            self.list.splice(index..index + 1, 1);
        }
    }

    /// Adds an older page on top without moving what is being read.
    pub fn prepend(&mut self, older: Vec<Message>) {
        let added = older.len();
        self.messages.splice(0..0, older);
        self.list.splice(0..0, added);
        self.remeasure(added);
    }

    /// A row depends on the one before it (grouping, day): measure it again.
    fn remeasure(&self, index: usize) {
        if index < self.messages.len() {
            self.list.splice(index..index + 1, 1);
        }
    }

    /// Keeps the newest page of what is on screen before leaving it.
    pub fn remember(&mut self) {
        if self.anchor.is_some() || self.messages.is_empty() {
            return;
        }
        let stored: Vec<Message> = self
            .messages
            .iter()
            .filter(|m| !is_local(m.id))
            .cloned()
            .collect();
        let from = stored.len().saturating_sub(HISTORY_PAGE);
        self.cache
            .insert((self.current, self.topic), stored[from..].to_vec());
    }

    /// Shows what was cached for the current stream, if anything.
    pub fn recall(&mut self) {
        let Some(cached) = self.cache.get(&(self.current, self.topic)) else {
            return;
        };
        self.messages = cached.clone();
        self.list.reset(self.messages.len());
        self.has_older = Some(self.messages.len() >= HISTORY_PAGE);
    }

    /// The newest page from the server replaces what was shown. Only what arrived
    /// after it, over the socket, is kept.
    pub fn sync_page(&mut self, page: Vec<Message>) {
        let newest = page.last().map(|m| m.id);
        let mut arrived = std::mem::take(&mut self.messages);
        arrived.retain(|m| newest.is_some_and(|newest| m.id > newest));
        self.messages = page;
        self.messages.append(&mut arrived);
        self.list.reset(self.messages.len());
    }

    /// Keeps cached streams in step with messages that are not on screen.
    pub fn cache_apply(&mut self, message: &Message) {
        let Some(cached) = self.cache.get_mut(&(message.channel_id, message.topic_id)) else {
            return;
        };
        match cached.binary_search_by_key(&message.id, |m| m.id) {
            Ok(index) if message.deleted => {
                cached.remove(index);
            }
            Ok(index) => cached[index] = message.clone(),
            Err(index) if !message.deleted && index == cached.len() => cached.push(message.clone()),
            Err(_) => {}
        }
    }

    pub fn clear_messages(&mut self) {
        self.messages.clear();
        self.list.reset(0);
        self.has_older = None;
    }

    /// Lays out again the row that holds an attachment, after its image arrived.
    pub fn remeasure_attachment(&self, attachment: i64) {
        let row = self
            .messages
            .iter()
            .position(|m| m.attachments.iter().any(|a| a.id == attachment));
        if let Some(index) = row {
            self.list.splice(index..index + 1, 1);
        }
    }

    pub fn jump_to(&self, id: i64) -> bool {
        let found = self.position(id);
        if let Ok(index) = found {
            self.list.scroll_to_reveal_item(index);
        }
        found.is_ok()
    }
}
