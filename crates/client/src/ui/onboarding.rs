//! Signed in but in no company yet: create one (instance owner) or join by invite.

use super::validate::Rule;
use super::{dialog::field, prelude::*, widgets::spinner};

impl Hypinu {
    pub fn onboarding_view(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let owner = chat.member.is_owner;
        let (title, subtitle) = if owner {
            (
                "Crie sua org",
                "Ela nasce com o servidor Geral e o canal #geral. Depois você convida as pessoas.",
            )
        } else {
            (
                "Entre em uma org",
                "Cole o convite que a administração enviou.",
            )
        };
        let create = owner.then(|| {
            v_flex()
                .gap_3()
                .child(self.checked(
                    Rule::Name,
                    field("Nome da org", &self.company_name),
                    &self.company_name,
                    cx,
                ))
                .child(
                    btn("create-first-company")
                        .primary()
                        .w_full()
                        .label("Criar org")
                        .when(self.busy, |button| button.child(spinner()))
                        .inactive(
                            self.busy || self.problem(Rule::Name, &self.company_name, cx).is_some(),
                        )
                        .on_click(
                            cx.listener(|this, _, window, cx| this.create_company(window, cx)),
                        ),
                )
        });
        let join = (!owner).then(|| {
            v_flex()
                .gap_3()
                .child(field("Convite", &self.join_code))
                .child(
                    btn("join-first-company")
                        .primary()
                        .w_full()
                        .label("Entrar na org")
                        .when(self.busy, |button| button.child(spinner()))
                        .inactive(self.busy)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.join_with_code(window, cx)),
                        ),
                )
        });
        let notice = (!self.notice.is_empty()).then(|| {
            div()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(self.notice.clone())
        });
        v_flex().size_full().items_center().justify_center().child(
            v_flex()
                .w(px(380.))
                .gap_4()
                .child(
                    v_flex()
                        .gap_1()
                        .child(div().text_2xl().font_weight(FontWeight::BOLD).child(title))
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(subtitle),
                        ),
                )
                .children(create)
                .children(join)
                .children(notice)
                .child(
                    btn("onboarding-sign-out")
                        .link()
                        .label("Sair da conta")
                        .on_click(cx.listener(|this, _, window, cx| this.ask_sign_out(window, cx))),
                ),
        )
    }
}
