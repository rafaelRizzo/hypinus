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
mod viewer;
mod voice;
mod widgets;
mod workspace;

pub use room::ShareChoice;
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
use widgets::HEADER_HEIGHT;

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
            div().w(px(200.)).child(
                Input::new(&self.channel_search)
                    .small()
                    .prefix(icon("search").size_3p5())
                    .aria_label("Buscar nesta conversa"),
            )
        });
        let pins = messages.map(|_| {
            icon_button("pins", "pin", "Mensagens fixadas")
                .on_click(cx.listener(|this, _, window, cx| this.open_pins(window, cx)))
        });
        let title = channel.map_or_else(
            || {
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
            let text = if chat.server.is_some() {
                "Nenhum canal neste servidor."
            } else {
                "Você ainda não está em nenhum servidor desta empresa."
            };
            return content.child(empty_state(text, cx)).children(notice);
        }
        if chat.showing_messages() {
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
                .children(self.topic_header(chat, cx))
                .children(older)
                .child(appear(place("messages"), self.messages(chat, cx), cx))
                .children(newest)
                .children(notice)
                .child(self.composer_area(chat, cx));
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
        h_flex()
            .size_full()
            .children((!theater).then(|| self.sidebar(chat, cx)))
            .child(
                v_flex()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .child(self.header(chat, cx))
                    .child({
                        let content = self.content(chat, window, cx);
                        let members = chat
                            .members_open
                            .then(|| self.members_panel(chat, cx))
                            .flatten()
                            .filter(|_| !theater)
                            .map(|panel| appear("members-panel", panel, cx));
                        h_flex()
                            .flex_1()
                            .min_h_0()
                            .items_stretch()
                            .child(v_flex().flex_1().min_w_0().h_full().child(content))
                            .children(members)
                    }),
            )
    }
}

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
        let title = self
            .chat
            .as_ref()
            .and_then(|chat| chat.server())
            .map_or_else(|| "Hypinus".into(), |server| server.name.to_uppercase());
        let title_bar = TitleBar::new().child(
            div()
                .flex_1()
                .flex()
                .justify_center()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().muted_foreground)
                .child(title),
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
    }
}
