//! What can be done with a received picture: save, copy and forward.

use std::{fs, path::PathBuf};

use gpui_kit::*;
use protocol::*;

use crate::{Hypinu, media};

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
        let format = match attachment.mime.as_str() {
            "image/jpeg" => ImageFormat::Jpeg,
            "image/gif" => ImageFormat::Gif,
            "image/webp" => ImageFormat::Webp,
            _ => ImageFormat::Png,
        };
        self.notice = match fs::read(source) {
            Ok(bytes) => {
                let image = Image::from_bytes(format, bytes);
                cx.write_to_clipboard(ClipboardItem::new_image(&image));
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
