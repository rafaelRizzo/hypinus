//! Writing, reacting to, editing, deleting and finding messages.

use gpui_kit::*;
use protocol::*;
use std::time::{Duration, Instant};

use crate::{Chat, Hypinu, actions::outbox::is_local};

use crate::media;

impl Chat {
    /// Slow mode of the current channel, as it applies to this member.
    pub fn slow_seconds(&self) -> u32 {
        let admin = self.is_admin();
        self.channel()
            .map_or(0, |c| if admin { 0 } else { c.slow_seconds })
    }
}

impl Hypinu {
    pub fn react(&mut self, message: i64, emoji: &'static str, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        chat.picking = None;
        self.background(
            cx,
            move |api| {
                let react = React {
                    emoji: emoji.into(),
                };
                api.post::<Message>(&format!("messages/{message}/reactions"), react)
            },
            |this, message, _| {
                if let Some(chat) = &mut this.chat {
                    chat.update(message);
                }
            },
        );
        cx.notify();
    }

    /// Arrow up on an empty composer edits the last message of the member here.
    pub fn edit_last(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.composer.read(cx).value().is_empty() {
            return;
        }
        let Some(chat) = &self.chat else { return };
        if chat.editing.is_some() {
            return;
        }
        let last = chat
            .messages
            .iter()
            .rev()
            .find(|m| !m.bot && m.author == chat.member.username && !is_local(m.id))
            // A message with only files has no text to edit.
            .filter(|m| !m.body.is_empty())
            .map(|m| (m.id, m.body.clone()));
        let Some((id, body)) = last else { return };
        chat.jump_to(id);
        self.start_edit(id, body, window, cx);
        // The field would move its caret with the same key.
        cx.stop_propagation();
    }

    /// Escape backs out of one thing at a time: pickers, then the edit or the reply.
    pub fn escape_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        if chat.emojis_open || chat.picking.is_some() {
            chat.emojis_open = false;
            chat.picking = None;
        } else if chat.editing.is_some() {
            return self.cancel_edit(window, cx);
        } else if chat.replying.take().is_none() {
            return cx.propagate();
        }
        cx.notify();
    }

    /// Quotes a message in the composer, ready to type the answer.
    pub fn reply_to(&mut self, quote: Quote, window: &mut Window, cx: &mut Context<Self>) {
        // An edit in progress would be sent as the answer.
        if self.chat.as_ref().is_some_and(|c| c.editing.is_some()) {
            self.cancel_edit(window, cx);
        }
        let Some(chat) = &mut self.chat else { return };
        chat.replying = Some(quote);
        self.composer
            .update(cx, |composer, cx| composer.focus(window, cx));
        cx.notify();
    }

    pub fn insert_emoji(&mut self, emoji: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |composer, cx| {
            let value = format!("{}{emoji}", composer.value());
            composer.set_value(value, window, cx);
            composer.focus(window, cx);
        });
    }

    /// Clears the composer at once: the outbox takes it from here.
    pub fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let body = self.composer.read(cx).value().to_string();
        if let Some(id) = self.chat.as_ref().and_then(|c| c.editing) {
            if !self.busy {
                self.save_edit(id, body, window, cx);
            }
            return;
        }
        let Some(chat) = &mut self.chat else { return };
        if !chat.showing_messages() || (body.trim().is_empty() && chat.pending.is_empty()) {
            return;
        }
        let body = if body.trim().is_empty() {
            String::new()
        } else {
            body
        };
        if !body.is_empty() && !valid_body(&body) {
            return self.fail(format!("máximo de {MAX_MESSAGE_CHARS} caracteres"), cx);
        }
        // The server has the last word: this only keeps the text in the field.
        let slow = chat.slow_seconds();
        let left = chat
            .slow_until
            .get(&chat.current)
            .and_then(|until| until.checked_duration_since(Instant::now()));
        if let Some(left) = left.filter(|_| slow > 0) {
            return self.fail(format!("modo lento: aguarde {} s", left.as_secs() + 1), cx);
        }
        // Reading old messages: go back to where this one is going to land.
        if chat.anchor.is_some() {
            let (channel, topic) = (chat.current, chat.topic);
            self.show(channel, topic, cx);
        }
        let Some(chat) = &mut self.chat else { return };
        let reply_to = chat.replying.take();
        let files = std::mem::take(&mut chat.pending);
        chat.emojis_open = false;
        chat.queue(body, reply_to, files);
        if slow > 0 {
            let until = Instant::now() + Duration::from_secs(slow.into());
            chat.slow_until.insert(chat.current, until);
        }
        chat.list.scroll_to_end();
        self.notice = SharedString::default();
        self.composer
            .update(cx, |composer, cx| composer.set_value("", window, cx));
        self.pump_outbox(cx);
        cx.notify();
    }

    pub fn choose_files(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Anexar".into()),
        });
        cx.spawn(async move |this, cx| {
            // Cancelled or unsupported dialogs add nothing.
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.attach(paths, cx);
            });
        })
        .detach();
    }

    /// Plays audio and saves everything else.
    pub fn open_attachment(&mut self, attachment: Attachment, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        if let Some(player) = &chat.player
            && player.attachment == attachment.id
            && player.playing()
        {
            chat.player = None;
            cx.notify();
            return;
        }
        let id = attachment.id;
        // Audio plays from the cache of the app.
        let cached = attachment
            .mime
            .starts_with("audio/")
            .then(|| media::cache_path(chat.api.base(), id, &attachment.mime))
            .flatten();
        let Some(path) = cached else {
            return self.save_attachment(&attachment, false, cx);
        };
        self.notice = "Baixando...".into();
        self.background(
            cx,
            move |api| {
                if !path.exists() {
                    api.download(id, &path)?;
                }
                Ok(path)
            },
            move |this, path, cx| {
                this.notice = SharedString::default();
                match media::Player::play(&path, id) {
                    Ok(player) => {
                        if let Some(chat) = &mut this.chat {
                            chat.player = Some(player);
                            this.follow_playback(cx);
                        }
                    }
                    Err(error) => this.notice = error.into(),
                }
            },
        );
        cx.notify();
    }
}
impl Hypinu {
    /// Puts the text of a message back in the composer.
    pub fn start_edit(
        &mut self,
        id: i64,
        body: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = &mut self.chat else { return };
        chat.editing = Some(id);
        chat.replying = None;
        self.composer.update(cx, |composer, cx| {
            composer.set_value(body, window, cx);
            composer.focus(window, cx);
        });
        cx.notify();
    }

    pub fn cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        chat.editing = None;
        self.composer
            .update(cx, |composer, cx| composer.set_value("", window, cx));
        cx.notify();
    }

    pub fn save_edit(
        &mut self,
        id: i64,
        body: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !valid_body(&body) {
            return self.fail("mensagem vazia ou longa demais", cx);
        }
        let Some(chat) = &self.chat else { return };
        let api = chat.api.clone();
        let work = move || api.put::<Message>(&format!("messages/{id}"), EditMessage { body });
        self.request(window, cx, work, |this, message, window, cx| {
            if let Some(chat) = &mut this.chat {
                chat.update(message);
            }
            this.cancel_edit(window, cx);
        });
    }

    pub fn delete_message(&mut self, id: i64, cx: &mut Context<Self>) {
        self.background(
            cx,
            move |api| api.delete::<Message>(&format!("messages/{id}")),
            |this, message, _| {
                if let Some(chat) = &mut this.chat {
                    chat.cache_apply(&message);
                    chat.update(message);
                }
            },
        );
    }

    /// Searches the whole company.
    pub fn run_search(&mut self, cx: &mut Context<Self>) {
        let term = self.search.read(cx).value().to_string();
        self.search_for(term, None, cx);
    }

    pub fn search_for(&mut self, term: String, channel: Option<i64>, cx: &mut Context<Self>) {
        let term = term.trim().to_string();
        if term.chars().count() < 2 {
            return self.fail("busque com pelo menos 2 caracteres", cx);
        }
        let Some(chat) = &self.chat else { return };
        let company = chat.company;
        self.background(
            cx,
            move |api| api.search(company, channel, &term),
            |this, results, _| {
                if let Some(chat) = &mut this.chat {
                    chat.results = Some(results);
                }
            },
        );
    }
}
