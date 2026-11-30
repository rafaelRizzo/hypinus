//! Entering and leaving rooms, sharing the screen and choosing audio devices.

use std::{collections::HashMap, sync::Arc};

use futures::{StreamExt, channel::mpsc};
use gpui_kit::{
    component::slider::{SliderEvent, SliderState},
    *,
};
use protocol::*;

use crate::{
    Hypinu,
    call::{self, Command, Peer, Preview, ShareRequest, SourceKind, Update},
    settings::{self, Device},
    sounds::{self, Sound},
};

/// The room this client is in.
pub struct InCall {
    pub channel: i64,
    pub company: i64,
    pub name: String,
    pub handle: call::Call,
    pub peers: Vec<Peer>,
    /// Volume sliders of the others, from 0 to 100, by `settings::volume_key`.
    pub volumes: HashMap<String, (Entity<SliderState>, Subscription)>,
    pub connected: bool,
    pub muted: bool,
    pub deaf: bool,
    pub sharing: bool,
    /// Whose screen is on the stage.
    pub watching: Option<String>,
    /// The picture being drawn, with whose it is and which frame.
    pub picture: Option<(String, u64, Arc<RenderImage>)>,
    /// The whole monitor was asked for, to be given back when the watching ends.
    pub fullscreen: bool,
    _updates: Task<()>,
}

impl InCall {
    /// A call of the demonstration screens, with nothing behind it.
    #[cfg(debug_assertions)]
    pub fn demo(channel: i64, company: i64, name: &str, peers: Vec<Peer>) -> Self {
        Self {
            channel,
            company,
            name: name.into(),
            handle: call::Call::idle(),
            peers,
            volumes: HashMap::new(),
            connected: true,
            muted: false,
            deaf: false,
            sharing: false,
            watching: None,
            picture: None,
            fullscreen: false,
            _updates: Task::ready(()),
        }
    }
}

/// Deferred: the call may end from inside an update of the window.
fn end_fullscreen(cx: &mut App) {
    cx.defer(|cx| {
        for window in cx.windows() {
            let _ = window.update(cx, |_, window, _| {
                if window.is_fullscreen() {
                    window.toggle_fullscreen();
                }
            });
        }
    });
}

impl Hypinu {
    pub fn join_room(&mut self, channel: i64, cx: &mut Context<Self>) {
        let Some(chat) = &self.chat else { return };
        if chat.call.as_ref().is_some_and(|c| c.channel == channel) {
            return;
        }
        let Some(name) = chat
            .channels
            .iter()
            .find(|c| c.id == channel)
            .map(|c| c.name.clone())
        else {
            return;
        };
        let company = chat.company;
        self.leave_room(cx);
        self.notice = "Entrando na sala...".into();
        self.background(
            cx,
            move |api| api.post::<CallToken>(&format!("channels/{channel}/call"), ()),
            move |this, token, cx| {
                this.notice = SharedString::default();
                this.start_call(channel, company, name, token, cx);
            },
        );
        cx.notify();
    }

    fn start_call(
        &mut self,
        channel: i64,
        company: i64,
        name: String,
        token: CallToken,
        cx: &mut Context<Self>,
    ) {
        // The media never goes in clear text across the network.
        let local =
            token.url.starts_with("ws://127.0.0.1") || token.url.starts_with("ws://localhost");
        if !local && !token.url.starts_with("wss://") {
            self.notice = "o servidor de salas precisa usar wss://".into();
            return;
        }
        let (sender, mut receiver) = mpsc::unbounded();
        let volumes = self
            .chat
            .as_ref()
            .and_then(|chat| settings::load().volumes_per_server.remove(chat.api.base()))
            .unwrap_or_default();
        let handle = call::join(token.url, token.token, volumes, sender);
        let updates = cx.spawn(async move |this, cx| {
            while let Some(update) = receiver.next().await {
                if this
                    .update(cx, |this, cx| this.apply_call(channel, update, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        if let Some(chat) = &mut self.chat {
            chat.call = Some(InCall {
                channel,
                company,
                name,
                handle,
                peers: Vec::new(),
                volumes: HashMap::new(),
                connected: false,
                muted: false,
                deaf: false,
                sharing: false,
                watching: None,
                picture: None,
                fullscreen: false,
                _updates: updates,
            });
        }
        cx.notify();
    }

    fn apply_call(&mut self, channel: i64, update: Update, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        let Some(call) = chat.call.as_mut().filter(|c| c.channel == channel) else {
            return;
        };
        match update {
            Update::Connected => {
                call.connected = true;
                sounds::play(Sound::Join);
            }
            Update::Peers(peers) => {
                // Watching is always asked for: it only lets go when the share ends.
                let ended = call
                    .watching
                    .as_ref()
                    .is_some_and(|name| !peers.iter().any(|p| p.name == *name && p.sharing));
                if ended {
                    self.watch_screen(None, cx);
                }
                let Some(call) = self.call_mut() else { return };
                if call.peers == peers {
                    return;
                }
                // Others coming and going, once the first list is in.
                if !call.peers.is_empty() {
                    let known = |list: &[Peer], name: &str| list.iter().any(|p| p.name == name);
                    if peers.iter().any(|p| !known(&call.peers, &p.name)) {
                        sounds::play(Sound::Join);
                    } else if call.peers.iter().any(|p| !known(&peers, &p.name)) {
                        sounds::play(Sound::Leave);
                    }
                }
                call.peers = peers;
                self.add_volumes(cx);
            }
            Update::Sharing(sharing) => call.sharing = sharing,
            Update::Frame => {
                call.handle.screens.acknowledge();
                return self.draw_frame(cx);
            }
            Update::Notice(notice) => self.notice = notice.into(),
            Update::Ended(reason) => {
                if call.connected {
                    sounds::play(Sound::Leave);
                }
                if let Some(call) = chat.call.take() {
                    if call.fullscreen {
                        end_fullscreen(cx);
                    }
                    if let Some((_, _, old)) = call.picture {
                        cx.drop_image(old, None);
                    }
                }
                if let Some(reason) = reason {
                    self.notice = reason.into();
                }
            }
        }
        cx.notify();
    }

    /// A voice slider and a screen slider for whoever does not have them yet.
    pub fn add_volumes(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        let saved = settings::load()
            .volumes_per_server
            .remove(chat.api.base())
            .unwrap_or_default();
        let Some(call) = &mut chat.call else { return };
        for peer in call.peers.iter().filter(|p| !p.me) {
            for stream in [false, true] {
                let key = settings::volume_key(&peer.person, stream);
                call.volumes.entry(key.clone()).or_insert_with(|| {
                    let level = saved.get(&key).copied().unwrap_or(1.) * 100.;
                    let slider = cx.new(|_| SliderState::new().default_value(level));
                    let changed = cx.subscribe(&slider, move |this, _, event: &SliderEvent, cx| {
                        this.set_volume(&key, event, cx)
                    });
                    (slider, changed)
                });
            }
        }
    }

    /// Heard while dragging, saved when let go.
    fn set_volume(&mut self, key: &str, event: &SliderEvent, cx: &mut Context<Self>) {
        let (value, done) = match event {
            SliderEvent::Change(value) => (value, false),
            SliderEvent::Release(value) => (value, true),
        };
        let level = value.end() / 100.;
        if let Some(call) = self.call_mut() {
            call.handle.send(Command::Volume(key.to_string(), level));
        }
        if done {
            let Some(chat) = &self.chat else { return };
            let mut saved = settings::load();
            saved
                .volumes_per_server
                .entry(chat.api.base().to_string())
                .or_default()
                .insert(key.to_string(), level);
            if let Err(error) = settings::save(&saved) {
                self.notice = error.into();
            }
        }
        cx.notify();
    }

    /// Turns the newest frame of the watched screen into an image to draw.
    fn draw_frame(&mut self, cx: &mut Context<Self>) {
        let Some(call) = self.chat.as_mut().and_then(|c| c.call.as_mut()) else {
            return;
        };
        let Some(owner) = call.watching.clone() else {
            return;
        };
        let Some(frame) = call.handle.screens.get(&owner) else {
            return;
        };
        if call
            .picture
            .as_ref()
            .is_some_and(|(name, sequence, _)| *name == owner && *sequence == frame.sequence)
        {
            return;
        }
        let Some(buffer) =
            image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra.to_vec())
        else {
            return;
        };
        let picture = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
        // Each frame has its own texture: the previous one is freed right away.
        if let Some((_, _, old)) = call.picture.replace((owner, frame.sequence, picture)) {
            cx.drop_image(old, None);
        }
        cx.notify();
    }

    pub fn leave_room(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        // Dropping the call leaves the room.
        if let Some(call) = chat.call.take() {
            if call.connected {
                sounds::play(Sound::Leave);
            }
            if call.fullscreen {
                end_fullscreen(cx);
            }
            if let Some((_, _, old)) = call.picture {
                cx.drop_image(old, None);
            }
        }
        cx.notify();
    }

    fn call_mut(&mut self) -> Option<&mut InCall> {
        self.chat.as_mut()?.call.as_mut()
    }

    pub fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        if let Some(call) = self.call_mut() {
            call.muted = !call.muted;
            // Speaking again also means wanting to hear.
            if !call.muted && call.deaf {
                call.deaf = false;
                call.handle.send(Command::Deafen(false));
            }
            call.handle.send(Command::Mute(call.muted));
        }
        cx.notify();
    }

    pub fn toggle_deafen(&mut self, cx: &mut Context<Self>) {
        if let Some(call) = self.call_mut() {
            call.deaf = !call.deaf;
            call.muted = call.deaf;
            call.handle.send(Command::Deafen(call.deaf));
            call.handle.send(Command::Mute(call.muted));
        }
        cx.notify();
    }

    /// `None` stops watching.
    pub fn watch_screen(&mut self, owner: Option<String>, cx: &mut Context<Self>) {
        if let Some(call) = self.call_mut() {
            if owner.is_none() {
                if std::mem::take(&mut call.fullscreen) {
                    end_fullscreen(cx);
                }
            }
            let stale = call
                .picture
                .take_if(|(name, ..)| Some(&*name) != owner.as_ref());
            if let Some((_, _, old)) = stale {
                cx.drop_image(old, None);
            }
            call.handle.send(Command::Watch(owner.clone()));
            call.watching = owner;
        }
        self.draw_frame(cx);
        cx.notify();
    }

    pub fn toggle_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(call) = self.call_mut() {
            call.fullscreen = !window.is_fullscreen();
            window.toggle_fullscreen();
        }
        cx.notify();
    }

    pub fn share_screen(&mut self, request: ShareRequest, cx: &mut Context<Self>) {
        if let Some(call) = self.call_mut() {
            call.handle.send(Command::Share(request));
        }
        cx.notify();
    }

    pub fn stop_sharing(&mut self, cx: &mut Context<Self>) {
        if let Some(call) = self.call_mut() {
            call.handle.send(Command::StopShare);
        }
        cx.notify();
    }

    /// Lists screens and windows off the UI thread, then offers them.
    pub fn load_share_sources(&mut self, cx: &mut Context<Self>) {
        let work = cx.background_spawn(async {
            let sources = call::sources();
            // Only the screens: capturing every window would take seconds.
            let previews: Vec<(u64, Preview)> = sources
                .iter()
                .filter(|s| s.kind == SourceKind::Screen)
                .filter_map(|s| Some((s.id, call::preview(s)?)))
                .collect();
            (sources, previews)
        });
        cx.spawn(async move |this, cx| {
            let (sources, previews) = work.await;
            let _ = this.update(cx, |this, cx| {
                this.update_chat(cx, |chat| {
                    chat.share.source = sources.first().cloned();
                    chat.share.sources = sources;
                    chat.share.previews = previews
                        .into_iter()
                        .filter_map(|(id, p)| {
                            let buffer =
                                image::RgbaImage::from_raw(p.thumb_width, p.thumb_height, p.bgra)?;
                            let frames = vec![image::Frame::new(buffer)];
                            let picture = Arc::new(RenderImage::new(frames));
                            Some((id, (p.width, p.height, picture)))
                        })
                        .collect();
                })
            });
        })
        .detach();
    }

    pub fn load_audio_devices(&mut self, cx: &mut Context<Self>) {
        let work = cx.background_spawn(async { settings::audio_devices() });
        cx.spawn(async move |this, cx| {
            let devices = work.await;
            let _ = this.update(cx, |this, cx| match devices {
                Ok(devices) => this.update_chat(cx, |chat| chat.audio_devices = devices),
                Err(error) => this.fail(error, cx),
            });
        })
        .detach();
    }

    pub fn set_sounds(&mut self, on: bool, cx: &mut Context<Self>) {
        let mut saved = settings::load();
        saved.sounds = on;
        if let Err(error) = settings::save(&saved) {
            self.notice = error.into();
        }
        self.update_chat(cx, |chat| chat.sounds = on);
        // Lets the member hear what was just turned on.
        sounds::play(Sound::Message);
    }

    /// Saves the chosen microphone or speaker and applies it to the call going on.
    pub fn choose_device(&mut self, input: bool, device: Option<Device>, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        if input {
            chat.devices.input = device;
        } else {
            chat.devices.output = device;
        }
        let mut saved = settings::load();
        saved.devices = chat.devices.clone();
        if let Err(error) = settings::save(&saved) {
            self.notice = error.into();
        }
        if let Some(call) = &chat.call {
            call.handle.send(Command::Devices(chat.devices.clone()));
        }
        cx.notify();
    }
}
