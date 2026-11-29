//! Where messages are written.

use gpui_kit::component::input::{Escape, MoveUp, Textarea};

use super::{prelude::*, rich::one_line};

const EMOJIS: [&str; 40] = [
    "😀", "😁", "😂", "🤣", "😊", "😉", "😍", "😘", "😎", "🤔", "😐", "🙄", "😴", "😢", "😭", "😡",
    "😱", "🥳", "🤝", "👍", "👎", "👏", "🙏", "💪", "👀", "❤️", "💔", "🔥", "🎉", "✨", "✅", "❌",
    "⚠️", "❓", "💡", "📌", "📎", "🚀", "☕", "🐛",
];

impl Hypinu {
    pub fn composer_area(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let replying = chat.replying.as_ref().map(|quote| {
            h_flex()
                .gap_2()
                .items_center()
                .child(div().flex_1().min_w_0().truncate().text_sm().child(format!(
                    "Respondendo {}: {}",
                    quote.author,
                    one_line(&quote.preview)
                )))
                .child(
                    icon_button("cancel-reply", "x", "Cancelar resposta").on_click(cx.listener(
                        |this, _, _, cx| this.update_chat(cx, |chat| chat.replying = None),
                    )),
                )
        });
        let pending: Vec<_> = chat
            .pending
            .iter()
            .enumerate()
            .map(|(index, path)| match chat.draft_waves.get(path) {
                Some(wave) => self.voice_draft(chat, index, path, wave, cx),
                None => self.draft_file(index, path, cx),
            })
            .collect();
        let emojis = chat.emojis_open.then(|| {
            h_flex()
                .flex_wrap()
                .children(EMOJIS.iter().enumerate().map(|(index, emoji)| {
                    let emoji: &'static str = emoji;
                    btn(("emoji", index)).ghost().small().label(emoji).on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.insert_emoji(emoji, window, cx)
                        }),
                    )
                }))
        });
        v_flex()
            // Before the field: with text in it, arrow up keeps moving the caret.
            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| this.edit_last(window, cx)))
            // The field passes Escape on when it has nothing of its own to close.
            .on_action(cx.listener(|this, _: &Escape, window, cx| this.escape_composer(window, cx)))
            .gap_2()
            .p_2()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .children(replying)
            .children(self.editing_banner(chat, cx))
            .children(emojis)
            .child(h_flex().gap_2().flex_wrap().children(pending))
            .children(
                chat.recorder
                    .as_ref()
                    .map(|recorder| self.recording_bar(recorder, cx)),
            )
            .child(
                h_flex()
                    // The field gives way to the recording bar.
                    .when(chat.recorder.is_some(), |row| row.invisible().h(px(0.)))
                    .gap_2()
                    .items_end()
                    .child(
                        btn("attach")
                            .ghost()
                            .icon(icon("paperclip"))
                            .accessibility_label("Anexar arquivo")
                            .tooltip("Anexar arquivo, imagem ou vídeo")
                            .on_click(cx.listener(|this, _, _, cx| this.choose_files(cx))),
                    )
                    .child(
                        btn("record")
                            .ghost()
                            .icon(icon("mic"))
                            .accessibility_label("Gravar áudio")
                            .tooltip("Gravar áudio")
                            .on_click(cx.listener(|this, _, _, cx| this.start_recording(cx))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(Textarea::new(&self.composer).aria_label("Mensagem")),
                    )
                    .child(
                        btn("emojis")
                            .ghost()
                            .icon(icon("face-slightly-smiling"))
                            .tooltip("Emojis")
                            .accessibility_label("Emojis")
                            .selected(chat.emojis_open)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.update_chat(cx, |chat| chat.emojis_open = !chat.emojis_open)
                            })),
                    ),
            )
    }
}
impl Hypinu {
    pub fn editing_banner(&self, chat: &Chat, cx: &mut Context<Self>) -> Option<Div> {
        chat.editing?;
        Some(
            h_flex()
                .gap_2()
                .items_center()
                .child(icon("pencil").size_4())
                .child(
                    div()
                        .flex_1()
                        .text_sm()
                        .child("Editando mensagem: Enter salva"),
                )
                .child(
                    icon_button("cancel-edit", "x", "Cancelar edição")
                        .on_click(cx.listener(|this, _, window, cx| this.cancel_edit(window, cx))),
                ),
        )
    }
}
