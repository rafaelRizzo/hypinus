//! Management dialogs, one per subject, and the private channel panel of the sidebar.

use super::widgets::glow;
use super::{rich::rich_text, validate::Rule};
use gpui_kit::component::{
    WindowExt,
    menu::{DropdownMenu, PopupMenu, PopupMenuItem},
};

use super::{
    dialog::{field, group, select_button, select_menu},
    prelude::*,
    sidebar::person,
};

impl Hypinu {
    pub fn open_server_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(server) = self.chat.as_ref().and_then(|c| c.server()).cloned() else {
            return;
        };
        self.fill_about(server.description, server.rules, window, cx);
        self.load_people(cx);
        self.server_rename
            .update(cx, |field, cx| field.set_value(server.name, window, cx));
        let (body, footer) = (Self::server_settings_body, Self::server_settings_footer);
        self.open_form("Configurar servidor", body, footer, window, cx);
    }

    pub fn open_channel_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(channel) = self.chat.as_ref().and_then(|c| c.channel()).cloned() else {
            return;
        };
        self.update_chat(cx, |chat| chat.new_slow = channel.slow_seconds);
        self.rename_name
            .update(cx, |field, cx| field.set_value(channel.name, window, cx));
        let (body, footer) = (Self::channel_body, Self::channel_footer);
        self.open_form("Configurar canal", body, footer, window, cx);
    }

    /// Renames the channel if the name changed, and closes its settings.
    pub fn save_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.rename_name.read(cx).value().trim().to_string();
        let current = self.chat.as_ref().and_then(|c| c.channel());
        if current.is_none_or(|c| c.name != typed) {
            if typed.is_empty() {
                return self.fail("digite o nome do canal", cx);
            }
            if Rule::ChannelName.problem(&typed).is_some() {
                return;
            }
            self.rename_channel(window, cx);
        }
        self.save_slow(cx);
        window.close_dialog(cx);
    }

    fn save_slow(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &self.chat else { return };
        let seconds = chat.new_slow;
        let Some(channel) = chat.channel().filter(|c| c.slow_seconds != seconds) else {
            return;
        };
        let path = format!("channels/{}/slow", channel.id);
        self.change(cx, move |api| api.put(&path, SlowMode { seconds }));
    }

    /// How long each member waits between messages.
    fn slow_picker(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let label = |seconds: u32| match seconds {
            0 => "Desligado".to_string(),
            1..60 => format!("1 mensagem a cada {seconds} s"),
            _ => format!("1 mensagem a cada {} min", seconds / 60),
        };
        let current = chat.new_slow;
        let app = cx.entity();
        let picker = select_button("slow-mode", label(current)).dropdown_menu(
            move |mut menu: PopupMenu, _, _| {
                menu = select_menu(menu);
                for choice in SLOW_CHOICES {
                    let app = app.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label(choice))
                            .checked(choice == current)
                            .on_click(move |_, _, cx| {
                                app.update(cx, |this, cx| {
                                    this.update_chat(cx, |chat| chat.new_slow = choice)
                                })
                            }),
                    );
                }
                menu
            },
        );
        group("Modo lento", cx).child(picker).child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("Administradores não esperam."),
        )
    }

    /// Same as `save_channel`, for the server.
    pub fn save_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.server_rename.read(cx).value().trim().to_string();
        // Nothing is sent unless everything can be.
        if Rule::Name.problem(&typed).is_some() || self.about_refused(cx) {
            return;
        }
        let current = self.chat.as_ref().and_then(|c| c.server());
        if current.is_none_or(|s| s.name != typed) {
            if typed.is_empty() {
                return self.fail("digite o nome do servidor", cx);
            }
            self.rename_server(window, cx);
        }
        self.save_about(cx);
        window.close_dialog(cx);
    }

    fn channel_footer(&self, _: &Chat, cx: &mut Context<Self>) -> Div {
        let blocked = self
            .problem(Rule::ChannelName, &self.rename_name, cx)
            .is_some();
        self.form_footer("Salvar", Self::save_channel, blocked, cx)
    }

    fn server_settings_footer(&self, _: &Chat, cx: &mut Context<Self>) -> Div {
        let blocked =
            self.problem(Rule::Name, &self.server_rename, cx).is_some() || self.about_refused(cx);
        self.form_footer("Salvar", Self::save_server, blocked, cx)
    }

    /// A full size button that runs an action of the app.
    pub(super) fn action(
        &self,
        id: &'static str,
        symbol: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
        run: fn(&mut Self, &mut Window, &mut Context<Self>),
    ) -> Button {
        btn(id)
            .icon(icon(symbol))
            .label(label)
            .inactive(self.busy)
            .on_click(cx.listener(move |this, _, window, cx| run(this, window, cx)))
    }

    /// The current channel: its name, webhook and deletion.
    pub fn channel_body(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let Some(channel) = chat.channel().filter(|c| !c.dm) else {
            return div().text_sm().child("Este canal não existe mais.");
        };
        let id = channel.id;
        let webhook = (channel.kind == ChannelKind::Chat).then(|| {
            let create = self.action(
                "webhook",
                "webhook",
                "Copiar novo",
                cx,
                |this, window, cx| {
                    let warning = Warning {
                        title: "Gerar um novo webhook?".into(),
                        detail: "A URL anterior, se existir, para de funcionar.",
                        verb: "Gerar",
                    };
                    this.confirm(warning, window, cx, |this, _, cx| this.create_webhook(cx));
                },
            );
            let revoke = self.action(
                "webhook-revoke",
                "unplug",
                "Revogar",
                cx,
                |this, window, cx| {
                    let warning = Warning {
                        title: "Revogar o webhook?".into(),
                        detail: "Sistemas que usam a URL atual param de publicar.",
                        verb: "Revogar",
                    };
                    this.confirm(warning, window, cx, |this, _, cx| this.revoke_webhook(cx));
                },
            );
            group("Webhook", cx).child(
                h_flex()
                    .gap_2()
                    .child(create.flex_1())
                    .child(revoke.danger().flex_1()),
            )
        });
        let delete = self
            .danger_button(
                "delete-channel",
                "trash",
                "Excluir canal",
                Warning {
                    title: format!("Excluir o canal {}?", channel.name),
                    detail: "Ele some para todos, com tópicos e mensagens. O histórico fica no banco.",
                    verb: "Excluir canal",
                },
                cx,
                move |this, window, cx| {
                    window.close_all_dialogs(cx);
                    this.delete_channel(id, cx)
                },
            )
            .w_full();
        v_flex()
            .gap_4()
            .pt_2()
            .child(self.checked(
                Rule::ChannelName,
                field("Nome do canal", &self.rename_name),
                &self.rename_name,
                cx,
            ))
            .children((channel.kind != ChannelKind::Voice).then(|| self.slow_picker(chat, cx)))
            .children(webhook)
            .child(delete)
    }

    /// The current server: its name, photo, who is in it and deletion.
    pub fn server_settings_body(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let Some(server) = chat.server() else {
            return div().text_sm().child("Este servidor não existe mais.");
        };
        let row = |name: &String, button: Button, cx: &mut Context<Self>| {
            h_flex()
                .gap_3()
                .items_center()
                .child(person(name, chat.status_of(name), 24., cx))
                .child(div().flex_1().text_sm().child(name.clone()))
                .child(button)
        };
        let members: Vec<_> = chat
            .server_people
            .iter()
            .enumerate()
            .filter(|(_, name)| **name != chat.member.username)
            .map(|(index, name)| {
                let username = name.clone();
                let warning = Warning {
                    title: format!("Remover {name} do servidor?"),
                    detail: "A pessoa deixa de ver o servidor e seus canais privados.",
                    verb: "Remover",
                };
                let button = self.confirm_button(
                    ("server-member", index),
                    "user-minus",
                    "Remover do servidor",
                    warning,
                    cx,
                    move |this, _, cx| this.remove_server_member(username.clone(), cx),
                );
                row(name, button, cx)
            })
            .collect();
        let outside: Vec<_> = chat
            .people
            .iter()
            .filter(|name| !chat.server_people.contains(name))
            .enumerate()
            .map(|(index, name)| {
                let username = name.clone();
                let button = btn(("add-server-member", index))
                    .xsmall()
                    .outline()
                    .icon(icon("user-plus"))
                    .label("Adicionar")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.add_server_member(username.clone(), cx)
                    }));
                row(name, button, cx)
            })
            .collect();
        let alone = (members.is_empty() && outside.is_empty()).then(|| {
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Só você por enquanto. Mande um convite.")
        });
        let id = server.id;
        let photo = group("Foto", cx)
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        btn("change-icon")
                            .flex_1()
                            .icon(icon("image-plus"))
                            .label("Trocar foto")
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.choose_server_icon(id, cx)),
                            ),
                    )
                    .children(server.icon.is_some().then(|| {
                        btn("remove-icon")
                            .flex_1()
                            .danger()
                            .icon(icon("image-off"))
                            .label("Remover")
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.remove_server_icon(id, cx)),
                            )
                    })),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("PNG, JPEG, GIF ou WebP, até 2 MB."),
            );
        let invite = self.action(
            "invite",
            "ticket",
            "Copiar convite para este servidor",
            cx,
            Self::create_invite,
        );
        let delete = self.action(
            "delete-server",
            "trash",
            "Excluir servidor",
            cx,
            Self::ask_delete_current_server,
        );
        v_flex()
            .gap_4()
            .pt_2()
            .child(self.checked(
                Rule::Name,
                field("Nome do servidor", &self.server_rename),
                &self.server_rename,
                cx,
            ))
            .child(self.about_fields(cx))
            .child(photo)
            .child(
                group("Membros", cx)
                    .children(members)
                    .children(outside)
                    .children(alone)
                    .child(invite.w_full()),
            )
            .child(delete.danger().w_full())
    }

    /// What the current server is for and its rules, for everyone in it.
    pub fn about_body(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let Some(server) = chat.server() else {
            return div().text_sm().child("Este servidor não existe mais.");
        };
        let description = (!server.description.is_empty()).then(|| {
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(server.description.clone())
        });
        let rules = (!server.rules.is_empty()).then(|| {
            group("Regras", cx).child(div().text_sm().child(rich_text(
                server.id,
                &server.rules,
                cx,
            )))
        });
        v_flex()
            .gap_4()
            .pt_2()
            .children(description)
            .children(rules)
    }

    /// What concerns the whole company: announcements, audit and who has access.
    pub fn company_admin_body(&self, _: &Chat, cx: &mut Context<Self>) -> Div {
        let publish = self.action(
            "announce",
            "megaphone",
            "Publicar comunicado",
            cx,
            Self::publish_announcement,
        );
        let export = self.action(
            "audit",
            "file-down",
            "Exportar auditoria",
            cx,
            |this, _, cx| this.export_audit(cx),
        );
        let disable = self.action(
            "disable-member",
            "user-x",
            "Desativar",
            cx,
            Self::disable_member,
        );
        let enable = self.action(
            "enable-member",
            "user-check",
            "Reativar",
            cx,
            Self::enable_member,
        );
        v_flex()
            .gap_4()
            .pt_2()
            .child(
                group("Comunicado", cx)
                    .child(self.checked(
                        Rule::Announcement,
                        glow(
                            &self.announcement_text,
                            Input::new(&self.announcement_text).aria_label("Texto do comunicado"),
                        ),
                        &self.announcement_text,
                        cx,
                    ))
                    .child(publish.w_full()),
            )
            .child(
                group("Acesso à org", cx)
                    .child(glow(
                        &self.member_name,
                        Input::new(&self.member_name).aria_label("Usuário"),
                    ))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(disable.danger().flex_1())
                            .child(enable.flex_1()),
                    ),
            )
            .child(group("Auditoria", cx).child(export.w_full()))
    }
}
