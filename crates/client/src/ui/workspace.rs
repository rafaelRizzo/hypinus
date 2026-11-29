//! Dialogs about companies, servers and who to talk to.

use super::validate::Rule;
use gpui_kit::component::switch::Switch;

use super::{
    dialog::{field, field_label, group},
    prelude::*,
    sidebar::person,
};

impl Hypinu {
    pub fn open_new_company(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let body = Self::company_body;
        self.open_form("Nova org", body, Self::company_footer, window, cx);
    }

    pub fn open_join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let body = Self::join_body;
        self.open_form("Entrar com convite", body, Self::join_footer, window, cx);
    }

    fn company_body(&self, _: &Chat, cx: &mut Context<Self>) -> Div {
        let join = h_flex()
            .gap_3()
            .items_center()
            .child(
                v_flex()
                    .flex_1()
                    .child(field_label("Participar como administrador"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Desligado, o app gera um convite para o administrador."),
                    ),
            )
            .child(
                Switch::new("join-new-company")
                    .cursor_pointer()
                    .checked(self.join_new_company)
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.join_new_company = *on;
                        cx.notify();
                    })),
            );
        v_flex()
            .gap_4()
            .pt_2()
            .child(self.checked(
                Rule::Name,
                field("Nome", &self.company_name),
                &self.company_name,
                cx,
            ))
            .child(join)
    }

    fn company_footer(&self, _: &Chat, cx: &mut Context<Self>) -> Div {
        let blocked = self.problem(Rule::Name, &self.company_name, cx).is_some();
        self.form_footer("Criar org", Self::create_company, blocked, cx)
    }

    fn join_body(&self, _: &Chat, _: &mut Context<Self>) -> Div {
        v_flex().pt_2().child(field("Código", &self.join_code))
    }

    fn join_footer(&self, _: &Chat, cx: &mut Context<Self>) -> Div {
        self.form_footer("Entrar", Self::join_with_code, false, cx)
    }

    /// Everyone of the company, online first.
    pub fn direct_body(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let mut people: Vec<&String> = chat
            .people
            .iter()
            .filter(|name| **name != chat.member.username)
            .collect();
        people.sort_by_key(|name| !chat.online_in_company(name));
        let rows: Vec<_> = people
            .into_iter()
            .enumerate()
            .map(|(index, name)| {
                let online = chat.online_in_company(name);
                let username = name.clone();
                btn(("person", index))
                    .ghost()
                    .w_full()
                    .h(px(40.))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .items_center()
                            .child(person(name, chat.status_of(name), 28., cx))
                            .child(div().flex_1().child(name.clone()))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(if online { "online" } else { "offline" }),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        gpui_kit::component::WindowExt::close_all_dialogs(window, cx);
                        this.open_dm(username.clone(), cx)
                    }))
            })
            .collect();
        let empty = rows.is_empty().then(|| {
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Ninguém além de você nesta org. Copie um convite em Configurar servidor.")
        });
        group("PESSOAS", cx).children(rows).children(empty)
    }
}
