//! A room: who is inside, the shared screen and the controls of the call.

use std::{collections::HashMap, sync::Arc};

use gpui_kit::component::{
    WindowExt,
    menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem},
    slider::{Slider, SliderState},
    switch::Switch,
};

use super::{
    dialog::{field_label, select_button, select_menu},
    prelude::*,
    widgets::{avatar, danger_icon, spinner},
};
use crate::{
    actions::calls::InCall,
    call::{Peer, QUALITIES, ShareRequest, Source, SourceKind},
    media::fill,
    settings,
    ui::{
        DIRECT_CALL,
        motion::{appear, fade_in},
    },
};

/// What the next share will send.
pub struct ShareChoice {
    pub sources: Vec<Source>,
    /// Miniatures of the screens, with their real size, by source id.
    pub previews: HashMap<u64, (u32, u32, Arc<RenderImage>)>,
    pub source: Option<Source>,
    pub quality: usize,
    pub system_audio: bool,
}

impl Default for ShareChoice {
    fn default() -> Self {
        Self {
            sources: Vec::new(),
            previews: HashMap::new(),
            source: None,
            // 1080p 30 fps: sharp text without asking much of the network.
            quality: 1,
            system_audio: false,
        }
    }
}

/// A round control of the call bar. `on` marks what is switched off or active.
fn control(id: &'static str, symbol: &str, label: &'static str, on: bool, cx: &App) -> Button {
    let button = btn(id)
        .size(px(44.))
        .rounded_full()
        .icon(icon(symbol))
        .accessibility_label(label)
        .tooltip(label);
    if on {
        button.primary()
    } else {
        let _ = cx;
        button.secondary()
    }
}

/// How loud one voice or screen is played.
fn volume(symbol: &str, label: String, state: &Entity<SliderState>) -> Div {
    h_flex()
        .gap_2()
        .items_center()
        .child(icon(symbol).size_3())
        .child(
            div()
                .w(px(120.))
                .child(Slider::new(state).accessibility_label(label)),
        )
}

/// Right click on someone of the call this member is in: how loud to play them.
pub fn with_volume_menu(row: Stateful<Div>, call: Option<&InCall>, name: &str) -> AnyElement {
    let Some(call) = call else {
        return row.into_any_element();
    };
    let Some(peer) = call.peers.iter().find(|p| p.name == name) else {
        return row.into_any_element();
    };
    let slider = |stream| {
        let key = settings::volume_key(&peer.person, stream);
        call.volumes.get(&key).map(|(state, _)| state.clone())
    };
    // Nobody has a slider for themselves.
    let Some(voice) = slider(false) else {
        return row.into_any_element();
    };
    let screen = peer.sound.then(|| slider(true)).flatten();
    let name = name.to_string();
    row.context_menu(move |menu: PopupMenu, _, _| {
        let item = |symbol: &'static str, label: String, state: Entity<SliderState>| {
            PopupMenuItem::element(move |_, _| {
                // Dragging is not choosing the item, which would close the menu.
                volume(symbol, label.clone(), &state)
                    .py_2()
                    .pr_2()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            })
        };
        let menu = menu.label(name.clone()).item(item(
            "volume-2",
            format!("Volume de {name}"),
            voice.clone(),
        ));
        match &screen {
            Some(screen) => menu.item(item(
                "monitor",
                format!("Volume da tela de {name}"),
                screen.clone(),
            )),
            None => menu,
        }
    })
    .into_any_element()
}

/// One person of the room, with a ring while speaking.
fn tile(peer: &Peer, size: f32, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let ring = if peer.speaking {
        theme.success
    } else {
        gpui_kit::transparent_black()
    };
    let label = if peer.me {
        format!("{} (você)", peer.name)
    } else {
        peer.name.clone()
    };
    v_flex()
        .id(SharedString::from(format!("peer-{}", peer.name)))
        .items_center()
        .gap_2()
        .p_2()
        .child(
            div()
                .p(px(3.))
                .rounded_full()
                .border_2()
                .border_color(ring)
                .child(avatar(&peer.name, size)),
        )
        .child(
            h_flex()
                .gap_1()
                .items_center()
                .text_sm()
                .child(label)
                .children(
                    peer.muted
                        .then(|| icon("mic-off").size_3().text_color(theme.danger)),
                )
                .children(peer.sharing.then(|| icon("monitor").size_3())),
        )
}

impl Hypinu {
    /// Mute, deafen, share and leave: the same bar on the room and when collapsed.
    fn call_controls(&self, call: &InCall, cx: &mut Context<Self>) -> Div {
        let mute = control(
            "call-mute",
            if call.muted { "mic-off" } else { "mic" },
            if call.muted {
                "Ligar microfone"
            } else {
                "Desligar microfone"
            },
            call.muted,
            cx,
        )
        .on_click(cx.listener(|this, _, _, cx| this.toggle_mute(cx)));
        let deafen = control(
            "call-deafen",
            if call.deaf {
                "headphone-off"
            } else {
                "headphones"
            },
            if call.deaf {
                "Voltar a ouvir"
            } else {
                "Silenciar a sala"
            },
            call.deaf,
            cx,
        )
        .on_click(cx.listener(|this, _, _, cx| this.toggle_deafen(cx)));
        let share = control(
            "call-share",
            if call.sharing {
                "monitor-off"
            } else {
                "monitor-up"
            },
            if call.sharing {
                "Parar de compartilhar"
            } else {
                "Compartilhar tela"
            },
            call.sharing,
            cx,
        )
        .on_click(cx.listener(|this, _, window, cx| {
            let sharing = this
                .chat
                .as_ref()
                .and_then(|c| c.call.as_ref())
                .is_some_and(|c| c.sharing);
            if sharing {
                this.stop_sharing(cx);
            } else {
                this.open_share(window, cx);
            }
        }));
        let leave = btn("call-leave")
            .danger()
            .h(px(44.))
            .px_4()
            .rounded_full()
            .icon(icon("phone-off"))
            .label("Sair")
            .on_click(cx.listener(|this, _, _, cx| this.leave_room(cx)));
        h_flex()
            .gap_2()
            .justify_center()
            .items_center()
            .child(mute)
            .child(deafen)
            .child(share)
            .child(leave)
    }

    /// The watched screen over the whole monitor.
    pub fn fullscreen_view(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let call = self.chat.as_ref()?.call.as_ref().filter(|c| c.fullscreen)?;
        let stage = self.stage(call, window, cx)?;
        Some(
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child(stage),
        )
    }

    /// The shared screen being watched, as large as the space allows.
    fn stage(&self, call: &InCall, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let owner = call.watching.clone()?;
        let view = window.viewport_size();
        // Sidebar, headers, people and controls take their share of the window.
        let (used_width, used_height) = if call.fullscreen {
            (0., 48.)
        } else {
            (348., 340.)
        };
        let mut room = (
            (f32::from(view.width) - used_width).max(200.),
            (f32::from(view.height) - used_height).max(150.),
        );
        // Above a direct message the call has only part of the window.
        let direct = self
            .chat
            .as_ref()
            .and_then(|chat| chat.channel())
            .is_some_and(|c| c.dm && c.id == call.channel);
        if direct && !call.fullscreen {
            room.1 = (f32::from(view.height) * DIRECT_CALL - 190.).max(100.);
        }
        let picture = call.picture.as_ref().filter(|(name, _, _)| *name == owner);
        let content = match picture {
            Some((_, _, image)) => {
                let size = image.size(0);
                let (width, height) =
                    fill((size.width.0 as u32, size.height.0 as u32), room.0, room.1);
                div().child(
                    img(ImageSource::Render(image.clone()))
                        .w(px(width))
                        .h(px(height))
                        .rounded_lg(),
                )
            }
            None => v_flex()
                .h(px(room.1))
                .items_center()
                .justify_center()
                .child(spinner()),
        };
        let others: Vec<_> =
            call.peers
                .iter()
                .filter(|p| p.sharing)
                .enumerate()
                .map(|(index, peer)| {
                    let name = peer.name.clone();
                    btn(("watch", index))
                        .xsmall()
                        .map(|b| {
                            if peer.name == owner {
                                b.primary()
                            } else {
                                b.secondary()
                            }
                        })
                        .icon(icon("monitor"))
                        .label(if peer.me {
                            "Minha tela".to_string()
                        } else {
                            peer.name.clone()
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.watch_screen(Some(name.clone()), cx)
                        }))
                })
                .collect();
        // Only a screen of someone else that comes with sound.
        let sound = call
            .peers
            .iter()
            .find(|p| p.name == owner && p.sound && !p.me)
            .and_then(|p| call.volumes.get(&settings::volume_key(&p.person, true)))
            .map(|(state, _)| volume("monitor", format!("Volume da tela de {owner}"), state));
        let (symbol, label) = if call.fullscreen {
            ("shrink", "Sair da tela cheia (Esc)")
        } else {
            ("fullscreen", "Tela cheia")
        };
        let fullscreen = icon_button("fullscreen", symbol, label)
            .on_click(cx.listener(|this, _, window, cx| this.toggle_fullscreen(window, cx)));
        let stop = btn("stop-watching")
            .xsmall()
            .danger()
            .icon(icon("x"))
            .label("Parar de assistir")
            .on_click(cx.listener(|this, _, _, cx| this.watch_screen(None, cx)));
        Some(
            v_flex()
                .items_center()
                .gap_2()
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .justify_center()
                        .items_center()
                        .children(others)
                        .children(sound)
                        .child(fullscreen)
                        .child(stop),
                )
                .child(content),
        )
    }

    /// What is being shared, each waiting to be asked for. While watching, the
    /// buttons over the picture switch between screens instead.
    fn offers(&self, call: &InCall, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if call.watching.is_some() {
            return Vec::new();
        }
        call.peers
            .iter()
            .filter(|p| p.sharing)
            .enumerate()
            .map(|(index, peer)| {
                let name = peer.name.clone();
                let (text, action) = if peer.me {
                    (
                        "Você está transmitindo sua tela".to_string(),
                        "Ver minha tela",
                    )
                } else {
                    (format!("{} está transmitindo", peer.name), "Assistir")
                };
                let theme = cx.theme();
                let (surface, success) = (theme.muted, theme.success);
                let card = h_flex()
                    .gap_3()
                    .px_4()
                    .py_2()
                    .pr_2()
                    .items_center()
                    .rounded_lg()
                    .bg(surface)
                    .child(icon("monitor-up").size_4().text_color(success))
                    .child(div().text_sm().child(text))
                    .child(
                        btn(("offer", index))
                            .small()
                            .primary()
                            .label(action)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.watch_screen(Some(name.clone()), cx)
                            })),
                    );
                fade_in(
                    ("offer-card", index),
                    h_flex().justify_center().child(card),
                    cx,
                )
            })
            .collect()
    }

    /// What a room channel shows.
    pub fn room_view(&self, chat: &Chat, window: &Window, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let channel = chat.current;
        let Some(call) = chat.call.as_ref().filter(|c| c.channel == channel) else {
            let inside = chat.rooms.get(&channel).cloned().unwrap_or_default();
            let people = inside.iter().map(|name| {
                v_flex()
                    .items_center()
                    .gap_1()
                    .child(avatar(name, 48.))
                    .child(div().text_sm().child(name.clone()))
            });
            let limit = chat.channel().and_then(|c| c.user_limit);
            let full = limit.is_some_and(|limit| inside.len() >= limit as usize);
            let status = match inside.len() {
                0 => "Ninguém na sala".to_string(),
                1 => "1 pessoa na sala".to_string(),
                n => format!("{n} pessoas na sala"),
            };
            let status = match limit {
                Some(limit) => format!("{status}, limite de {limit}"),
                None => status,
            };
            return v_flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .gap_4()
                .child(icon("volume-2").size_8().text_color(muted))
                .child(
                    h_flex()
                        .gap_4()
                        .flex_wrap()
                        .justify_center()
                        .children(people),
                )
                .child(div().text_sm().text_color(muted).child(status))
                .child(
                    btn("join-room")
                        .primary()
                        .icon(icon("phone"))
                        .label(if full { "Sala cheia" } else { "Entrar na sala" })
                        .inactive(full)
                        .on_click(cx.listener(move |this, _, _, cx| this.join_room(channel, cx))),
                );
        };
        let stage = self.stage(call, window, cx);
        let watching = stage.is_some();
        let stage = stage.map(|stage| appear("watched-screen", stage, cx));
        let offers = self.offers(call, cx);
        let tiles = call.peers.iter().map(|peer| {
            let card = tile(peer, if watching { 36. } else { 72. }, cx);
            with_volume_menu(card, Some(call), &peer.name)
        });
        let people = h_flex()
            .flex_wrap()
            .justify_center()
            .gap_2()
            .children(tiles);
        let connecting = (!call.connected).then(|| {
            h_flex()
                .gap_2()
                .justify_center()
                .child(spinner())
                .child(div().text_sm().text_color(muted).child("Conectando..."))
        });
        v_flex()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(
                v_flex()
                    .id("room-stage")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .justify_center()
                    .gap_3()
                    .children(connecting)
                    .children(stage)
                    .children(offers)
                    .child(people),
            )
            .child(self.call_controls(call, cx))
    }

    /// Under the channel list while in a call, wherever the user is looking.
    pub fn call_panel(&self, chat: &Chat, cx: &mut Context<Self>) -> Option<Div> {
        let call = chat.call.as_ref()?;
        let (channel, company) = (call.channel, call.company);
        let status = if call.sharing {
            "Na sala, transmitindo"
        } else if call.connected {
            "Na sala"
        } else {
            "Conectando..."
        };
        let mute = icon_button(
            "panel-mute",
            if call.muted { "mic-off" } else { "mic" },
            "Microfone",
        )
        .selected(call.muted)
        .on_click(cx.listener(|this, _, _, cx| this.toggle_mute(cx)));
        let leave = danger_icon("panel-leave", "phone-off", "Sair da sala", cx)
            .on_click(cx.listener(|this, _, _, cx| this.leave_room(cx)));
        let theme = cx.theme();
        let (success, muted, line) = (theme.success, theme.muted_foreground, theme.border);
        let back = div()
            .id("panel-room")
            .flex_1()
            .min_w_0()
            .cursor_pointer()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(success)
                    .child(status),
            )
            .child(
                div()
                    .truncate()
                    .text_xs()
                    .text_color(muted)
                    .child(call.name.clone()),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.chat.as_ref().is_some_and(|c| c.company == company) {
                    this.show(channel, None, cx);
                }
            }));
        Some(
            h_flex()
                .flex_shrink_0()
                .gap_1()
                .px_3()
                .py_2()
                .items_center()
                .border_t_1()
                .border_color(line)
                .child(back)
                .child(mute)
                .child(leave),
        )
    }

    pub fn open_share(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(chat) = &mut self.chat {
            chat.share.sources.clear();
            chat.share.source = None;
            for (_, (_, _, old)) in chat.share.previews.drain() {
                cx.drop_image(old, None);
            }
        }
        self.load_share_sources(cx);
        self.open_form(
            "Compartilhar tela",
            Hypinu::share_body,
            Hypinu::share_footer,
            window,
            cx,
        );
    }

    fn share_body(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let (muted, surface, primary) = (theme.muted_foreground, theme.muted, theme.primary);
        let choice = &chat.share;
        // Screens as miniatures, to tell two monitors apart; windows by name.
        let screens = choice
            .sources
            .iter()
            .enumerate()
            .filter(|(_, source)| source.kind == SourceKind::Screen)
            .map(|(index, source)| {
                let selected = choice.source.as_ref() == Some(source);
                let picked = source.clone();
                let preview = choice.previews.get(&source.id);
                let label = preview.map_or_else(
                    || source.title.clone(),
                    |(width, height, _)| format!("{}  {width}x{height}", source.title),
                );
                let picture = match preview {
                    Some((_, _, image)) => {
                        let size = image.size(0);
                        let (width, height) =
                            fill((size.width.0 as u32, size.height.0 as u32), 208., 130.);
                        div().child(
                            img(ImageSource::Render(image.clone()))
                                .w(px(width))
                                .h(px(height))
                                .rounded_md(),
                        )
                    }
                    None => div().w(px(208.)).h(px(117.)).rounded_md().bg(surface),
                };
                v_flex()
                    .id(("share-screen", index))
                    .gap_1()
                    .p_1()
                    .items_center()
                    .rounded_lg()
                    .border_2()
                    .border_color(if selected {
                        primary
                    } else {
                        gpui_kit::transparent_black()
                    })
                    .cursor_pointer()
                    .hover(|card| card.bg(surface))
                    .child(picture)
                    .child(div().text_xs().child(label))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let picked = picked.clone();
                        this.update_chat(cx, |chat| chat.share.source = Some(picked))
                    }))
            })
            .collect::<Vec<_>>();
        let windows = choice
            .sources
            .iter()
            .enumerate()
            .filter(|(_, source)| source.kind == SourceKind::Window)
            .map(|(index, source)| {
                let selected = choice.source.as_ref() == Some(source);
                let picked = source.clone();
                h_flex()
                    .id(("share-window", index))
                    .gap_2()
                    .px_2()
                    .py_1()
                    .items_center()
                    .rounded_md()
                    .cursor_pointer()
                    .when(selected, |row| row.bg(surface))
                    .hover(|row| row.bg(surface))
                    .child(icon("app-window").size_4())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .child(source.title.clone()),
                    )
                    .children(selected.then(|| icon("check").size_4()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let picked = picked.clone();
                        this.update_chat(cx, |chat| chat.share.source = Some(picked))
                    }))
            })
            .collect::<Vec<_>>();
        let list = if choice.sources.is_empty() {
            h_flex()
                .gap_2()
                .p_3()
                .child(spinner())
                .child(
                    div()
                        .text_sm()
                        .text_color(muted)
                        .child("Procurando telas..."),
                )
                .into_any_element()
        } else {
            let windows = (!windows.is_empty()).then(|| {
                v_flex()
                    .gap_1()
                    .child(div().text_xs().text_color(muted).child("Ou uma janela"))
                    .child(
                        v_flex()
                            .id("share-windows")
                            .max_h(px(110.))
                            .overflow_y_scroll()
                            .gap_1()
                            .children(windows),
                    )
            });
            v_flex()
                .gap_2()
                .child(
                    h_flex()
                        .flex_wrap()
                        .justify_center()
                        .gap_1()
                        .children(screens),
                )
                .children(windows)
                .into_any_element()
        };
        let app = cx.entity();
        let current = choice.quality;
        let quality = select_button("share-quality", QUALITIES[current].label).dropdown_menu(
            move |mut menu: PopupMenu, _, _| {
                menu = select_menu(menu);
                for (index, quality) in QUALITIES.iter().enumerate() {
                    let app = app.clone();
                    menu = menu.item(
                        PopupMenuItem::new(quality.label)
                            .checked(index == current)
                            .on_click(move |_, _, cx| {
                                app.update(cx, |this, cx| {
                                    this.update_chat(cx, |chat| chat.share.quality = index)
                                })
                            }),
                    );
                }
                menu
            },
        );
        let sound = h_flex()
            .gap_3()
            .items_center()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(field_label("Compartilhar o som do computador"))
                    .child(div().text_xs().text_color(muted).child(
                        "Vai tudo o que o computador toca, menos as vozes da sala: não há eco.",
                    )),
            )
            .child(
                Switch::new("share-sound")
                    .cursor_pointer()
                    .checked(choice.system_audio)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        let checked = *checked;
                        this.update_chat(cx, |chat| chat.share.system_audio = checked)
                    })),
            );
        v_flex()
            .gap_4()
            .child(
                v_flex()
                    .gap_1()
                    .child(field_label("O que mostrar"))
                    .child(list),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(field_label("Qualidade"))
                    .child(quality)
                    .child(div().text_xs().text_color(muted).child(
                        "Nunca maior que a própria tela. 60 fps e 1440p pedem mais do computador e da rede.",
                    )),
            )
            .child(sound)
    }

    fn share_footer(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let ready = chat.share.source.is_some();
        h_flex()
            .w_full()
            .gap_2()
            .child(
                btn("cancel-share")
                    .flex_1()
                    .label("Cancelar")
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
                btn("start-share")
                    .flex_1()
                    .primary()
                    .label("Compartilhar")
                    .inactive(!ready)
                    .on_click(cx.listener(|this, _, window, cx| {
                        let Some(chat) = &this.chat else { return };
                        let Some(source) = chat.share.source.clone() else {
                            return;
                        };
                        let request = ShareRequest {
                            source,
                            quality: QUALITIES[chat.share.quality],
                            system_audio: chat.share.system_audio,
                        };
                        window.close_dialog(cx);
                        this.share_screen(request, cx);
                    })),
            )
    }
}
