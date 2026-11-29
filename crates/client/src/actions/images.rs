//! What can be done with a received picture: save, copy and forward.

use std::{fs, path::PathBuf};

use gpui_kit::*;
use protocol::*;

use crate::{Hypinu, media};

#[cfg(windows)]
fn to_clipboard(source: &std::path::Path) -> Result<(), String> {
    let text = |error: &dyn std::fmt::Display| error.to_string();
    let bytes = fs::read(source).map_err(|e| text(&e))?;
    // By content: the cached file may have no extension.
    let picture = image::load_from_memory(&bytes)
        .map_err(|e| text(&e))?
        .into_rgba8();
    let (width, height) = (picture.width() as usize, picture.height() as usize);
    arboard::Clipboard::new()
        .and_then(|mut clipboard| {
            clipboard.set_image(arboard::ImageData {
                width,
                height,
                bytes: picture.into_raw().into(),
            })
        })
        .map_err(|e| text(&e))
}

impl Hypinu {
    /// The picture on disk, if it was already fetched.
    fn picture_path(&self, id: i64) -> Option<PathBuf> {
        self.chat.as_ref()?.images.get(&id).cloned()
    }

    pub fn save_picture(&mut self, attachment: &Attachment, cx: &mut Context<Self>) {
        let Some(source) = self.picture_path(attachment.id) else {
            return;
        };
        self.choose_target(&attachment.file_name, false, cx, move |this, target, cx| {
            this.notice = match fs::copy(source, &target) {
                Ok(_) => format!("Salvo em {}", target.display()).into(),
                Err(error) => format!("falha ao salvar: {error}").into(),
            };
            cx.notify();
        });
    }

    pub fn copy_picture(&mut self, attachment: &Attachment, cx: &mut Context<Self>) {
        let Some(source) = self.picture_path(attachment.id) else {
            return;
        };
        self.copy_picture_file(source, cx);
    }

    /// Said to be copied only once the clipboard took it.
    #[cfg(windows)]
    fn copy_picture_file(&mut self, source: PathBuf, cx: &mut Context<Self>) {
        // Decoding a large picture takes a moment: off the UI thread.
        let copy = cx.background_spawn(async move { to_clipboard(&source) });
        cx.spawn(async move |this, cx| {
            let copied = copy.await;
            let _ = this.update(cx, |this, cx| {
                this.notice = match copied {
                    Ok(()) => "Imagem copiada".into(),
                    Err(error) => format!("falha ao copiar: {error}").into(),
                };
                cx.notify();
            });
        })
        .detach();
    }

    #[cfg(not(windows))]
    fn copy_picture_file(&mut self, source: PathBuf, cx: &mut Context<Self>) {
        self.notice = match fs::read(&source) {
            Ok(bytes) => {
                let format = match image::guess_format(&bytes) {
                    Ok(image::ImageFormat::Jpeg) => ImageFormat::Jpeg,
                    Ok(image::ImageFormat::Gif) => ImageFormat::Gif,
                    Ok(image::ImageFormat::WebP) => ImageFormat::Webp,
                    _ => ImageFormat::Png,
                };
                let picture = Image::from_bytes(format, bytes);
                cx.write_to_clipboard(ClipboardItem::new_image(&picture));
                "Imagem copiada".into()
            }
            Err(error) => format!("falha ao copiar: {error}").into(),
        };
        cx.notify();
    }

    /// Sends the picture again to another conversation. The server keeps each file
    /// in one channel, so it is uploaded there under its own name.
    pub fn forward_picture(
        &mut self,
        attachment: &Attachment,
        channel: i64,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self.picture_path(attachment.id) else {
            return;
        };
        let folder = std::env::temp_dir().join(format!("hypinu-encaminhar-{}", attachment.id));
        let target = folder.join(media::safe_file_name(&attachment.file_name));
        if let Err(error) = fs::create_dir_all(&folder).and_then(|()| fs::copy(source, &target)) {
            return self.fail(format!("falha ao encaminhar: {error}"), cx);
        }
        let Some(chat) = &mut self.chat else { return };
        chat.queue_to(channel, None, String::new(), None, vec![target]);
        self.notice = format!("Encaminhada para {name}").into();
        self.pump_outbox(cx);
        cx.notify();
    }
}
