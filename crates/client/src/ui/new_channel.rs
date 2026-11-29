//! Creating a channel: kind, name and visibility, with the decision in the footer.

use super::validate::Rule;
use super::widgets::glow;
use gpui_kit::component::{
    WindowExt,
    menu::{DropdownMenu, PopupMenu, PopupMenuItem},
    switch::Switch,
};

use super::{
    dialog::{field_label, select_button, select_menu},
    prelude::*,
    sidebar::channel_icon,
};

/// What each kind is called, drawn as and used for.
fn describe(kind: ChannelKind) -> (&'static str, &'static str, &'static str) {
    match kind {
        ChannelKind::Chat => (
            "hash",
            "Chat",
            "Conversa corrida em tempo real, para o dia a dia",
        ),
        ChannelKind::Forum => (
            "message-square",
            "Fórum",
            "Cada assunto vira um tópico com sua própria conversa",
        ),
        ChannelKind::Kanban => (
            "square-kanban",
            "Kanban",
            "Cartões em colunas, com responsável, para tarefas",
        ),
        ChannelKind::Voice => (
            "volume-2",
            "Voz",
            "Sala para conversar e compartilhar a tela",
        ),
    }
}

impl Hypinu {
    pub fn open_new_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        chat.new_kind = ChannelKind::Chat;
        chat.new_private = false;
        chat.new_limit = None;
        self.channel_name
            .update(cx, |field, cx| field.set_value("", window, cx));
        self.open_form(
            "Criar canal",
            Hypinu::new_channel_body,
            Hypinu::new_channel_footer,
            window,
            cx,
        );
    }

    /// One option of the list: a radio mark, the kind and what it is for.
    fn kind_row(&self, chat: &Chat, kind: ChannelKind, cx: &mut Context<Self>) -> Stateful<Div> {
        let (symbol, name, purpose) = describe(kind);
        let selected = chat.new_kind == kind;
        let theme = cx.theme();
        let (primary, muted, surface) = (theme.primary, theme.muted_foreground, theme.muted);
        let radio = div()
            .size(px(18.))
            .flex_shrink_0()
            .rounded_full()
            .border_2()
            .border_color(if selected { primary } else { muted })
            .flex()
            .items_center()
            .justify_center()
            .children(selected.then(|| div().size(px(8.)).rounded_full().bg(primary)));
        h_flex()
            .id(("kind", kind as usize))
            .w_full()
            .gap_3()
            .px_2()
            .py_2()
            .items_center()
            .rounded_md()
            .cursor_pointer()
            .when(selected, |row| row.bg(surface))
            .hover(|row| row.bg(surface))
            .child(radio)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(icon(symbol).size_4())
                            .child(div().font_weight(FontWeight::MEDIUM).child(name)),
                    )
                    .child(div().text_xs().text_color(muted).child(purpose)),
            )
            .on_click(
                cx.listener(move |this, _, _, cx| {
                    this.update_chat(cx, |chat| chat.new_kind = kind)
                }),
            )
    }

    fn new_channel_body(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let server = chat.server().map(|server| {
            div()
                .text_sm()
                .text_color(muted)
                .child(format!("no servidor {}", server.name))
        });
        let kinds = [
            ChannelKind::Chat,
            ChannelKind::Voice,
            ChannelKind::Forum,
            ChannelKind::Kanban,
        ];
        let rows = kinds.map(|kind| self.kind_row(chat, kind, cx));
        // The icon in the field is the one the channel will have.
        let preview = channel_icon(&Channel {
            id: 0,
            server_id: None,
            name: String::new(),
            kind: chat.new_kind,
            private: chat.new_private,
            dm: false,
            unread: 0,
            user_limit: None,
            slow_seconds: 0,
        });
        let private = h_flex()
            .gap_3()
            .items_center()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(icon("lock").size_4())
                            .child(div().font_weight(FontWeight::MEDIUM).child("Canal privado")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child("Só quem for adicionado vê o canal."),
                    ),
            )
            .child(
                Switch::new("private-channel")
                    .cursor_pointer()
                    .checked(chat.new_private)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        let checked = *checked;
                        this.update_chat(cx, |chat| chat.new_private = checked)
                    })),
            );
        v_flex()
            .gap_4()
            .children(server)
            .child(
                v_flex()
                    .gap_1()
                    .child(field_label("Tipo de canal"))
                    .children(rows),
            )
            .child(
                v_flex().gap_1().child(field_label("Nome do canal")).child(
                    self.checked(
                        Rule::ChannelName,
                        glow(
                            &self.channel_name,
                            Input::new(&self.channel_name)
                                .prefix(preview.size_4())
                                .aria_label("Nome do canal"),
                        ),
                        &self.channel_name,
                        cx,
                    ),
                ),
            )
            .child(private)
            .children((chat.new_kind == ChannelKind::Voice).then(|| self.limit_picker(chat, cx)))
    }

    /// How many people the room takes.
    fn limit_picker(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        const CHOICES: [Option<u32>; 8] = [
            None,
            Some(2),
            Some(3),
            Some(5),
            Some(8),
            Some(10),
            Some(15),
            Some(20),
        ];
        let label = |limit: Option<u32>| match limit {
            Some(limit) => format!("{limit} pessoas"),
            None => format!("Sem limite (até {MAX_ROOM_USERS})"),
        };
        let current = chat.new_limit;
        let app = cx.entity();
        let picker = select_button("room-limit", label(current)).dropdown_menu(
            move |mut menu: PopupMenu, _, _| {
                menu = select_menu(menu);
                for choice in CHOICES {
                    let app = app.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label(choice))
                            .checked(choice == current)
                            .on_click(move |_, _, cx| {
                                app.update(cx, |this, cx| {
                                    this.update_chat(cx, |chat| chat.new_limit = choice)
                                })
                            }),
                    );
                }
                menu
            },
        );
        v_flex()
            .gap_1()
            .child(field_label("Limite de pessoas"))
            .child(picker)
    }

    fn new_channel_footer(&self, _: &Chat, cx: &mut Context<Self>) -> Div {
        let unnamed = self.channel_name.read(cx).value().trim().is_empty();
        let refused = self
            .problem(Rule::ChannelName, &self.channel_name, cx)
            .is_some();
        h_flex()
            .w_full()
            .gap_2()
            .child(
                btn("cancel-channel")
                    .flex_1()
                    .label("Cancelar")
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
                btn("create-channel")
                    .flex_1()
                    .primary()
                    .label("Criar canal")
                    .when(self.busy, |button| button.child(super::widgets::spinner()))
                    .inactive(self.busy || unnamed || refused)
                    .on_click(cx.listener(|this, _, window, cx| this.create_channel(window, cx))),
            )
    }
}
