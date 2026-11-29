//! What is on screen from the window opening until there is something to show:
//! one screen, so that opening the app is a single transition.

use std::time::Duration;

use super::{
    prelude::*,
    widgets::{brand_mark, spinner},
};

const FADE: Duration = Duration::from_millis(320);

impl Hypinu {
    pub fn splash_view(&self, cx: &mut Context<Self>) -> Div {
        // Opening failed: say why and offer a way out instead of spinning forever.
        let failed = !self.restoring && !self.notice.is_empty();
        let status = if failed {
            let retry = btn("retry-opening")
                .primary()
                .icon(icon("refresh-cw"))
                .label("Tentar de novo")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.notice = SharedString::default();
                    this.load_workspace(cx);
                    cx.notify();
                }));
            let leave = btn("leave-opening")
                .link()
                .label("Sair da conta")
                .on_click(cx.listener(|this, _, window, cx| this.ask_sign_out(window, cx)));
            v_flex()
                .gap_3()
                .items_center()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(self.notice.clone()),
                )
                .child(retry)
                .child(leave)
        } else {
            v_flex().h(px(24.)).items_center().child(spinner())
        };
        let content = v_flex()
            .gap_5()
            .items_center()
            .child(brand_mark(72.))
            .child(
                div()
                    .text_2xl()
                    .font_weight(FontWeight::BOLD)
                    .child("Hypinus"),
            )
            .child(status);
        v_flex().size_full().items_center().justify_center().child(
            div().child(content).with_animation(
                "splash",
                Animation::new(FADE).with_easing(ease_out_quint()),
                |content, delta| content.opacity(delta).mt(px(16. * (1. - delta))),
            ),
        )
    }
}
