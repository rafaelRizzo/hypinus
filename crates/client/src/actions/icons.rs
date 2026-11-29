//! Server pictures: choosing, removing and keeping a local copy.

use std::{fs, path::PathBuf};

use gpui_kit::*;

use crate::{Hypinu, media};

/// The limit the server enforces.
const MAX_BYTES: u64 = 2 * 1024 * 1024;

/// The bytes of a chosen picture, if it is small enough to be accepted.
pub fn read_icon(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let failed = |e: std::io::Error| format!("falha ao ler a imagem: {e}");
    if fs::metadata(path).map_err(failed)?.len() > MAX_BYTES {
        return Err("a foto precisa ter no máximo 2 MB".into());
    }
    fs::read(path).map_err(failed)
}

impl Hypinu {
    pub fn choose_server_icon(&mut self, server: i64, cx: &mut Context<Self>) {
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
            let _ = this.update(cx, |this, cx| this.upload_server_icon(server, path, cx));
        })
        .detach();
    }

    /// Picks the picture of a server that does not exist yet.
    pub fn choose_new_icon(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Usar como foto".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| match read_icon(&path) {
                Ok(_) => this.update_chat(cx, |chat| chat.new_icon = Some(path)),
                Err(error) => this.fail(error, cx),
            });
        })
        .detach();
    }

    fn upload_server_icon(&mut self, server: i64, path: PathBuf, cx: &mut Context<Self>) {
        self.notice = "Enviando a foto...".into();
        self.background(
            cx,
            move |api| {
                let bytes = read_icon(&path)?;
                api.send_bytes(&format!("servers/{server}/icon"), &bytes)
            },
            |this, (), cx| {
                this.notice = "Foto atualizada".into();
                this.load_workspace(cx);
            },
        );
        cx.notify();
    }

    pub fn remove_server_icon(&mut self, server: i64, cx: &mut Context<Self>) {
        self.change(cx, move |api| api.delete(&format!("servers/{server}/icon")));
    }

    /// Downloads the pictures of the current company that are not on disk yet.
    pub fn fetch_icons(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        let base = chat.api.base().to_string();
        let wanted: Vec<(i64, String, PathBuf)> = chat
            .company()
            .into_iter()
            .flat_map(|company| &company.servers)
            .filter_map(|server| {
                let key = server.icon.clone()?;
                let path = media::icon_path(&base, &key)?;
                Some((server.id, key, path))
            })
            .filter(|(_, key, _)| !chat.icons.contains_key(key))
            .collect();
        for (server, key, path) in wanted {
            self.background(
                cx,
                move |api| {
                    if !path.exists() {
                        api.fetch(&format!("servers/{server}/icon"), &path)?;
                    }
                    Ok(path)
                },
                move |this, path, _| {
                    if let Some(chat) = &mut this.chat {
                        chat.icons.insert(key, path);
                    }
                },
            );
        }
    }
}
