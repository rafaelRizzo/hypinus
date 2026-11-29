//! Who is in the current channel, on the right. Private channels are managed here.

use super::widgets::glow;
use gpui_kit::component::{
    menu::{DropdownMenu, PopupMenu},
    tooltip::Tooltip,
};

use super::{
    prelude::*,
    resize::{Panel, resize_handle},
    sidebar::person,
    widgets::{crown, menu_item, panel},
};

impl Hypinu {
    pub fn members_panel(&self, chat: &Chat, cx: &mut Context<Self>) -> Option<Div> {
        let channel = chat.channel().filter(|c| !c.dm)?;
        let manage = channel.private && chat.is_admin();
        let private = channel.private;
        let (online, offline): (Vec<_>, Vec<_>) = chat
            .members
            .iter()
            .enumerate()
            .partition(|(_, name)| chat.online_in_company(name));
        let mut list = v_flex()
            .id("members-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_2()
            .py_2()
            .gap(px(2.));
        for (title, group, is_online) in [("ONLINE", online, true), ("OFFLINE", offline, false)] {
            if group.is_empty() {
                continue;
            }
            list = list.child(
                div()
                    .px_2()
                    .pt_2()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{title} ({})", group.len())),
            );
            for (index, name) in group {
                let badge = if chat.roles.owners.contains(name) {
                    Some((crown(14.).into_any_element(), "Dono"))
                } else if chat.roles.admins.contains(name) {
                    Some((
                        icon("shield").size_3p5().into_any_element(),
                        "Administrador",
                    ))
                } else {
                    None
                };
                let badge = badge.map(|(mark, role)| {
                    div()
                        .id(("role", index))
                        .child(mark)
                        .tooltip(move |window, cx| Tooltip::new(role).build(window, cx))
                });
                let me = *name == chat.member.username;
                let remove = (private && (manage || me)).then(|| {
                    let username = name.clone();
                    self.confirm_button(
                        ("channel-member", index),
                        if me { "log-out" } else { "user-minus" },
                        if me { "Sair do canal" } else { "Remover" },
                        if me {
                            Warning {
                                title: "Sair do canal?".into(),
                                detail: "Você deixa de vê-lo. Só um administrador pode adicionar de novo.",
                                verb: "Sair",
                            }
                        } else {
                            Warning {
                                title: format!("Remover {name} do canal?"),
                                detail: "A pessoa deixa de ver o canal e o histórico.",
                                verb: "Remover",
                            }
                        },
                        cx,
                        move |this, _, cx| this.remove_channel_member(username.clone(), cx),
                    )
                });
                let who = h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(person(name, chat.status_of(name), 28., cx))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1p5()
                            .items_center()
                            .child(div().truncate().text_sm().child(name.clone()))
                            .children(badge),
                    );
                // Clicking someone else offers to talk in private.
                let who = if me {
                    div().px_2().py_1().child(who).into_any_element()
                } else {
                    let (app, username) = (cx.entity(), name.clone());
                    btn(("member", index))
                        .ghost()
                        .w_full()
                        .h(px(36.))
                        .px_2()
                        .accessibility_label(name.clone())
                        .child(who)
                        .dropdown_menu(move |menu: PopupMenu, _, _| {
                            let (app, username) = (app.clone(), username.clone());
                            menu.item(
                                menu_item("Mensagem privada", "message-square", false, false)
                                    .on_click(move |_, _, cx| {
                                        app.update(cx, |this, cx| {
                                            this.open_dm(username.clone(), cx)
                                        })
                                    }),
                            )
                        })
                        .into_any_element()
                };
                list = list.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .when(!is_online, |row| row.opacity(0.5))
                        .child(div().flex_1().min_w_0().child(who))
                        .children(remove),
                );
            }
        }
        let add = manage.then(|| {
            div().p_2().child(glow(
                &self.channel_member,
                Input::new(&self.channel_member).aria_label("Adicionar ao canal"),
            ))
        });
        Some(
            panel(cx)
                .relative()
                .w(px(chat.members_width))
                .flex_shrink_0()
                .child(list)
                .children(add)
                .child(resize_handle(Panel::Members, cx)),
        )
    }
}

impl Hypinu {
    pub fn toggle_members(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        chat.members_open = !chat.members_open;
        let open = chat.members_open;
        self.save_preference(cx, |saved| saved.members_open = open);
        cx.notify();
    }
}
