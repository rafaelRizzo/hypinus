//! Keeping the state in step with the server: events, loading and read marks.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use gpui_kit::*;
use protocol::*;

use crate::{
    Hypinu,
    actions::{muting::mentions, outbox::is_local},
    media,
    net::Net,
    notify,
    sounds::{self, Sound},
};

pub const MAX_PREVIEW_BYTES: u64 = 10 * 1024 * 1024;
const HIGHLIGHT: Duration = Duration::from_millis(2200);
const PLAYBACK_FRAME: Duration = Duration::from_millis(60);
const SOUND_GAP: Duration = Duration::from_millis(800);

fn is_wav(mime: &str) -> bool {
    matches!(mime, "audio/wav" | "audio/x-wav")
}

impl Hypinu {
    pub fn apply(&mut self, event: Net, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        match event {
            // Anything may have changed while disconnected.
            Net::Connected => {
                chat.online = true;
                // More than a page may have been missed: start over, leaving no hole.
                chat.clear_messages();
                chat.cache.clear();
                chat.anchor = None;
                self.load_workspace(cx);
            }
            Net::Disconnected => chat.online = false,
            Net::Event(Event::MessageCreated(message)) => {
                chat.stopped_typing(&message);
                self.receive(message, cx)
            }
            Net::Event(Event::Typing(typing)) => self.someone_typing(typing, cx),
            Net::Event(Event::MessageChanged(message)) => {
                chat.cache_apply(&message);
                chat.update(message);
            }
            // Read marks are not shown: unread counts come from the server.
            Net::Event(Event::Read(_)) => {}
            // Access may have changed: nothing cached is trusted.
            Net::Event(Event::ChannelsChanged) => {
                chat.cache.clear();
                self.load_workspace(cx);
            }
            Net::Event(Event::BoardChanged) => self.load_board(cx),
            Net::Event(Event::AnnouncementsChanged) => self.load_announcements(cx),
            Net::Event(Event::VoiceChanged(state)) => {
                // Someone started a call in a direct message.
                let started = !chat.rooms.contains_key(&state.channel_id)
                    && !state.participants.is_empty()
                    && !state.participants.contains(&chat.member.username);
                let caller = chat
                    .channels
                    .iter()
                    .find(|c| started && c.dm && c.id == state.channel_id)
                    .map(|c| c.name.clone());
                if let Some(caller) = caller
                    && chat.status != Status::Dnd
                    && !chat.silenced(state.channel_id)
                {
                    sounds::play(Sound::Join);
                    if cx.active_window().is_none() {
                        notify::send(caller, "está te ligando".into(), cx);
                    }
                }
                if state.participants.is_empty() {
                    chat.rooms.remove(&state.channel_id);
                } else {
                    chat.rooms.insert(state.channel_id, state.participants);
                }
            }
            Net::Event(Event::Presence(presence)) => {
                chat.presence.insert(presence.company_id, presence.online);
                chat.statuses.insert(presence.company_id, presence.statuses);
            }
        }
        cx.notify();
    }

    /// A new message: counts it as unread, notifies and shows it where it belongs.
    fn receive(&mut self, message: Message, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        let focused = cx.active_window().is_some();
        let mine = !message.bot && message.author == chat.member.username;
        let watching = focused && chat.results.is_none() && chat.belongs_here(&message);
        if !mine && !watching {
            let called = mentions(&message.body, &chat.member.username);
            let silenced = chat.silenced(message.channel_id);
            if silenced && called {
                chat.mentioned.insert(message.channel_id);
            }
            let loud = chat.status != Status::Dnd && (!silenced || called);
            if loud && chat.last_sound.is_none_or(|at| at.elapsed() > SOUND_GAP) {
                chat.last_sound = Some(Instant::now());
                sounds::play(Sound::Message);
            }
            let mut place = String::new();
            if let Some(channel) = chat.channel_mut(message.channel_id) {
                if message.topic_id.is_none() {
                    channel.unread = (channel.unread + 1).min(100);
                }
                if !channel.dm {
                    place = format!(" em #{}", channel.name);
                }
            }
            if loud && !focused {
                let title = format!("{}{place}", message.author);
                notify::send(title, message.body.chars().take(120).collect(), cx);
            }
        }
        chat.arrived(&message);
        chat.cache_apply(&message);
        // While looking at an old page, appending would leave a hole.
        if chat.anchor.is_none() {
            let appended = chat.belongs_here(&message);
            chat.insert(message);
            if appended && mine {
                chat.list.scroll_to_end();
            }
        }
        self.fetch_images(cx);
        if focused {
            self.mark_read(cx);
        }
    }

    /// Companies, servers and channels, keeping the current place when it still exists.
    pub fn load_workspace(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &self.chat else { return };
        let wanted = chat.company;
        self.background(
            cx,
            move |api| {
                let companies: Vec<Company> = api.get("companies")?;
                let company = companies
                    .iter()
                    .find(|c| c.id == wanted)
                    .or(companies.first())
                    .map_or(0, |c| c.id);
                let channels: Vec<Channel> = match company {
                    0 => Vec::new(),
                    id => api.get(&format!("companies/{id}/channels"))?,
                };
                Ok((companies, company, channels))
            },
            move |this, (companies, company, channels), cx| {
                let Some(chat) = &mut this.chat else { return };
                // The user switched company while this was loading.
                if chat.company != wanted {
                    return;
                }
                chat.loading.workspace = false;
                chat.companies = companies;
                chat.company = company;
                chat.channels = channels;
                this.keep_place(cx);
                this.fetch_icons(cx);
                this.fetch_avatars(cx);
                this.load_rooms(cx);
                this.load_announcements(cx);
            },
        );
    }

    /// Who is already in the rooms: later changes arrive as events.
    fn load_rooms(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &self.chat else { return };
        let company = chat.company;
        if company == 0 {
            return;
        }
        self.background(
            cx,
            move |api| api.get::<Vec<CallState>>(&format!("companies/{company}/calls")),
            move |this, states, _| {
                if let Some(chat) = &mut this.chat
                    && chat.company == company
                {
                    chat.rooms = states
                        .into_iter()
                        .map(|s| (s.channel_id, s.participants))
                        .collect();
                }
            },
        );
    }

    /// After the lists changed: stays where possible, otherwise goes somewhere that exists.
    fn keep_place(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        let exists = |id| {
            chat.company()
                .is_some_and(|c| c.servers.iter().any(|s| s.id == id))
        };
        if !chat.server.is_some_and(exists) {
            chat.server = chat.company().and_then(|c| c.servers.first()).map(|s| s.id);
        }
        if chat.channel().is_some() {
            // Same channel: refresh what may have changed around it.
            if chat.messages.is_empty() {
                self.reload(cx);
            } else {
                self.load_members(cx);
            }
        } else {
            // Deleted, or this member was removed from it.
            let first = if chat.direct {
                chat.channels.iter().find(|c| c.dm).map(|c| c.id)
            } else {
                chat.first_channel(chat.server)
            };
            let first = first.unwrap_or(0);
            self.show(first, None, cx);
        }
    }

    pub fn load_announcements(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &self.chat else { return };
        let company = chat.company;
        if company == 0 {
            return;
        }
        self.background(
            cx,
            move |api| api.get::<Vec<Announcement>>(&format!("companies/{company}/announcements")),
            move |this, announcements, _| {
                if let Some(chat) = &mut this.chat
                    && chat.company == company
                {
                    chat.announcements = announcements;
                }
            },
        );
    }

    /// Everyone of the company and of the current server, for dialogs that pick people.
    pub fn load_people(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &self.chat else { return };
        let (company, server) = (chat.company, chat.server);
        self.background(
            cx,
            move |api| {
                let people: Vec<String> = api.get(&format!("companies/{company}/members"))?;
                let server_people: Vec<String> = match server {
                    Some(id) => api.get(&format!("servers/{id}/members"))?,
                    None => Vec::new(),
                };
                Ok((people, server_people))
            },
            move |this, (people, server_people), _| {
                if let Some(chat) = &mut this.chat
                    && (chat.company, chat.server) == (company, server)
                {
                    chat.people = people;
                    chat.server_people = server_people;
                }
            },
        );
    }

    pub fn load_members(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        let company = chat.company;
        let Some(channel) = chat.channel().filter(|c| !c.dm).map(|c| c.id) else {
            chat.members.clear();
            return;
        };
        self.background(
            cx,
            move |api| {
                let members = api.get::<Vec<String>>(&format!("channels/{channel}/members"))?;
                // An older server has no roles: the list still shows.
                let roles = api.get::<Roles>(&format!("companies/{company}/roles"));
                Ok((members, roles.unwrap_or_default()))
            },
            move |this, (members, roles), _| {
                if let Some(chat) = &mut this.chat
                    && chat.current == channel
                {
                    chat.members = members;
                    chat.roles = roles;
                }
            },
        );
    }

    /// Loads what the current channel and topic show.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        if self.chat.as_ref().is_none_or(|c| c.channel().is_none()) {
            return;
        }
        self.load_board(cx);
        self.load_history(cx);
        self.load_members(cx);
    }

    pub fn load_board(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        if matches!(chat.kind(), ChannelKind::Chat | ChannelKind::Voice) || chat.channel().is_none()
        {
            return;
        }
        let channel = chat.current;
        // Placeholders only for the first load, not for refreshes.
        chat.loading.board = chat.board.columns.is_empty() && chat.board.topics.is_empty();
        self.background(
            cx,
            move |api| Ok(api.get::<Board>(&format!("channels/{channel}/board"))),
            move |this, board, cx| {
                let Some(chat) = &mut this.chat else { return };
                if chat.current != channel {
                    return;
                }
                chat.loading.board = false;
                chat.board = match board {
                    Ok(board) => board,
                    Err(error) => return this.notice = error.into(),
                };
                // The open topic may have just been deleted by someone else.
                if let Some(topic) = chat.topic
                    && !chat.board.topics.iter().any(|t| t.id == topic)
                {
                    this.show(channel, None, cx);
                }
            },
        );
    }

    fn history_path(channel: i64, topic: Option<i64>, before: Option<i64>) -> String {
        let query: Vec<String> = [("topic", topic), ("before", before)]
            .iter()
            .filter_map(|(name, value)| value.map(|v| format!("{name}={v}")))
            .collect();
        format!("channels/{channel}/messages?{}", query.join("&"))
    }

    pub fn load_history(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        if !chat.showing_messages() {
            return;
        }
        chat.loading.history = chat.messages.is_empty();
        let (channel, topic, anchor) = (chat.current, chat.topic, chat.anchor);
        // The page that ends at the anchor, so an old search result is reachable.
        let path = Self::history_path(channel, topic, anchor.map(|id| id + 1));
        self.background(
            cx,
            move |api| Ok(api.get::<History>(&path)),
            move |this, history, cx| {
                let Some(chat) = &mut this.chat else { return };
                // The user may have moved elsewhere while this was loading.
                if (chat.current, chat.topic, chat.anchor) != (channel, topic, anchor) {
                    return;
                }
                chat.loading.history = false;
                let history = match history {
                    Ok(history) => history,
                    Err(error) => return this.notice = error.into(),
                };
                let full = history.messages.len() == HISTORY_PAGE;
                if anchor.is_none() {
                    chat.has_older = Some(full);
                    chat.sync_page(history.messages);
                    chat.show_outbox();
                } else {
                    chat.has_older.get_or_insert(full);
                    history.messages.into_iter().for_each(|m| chat.insert(m));
                }
                match anchor {
                    Some(id) => {
                        if chat.jump_to(id) {
                            this.flash(id, cx);
                        }
                    }
                    None => chat.list.scroll_to_end(),
                }
                this.fetch_images(cx);
                if cx.active_window().is_some() {
                    this.mark_read(cx);
                }
            },
        );
    }

    /// Prepends the page before the oldest message on screen.
    pub fn load_older(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        let Some(first) = chat.messages.first().map(|m| m.id) else {
            return;
        };
        // Hides the button while the request runs.
        chat.has_older = Some(false);
        let (channel, topic) = (chat.current, chat.topic);
        let path = Self::history_path(channel, topic, Some(first));
        self.background(
            cx,
            move |api| Ok(api.get::<History>(&path)),
            move |this, history, cx| {
                let Some(chat) = &mut this.chat else { return };
                let same_place = (chat.current, chat.topic) == (channel, topic)
                    && chat.messages.first().is_some_and(|m| m.id == first);
                if !same_place {
                    return;
                }
                match history {
                    Ok(history) => {
                        chat.has_older = Some(history.messages.len() == HISTORY_PAGE);
                        chat.prepend(history.messages);
                        this.fetch_images(cx);
                    }
                    Err(error) => {
                        chat.has_older = Some(true);
                        this.notice = error.into();
                    }
                }
            },
        );
        cx.notify();
    }

    /// Downloads the small images on screen so they can be shown inline.
    pub fn fetch_images(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        let wanted: Vec<(i64, bool, PathBuf)> = chat
            .messages
            .iter()
            .flat_map(|m| &m.attachments)
            .filter(|a| {
                (a.mime.starts_with("image/") || is_wav(&a.mime)) && a.size <= MAX_PREVIEW_BYTES
            })
            .filter(|a| !chat.requested.contains(&a.id))
            .filter_map(|a| {
                let path = media::cache_path(chat.api.base(), a.id, &a.mime)?;
                Some((a.id, is_wav(&a.mime), path))
            })
            .collect();
        for (id, audio, path) in wanted {
            if let Some(chat) = &mut self.chat {
                chat.requested.insert(id);
            }
            self.background(
                cx,
                move |api| {
                    if !path.exists() {
                        api.download(id, &path)?;
                    }
                    let wave = audio.then(|| media::waveform(&path)).flatten();
                    // Reads only the header.
                    let size = (!audio)
                        .then(|| image::image_dimensions(&path).ok())
                        .flatten();
                    Ok((path, wave, size))
                },
                move |this, (path, wave, size), _| {
                    if let Some(chat) = &mut this.chat {
                        if let Some(wave) = wave {
                            chat.waveforms.insert(id, wave);
                        } else if !audio {
                            chat.images.insert(id, path);
                            if let Some(size) = size {
                                chat.dimensions.insert(id, size);
                            }
                        }
                        chat.remeasure_attachment(id);
                    }
                },
            );
        }
    }

    /// Read marks only exist for chat channels, and only for the newest page.
    pub fn mark_read(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        if chat.topic.is_some() || chat.anchor.is_some() || chat.results.is_some() {
            return;
        }
        let channel = chat.current;
        let stored = chat.messages.iter().rev().find(|m| !is_local(m.id));
        let Some(last) = stored.map(|m| m.id) else {
            return;
        };
        if let Some(current) = chat.channel_mut(channel) {
            current.unread = 0;
        }
        chat.mentioned.remove(&channel);
        if last <= chat.read_sent {
            return;
        }
        chat.read_sent = last;
        self.background(
            cx,
            move |api| {
                let mark = MarkRead { message_id: last };
                api.post::<()>(&format!("channels/{channel}/read"), mark)
            },
            |_, (), _| {},
        );
    }

    /// Redraws while a voice message plays, so that its progress moves.
    pub fn follow_playback(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PLAYBACK_FRAME).await;
                let playing = this.update(cx, |this, cx| {
                    cx.notify();
                    let Some(chat) = &mut this.chat else {
                        return false;
                    };
                    let playing = chat.player.as_ref().is_some_and(|p| p.playing());
                    if !playing {
                        chat.player = None;
                    }
                    playing
                });
                if !matches!(playing, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Marks a message for a moment, after jumping to it.
    pub fn flash(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        chat.highlight = Some(id);
        let wait = cx.background_executor().timer(HIGHLIGHT);
        cx.spawn(async move |this, cx| {
            wait.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(chat) = &mut this.chat
                    && chat.highlight == Some(id)
                {
                    chat.highlight = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Switches to a channel, or to a topic of the current one.
    pub fn show(&mut self, channel: i64, topic: Option<i64>, cx: &mut Context<Self>) {
        self.show_at(channel, topic, None, cx);
    }

    /// Like `show`, ending the page at an old message when `anchor` is given.
    pub fn show_at(
        &mut self,
        channel: i64,
        topic: Option<i64>,
        anchor: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = &mut self.chat else { return };
        chat.remember();
        if chat.current != channel {
            chat.board = Board::default();
            chat.members.clear();
        }
        chat.current = channel;
        // A search result or a link may live on another server, or be a direct message.
        if let Some(channel) = chat.channel() {
            let server = channel.server_id;
            chat.direct = channel.dm;
            chat.server = server.or(chat.server);
        }
        chat.loading.history = false;
        chat.loading.board = false;
        chat.topic = topic;
        chat.anchor = anchor;
        chat.clear_messages();
        if anchor.is_none() {
            chat.recall();
            chat.show_outbox();
        }
        chat.highlight = None;
        chat.viewing = None;
        chat.replying = None;
        chat.picking = None;
        // An edit in progress survives navigation: dropping it would leave the old
        // text in the composer, ready to be posted somewhere else.
        chat.results = None;
        chat.read_sent = 0;
        self.notice = SharedString::default();
        self.reload(cx);
        cx.notify();
    }
}
