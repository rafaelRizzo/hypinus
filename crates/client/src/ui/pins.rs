//! The pinned messages of the conversation, in a dialog.

use gpui_kit::component::WindowExt;

use super::{prelude::*, rich::one_line, widgets::avatar};

impl Hypinu {
    pub fn open_pins(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load_pins(cx);
        self.open_panel("Mensagens fixadas", Self::pins_body, window, cx);
    }

    fn pins_body(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        if chat.pins.is_empty() {
            return div()
                .pt_2()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Nada fixado nesta conversa.");
        }
        let rows: Vec<_> = chat
            .pins
            .iter()
            .map(|message| {
                let (channel, topic, id) = (message.channel_id, message.topic_id, message.id);
                let preview: String = one_line(&message.body).chars().take(200).collect();
                let preview = if preview.is_empty() {
                    "(anexo)".to_string()
                } else {
                    preview
                };
                h_flex()
                    .gap_3()
                    .items_start()
                    .p_3()
                    .rounded_md()
                    .bg(cx.theme().muted)
                    .child(avatar(&message.author, 28.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .child(message.author.clone()),
                            )
                            .child(div().text_sm().child(preview)),
                    )
                    .child(
                        icon_button(("pin-jump", id as u64), "arrow-right", "Ir para a mensagem")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                window.close_all_dialogs(cx);
                                this.show_at(channel, topic, Some(id), cx)
                            })),
                    )
                    .child(
                        icon_button(("unpin", id as u64), "pin-off", "Desafixar").on_click(
                            cx.listener(move |this, _, _, cx| this.set_pin(id, false, cx)),
                        ),
                    )
            })
            .collect();
        v_flex().pt_2().gap_2().children(rows)
    }
}
