//! Pinned messages and the search inside one conversation.

use gpui_kit::*;
use protocol::*;

use crate::Hypinu;

impl Hypinu {
    pub fn set_pin(&mut self, id: i64, pinned: bool, cx: &mut Context<Self>) {
        self.background(
            cx,
            move |api| {
                let path = format!("messages/{id}/pin");
                if pinned {
                    api.post::<Message>(&path, ())
                } else {
                    api.delete::<Message>(&path)
                }
            },
            |this, message, _| {
                let Some(chat) = &mut this.chat else { return };
                if !message.pinned {
                    chat.pins.retain(|m| m.id != message.id);
                }
                chat.cache_apply(&message);
                chat.update(message);
            },
        );
    }

    pub fn load_pins(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        chat.pins.clear();
        let channel = chat.current;
        self.background(
            cx,
            move |api| api.get::<Vec<Message>>(&format!("channels/{channel}/pins")),
            move |this, pins, _| {
                if let Some(chat) = &mut this.chat
                    && chat.current == channel
                {
                    chat.pins = pins;
                }
            },
        );
    }

    /// Searches only the conversation on screen.
    pub fn search_here(&mut self, cx: &mut Context<Self>) {
        let Some(channel) = self.chat.as_ref().map(|c| c.current) else {
            return;
        };
        let term = self.channel_search.read(cx).value().to_string();
        self.search_for(term, Some(channel), cx);
    }
}
