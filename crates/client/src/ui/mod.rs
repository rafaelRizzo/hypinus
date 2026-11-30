//! Rendering only. State lives in `state.rs`, what the user does in `actions/`.

mod account;
mod announcements;
mod composer;
mod dialog;
mod forum;
mod kanban;
mod loading;
mod login;
mod members;
mod message;
mod motion;
mod new_channel;
mod new_server;
mod onboarding;
mod panels;
mod pins;
mod resize;
mod rich;
mod room;
mod search;
mod sending;
mod sidebar;
mod splash;
pub mod theme;
mod validate;
mod viewer;
mod voice;
mod widgets;
mod workspace;

pub use room::ShareChoice;
pub use validate::Rule;
pub use widgets::Warning;
pub use widgets::set_pictures;

/// What every screen imports.
mod prelude {
    pub use gpui_kit::{
        component::{
            ActiveTheme, Disableable, Icon, Selectable, Sizable, TitleBar,
            button::{Button, ButtonVariants},
            h_flex,
            input::{Input, InputState},
            v_flex,
        },
        prelude::FluentBuilder as _,
        *,
    };
    pub use protocol::*;

    pub use super::widgets::{Inactive, Warning, btn, icon, icon_button};
    pub use crate::{Chat, Hypinu};
}

use motion::{appear, fade_in};
use prelude::*;
use resize::ResizeDrag;
use widgets::glow;
use widgets::{GAP, HEADER_HEIGHT, panel};

impl Hypinu {
    /// Virtualized: rows are built only when they scroll into view.
    pub fn messages(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        if chat.loading.history && chat.messages.is_empty() {
            return loading::messages_skeleton();
        }
        if chat.messages.is_empty() {
            return empty_state("Nenhuma mensagem ainda. Escreva a primeira.", cx);
        }
        let rows = list(
            chat.list.clone(),
            cx.processor(|this, index: usize, _, cx| {
                let row = this
                    .chat
                    .as_ref()
                    .and_then(|chat| this.message_row(chat, index, cx));
                row.unwrap_or_else(div).into_any_element()
            }),
        )
        .size_full();
        div().flex_1().min_h_0().child(rows)
    }

    /// Edge to edge and as tall as the top of the sidebar, so the lines meet.
    fn header(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let channel = chat.channel();
        // Boards show their column and tag controls only on demand.
        let manage = channel
            .filter(|c| {
                chat.is_admin() && matches!(c.kind, ChannelKind::Forum | ChannelKind::Kanban)
            })
            .map(|_| {
                icon_button(
                    "manage-board",
                    "sliders-horizontal",
                    "Gerenciar colunas e tags",
                )
                .selected(chat.admin_open)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.update_chat(cx, |chat| chat.admin_open = !chat.admin_open)
                }))
            });
        let configure = channel.filter(|c| chat.is_admin() && !c.dm).map(|_| {
            icon_button("configure-channel", "settings", "Configurar canal")
                .on_click(cx.listener(|this, _, window, cx| this.open_channel_settings(window, cx)))
        });
        let people = channel.filter(|c| !c.dm).map(|_| {
            icon_button("toggle-members", "users", "Mostrar ou esconder membros")
                .selected(chat.members_open)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_members(cx)))
        });
        let messages = channel.filter(|c| c.kind == ChannelKind::Chat);
        let search = messages.map(|_| {
            div().w(px(200.)).child(glow(
                &self.channel_search,
                Input::new(&self.channel_search)
                    .prefix(icon("search").size_3p5())
                    .aria_label("Buscar nesta conversa"),
            ))
        });
        let pins = messages.map(|_| {
            icon_button("pins", "pin", "Mensagens fixadas")
                .on_click(cx.listener(|this, _, window, cx| this.open_pins(window, cx)))
        });
        let call = channel
            .filter(|c| c.dm && chat.call.as_ref().is_none_or(|call| call.channel != c.id))
            .map(|c| {
                let id = c.id;
                icon_button("dm-call", "phone", "Ligar")
                    .on_click(cx.listener(move |this, _, _, cx| this.join_room(id, cx)))
            });
        let title = channel.map_or_else(
            || {
                if chat.direct {
                    return "Mensagens diretas".to_string();
                }
                chat.server()
                    .map_or_else(String::new, |server| server.name.clone())
            },
            |c| c.name.clone(),
        );
        let server = channel
            .filter(|c| !c.dm)
            .and(chat.server())
            .map(|server| server.name.clone());
        h_flex()
            .h(px(HEADER_HEIGHT))
            .flex_shrink_0()
            .px_4()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .children(channel.map(|c| {
                if c.dm {
                    icon("at-sign").size_4()
                } else {
                    sidebar::channel_icon(c).size_4()
                }
            }))
            .child(div().font_weight(FontWeight::BOLD).child(title))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .children(server),
            )
            .children(search)
            .children(call)
            .children(pins)
            .children(manage)
            .children(configure)
            .children(people)
    }

    fn content(&self, chat: &Chat, window: &Window, cx: &mut Context<Self>) -> Div {
        let notice = (!self.notice.is_empty()).then(|| {
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(self.notice.clone())
        });
        let content = v_flex().flex_1().min_h_0().p_3().gap_2().children(
            self.announcements(chat, cx)
                .map(|list| fade_in("announcements", div().child(list), cx)),
        );
        // Replayed when what is being looked at changes, not when panels around it do.
        let place =
            |kind: &str| SharedString::from(format!("{kind}-{}-{:?}", chat.current, chat.topic));

        if chat.loading.workspace {
            return content.child(loading::messages_skeleton());
        }
        if let Some(results) = &chat.results {
            return content
                .child(appear(
                    place("results"),
                    self.results_view(chat, results, cx),
                    cx,
                ))
                .children(notice);
        }
        if chat.channel().is_none() {
            let text = if chat.direct {
                "Comece uma conversa pelo + ao lado de Mensagens diretas."
            } else if chat.server.is_some() {
                "Nenhum canal neste servidor."
            } else {
                "Você ainda não está em nenhum servidor desta org."
            };
            return content.child(empty_state(text, cx)).children(notice);
        }
        // A direct message in a call: only the call while the screen is enlarged,
        // otherwise the call above and the conversation below.
        let direct = chat.channel().is_some_and(|c| c.dm);
        let calling = chat
            .call
            .as_ref()
            .filter(|c| direct && c.channel == chat.current);
        if calling.is_some_and(|c| c.theater) {
            return content
                .child(appear(place("room"), self.room_view(chat, window, cx), cx))
                .children(notice);
        }
        if chat.showing_messages() {
            let split = calling.is_some().then(|| {
                let height = f32::from(window.viewport_size().height) * DIRECT_CALL;
                let call = self
                    .room_view(chat, window, cx)
                    .flex_none()
                    .h(px(height))
                    .pb_2()
                    .border_b_1()
                    .border_color(cx.theme().border);
                appear(place("direct-call"), call, cx)
            });
            // The other side called and this member has not answered.
            let ringing = (direct && calling.is_none() && chat.rooms.contains_key(&chat.current))
                .then(|| {
                    let channel = chat.current;
                    let bar = h_flex()
                        .gap_3()
                        .justify_center()
                        .items_center()
                        .child(icon("phone-call").size_4().text_color(cx.theme().success))
                        .child(div().text_sm().child("Chamada em andamento"))
                        .child(
                            btn("answer")
                                .small()
                                .primary()
                                .label("Entrar na chamada")
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.join_room(channel, cx)),
                                ),
                        );
                    fade_in("ringing", bar, cx)
                });
            let older = (chat.has_older == Some(true)).then(|| {
                btn("older")
                    .ghost()
                    .small()
                    .label("Carregar mensagens anteriores")
                    .on_click(cx.listener(|this, _, _, cx| this.load_older(cx)))
            });
            let (channel, topic) = (chat.current, chat.topic);
            let newest = chat.anchor.map(|_| {
                btn("newest")
                    .small()
                    .primary()
                    .label("Ir para as mensagens mais recentes")
                    .on_click(cx.listener(move |this, _, _, cx| this.show(channel, topic, cx)))
            });
            return content
                .children(split)
                .children(ringing)
                .children(self.topic_header(chat, cx))
                .children(older)
                .child(appear(place("messages"), self.messages(chat, cx), cx))
                .children(newest)
                .children(notice)
                // The room above is where "is writing" shows up.
                .child(self.composer_area(chat, cx).mt_3());
        }
        if chat.kind() == ChannelKind::Voice {
            return content
                .child(appear(place("room"), self.room_view(chat, window, cx), cx))
                .children(notice);
        }
        let kanban = chat.kind() == ChannelKind::Kanban;
        let board = if chat.loading.board {
            loading::board_skeleton(kanban)
        } else if kanban {
            self.kanban_view(chat, cx)
        } else {
            self.forum_view(chat, cx)
        };
        content
            .child(appear(place("board"), board, cx))
            .children(notice)
    }

    fn chat_view(&self, chat: &Chat, window: &Window, cx: &mut Context<Self>) -> Div {
        // Nothing to navigate until the member belongs to a company.
        if chat.company == 0 && !chat.loading.workspace {
            return self.onboarding_view(chat, cx);
        }
        // Watching a screen enlarged: the navigation steps aside.
        let theater = chat
            .call
            .as_ref()
            .is_some_and(|c| c.theater && c.channel == chat.current);
        let content = self.content(chat, window, cx);
        let main = panel(cx)
            .flex_1()
            .min_w_0()
            .bg(cx.theme().background)
            .child(self.header(chat, cx))
            .child(content);
        let members = chat
            .members_open
            .then(|| self.members_panel(chat, cx))
            .flatten()
            .filter(|_| !theater)
            .map(|members| appear("members-panel", members, cx));
        h_flex()
            .size_full()
            .items_stretch()
            .p(px(GAP))
            .gap(px(GAP))
            .children((!theater).then(|| self.sidebar(chat, cx)))
            .child(main)
            .children(members)
    }
}

/// Share of the window a call takes above its direct message.
pub const DIRECT_CALL: f32 = 0.5;

fn empty_state(text: &'static str, cx: &App) -> Div {
    v_flex()
        .flex_1()
        .min_h_0()
        .items_center()
        .justify_center()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(text)
}

impl Render for Hypinu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Nothing but the watched screen: no title bar, no navigation.
        if let Some(screen) = self.fullscreen_view(window, cx) {
            return screen
                .bg(cx.theme().background)
                .text_color(cx.theme().foreground)
                .into_any_element();
        }
        let view = match &self.chat {
            // Stays until the first load, so the app appears whole.
            Some(chat) if chat.loading.workspace && chat.companies.is_empty() => {
                self.splash_view(cx).into_any_element()
            }
            Some(chat) => {
                let screen = self.chat_view(chat, window, cx);
                appear("chat-screen", screen, cx)
            }
            None if self.restoring => self.splash_view(cx).into_any_element(),
            None => {
                let screen = self.login_view(cx);
                appear("login-screen", screen, cx)
            }
        };
        // The server you are in, centered in our own title bar.
        let title = self.chat.as_ref().and_then(|chat| {
            if chat.direct {
                return Some("MENSAGENS DIRETAS".to_string());
            }
            chat.server().map(|server| server.name.to_uppercase())
        });
        // Over the drag area of the title bar: without `occlude` the click moves the window.
        let update = self.update.as_ref().map(|version| {
            let button = btn("update")
                .xsmall()
                .primary()
                .label(format!("Baixar {version}"))
                .tooltip("Há uma versão nova: baixe, feche o app e execute o arquivo")
                .on_click(|_, _, cx| cx.open_url(&crate::update::download_url()));
            let layer = div()
                .absolute()
                .top_0()
                .bottom_0()
                .right_2()
                .flex()
                .items_center()
                .child(div().occlude().child(button));
            fade_in("update-notice", layer, cx)
        });
        let title_bar = TitleBar::new().child(
            div()
                .relative()
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().muted_foreground)
                .children(title)
                .children(update),
        );
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            // A click nothing else claimed leaves the field being typed in: fields and
            // buttons, which run first, prevent the default.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                if !window.default_prevented() {
                    window.blur(cx);
                }
            })
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<ResizeDrag>, window, cx| {
                    let panel = event.drag(cx).0;
                    let x = f32::from(event.event.position.x);
                    let width = f32::from(window.viewport_size().width);
                    this.drag_panel(panel, x, width, cx);
                }),
            )
            .on_drop(cx.listener(|this, _: &ResizeDrag, _, cx| this.save_widths(cx)))
            .child(title_bar)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(view)
                    .children(self.viewer(window, cx)),
            )
            .into_any_element()
    }
}
