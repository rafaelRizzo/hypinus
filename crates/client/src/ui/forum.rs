//! Forum list, the header of an open topic and tag management.

use super::validate::Rule;
use super::widgets::glow;
use super::{
    dialog::field,
    prelude::*,
    widgets::{avatar, spinner},
};

fn tag_color(name: &str) -> Hsla {
    let hue = match name {
        "red" => 0.,
        "orange" => 30.,
        "yellow" => 50.,
        "green" => 130.,
        "blue" => 215.,
        _ => 275.,
    };
    hsla(hue / 360., 0.65, 0.45, 1.)
}

pub fn tag_chips(board: &Board, ids: &[i64]) -> Div {
    h_flex().gap_1().flex_wrap().children(
        board
            .tags
            .iter()
            .filter(|tag| ids.contains(&tag.id))
            .map(|tag| {
                div()
                    .px_2()
                    .rounded_md()
                    .text_xs()
                    .bg(tag_color(&tag.color))
                    .text_color(white())
                    .child(tag.name.clone())
            }),
    )
}

/// A topic with the given change applied, ready to be saved.
pub fn edited(topic: &Topic, change: impl FnOnce(&mut EditTopic)) -> EditTopic {
    let mut edit = EditTopic {
        title: topic.title.clone(),
        description: topic.description.clone(),
        assignee: topic.assignee.clone(),
        tags: topic.tags.clone(),
    };
    change(&mut edit);
    edit
}

impl Hypinu {
    /// Admin controls for tags: type a name, then pick a color, rename or delete.
    pub fn tag_creator(&self, cx: &mut Context<Self>) -> Div {
        let mut existing = Vec::new();
        for tag in self.chat.iter().flat_map(|chat| &chat.board.tags) {
            let id = tag.id;
            let rename = btn(("rename-tag", id as u64))
                .xsmall()
                .ghost()
                .label(tag.name.clone())
                .text_color(tag_color(&tag.color))
                .tooltip("Renomear para o nome digitado")
                .on_click(cx.listener(move |this, _, _, cx| this.rename_tag(id, cx)));
            let delete = self.confirm_button(
                ("delete-tag", id as u64),
                "x",
                "Excluir tag",
                Warning {
                    title: format!("Excluir a tag {}?", tag.name),
                    detail: "Ela sai de todos os tópicos e cartões. Não há como desfazer.",
                    verb: "Excluir",
                },
                cx,
                move |this, _, cx| this.delete_tag(id, cx),
            );
            existing.push(h_flex().child(rename).child(delete));
        }
        h_flex()
            .gap_1()
            .flex_wrap()
            .items_center()
            .children(existing)
            .child(div().text_sm().child("Nova tag:"))
            .children(TAG_COLORS.iter().enumerate().map(|(index, color)| {
                let color: &'static str = color;
                div().id(("tag-color", index)).child(
                    btn(("tag-color-button", index))
                        .xsmall()
                        .label("●")
                        .text_color(tag_color(color))
                        .tooltip(color)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let Some(name) = this.label(Rule::Tag, cx) else {
                                return;
                            };
                            let tag = NewTag {
                                name,
                                color: color.into(),
                            };
                            let Some(chat) = &this.chat else { return };
                            let path = format!("companies/{}/tags", chat.company);
                            this.change_board(cx, move |api| api.post(&path, tag));
                        })),
                )
            }))
    }

    /// A tag or a person to pick: filled when it applies to the topic.
    fn choice(
        id: impl Into<ElementId>,
        label: String,
        color: Hsla,
        on: bool,
        cx: &App,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        h_flex()
            .id(id)
            .gap_1()
            .px_2()
            .py(px(2.))
            .items_center()
            .rounded_full()
            .border_1()
            .text_xs()
            .cursor_pointer()
            .border_color(if on { color } else { theme.border })
            .text_color(if on {
                theme.foreground
            } else {
                theme.muted_foreground
            })
            .hover(|chip| chip.border_color(color))
            .child(div().size(px(8.)).rounded_full().bg(color))
            .child(label)
            .children(on.then(|| icon("check").size_3()))
    }

    fn property(label: &'static str, cx: &App) -> Div {
        h_flex().gap_2().flex_wrap().items_center().child(
            div()
                .w(px(90.))
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(label),
        )
    }

    /// Tags and, for Kanban cards, who is responsible. One click saves.
    fn topic_properties(&self, chat: &Chat, topic: &Topic, cx: &mut Context<Self>) -> Div {
        let id = topic.id;
        let tags: Vec<_> = chat
            .board
            .tags
            .iter()
            .map(|tag| {
                let (tag_id, topic) = (tag.id, topic.clone());
                let on = topic.tags.contains(&tag_id);
                Self::choice(
                    ("topic-tag", tag_id as u64),
                    tag.name.clone(),
                    tag_color(&tag.color),
                    on,
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let edit = edited(&topic, |edit| {
                        if on {
                            edit.tags.retain(|t| *t != tag_id);
                        } else {
                            edit.tags.push(tag_id);
                        }
                    });
                    this.save_topic(id, edit, cx);
                }))
            })
            .collect();
        // Only Kanban cards have someone responsible.
        let assignees = (chat.kind() == ChannelKind::Kanban).then(|| {
            let color = cx.theme().primary;
            let people: Vec<_> = chat
                .board
                .members
                .iter()
                .enumerate()
                .map(|(index, name)| {
                    let on = topic.assignee.as_ref() == Some(name);
                    let (name, topic) = (name.clone(), topic.clone());
                    Self::choice(("assignee", index), name.clone(), color, on, cx).on_click(
                        cx.listener(move |this, _, _, cx| {
                            let edit = edited(&topic, |edit| {
                                edit.assignee = (!on).then(|| name.clone());
                            });
                            this.save_topic(id, edit, cx);
                        }),
                    )
                })
                .collect();
            Self::property("Responsável", cx).children(people)
        });
        let tags = (!tags.is_empty()).then(|| Self::property("Tags", cx).children(tags));
        v_flex().gap_2().children(tags).children(assignees)
    }

    pub fn topic_header(&self, chat: &Chat, cx: &mut Context<Self>) -> Option<Div> {
        let id = chat.topic?;
        let channel = chat.current;
        let topic = chat.board.topics.iter().find(|t| t.id == id)?;
        let muted = cx.theme().muted_foreground;
        let owns = chat.is_admin() || topic.author == chat.member.username;
        // The fields are only offered once they hold this topic: otherwise "Salvar"
        // could overwrite it with the text of another one.
        let editing = chat.loaded_topic == Some(id);

        let back = btn("back")
            .ghost()
            .xsmall()
            .icon(icon("arrow-left"))
            .label(
                chat.channel()
                    .map_or_else(|| "Voltar".into(), |c| c.name.clone()),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.show(channel, None, cx)));
        let edit = (!editing).then(|| {
            btn("edit-topic")
                .ghost()
                .xsmall()
                .icon(icon("pencil"))
                .label("Editar")
                .on_click(cx.listener(move |this, _, window, cx| this.edit_fields(id, window, cx)))
        });
        let delete = owns.then(|| {
            self.confirm_button(
                "delete-topic",
                "trash",
                "Excluir",
                Warning {
                    title: format!("Excluir \"{}\"?", topic.title),
                    detail: "O item e suas mensagens deixam de aparecer para todos.",
                    verb: "Excluir",
                },
                cx,
                move |this, _, cx| this.delete_topic(id, cx),
            )
        });
        let toolbar = h_flex()
            .gap_1()
            .items_center()
            .child(back)
            .child(div().flex_1())
            .children(edit)
            .children(delete);

        let text = if editing {
            let save = btn("save-topic")
                .primary()
                .icon(icon("check"))
                .label("Salvar")
                .inactive(
                    self.busy
                        || self.problem(Rule::Title, &self.edit_title, cx).is_some()
                        || self
                            .problem(Rule::Description, &self.edit_description, cx)
                            .is_some(),
                )
                .on_click(cx.listener(|this, _, window, cx| this.save_topic_fields(window, cx)));
            let cancel =
                btn("cancel-topic")
                    .ghost()
                    .label("Cancelar")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_chat(cx, |chat| chat.loaded_topic = None)
                    }));
            v_flex()
                .gap_3()
                .child(self.checked(
                    Rule::Title,
                    field("Título", &self.edit_title),
                    &self.edit_title,
                    cx,
                ))
                .child(self.checked(
                    Rule::Description,
                    field("Descrição", &self.edit_description),
                    &self.edit_description,
                    cx,
                ))
                .child(h_flex().gap_2().child(save).child(cancel))
        } else {
            let description = if topic.description.is_empty() {
                div().text_sm().text_color(muted).child("Sem descrição.")
            } else {
                div().text_sm().child(topic.description.clone())
            };
            v_flex()
                .gap_2()
                .child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .child(topic.title.clone()),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(avatar(&topic.author, 20.))
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child(format!("Aberto por {}", topic.author)),
                        ),
                )
                .child(description)
        };

        Some(
            v_flex()
                .gap_2()
                .child(toolbar)
                .child(
                    v_flex()
                        .gap_3()
                        .p_4()
                        .rounded_lg()
                        .border_1()
                        .border_color(cx.theme().border)
                        .bg(cx.theme().muted)
                        .child(text)
                        .child(self.topic_properties(chat, topic, cx)),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(div().text_xs().text_color(muted).child("CONVERSA"))
                        .child(div().flex_1().h(px(1.)).bg(cx.theme().border)),
                ),
        )
    }

    pub fn new_item_row(&self, button: &'static str, cx: &mut Context<Self>) -> Div {
        let row = h_flex()
            .gap_2()
            .child(
                div().flex_1().child(glow(
                    &self.item_title,
                    Input::new(&self.item_title)
                        .prefix(icon("plus").size_4())
                        .aria_label("Título do novo item"),
                )),
            )
            .child(
                btn("new-item")
                    .primary()
                    .label(button)
                    .when(self.busy, |button| button.child(spinner()))
                    .inactive(
                        self.busy || self.problem(Rule::Title, &self.item_title, cx).is_some(),
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.create_topic(window, cx))),
            );
        self.checked(Rule::Title, row, &self.item_title, cx)
    }

    /// One topic of the list: the whole card opens it.
    fn topic_card(&self, chat: &Chat, topic: &Topic, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = topic.id;
        let theme = cx.theme();
        let (muted, border, hover) = (theme.muted_foreground, theme.border, theme.muted);
        let preview = (!topic.description.is_empty()).then(|| {
            div()
                .truncate()
                .text_sm()
                .text_color(muted)
                .child(topic.description.clone())
        });
        h_flex()
            .id(("topic", id as u64))
            .w_full()
            .gap_3()
            .p_3()
            .items_center()
            .rounded_lg()
            .border_1()
            .border_color(border)
            .cursor_pointer()
            .hover(|card| card.bg(hover).border_color(muted))
            .child(avatar(&topic.author, 36.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(topic.title.clone()),
                    )
                    .children(preview)
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(format!("por {}", topic.author)),
                            )
                            .child(tag_chips(&chat.board, &topic.tags)),
                    ),
            )
            .child(icon("chevron-right").size_4().text_color(muted))
            .on_click(cx.listener(move |this, _, _, cx| this.open_topic(id, cx)))
    }

    pub fn forum_view(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let topics: Vec<_> = chat
            .board
            .topics
            .iter()
            .map(|topic| self.topic_card(chat, topic, cx))
            .collect();
        let empty = topics.is_empty().then(|| {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_2()
                .child(icon("message-square").size_8().text_color(muted))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Nenhum tópico ainda"),
                )
                .child(div().text_sm().text_color(muted).child(
                    "Cada assunto vira um tópico com sua própria conversa. \
                     Escreva o título acima e aperte Enter.",
                ))
        });
        let list = (!topics.is_empty()).then(|| {
            v_flex()
                .id("topics")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .gap_2()
                .children(topics)
        });
        v_flex()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(self.new_item_row("Criar tópico", cx))
            .children((chat.is_admin() && chat.admin_open).then(|| {
                let row = h_flex()
                    .gap_2()
                    .child(glow(
                        &self.label_name,
                        Input::new(&self.label_name).aria_label("Nome da tag"),
                    ))
                    .child(self.tag_creator(cx));
                self.checked(Rule::Tag, row, &self.label_name, cx)
            }))
            .children(empty)
            .children(list)
    }
}
