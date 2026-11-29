//! Channels, direct messages, private members and webhooks.

use gpui_kit::*;
use protocol::*;

use crate::{Hypinu, ui::Rule};

impl Hypinu {
    pub fn create_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.channel_name.read(cx).value().trim().to_string();
        if name.is_empty() {
            return self.fail("informe o nome do canal", cx);
        }
        if Rule::ChannelName.problem(&name).is_some() {
            return;
        }
        let Some(chat) = &self.chat else { return };
        let Some(server) = chat.server else {
            return self.fail("escolha um servidor", cx);
        };
        let api = chat.api.clone();
        let channel = NewChannel {
            name,
            kind: chat.new_kind,
            private: chat.new_private,
            user_limit: chat
                .new_limit
                .filter(|_| chat.new_kind == ChannelKind::Voice),
        };
        let work = move || api.post::<Channel>(&format!("servers/{server}/channels"), channel);
        self.request(window, cx, work, |this, channel, window, cx| {
            this.channel_name
                .update(cx, |field, cx| field.set_value("", window, cx));
            let id = channel.id;
            if let Some(chat) = &mut this.chat {
                chat.channels.retain(|c| c.id != id);
                chat.channels.push(channel);
            }
            gpui_kit::component::WindowExt::close_all_dialogs(window, cx);
            this.show(id, None, cx);
        });
    }

    /// Creates (or replaces) the webhook of the current channel and copies its URL.
    pub fn create_webhook(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &self.chat else { return };
        let (channel, base) = (chat.current, chat.api.base().to_string());
        self.background(
            cx,
            move |api| api.post::<Webhook>(&format!("channels/{channel}/webhook"), ()),
            move |this, webhook, cx| {
                let url = format!("{base}{}", webhook.path);
                cx.write_to_clipboard(ClipboardItem::new_string(url));
                this.notice = "URL do webhook copiada (a anterior deixou de valer)".into();
            },
        );
    }

    pub fn revoke_webhook(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &self.chat else { return };
        let channel = chat.current;
        self.background(
            cx,
            move |api| api.delete::<()>(&format!("channels/{channel}/webhook")),
            |this, (), _| this.notice = "Webhook revogado".into(),
        );
    }
}
impl Hypinu {
    pub fn open_dm(&mut self, username: String, cx: &mut Context<Self>) {
        let Some(chat) = &self.chat else { return };
        let company = chat.company;
        self.background(
            cx,
            move |api| {
                let id: i64 = api.post(&format!("companies/{company}/dms/{username}"), ())?;
                let channels: Vec<Channel> = api.get(&format!("companies/{company}/channels"))?;
                Ok((id, channels))
            },
            |this, (id, channels), cx| {
                if let Some(chat) = &mut this.chat {
                    chat.channels = channels;
                }
                this.show(id, None, cx);
            },
        );
    }

    pub fn add_channel_member(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let username = self.channel_member.read(cx).value().trim().to_lowercase();
        if !valid_username(&username) {
            return self.fail("informe o usuário", cx);
        }
        let Some(chat) = &self.chat else { return };
        let channel = chat.current;
        self.channel_member
            .update(cx, |field, cx| field.set_value("", window, cx));
        self.change(cx, move |api| {
            api.post(&format!("channels/{channel}/members/{username}"), ())
        });
    }

    pub fn remove_channel_member(&mut self, username: String, cx: &mut Context<Self>) {
        let Some(chat) = &self.chat else { return };
        let channel = chat.current;
        self.change(cx, move |api| {
            api.delete(&format!("channels/{channel}/members/{username}"))
        });
    }

    pub fn rename_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.rename_name.read(cx).value().trim().to_string();
        if name.is_empty() {
            return self.fail("digite o novo nome", cx);
        }
        let Some(chat) = &self.chat else { return };
        let channel = chat.current;
        self.rename_name
            .update(cx, |field, cx| field.set_value("", window, cx));
        self.change(cx, move |api| {
            api.put(&format!("channels/{channel}"), Rename { name })
        });
    }

    pub fn delete_channel(&mut self, channel: i64, cx: &mut Context<Self>) {
        self.change(cx, move |api| api.delete(&format!("channels/{channel}")));
    }
}
