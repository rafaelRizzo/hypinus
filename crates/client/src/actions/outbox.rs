//! Optimistic sending: a message shows up at once and goes to the server behind
//! the scenes. Only a failure is ever mentioned.

use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use gpui_kit::Context;
use protocol::*;

use crate::{Chat, Hypinu, net::Api};

/// Ids from here up are local: they sort after anything the server numbered.
const LOCAL_IDS: i64 = i64::MAX / 2;

pub fn is_local(id: i64) -> bool {
    id >= LOCAL_IDS
}

/// A message on its way to the server.
#[derive(Clone)]
pub struct Outgoing {
    pub id: i64,
    pub channel: i64,
    pub topic: Option<i64>,
    pub body: String,
    pub reply_to: Option<Quote>,
    pub files: Vec<PathBuf>,
    /// The same on every attempt, so that a retry never duplicates.
    client_id: String,
    created_at: i64,
    /// Why the last attempt failed. `None` while on its way.
    pub error: Option<String>,
}

impl Outgoing {
    fn as_message(&self, author: &str) -> Message {
        Message {
            id: self.id,
            channel_id: self.channel,
            topic_id: self.topic,
            author: author.into(),
            edited: false,
            pinned: false,
            deleted: false,
            bot: false,
            body: self.body.clone(),
            created_at: self.created_at,
            reply_to: self.reply_to.clone(),
            reactions: Vec::new(),
            attachments: Vec::new(),
        }
    }

    fn deliver(&self, api: Api) -> Result<Message, String> {
        let attachments = self
            .files
            .iter()
            .map(|path| api.upload(self.channel, path))
            .collect::<Result<Vec<_>, _>>()?;
        let message = SendMessage {
            body: self.body.clone(),
            topic_id: self.topic,
            reply_to: self.reply_to.as_ref().map(|quote| quote.id),
            attachments,
            client_id: self.client_id.clone(),
        };
        api.post(&format!("channels/{}/messages", self.channel), message)
    }
}

impl Chat {
    /// Queues a message for the current channel and puts it on screen.
    pub fn queue(&mut self, body: String, reply_to: Option<Quote>, files: Vec<PathBuf>) {
        self.queue_to(self.current, self.topic, body, reply_to, files);
    }

    /// Queues a message for any conversation.
    pub fn queue_to(
        &mut self,
        channel: i64,
        topic: Option<i64>,
        body: String,
        reply_to: Option<Quote>,
        files: Vec<PathBuf>,
    ) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        self.sent += 1;
        self.outbox.push(Outgoing {
            id: LOCAL_IDS + self.sent,
            channel,
            topic,
            body,
            reply_to,
            files,
            client_id: format!("{:x}-{}", now.as_nanos(), self.sent),
            created_at: now.as_millis() as i64,
            error: None,
        });
        self.show_outbox();
    }

    /// Puts what is still on its way at the end of the stream on screen.
    pub fn show_outbox(&mut self) {
        let (channel, topic) = (self.current, self.topic);
        let waiting: Vec<Message> = self
            .outbox
            .iter()
            .filter(|o| (o.channel, o.topic) == (channel, topic))
            .map(|o| o.as_message(&self.member.username))
            .collect();
        waiting.into_iter().for_each(|message| self.insert(message));
    }

    /// The server's copy can arrive over the socket before the answer to the
    /// request: the local one leaves the screen so it is not seen twice.
    pub fn arrived(&mut self, message: &Message) {
        if message.bot || message.author != self.member.username {
            return;
        }
        let twin = self.sending.and_then(|id| {
            self.outbox.iter().find(|o| {
                o.id == id
                    && (o.channel, o.topic) == (message.channel_id, message.topic_id)
                    && o.body == message.body
            })
        });
        if let Some(id) = twin.map(|o| o.id) {
            self.drop_row(id);
        }
    }
}

impl Hypinu {
    /// Sends the oldest waiting message. One at a time, to arrive in order.
    pub fn pump_outbox(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        if chat.sending.is_some() {
            return;
        }
        let Some(next) = chat.outbox.iter().find(|o| o.error.is_none()).cloned() else {
            return;
        };
        let id = next.id;
        chat.sending = Some(id);
        self.background(
            cx,
            move |api| Ok(next.deliver(api)),
            move |this, result, cx| {
                let Some(chat) = &mut this.chat else { return };
                chat.sending = None;
                match result {
                    Ok(message) => {
                        chat.outbox.retain(|o| o.id != id);
                        chat.drop_row(id);
                        chat.cache_apply(&message);
                        if chat.anchor.is_none() {
                            chat.insert(message);
                        }
                        this.fetch_images(cx);
                    }
                    Err(error) => {
                        if let Some(failed) = chat.outbox.iter_mut().find(|o| o.id == id) {
                            failed.error = Some(error);
                        }
                        chat.touch(id);
                    }
                }
                this.pump_outbox(cx);
            },
        );
    }

    pub fn retry_send(&mut self, id: i64, cx: &mut Context<Self>) {
        if let Some(chat) = &mut self.chat {
            if let Some(failed) = chat.outbox.iter_mut().find(|o| o.id == id) {
                failed.error = None;
            }
            chat.touch(id);
        }
        self.pump_outbox(cx);
        cx.notify();
    }

    pub fn discard_send(&mut self, id: i64, cx: &mut Context<Self>) {
        self.update_chat(cx, |chat| {
            chat.outbox.retain(|o| o.id != id);
            chat.drop_row(id);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_ids_never_meet_server_ids() {
        assert!(!is_local(1));
        assert!(is_local(LOCAL_IDS + 1));
    }
}
