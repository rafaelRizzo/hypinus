//! Navigation: company switcher, server rail, channels, direct messages and the account.

use super::{room::with_volume_menu, widgets::glow};
use gpui_kit::component::{
    Placement,
    menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem},
};

use crate::actions::status::{STATUSES, status_name};

use super::{
    loading::sidebar_skeleton,
    motion::{SETTLE_SPREAD, settle},
    prelude::*,
    resize::{Panel, resize_handle},
    widgets::{GAP, HEADER_HEIGHT, avatar, brand_mark, menu_item, panel, status_dot},
};

/// The column of servers: a square of 40 and the ring around it.
pub const RAIL_WIDTH: f32 = 46.;

/// A menu as wide as the headers of the channel panel: the sidebar without the rail,
/// the gap, the border of the panel and the side padding.
fn menu_width(chat: &Chat) -> f32 {
    chat.sidebar_width - RAIL_WIDTH - GAP - 18.
}

/// Plain text form, for titles and search results.
pub fn channel_label(channel: &Channel) -> String {
    let prefix = if channel.dm { "@" } else { "#" };
    format!("{prefix} {}", channel.name)
}

pub fn channel_icon(channel: &Channel) -> Icon {
    icon(match channel.kind {
        ChannelKind::Chat if channel.private => "lock",
        ChannelKind::Chat => "hash",
        ChannelKind::Forum => "message-square",
        ChannelKind::Kanban => "square-kanban",
        ChannelKind::Voice => "volume-2",
    })
}

/// A person with a dot telling whether they are online.
pub fn person(name: &str, status: Option<Status>, size: f32, cx: &App) -> Div {
    let dot = if size < 28. { 8. } else { 10. };
    div()
        .relative()
        .flex_shrink_0()
        .size(px(size))
        .child(avatar(name, size))
        .child(
            div()
                .absolute()
                .right(px(-3.))
                .bottom(px(-3.))
                // A ring of the background sets the dot apart from the avatar.
                .p(px(2.))
                .rounded_full()
                .bg(cx.theme().sidebar)
                .child(status_dot(status, dot)),
        )
}

/// A section title, with room for one action on the right.
pub fn section(title: &'static str, action: Option<Button>, cx: &App) -> Div {
    h_flex()
        .mt_3()
        .h_6()
        .px_2()
        .items_center()
        .child(
            div()
                .flex_1()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().muted_foreground)
                .child(title),
        )
        .children(action)
}

fn badge(count: usize, cx: &App) -> Div {
    let text = if count > 99 {
        "99+".into()
    } else {
        count.to_string()
    };
    div()
        .px(px(6.))
        .rounded_full()
        .text_xs()
        .bg(cx.theme().primary)
        .text_color(cx.theme().primary_foreground)
        .child(text)
}

/// A status in a menu: its mark, its name, what it changes and whether it is in use.
fn status_item(
    status: Status,
    name: &'static str,
    detail: &'static str,
    current: bool,
) -> PopupMenuItem {
    PopupMenuItem::element(move |_, cx| {
        h_flex()
            .w_full()
            .py_1()
            .gap_3()
            .items_center()
            .cursor_pointer()
            .child(status_dot(Some(status), 12.))
            .child(v_flex().flex_1().min_w_0().child(div().child(name)).when(
                !detail.is_empty(),
                |text| {
                    text.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(detail),
                    )
                },
            ))
            .children(current.then(|| icon("check").size_4()))
    })
}

/// A menu entry that runs an action of the app.
fn entry(
    label: &str,
    symbol: &'static str,
    app: &Entity<Hypinu>,
    run: impl Fn(&mut Hypinu, &mut Window, &mut Context<Hypinu>) + 'static,
) -> PopupMenuItem {
    on_choose(menu_item(label.to_string(), symbol, false, false), app, run)
}

/// Like `entry`, for what destroys or takes access away.
fn danger_entry(
    label: &'static str,
    symbol: &'static str,
    app: &Entity<Hypinu>,
    run: impl Fn(&mut Hypinu, &mut Window, &mut Context<Hypinu>) + 'static,
) -> PopupMenuItem {
    on_choose(menu_item(label, symbol, true, false), app, run)
}

fn on_choose(
    item: PopupMenuItem,
    app: &Entity<Hypinu>,
    run: impl Fn(&mut Hypinu, &mut Window, &mut Context<Hypinu>) + 'static,
) -> PopupMenuItem {
    let app = app.clone();
    item.on_click(move |_, window, cx| app.update(cx, |this, cx| run(this, window, cx)))
}

/// While the menu being built is on screen, the rail keeps its tooltips to itself.
fn hold_tooltips(app: &Entity<Hypinu>, cx: &mut Context<PopupMenu>) {
    let menu = cx.entity_id();
    let (opened, closed, released) = (app.clone(), app.clone(), app.clone());
    let close = move |app: &Entity<Hypinu>, cx: &mut App| {
        app.update(cx, |this, cx| {
            if this.open_menu == Some(menu) {
                this.open_menu = None;
                cx.notify();
            }
        })
    };
    // Deferred: a menu may be built while the app is being drawn.
    cx.defer(move |cx| {
        opened.update(cx, |this, cx| {
            this.open_menu = Some(menu);
            cx.notify();
        })
    });
    cx.subscribe_self(move |_, _: &DismissEvent, cx| close(&closed, cx))
        .detach();
    cx.on_release(move |_, cx| close(&released, cx)).detach();
}

impl Hypinu {
    /// The company: which one is open, how to get into another and how to run it.
    /// What concerns a server lives in `server_header`.
    fn switcher(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let app = cx.entity();
        let name = chat
            .company()
            .map_or_else(|| "Hypinus".into(), |c| c.name.clone());
        let companies: Vec<(i64, String)> = chat
            .companies
            .iter()
            .map(|c| (c.id, c.name.clone()))
            .collect();
        let (current, owner, admin) = (chat.company, chat.member.is_owner, chat.is_admin());
        // As wide as the button that opens it.
        let width = menu_width(chat);
        let role = match (admin, owner) {
            (true, true) => "Org · Dono",
            (true, false) => "Org · Administrador",
            _ => "Org · Membro",
        };
        let menu = move |mut menu: PopupMenu, _: &mut Window, cx: &mut Context<PopupMenu>| {
            hold_tooltips(&app, cx);
            // As wide as the button that opens it.
            menu = menu.min_w(px(width)).max_w(px(width)).label("Suas orgs");
            for (id, name) in &companies {
                let id = *id;
                let item = menu_item(name.clone(), "building-2", false, id == current);
                menu = menu.item(on_choose(item, &app, move |this, _, cx| {
                    this.select_company(id, cx)
                }));
            }
            menu = menu.item(entry(
                "Entrar em outra com convite",
                "ticket",
                &app,
                |this, window, cx| this.open_join(window, cx),
            ));
            if owner {
                menu = menu.item(entry("Criar org", "plus", &app, |this, window, cx| {
                    this.open_new_company(window, cx)
                }));
            }
            if admin {
                menu = menu.label("Org atual").item(entry(
                    "Administrar org",
                    "shield",
                    &app,
                    |this, window, cx| {
                        this.open_panel("Administrar org", Hypinu::company_admin_body, window, cx)
                    },
                ));
            }
            menu
        };
        let trigger = btn("company-switcher")
            .ghost()
            .w_full()
            .h(px(40.))
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(role),
                            )
                            .child(div().truncate().font_weight(FontWeight::BOLD).child(name)),
                    )
                    .child(icon("chevron-down").size_4()),
            )
            .dropdown_menu(menu);
        h_flex()
            .h(px(HEADER_HEIGHT))
            .flex_shrink_0()
            .px_2()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(div().flex_1().min_w_0().child(trigger))
    }

    /// The server whose channels are listed: its name opens the same menu as a right
    /// click on its square.
    fn server_header(&self, chat: &Chat, cx: &mut Context<Self>) -> Option<Div> {
        let server = chat.server()?;
        let silenced = chat.muted.servers.contains(&server.id);
        let menu = Self::server_menu(chat.is_admin(), server, silenced, cx.entity());
        // Same width as the menu of the company.
        let width = menu_width(chat);
        let trigger = btn("server-header")
            .ghost()
            .w_full()
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::BOLD)
                            .child(server.name.clone()),
                    )
                    .child(icon("chevron-down").size_4()),
            )
            .dropdown_menu(move |popup, window, cx| {
                menu(popup, window, cx).min_w(px(width)).max_w(px(width))
            });
        Some(div().px_2().pt_2().child(trigger))
    }

    /// What a server offers.
    fn server_menu(
        admin: bool,
        server: &Server,
        silenced: bool,
        app: Entity<Hypinu>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let (id, has_icon) = (server.id, server.icon.is_some());
        move |mut menu, _, cx| {
            hold_tooltips(&app, cx);
            let (label, symbol) = if silenced {
                ("Ativar notificações", "bell")
            } else {
                ("Silenciar servidor", "bell-off")
            };
            // No separators: in the dark theme they match the menu and read as a gap.
            menu = menu
                .item(entry(
                    "Marcar como lido",
                    "check-check",
                    &app,
                    move |this, _, cx| this.read_server(id, cx),
                ))
                .item(entry(label, symbol, &app, move |this, _, cx| {
                    this.toggle_server_mute(id, cx)
                }));
            if !admin {
                return menu.item(danger_entry(
                    "Sair do servidor",
                    "log-out",
                    &app,
                    move |this, window, cx| this.ask_leave_server(id, window, cx),
                ));
            }
            menu = menu
                .item(entry(
                    "Novo canal",
                    "plus",
                    &app,
                    move |this, window, cx| {
                        this.select_server(id, cx);
                        this.open_new_channel(window, cx)
                    },
                ))
                .item(entry(
                    "Convidar pessoas",
                    "user-plus",
                    &app,
                    move |this, window, cx| {
                        this.select_server(id, cx);
                        this.create_invite(window, cx)
                    },
                ))
                .item(entry(
                    "Configurar servidor",
                    "settings",
                    &app,
                    move |this, window, cx| {
                        this.select_server(id, cx);
                        this.open_server_settings(window, cx)
                    },
                ))
                .item(entry(
                    "Trocar foto",
                    "image-plus",
                    &app,
                    move |this, _, cx| this.choose_server_icon(id, cx),
                ));
            if has_icon {
                menu = menu.item(danger_entry(
                    "Remover foto",
                    "image-off",
                    &app,
                    move |this, _, cx| this.remove_server_icon(id, cx),
                ));
            }
            menu.item(danger_entry(
                "Excluir servidor",
                "trash",
                &app,
                move |this, window, cx| this.ask_delete_server(id, window, cx),
            ))
        }
    }

    /// One square per server of the company, with a dot for unread messages.
    fn rail(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let servers: &[Server] = chat.company().map_or(&[], |c| &c.servers);
        let app = cx.entity();
        let admin = chat.is_admin();
        let quiet = self.open_menu.is_none();
        let squares: Vec<_> = servers
            .iter()
            .map(|server| {
                let id = server.id;
                let picture = server.icon.as_ref().and_then(|key| chat.icons.get(key));
                let initials: String = server
                    .name
                    .split_whitespace()
                    .take(2)
                    .filter_map(|word| word.chars().next())
                    .flat_map(char::to_uppercase)
                    .collect();
                let unread = chat
                    .channels
                    .iter()
                    .any(|c| c.server_id == Some(id) && chat.calls_attention(c));
                let selected = chat.server == Some(id) && !chat.direct;
                let square = btn(("server", id as u64))
                    .size(px(40.))
                    .rounded(px(10.))
                    .when(quiet, |square| {
                        square
                            .tooltip(server.name.clone())
                            .tooltip_placement(Placement::Right)
                    })
                    .accessibility_label(server.name.clone())
                    .on_click(cx.listener(move |this, _, _, cx| this.select_server(id, cx)));
                let square = match picture {
                    Some(path) => square.ghost().p_0().child(
                        img(path.clone())
                            .size(px(36.))
                            .rounded(px(8.))
                            .object_fit(ObjectFit::Cover),
                    ),
                    None if selected => square.primary().label(initials),
                    None => square.secondary().label(initials),
                };
                div()
                    .id(("server-slot", id as u64))
                    .relative()
                    .p(px(1.))
                    .rounded(px(12.))
                    .border_2()
                    .border_color(gpui_kit::transparent_black())
                    .child(square)
                    // Marks the current server, with or without a picture.
                    .children(selected.then(|| {
                        let color = if cx.theme().mode.is_dark() {
                            cx.theme().primary
                        } else {
                            cx.theme().ring
                        };
                        let ring = div()
                            .absolute()
                            .border_2()
                            .rounded(px(12.))
                            .border_color(color);
                        settle(("server-ring", id as u64), ring, cx)
                    }))
                    .children((unread && !selected).then(|| {
                        div()
                            .absolute()
                            .right(px(0.))
                            .top(px(0.))
                            .size(px(10.))
                            .rounded_full()
                            .bg(cx.theme().primary)
                    }))
                    .context_menu(Self::server_menu(
                        admin,
                        server,
                        chat.muted.servers.contains(&id),
                        app.clone(),
                    ))
            })
            .collect();
        let add = chat.is_admin().then(|| {
            btn("new-server")
                .outline()
                .size(px(40.))
                .rounded(px(10.))
                .icon(icon("plus"))
                .when(quiet, |add| add.tooltip("Novo servidor"))
                .on_click(cx.listener(|this, _, window, cx| this.open_new_server(window, cx)))
        });
        // The scroll area clips: it is wider and taller than the column by the room the
        // ring takes while closing in, and negative margins keep the layout in place.
        let room = px(SETTLE_SPREAD);
        let outer = div()
            .flex_1()
            .min_h_0()
            .w(px(RAIL_WIDTH + 2. * SETTLE_SPREAD))
            .mt(-room);
        outer.child(
            v_flex()
                .id("rail")
                .size_full()
                .overflow_y_scroll()
                .py(room)
                .items_center()
                .gap_2()
                .child(self.direct_square(chat, quiet, cx))
                .child(
                    div()
                        .w(px(24.))
                        .h(px(1.))
                        .flex_shrink_0()
                        .bg(cx.theme().border),
                )
                .children(squares)
                .children(add),
        )
    }

    /// The first square of the rail: the direct messages, apart from the servers.
    fn direct_square(&self, chat: &Chat, quiet: bool, cx: &mut Context<Self>) -> Div {
        let direct = || chat.channels.iter().filter(|c| c.dm);
        let unread: u32 = direct()
            .filter(|c| chat.calls_attention(c))
            .map(|c| c.unread)
            .sum();
        let calling = direct().any(|c| chat.rooms.contains_key(&c.id));
        let square = btn("direct-messages")
            .ghost()
            .size(px(40.))
            .p_0()
            .rounded(px(10.))
            .child(brand_mark(40.))
            .when(quiet, |square| {
                square
                    .tooltip("Mensagens diretas")
                    .tooltip_placement(Placement::Right)
            })
            .accessibility_label("Mensagens diretas")
            .on_click(cx.listener(|this, _, _, cx| this.select_direct(cx)));
        let selected = chat.direct.then(|| {
            let color = if cx.theme().mode.is_dark() {
                cx.theme().primary
            } else {
                cx.theme().ring
            };
            let ring = div()
                .absolute()
                .border_2()
                .rounded(px(12.))
                .border_color(color);
            settle("direct-ring", ring, cx)
        });
        div()
            .relative()
            .p(px(1.))
            .border_2()
            .border_color(gpui_kit::transparent_black())
            .flex_shrink_0()
            .child(square)
            .children(selected)
            // A call going on in some direct message.
            .children(calling.then(|| {
                div()
                    .absolute()
                    .right(px(-2.))
                    .top(px(-2.))
                    .p(px(2.))
                    .rounded_full()
                    .bg(cx.theme().background)
                    .child(icon("phone-call").size_3().text_color(cx.theme().success))
            }))
            .children((unread > 0 && !chat.direct).then(|| {
                div()
                    .absolute()
                    .right(px(-2.))
                    .bottom(px(-2.))
                    .child(badge(unread as usize, cx))
            }))
    }

    fn channel_row(
        &self,
        chat: &Chat,
        channel: &Channel,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = channel.id;
        let lead = if channel.dm {
            person(&channel.name, chat.status_of(&channel.name), 20., cx)
        } else {
            div().child(channel_icon(channel).size_4())
        };
        let silenced = chat.silenced(id);
        let unread = if chat.calls_attention(channel) {
            channel.unread
        } else {
            0
        };
        let faded = cx.theme().muted_foreground;
        let row = btn(("channel", id as u64))
            .ghost()
            .w_full()
            .selected(id == chat.current)
            // A full width child keeps the name on the left.
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(lead)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .when(unread > 0, |row| row.font_weight(FontWeight::BOLD))
                            .when(silenced, |row| row.text_color(faded))
                            .child(channel.name.clone()),
                    )
                    .children(silenced.then(|| icon("bell-off").size_3().text_color(faded)))
                    // A call going on in a direct message.
                    .children(
                        (channel.dm && chat.rooms.contains_key(&id))
                            .then(|| icon("phone-call").size_3().text_color(cx.theme().success)),
                    )
                    .children((unread > 0).then(|| badge(unread as usize, cx)))
                    .children(channel.user_limit.map(|limit| {
                        let inside = chat.rooms.get(&id).map_or(0, Vec::len);
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("{inside}/{limit}"))
                    })),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.show(id, None, cx)));
        let app = cx.entity();
        div()
            .id(("channel-slot", id as u64))
            .child(row)
            .context_menu(move |menu, _, cx| {
                hold_tooltips(&app, cx);
                let (label, symbol) = if silenced {
                    ("Ativar notificações", "bell")
                } else {
                    ("Silenciar canal", "bell-off")
                };
                menu.item(entry(
                    "Marcar como lido",
                    "check-check",
                    &app,
                    move |this, _, cx| this.read_channel(id, cx),
                ))
                .item(entry(label, symbol, &app, move |this, _, cx| {
                    this.toggle_channel_mute(id, cx)
                }))
            })
    }

    /// Who is inside a room, listed under it.
    fn room_people(chat: &Chat, channel: i64, cx: &App) -> Vec<AnyElement> {
        let muted = cx.theme().muted_foreground;
        let call = chat.call.as_ref().filter(|c| c.channel == channel);
        chat.rooms
            .get(&channel)
            .into_iter()
            .flatten()
            .map(|name| {
                let row = h_flex()
                    .id(SharedString::from(format!("inside-{channel}-{name}")))
                    .pl_8()
                    .py(px(2.))
                    .gap_2()
                    .items_center()
                    .child(avatar(name, 18.))
                    .child(div().text_xs().text_color(muted).child(name.clone()));
                with_volume_menu(row, call, name)
            })
            .collect()
    }

    fn channel_list(&self, chat: &Chat, cx: &mut Context<Self>) -> Stateful<Div> {
        let list = v_flex()
            .id("navigation")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_2()
            .pb_2()
            .gap(px(2.));
        if chat.loading.workspace {
            return list.child(sidebar_skeleton());
        }
        if chat.direct {
            return self.direct_list(chat, list, cx);
        }

        let pending = chat.announcements.iter().filter(|a| !a.acked).count();
        let announcements = btn("announcements")
            .ghost()
            .w_full()
            .selected(chat.announcements_open)
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(icon("megaphone").size_4())
                    .child(div().flex_1().child("Comunicados"))
                    .children((pending > 0).then(|| badge(pending, cx))),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.update_chat(cx, |chat| {
                    chat.announcements_open = !chat.announcements_open;
                })
            }));

        // Only once there is something to read.
        let about = chat
            .server()
            .filter(|s| !s.description.is_empty() || !s.rules.is_empty())
            .map(|_| {
                btn("about-server")
                    .ghost()
                    .w_full()
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_center()
                            .child(icon("info").size_4())
                            .child(div().flex_1().child("Sobre o servidor")),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_panel("Sobre o servidor", Hypinu::about_body, window, cx)
                    }))
            });

        let channels: Vec<_> = chat
            .channels
            .iter()
            .filter(|c| !c.dm && c.server_id == chat.server)
            .map(|c| {
                v_flex()
                    .gap(px(2.))
                    .child(self.channel_row(chat, c, cx))
                    .children(Self::room_people(chat, c.id, cx))
            })
            .collect();

        let new_channel = chat.is_admin().then(|| {
            icon_button("add-channel", "plus", "Novo canal")
                .on_click(cx.listener(|this, _, window, cx| this.open_new_channel(window, cx)))
        });
        list.child(announcements)
            .children(about)
            .children(chat.server().map(|_| section("CANAIS", new_channel, cx)))
            .children(channels)
    }

    fn direct_list(
        &self,
        chat: &Chat,
        list: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let direct: Vec<_> = chat
            .channels
            .iter()
            .filter(|c| c.dm)
            .map(|c| self.channel_row(chat, c, cx))
            .collect();
        let empty = direct.is_empty().then(|| {
            div()
                .px_2()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("Nenhuma conversa ainda")
        });
        let new_direct = icon_button("add-dm", "plus", "Nova mensagem direta").on_click(
            cx.listener(|this, _, window, cx| {
                this.load_people(cx);
                this.open_panel("Nova mensagem", Hypinu::direct_body, window, cx)
            }),
        );
        list.child(section("MENSAGENS DIRETAS", Some(new_direct), cx))
            .children(direct)
            .children(empty)
    }

    /// Who is signed in, under the rail: a click opens the account, a right click
    /// chooses how to be seen.
    fn account_button(&self, chat: &Chat, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let status = if chat.online {
            status_name(chat.status)
        } else {
            "Reconectando..."
        };
        let name = chat.member.username.clone();
        let hint = format!("{name} · {status}");
        let trigger = btn("account")
            .ghost()
            .size(px(44.))
            .p_0()
            .rounded(px(12.))
            .accessibility_label(hint.clone())
            .when(self.open_menu.is_none(), |button| {
                button.tooltip(hint).tooltip_placement(Placement::Right)
            })
            .child(person(&name, chat.status_of(&name), 34., cx))
            .on_click(cx.listener(|this, _, window, cx| this.open_account(window, cx)));
        let (app, current) = (cx.entity(), chat.status);
        div()
            .id("account-slot")
            .child(trigger)
            .context_menu(move |mut menu: PopupMenu, _, cx| {
                hold_tooltips(&app, cx);
                for (status, name, detail) in STATUSES {
                    let item = status_item(status, name, detail, status == current);
                    menu = menu.item(on_choose(item, &app, move |this, _, cx| {
                        this.set_status(status, cx)
                    }));
                }
                menu = menu.item(entry("Trocar foto", "image-plus", &app, |this, _, cx| {
                    this.choose_avatar(cx)
                }));
                menu.min_w(px(260.)).max_w(px(260.))
            })
    }

    pub fn sidebar(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let search = div().px_2().child(glow(
            &self.search,
            Input::new(&self.search)
                .prefix(icon("search").size_4())
                .aria_label("Buscar mensagens"),
        ));
        let servers = v_flex()
            .w(px(RAIL_WIDTH))
            .flex_shrink_0()
            .h_full()
            .items_center()
            .gap_2()
            .child(self.rail(chat, cx))
            .child(self.account_button(chat, cx));
        let channels = panel(cx)
            .flex_1()
            .min_w_0()
            .gap_2()
            .text_color(cx.theme().sidebar_foreground)
            .child(self.switcher(chat, cx))
            .children(
                (!chat.direct)
                    .then(|| self.server_header(chat, cx))
                    .flatten(),
            )
            .child(search)
            .child(self.channel_list(chat, cx))
            .children(self.call_panel(chat, cx));
        h_flex()
            .relative()
            .w(px(chat.sidebar_width))
            .flex_shrink_0()
            .h_full()
            .items_stretch()
            .gap(px(GAP))
            .child(servers)
            .child(channels)
            .child(resize_handle(Panel::Sidebar, cx))
    }
}
