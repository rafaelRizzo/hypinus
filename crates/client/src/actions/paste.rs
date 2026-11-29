//! Ctrl+V of a picture or of copied files attaches them to the message being written.
//! Plain text keeps going to whatever field has the focus.

use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use gpui_kit::{component::WindowExt, *};
use protocol::*;

use crate::{Hypinu, media};

enum Pasted {
    Files(Vec<PathBuf>),
    Picture(Image),
}

/// What the clipboard holds that would become an attachment.
fn attachable(item: ClipboardItem) -> Option<Pasted> {
    let mut files = Vec::new();
    let mut picture = None;
    let mut text = false;
    for entry in item.into_entries() {
        match entry {
            ClipboardEntry::ExternalPaths(paths) => {
                files.extend(paths.paths().iter().filter(|p| p.is_file()).cloned());
            }
            ClipboardEntry::Image(image) => picture = Some(image),
            ClipboardEntry::String(string) => text |= !string.text().is_empty(),
        }
    }
    if !files.is_empty() {
        Some(Pasted::Files(files))
    } else {
        // Spreadsheets copy cells as text and as a picture: the text is meant.
        picture.filter(|_| !text).map(Pasted::Picture)
    }
}

impl Hypinu {
    /// Returns whether the clipboard was taken as an attachment.
    pub fn paste_attachment(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let accepting = self.chat.as_ref().is_some_and(|chat| {
            chat.channel().is_some()
                && chat.showing_messages()
                && chat.results.is_none()
                && chat.editing.is_none()
        });
        if !accepting || window.has_active_dialog(cx) {
            return false;
        }
        let Some(pasted) = cx.read_from_clipboard().and_then(attachable) else {
            return false;
        };
        match pasted {
            Pasted::Files(files) => self.attach(files, cx),
            Pasted::Picture(image) => {
                // Converting a large screenshot takes a moment: off the UI thread.
                let save = cx.background_spawn(async move {
                    let extension = match image.format {
                        ImageFormat::Png => "png",
                        ImageFormat::Jpeg => "jpg",
                        ImageFormat::Gif => "gif",
                        ImageFormat::Webp => "webp",
                        _ => "bmp",
                    };
                    let stamp = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis();
                    media::save_pasted(&image.bytes, extension, stamp)
                });
                cx.spawn(async move |this, cx| {
                    let saved = save.await;
                    let _ = this.update(cx, |this, cx| match saved {
                        Ok(path) => this.attach(vec![path], cx),
                        Err(error) => this.fail(error, cx),
                    });
                })
                .detach();
            }
        }
        self.composer
            .update(cx, |composer, cx| composer.focus(window, cx));
        true
    }

    /// Adds files to the message being written.
    pub fn attach(&mut self, files: Vec<PathBuf>, cx: &mut Context<Self>) {
        // Said right away, not after the message is already on its way.
        let name = |file: &PathBuf| {
            file.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        };
        let (files, refused): (Vec<PathBuf>, Vec<PathBuf>) = files
            .into_iter()
            .partition(|file| attachment_mime(&name(file)).is_some());
        if !refused.is_empty() {
            let names: Vec<String> = refused.iter().map(name).collect();
            self.notice = format!("Tipo de arquivo não permitido: {}", names.join(", ")).into();
            cx.notify();
        }
        let Some(chat) = &mut self.chat else { return };
        // Read once here, not on every frame.
        for file in &files {
            if let Some(wave) = media::waveform(file) {
                chat.draft_waves.insert(file.clone(), wave);
            }
        }
        chat.pending.extend(files);
        chat.pending.truncate(MAX_ATTACHMENTS_PER_MESSAGE);
        cx.notify();
    }
}
