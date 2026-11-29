//! Files of the conversation on this computer: where they are saved and what opens them.

use std::path::{Path, PathBuf};

use gpui_kit::*;
use protocol::*;

use crate::{Hypinu, media, settings};

/// Windows treats the file as coming from the internet: Office opens it protected.
fn mark_downloaded(path: &Path) {
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        // Best effort: not every file system has alternate streams.
        let _ = std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
    #[cfg(not(windows))]
    let _ = path;
}

/// Only the types that can be attached are handed to the system: never a program.
pub fn can_open(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| attachment_mime(name).is_some())
}

impl Hypinu {
    /// Hands `then` where to write a new file: chosen by the user when `ask` or the
    /// preference says so, otherwise a free name in the download folder.
    pub fn choose_target(
        &mut self,
        name: &str,
        ask: bool,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, PathBuf, &mut Context<Self>) + 'static,
    ) {
        let preferences = settings::load();
        if !ask && !preferences.ask_where {
            return then(self, media::download_path(name), cx);
        }
        let chosen = cx.prompt_for_new_path(
            &preferences.download_folder(),
            Some(&media::safe_file_name(name)),
        );
        cx.spawn(async move |this, cx| {
            let result = chosen.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(Ok(Some(path))) => then(this, path, cx),
                Ok(Err(error)) => {
                    this.notice = format!("falha ao escolher onde salvar: {error}").into();
                    cx.notify();
                }
                _ => {}
            });
        })
        .detach();
    }

    pub fn save_attachment(&mut self, attachment: &Attachment, ask: bool, cx: &mut Context<Self>) {
        let id = attachment.id;
        self.choose_target(&attachment.file_name, ask, cx, move |this, path, cx| {
            this.notice = "Baixando...".into();
            this.background(
                cx,
                move |api| {
                    api.download(id, &path)?;
                    mark_downloaded(&path);
                    Ok(path)
                },
                move |this, path, cx| {
                    this.notice = format!("Salvo em {}", path.display()).into();
                    this.update_chat(cx, |chat| {
                        chat.saved.insert(id, path);
                    });
                },
            );
            cx.notify();
        });
    }

    /// The saved copy of an attachment, forgotten once it was moved or deleted.
    fn saved_copy(&mut self, id: i64, cx: &mut Context<Self>) -> Option<PathBuf> {
        let chat = self.chat.as_mut()?;
        let path = chat.saved.get(&id)?.clone();
        if path.exists() {
            return Some(path);
        }
        chat.saved.remove(&id);
        self.notice = "O arquivo foi movido ou apagado. Baixe de novo.".into();
        cx.notify();
        None
    }

    pub fn open_saved(&mut self, id: i64, cx: &mut Context<Self>) {
        if let Some(path) = self.saved_copy(id, cx).filter(|path| can_open(path)) {
            cx.open_with_system(&path);
        }
    }

    pub fn reveal_saved(&mut self, id: i64, cx: &mut Context<Self>) {
        if let Some(path) = self.saved_copy(id, cx) {
            cx.reveal_path(&path);
        }
    }

    pub fn choose_download_folder(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.set_download_folder(paths.into_iter().next(), cx)
            });
        })
        .detach();
    }

    /// `None` goes back to the Downloads folder of the system.
    pub fn set_download_folder(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        self.save_preference(cx, |saved| saved.download_dir = folder);
    }

    pub fn set_ask_where(&mut self, on: bool, cx: &mut Context<Self>) {
        self.save_preference(cx, |saved| saved.ask_where = on);
    }

    pub fn set_minimize_on_close(&mut self, on: bool, cx: &mut Context<Self>) {
        self.save_preference(cx, |saved| saved.minimize_on_close = on);
    }

    pub fn save_preference(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut settings::Settings),
    ) {
        let mut saved = settings::load();
        change(&mut saved);
        if let Err(error) = settings::save(&saved) {
            self.notice = error.into();
        }
        cx.notify();
    }
}
