//! Company announcements and their confirmation.

use super::prelude::*;

impl Hypinu {
    /// Unconfirmed announcements stay on top. The list shows all, and for admins
    /// who confirmed each one.
    pub fn announcements(&self, chat: &Chat, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let open = chat.announcements_open;
        let admin = chat.is_admin();
        let muted = cx.theme().muted_foreground;
        let items: Vec<_> = chat
            .announcements
            .iter()
            .filter(|a| open || !a.acked)
            .map(|announcement| {
                let id = announcement.id;
                let confirm = (!announcement.acked).then(|| {
                    btn(("ack", id as u64))
                        .small()
                        .primary()
                        .icon(icon("check"))
                        .label("Li e entendi")
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.confirm_announcement(id, cx)),
                        )
                });
                let confirmed = (open && admin).then(|| match announcement.acked_by.len() {
                    0 => "Ninguém confirmou ainda".to_string(),
                    count => format!(
                        "Confirmado por {count}: {}",
                        announcement.acked_by.join(", ")
                    ),
                });
                let footer = (confirm.is_some() || confirmed.is_some()).then(|| {
                    h_flex()
                        .gap_3()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(muted)
                                .children(confirmed),
                        )
                        .children(confirm)
                });
                let header = h_flex()
                    .gap_2()
                    .items_center()
                    .child(icon("megaphone").size_4())
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .child("Comunicado"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(format!("de {}", announcement.author)),
                    );
                v_flex()
                    .gap_2()
                    .p_3()
                    .rounded_lg()
                    .bg(cx.theme().muted)
                    .child(header)
                    .child(div().text_sm().child(announcement.body.clone()))
                    .children(footer)
            })
            .collect();
        (!items.is_empty()).then(|| {
            v_flex()
                .id("announcements-list")
                .max_h(px(220.))
                .overflow_y_scroll()
                .gap_2()
                .children(items)
        })
    }
}
