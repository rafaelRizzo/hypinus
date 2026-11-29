//! What the right click on a server or channel offers: reading it all and silencing it.
//! Silence is a preference of this computer, and a direct mention goes through it.

use protocol::*;

use crate::{Chat, Hypinu};
use gpui_kit::Context;

/// Whether the text calls this member by name: `@ana`, but not `@anabel`,
/// `@ana.silva` or an e-mail address.
pub fn mentions(body: &str, username: &str) -> bool {
    let name_part = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    let body = body.to_lowercase();
    let wanted = format!("@{}", username.to_lowercase());
    body.match_indices(&wanted).any(|(start, found)| {
        let glued = body[..start].chars().next_back().is_some_and(name_part);
        let mut after = body[start + found.len()..].chars();
        let longer = match after.next() {
            // A final period ends the sentence, not the name.
            Some('.') => after.next().is_some_and(name_part),
            next => next.is_some_and(name_part),
        };
        !glued && !longer
    })
}

impl Chat {
    /// The channel was silenced, by itself or along with its server.
    pub fn silenced(&self, channel: i64) -> bool {
        self.muted.channels.contains(&channel)
            || self
                .channels
                .iter()
                .find(|c| c.id == channel)
                .and_then(|c| c.server_id)
                .is_some_and(|server| self.muted.servers.contains(&server))
    }

    /// Whether the unread messages of a channel deserve a mark.
    pub fn calls_attention(&self, channel: &Channel) -> bool {
        channel.unread > 0 && (!self.silenced(channel.id) || self.mentioned.contains(&channel.id))
    }
}

impl Hypinu {
    pub fn toggle_channel_mute(&mut self, channel: i64, cx: &mut Context<Self>) {
        self.change_muted(cx, |chat| {
            if !chat.muted.channels.remove(&channel) {
                chat.muted.channels.insert(channel);
            }
        });
    }

    pub fn toggle_server_mute(&mut self, server: i64, cx: &mut Context<Self>) {
        self.change_muted(cx, |chat| {
            if !chat.muted.servers.remove(&server) {
                chat.muted.servers.insert(server);
            }
        });
    }

    fn change_muted(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Chat)) {
        let Some(chat) = &mut self.chat else { return };
        change(chat);
        let (server, muted) = (chat.api.base().to_string(), chat.muted.clone());
        self.save_preference(cx, |saved| {
            saved.muted_per_server.insert(server, muted);
        });
    }

    pub fn read_channel(&mut self, channel: i64, cx: &mut Context<Self>) {
        self.read_channels(|c| c.id == channel, cx);
    }

    pub fn read_server(&mut self, server: i64, cx: &mut Context<Self>) {
        self.read_channels(|c| c.server_id == Some(server), cx);
    }

    fn read_channels(&mut self, wanted: impl Fn(&Channel) -> bool, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        let mut unread = Vec::new();
        for channel in &mut chat.channels {
            if channel.unread > 0 && wanted(channel) {
                channel.unread = 0;
                unread.push(channel.id);
            }
        }
        if unread.is_empty() {
            return;
        }
        chat.mentioned.retain(|id| !unread.contains(id));
        cx.notify();
        self.background(
            cx,
            move |api| {
                for channel in unread {
                    // The server marks up to a message, so the newest is asked first.
                    let history: History = api.get(&format!("channels/{channel}/messages"))?;
                    if let Some(newest) = history.messages.last() {
                        let mark = MarkRead {
                            message_id: newest.id,
                        };
                        api.post::<()>(&format!("channels/{channel}/read"), mark)?;
                    }
                }
                Ok(())
            },
            |_, (), _| {},
        );
    }
}

#[cfg(test)]
mod tests {
    use super::mentions;

    #[test]
    fn only_the_whole_name_counts() {
        for text in ["@ana", "oi @Ana, viu?", "fala com @ana."] {
            assert!(mentions(text, "ana"), "{text}");
        }
        for text in ["ana", "@anabel", "@ana.silva", "eu@ana"] {
            assert!(!mentions(text, "ana"), "{text}");
        }
    }
}
