//! The first screen: how to get in.

use super::validate::Rule;
use super::widgets::glow;
use gpui_kit::{
    component::{
        ActiveTheme,
        button::ButtonVariants,
        h_flex,
        input::{Input, InputState},
        v_flex,
    },
    prelude::FluentBuilder as _,
    *,
};

use super::widgets::{Inactive, Warning, brand_mark, btn, spinner};
use crate::Hypinu;

fn field(label: &'static str, state: &Entity<InputState>) -> Div {
    v_flex()
        .gap_1()
        .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(label))
        .child(glow(state, Input::new(state).aria_label(label)))
}

impl Hypinu {
    /// One click enters a server already signed in to.
    fn saved_list(&self, cx: &mut Context<Self>) -> Div {
        let rows = self.saved_servers.iter().enumerate().map(|(index, url)| {
            let host = url.split_once("://").map_or(url.as_str(), |(_, host)| host);
            let warning = Warning {
                title: format!("Esquecer {host}?"),
                detail: "Será preciso informar usuário e senha para entrar de novo.",
                verb: "Esquecer",
            };
            let (open, forget) = (url.clone(), url.clone());
            h_flex()
                .gap_2()
                .child(
                    btn(("saved-server", index))
                        .flex_1()
                        .min_w_0()
                        .label(host.to_string())
                        .inactive(self.busy)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_server(open.clone(), window, cx)
                        })),
                )
                .child(self.confirm_button(
                    ("forget-server", index),
                    "trash",
                    "Esquecer servidor",
                    warning,
                    cx,
                    move |this, _, cx| this.forget_server(&forget, cx),
                ))
        });
        v_flex().gap_2().children(rows)
    }

    pub fn login_view(&self, cx: &mut Context<Self>) -> Div {
        let register = self.register;
        let (title, subtitle, action) = if register {
            (
                "Crie sua conta",
                "Use o convite que a administração enviou.",
                "Criar conta",
            )
        } else {
            ("Bem-vindo de volta", "Entre na sua conta.", "Entrar")
        };

        // Progress is neutral, a failure stands out.
        let notice = (!self.notice.is_empty()).then(|| {
            let tone = if self.busy {
                cx.theme().muted_foreground
            } else {
                cx.theme().danger
            };
            div()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(tone)
                .text_sm()
                .text_color(tone)
                .child(self.notice.clone())
        });

        let heading = v_flex()
            .gap_1()
            .items_center()
            .child(brand_mark(56.))
            .child(
                div()
                    .pt_3()
                    .text_2xl()
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(subtitle),
            );

        let saved = (!self.saved_servers.is_empty()).then(|| self.saved_list(cx));

        let form = v_flex()
            .gap_4()
            .p_6()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .child(field("Servidor", &self.server))
            .children(register.then(|| field("Convite", &self.invite)))
            .map(|form| {
                let username = field("Usuário", &self.username);
                let password = field("Senha", &self.password);
                if register {
                    form.child(self.checked(Rule::Username, username, &self.username, cx))
                        .child(self.checked(Rule::Password, password, &self.password, cx))
                } else {
                    form.child(username).child(password)
                }
            })
            .children(notice)
            .child(
                btn("sign-in")
                    .primary()
                    .w_full()
                    .label(if self.busy { "Conectando..." } else { action })
                    .when(self.busy, |button| button.child(spinner()))
                    .inactive(self.busy)
                    .on_click(cx.listener(|this, _, window, cx| this.sign_in(window, cx))),
            );

        let links = v_flex().gap_2().items_center().child(
            btn("switch-mode")
                .link()
                .label(if register {
                    "Já tenho conta"
                } else {
                    "Tenho um convite"
                })
                .on_click(cx.listener(|this, _, window, cx| {
                    this.register = !this.register;
                    this.notice = SharedString::default();
                    this.invite
                        .update(cx, |field, cx| field.set_value("", window, cx));
                    cx.notify();
                })),
        );

        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .p_4()
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(340.))
                    .gap_5()
                    .child(heading)
                    .children(saved)
                    .child(form)
                    .child(links),
            )
    }
}
