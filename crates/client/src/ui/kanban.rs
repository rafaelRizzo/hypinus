//! The Kanban board.

use super::prelude::*;
use super::validate::Rule;
use super::widgets::glow;

use super::forum::tag_chips;

/// What follows the pointer while a card is dragged.
#[derive(Clone)]
pub struct DraggedCard {
    id: i64,
    title: SharedString,
}

impl Render for DraggedCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.title.clone())
    }
}

impl Hypinu {
    pub fn card(
        &self,
        chat: &Chat,
        topic: &Topic,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = topic.id;
        let key = id as u64;
        let columns = &chat.board.columns;
        // Buttons do what dragging does, for keyboard users.
        let arrow = |name: &'static str, symbol: &'static str, target: Option<&Column>| {
            target.map(|column| {
                let column_id = column.id;
                btn((name, key))
                    .ghost()
                    .xsmall()
                    .icon(icon(symbol))
                    .tooltip(format!("Mover para {}", column.name))
                    .on_click(cx.listener(move |this, _, _, cx| this.move_card(id, column_id, cx)))
            })
        };
        let left = arrow(
            "left",
            "arrow-left",
            index.checked_sub(1).and_then(|i| columns.get(i)),
        );
        let right = arrow("right", "arrow-right", columns.get(index + 1));
        let dragged = DraggedCard {
            id,
            title: topic.title.clone().into(),
        };
        v_flex()
            .id(("card", key))
            .gap_1()
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .cursor_grab()
            .on_drag(dragged, |card, _, _, cx| cx.new(|_| card.clone()))
            .child(div().child(topic.title.clone()))
            .child(tag_chips(&chat.board, &topic.tags))
            .children(topic.assignee.as_ref().map(|name| {
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("@{name}"))
            }))
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        btn(("open-card", key))
                            .ghost()
                            .xsmall()
                            .label("Abrir")
                            .on_click(cx.listener(move |this, _, _, cx| this.open_topic(id, cx))),
                    )
                    .children(left)
                    .children(right),
            )
    }

    pub fn kanban_view(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        // Management controls show only while the admin menu is open.
        let admin = chat.is_admin() && chat.admin_open;
        let channel = chat.current;
        let columns: Vec<_> = chat
            .board
            .columns
            .iter()
            .enumerate()
            .map(|(index, column)| {
                let column_id = column.id;
                let key = column_id as u64;
                let cards: Vec<_> = chat
                    .board
                    .topics
                    .iter()
                    .filter(|t| t.column_id == Some(column_id))
                    .map(|topic| self.card(chat, topic, index, cx))
                    .collect();
                let controls = admin.then(|| {
                    h_flex()
                        .gap_1()
                        .child(
                            btn(("rename-column", key))
                                .ghost()
                                .xsmall()
                                .label("Renomear")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let Some(name) = this.label(Rule::Name, cx) else {
                                        return;
                                    };
                                    this.change_board(cx, move |api| {
                                        let path = format!("columns/{column_id}");
                                        api.put(&path, NewColumn { name })
                                    });
                                })),
                        )
                        .children(cards.is_empty().then(|| {
                            self.confirm_button(
                                ("delete-column", key),
                                "trash",
                                "Excluir coluna",
                                Warning {
                                    title: format!("Excluir a coluna {}?", column.name),
                                    detail: "A coluna vazia será removida do quadro.",
                                    verb: "Excluir",
                                },
                                cx,
                                move |this, _, cx| {
                                    this.change_board(cx, move |api| {
                                        api.delete(&format!("columns/{column_id}"))
                                    });
                                },
                            )
                        }))
                });
                let highlight = cx.theme().accent;
                v_flex()
                    .id(("column", key))
                    .bg(cx.theme().muted)
                    .w(px(260.))
                    .flex_shrink_0()
                    .h_full()
                    .gap_2()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .drag_over::<DraggedCard>(move |style, _, _, _| style.bg(highlight))
                    .on_drop(cx.listener(move |this, card: &DraggedCard, _, cx| {
                        this.move_card(card.id, column_id, cx)
                    }))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .child(column.name.clone()),
                    )
                    .children(controls)
                    .child(
                        v_flex()
                            .id(("cards", key))
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .gap_2()
                            .children(cards),
                    )
            })
            .collect();

        v_flex()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(self.new_item_row("Criar cartão", cx))
            .children(admin.then(|| {
                let row = h_flex()
                    .gap_2()
                    .child(glow(
                        &self.label_name,
                        Input::new(&self.label_name).aria_label("Nome da coluna ou tag"),
                    ))
                    .child(btn("new-column").label("Nova coluna").on_click(cx.listener(
                        move |this, _, _, cx| {
                            let Some(name) = this.label(Rule::Name, cx) else {
                                return;
                            };
                            this.change_board(cx, move |api| {
                                let path = format!("channels/{channel}/columns");
                                api.post(&path, NewColumn { name })
                            });
                        },
                    )))
                    .child(self.tag_creator(cx));
                // Columns take more than tags: the tag button checks its own limit.
                self.checked(Rule::Name, row, &self.label_name, cx)
            }))
            .child(
                h_flex()
                    .id("columns")
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .overflow_x_scroll()
                    .gap_3()
                    .children(columns),
            )
    }
}
