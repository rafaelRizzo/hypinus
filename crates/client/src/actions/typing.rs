//! "Is writing": announced while typing, shown until it expires or the message arrives.

use std::time::{Duration, Instant};

use gpui_kit::{AppContext, Context};
use protocol::*;

use crate::{Chat, Hypinu};

/// Least time between two announcements.
const AGAIN: Duration = Duration::from_secs(3);
/// How long one announcement stays on screen.
const SHOWN: Duration = Duration::from_secs(5);

impl Chat {
    /// Who is writing in the conversation on screen, as one line.
    pub fn typing_line(&self) -> Option<String> {
        let now = Instant::now();
        let mut names: Vec<&str> = self
            .typing
            .iter()
            .filter(|((channel, topic, _), until)| {
                (*channel, *topic) == (self.current, self.topic) && **until > now
            })
            .map(|((_, _, name), _)| name.as_str())
            .collect();
        names.sort_unstable();
        line(&names)
    }

    /// A message that arrived ends the writing of its author.
    pub fn stopped_typing(&mut self, message: &Message) {
        let key = (message.channel_id, message.topic_id, message.author.clone());
        self.typing.remove(&key);
    }
}

fn line(names: &[&str]) -> Option<String> {
    match names {
        [] => None,
        [one] => Some(format!("{one} está digitando...")),
        [one, other] => Some(format!("{one} e {other} estão digitando...")),
        _ => Some("Várias pessoas estão digitando...".into()),
    }
}

impl Hypinu {
    /// Called on every change of the composer.
    pub fn announce_typing(&mut self, cx: &mut Context<Self>) {
        let empty = self.composer.read(cx).value().trim().is_empty();
        let Some(chat) = &mut self.chat else { return };
        if empty || chat.editing.is_some() || !chat.showing_messages() {
            return;
        }
        let place = (chat.current, chat.topic);
        let recent = chat
            .typing_sent
            .is_some_and(|(at, when)| at == place && when.elapsed() < AGAIN);
        if recent {
            return;
        }
        chat.typing_sent = Some((place, Instant::now()));
        let api = chat.api.clone();
        let (channel, topic_id) = place;
        // A lost announcement is not worth a notice.
        cx.background_spawn(async move {
            let path = format!("channels/{channel}/typing");
            let _ = api.post::<()>(&path, StartTyping { topic_id });
        })
        .detach();
    }

    pub fn someone_typing(&mut self, typing: Typing, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        if typing.username == chat.member.username {
            return;
        }
        let now = Instant::now();
        chat.typing.retain(|_, until| *until > now);
        let key = (typing.channel_id, typing.topic_id, typing.username);
        chat.typing.insert(key, now + SHOWN);
        // Redraws once it has expired.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SHOWN).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::line;

    #[test]
    fn names_who_is_writing() {
        assert_eq!(line(&[]), None);
        assert_eq!(line(&["ana"]).unwrap(), "ana está digitando...");
        assert_eq!(
            line(&["ana", "bia"]).unwrap(),
            "ana e bia estão digitando..."
        );
        assert!(line(&["a", "b", "c"]).unwrap().starts_with("Várias"));
    }
}
