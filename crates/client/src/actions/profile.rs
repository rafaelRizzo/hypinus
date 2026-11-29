//! The picture of each member: choosing mine and keeping a copy of the others'.

use std::{collections::HashMap, path::PathBuf};

use gpui_kit::*;
use protocol::{Username, valid_username};

use crate::{Hypinu, actions::icons::read_icon, media, ui};

impl Hypinu {
    pub fn rename_me(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let username = self.new_username.read(cx).value().trim().to_lowercase();
        let Some(chat) = &self.chat else { return };
        if username == chat.member.username {
            return;
        }
        if !valid_username(&username) {
            return self.fail("use de 3 a 32 caracteres: a-z, 0-9, _ . -", cx);
        }
        let api = chat.api.clone();
        let chosen = username.clone();
        let work = move || api.post::<()>("me/username", Username { username: chosen });
        self.request(window, cx, work, move |this, (), _, cx| {
            if let Some(chat) = &mut this.chat {
                chat.member.username = username;
                chat.cache.clear();
            }
            this.notice = "Nome alterado. Use o novo no próximo login".into();
            this.load_workspace(cx);
            this.reload(cx);
        });
    }

    pub fn choose_avatar(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Usar como foto".into()),
        });
        cx.spawn(async move |this, cx| {
            // Cancelled or unsupported dialogs change nothing.
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| this.upload_avatar(path, cx));
        })
        .detach();
    }

    fn upload_avatar(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.notice = "Enviando a foto...".into();
        self.background(
            cx,
            move |api| {
                let bytes = read_icon(&path)?;
                api.send_bytes("me/avatar", &bytes)
            },
            |this, (), cx| {
                this.notice = "Foto atualizada".into();
                this.fetch_avatars(cx);
            },
        );
        cx.notify();
    }

    pub fn remove_avatar(&mut self, cx: &mut Context<Self>) {
        self.background(
            cx,
            |api| api.delete::<()>("me/avatar"),
            |this, (), cx| this.fetch_avatars(cx),
        );
    }

    /// Brings the pictures of the current company up to date.
    pub fn fetch_avatars(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &self.chat else { return };
        let company = chat.company;
        let base = chat.api.base().to_string();
        self.background(
            cx,
            move |api| {
                // An older server has no pictures: everyone keeps the initial.
                let keys: HashMap<String, String> = api
                    .get(&format!("companies/{company}/avatars"))
                    .unwrap_or_default();
                let mut pictures = HashMap::new();
                for (username, key) in keys {
                    let Some(path) = media::icon_path(&base, &key) else {
                        continue;
                    };
                    if path.exists()
                        || api
                            .fetch(&format!("companies/{company}/avatars/{username}"), &path)
                            .is_ok()
                    {
                        pictures.insert(username, path);
                    }
                }
                Ok(pictures)
            },
            |_, pictures, cx| {
                ui::set_pictures(pictures);
                cx.notify();
            },
        );
    }
}
