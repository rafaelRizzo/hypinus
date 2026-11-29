//! One message: avatar, header, quote, files, reactions and actions.

use chrono::{DateTime, Local, NaiveDate};

use gpui_kit::component::menu::{ContextMenuExt, PopupMenu};

use crate::actions::{downloads::can_open, outbox::is_local};

/// An entry of the menu of a file.
type FileAction = Box<dyn Fn(&mut Hypinu, &mut Context<Hypinu>)>;

use super::{
    prelude::*,
    rich::{one_line, rich_text},
    widgets::{avatar, danger_icon, menu_item},
};
use crate::sync::MAX_PREVIEW_BYTES;

/// Messages of the same author closer than this share one header.
const GROUP_MILLIS: i64 = 5 * 60 * 1000;
/// Room for reply, react, edit and delete.
const ACTIONS_WIDTH: f32 = 128.;

fn local(millis: i64) -> Option<DateTime<Local>> {
    DateTime::from_timestamp_millis(millis).map(|t| t.with_timezone(&Local))
}

fn day_of(message: &Message) -> Option<NaiveDate> {
    local(message.created_at).map(|t| t.date_naive())
}

fn day_label(day: NaiveDate, today: NaiveDate) -> String {
    match (today - day).num_days() {
        0 => "Hoje".into(),
        1 => "Ontem".into(),
        _ => day.format("%d/%m/%Y").to_string(),
    }
}

/// Whether the message reads as a continuation of the one before it.
fn continues(previous: &Message, message: &Message) -> bool {
    previous.author == message.author
        && previous.bot == message.bot
        && message.reply_to.is_none()
        && message.created_at - previous.created_at < GROUP_MILLIS
        && day_of(previous) == day_of(message)
}

/// Status of one of my messages, from the read marks of the other members.
fn receipt<'a>(
    message_id: i64,
    me: &str,
    reads: impl Iterator<Item = (&'a String, &'a i64)>,
    member_count: i64,
) -> Option<String> {
    let total = member_count - 1;
    if total < 1 {
        return None;
    }
    let readers = reads
        .filter(|(name, last)| name.as_str() != me && **last >= message_id)
        .count() as i64;
    Some(match readers {
        0 => "Enviada".into(),
        n if n >= total => "Lida por todos".into(),
        n => format!("Lida por {n} de {total}"),
    })
}

fn file_icon(mime: &str) -> &'static str {
    match mime.split_once('/') {
        Some(("image", _)) => "file-image",
        Some(("video", _)) => "file-video",
        _ if mime == "text/csv" || mime.contains("sheet") || mime.contains("excel") => {
            "file-spreadsheet"
        }
        _ if mime == "application/zip" => "file-archive",
        _ => "file-text",
    }
}

pub fn size_label(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{} KB", bytes / 1024),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.),
    }
}

impl Hypinu {
    pub fn attachment(
        &self,
        chat: &Chat,
        attachment: &Attachment,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = attachment.id;
        if attachment.mime.starts_with("image/") && attachment.size <= MAX_PREVIEW_BYTES {
            return self.thumbnail(chat, attachment, cx);
        }
        if let Some(wave) = chat.waveforms.get(&id) {
            return h_flex()
                .child(self.voice_message(chat, attachment, wave, cx))
                .into_any_element();
        }
        if !attachment.mime.starts_with("audio/") {
            return self.file_card(chat, attachment, cx);
        }
        // Audio without a waveform: other formats than the voice messages.
        let playing = chat
            .player
            .as_ref()
            .is_some_and(|p| p.attachment == id && p.playing());
        let target = attachment.clone();
        let button = btn(("attachment", id as u64))
            .small()
            .outline()
            .icon(icon(if playing { "square" } else { "play" }))
            .label(format!(
                "{} ({})",
                attachment.file_name,
                size_label(attachment.size)
            ))
            .on_click(cx.listener(move |this, _, _, cx| this.open_attachment(target.clone(), cx)));
        h_flex().child(button).into_any_element()
    }

    /// A file of the conversation: what it is and, apart from it, what can be done.
    fn file_card(
        &self,
        chat: &Chat,
        attachment: &Attachment,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (line, muted, faded) = (theme.border, theme.muted, theme.muted_foreground);
        let id = attachment.id;
        let kind = attachment
            .file_name
            .rsplit_once('.')
            .map_or_else(|| "ARQUIVO".into(), |(_, end)| end.to_uppercase());
        let preview = v_flex()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .text_sm()
                    .truncate()
                    .child(attachment.file_name.clone()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(faded)
                    .child(format!("{kind}, {}", size_label(attachment.size))),
            );
        let path = chat.saved.get(&id);
        let saved = path.is_some();
        let openable = path.is_some_and(|path| can_open(path));
        let actions = h_flex().flex_shrink_0().gap_1().map(|row| {
            if !saved {
                let target = attachment.clone();
                row.child(
                    btn(("download", id as u64))
                        .small()
                        .outline()
                        .icon(icon("download"))
                        .label("Baixar")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.save_attachment(&target, false, cx)
                        })),
                )
            } else if openable {
                row.child(
                    btn(("open", id as u64))
                        .small()
                        .outline()
                        .label("Abrir")
                        .on_click(cx.listener(move |this, _, _, cx| this.open_saved(id, cx))),
                )
                .child(
                    icon_button(("reveal", id as u64), "folder-open", "Mostrar na pasta")
                        .on_click(cx.listener(move |this, _, _, cx| this.reveal_saved(id, cx))),
                )
            } else {
                row.child(
                    btn(("reveal", id as u64))
                        .small()
                        .outline()
                        .icon(icon("folder-open"))
                        .label("Mostrar na pasta")
                        .on_click(cx.listener(move |this, _, _, cx| this.reveal_saved(id, cx))),
                )
            }
        });
        let app = cx.entity();
        let target = attachment.clone();
        let card = h_flex()
            .id(("file", id as u64))
            .w(px(360.))
            .max_w_full()
            .gap_3()
            .px_3()
            .py_2()
            .items_center()
            .rounded_lg()
            .border_1()
            .border_color(line)
            .bg(muted)
            .child(
                icon(file_icon(&attachment.mime))
                    .size_6()
                    .flex_shrink_0()
                    .text_color(faded),
            )
            .child(preview)
            .child(actions)
            .context_menu(move |mut menu: PopupMenu, _, _| {
                let item = |label: &'static str, symbol: &'static str, run: FileAction| {
                    let app = app.clone();
                    menu_item(label, symbol, false, false)
                        .on_click(move |_, _, cx| app.update(cx, |this, cx| run(this, cx)))
                };
                if openable {
                    menu = menu.item(item(
                        "Abrir",
                        "external-link",
                        Box::new(move |this, cx| this.open_saved(id, cx)),
                    ));
                }
                if saved {
                    menu = menu.item(item(
                        "Mostrar na pasta",
                        "folder-open",
                        Box::new(move |this, cx| this.reveal_saved(id, cx)),
                    ));
                }
                for (label, symbol, ask) in [
                    ("Baixar", "download", false),
                    ("Salvar como...", "save", true),
                ] {
                    let target = target.clone();
                    menu = menu.item(item(
                        label,
                        symbol,
                        Box::new(move |this, cx| this.save_attachment(&target, ask, cx)),
                    ));
                }
                let name = target.file_name.clone();
                menu.item(item(
                    "Copiar nome",
                    "copy",
                    Box::new(move |_, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(name.clone()))
                    }),
                ))
            });
        h_flex().child(card).into_any_element()
    }
    /// A line with the day, when it changes, and then the message.
    pub fn message_row(&self, chat: &Chat, index: usize, cx: &mut Context<Self>) -> Option<Div> {
        let message = chat.messages.get(index)?;
        let previous = index.checked_sub(1).and_then(|i| chat.messages.get(i));
        let day = day_of(message);
        let new_day = previous.is_none_or(|previous| day_of(previous) != day);
        let separator = day.filter(|_| new_day).map(|day| {
            let line = || div().flex_1().h(px(1.)).bg(cx.theme().border);
            h_flex()
                .gap_2()
                .py_2()
                .items_center()
                .child(line())
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(day_label(day, Local::now().date_naive())),
                )
                .child(line())
        });
        let grouped = previous.is_some_and(|previous| continues(previous, message));
        let body = self.message_body(chat, message, grouped, cx);
        Some(v_flex().w_full().children(separator).child(body))
    }

    fn message_body(
        &self,
        chat: &Chat,
        message: &Message,
        grouped: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let muted = cx.theme().muted_foreground;
        let id = message.id;
        let key = id as u64;
        let me = chat.member.username.as_str();
        let outgoing = chat.outbox.iter().find(|o| o.id == id);
        let unsent = is_local(id);
        let time = local(message.created_at)
            .map(|t| t.format("%H:%M").to_string())
            .unwrap_or_default();
        let author = if message.bot {
            format!("{} (bot)", message.author)
        } else {
            message.author.clone()
        };

        let hover = cx.theme().muted.opacity(0.5);
        let marked = chat.highlight == Some(id);
        // A continuation shows its time where the avatar would be, on hover.
        let lead = if grouped {
            div()
                .w(px(36.))
                .flex_shrink_0()
                .text_center()
                .text_xs()
                .text_color(muted)
                .opacity(0.)
                .group_hover("message", |style| style.opacity(1.))
                .child(time.clone())
        } else {
            avatar(&message.author, 36.)
        };
        let frame = h_flex()
            .group("message")
            .relative()
            .hover(move |style| style.bg(hover))
            .w_full()
            .items_start()
            .gap_3()
            .px_2()
            .py(px(if grouped { 2. } else { 6. }))
            .when(outgoing.is_some_and(|o| o.error.is_some()), |row| {
                row.bg(cx.theme().danger.opacity(0.08))
            })
            .rounded_md()
            // A jumped to message is marked by its background alone.
            .when(marked, |row| row.bg(cx.theme().primary.opacity(0.14)))
            .child(lead);
        // The right strip belongs to the actions toolbar.
        let column = v_flex().flex_1().min_w_0().gap_1().pr(px(ACTIONS_WIDTH));

        let quote = Quote {
            id,
            author: message.author.clone(),
            preview: message.body.chars().take(120).collect(),
        };
        // Shown on hover, like Discord. Transparent instead of hidden so that the
        // keyboard still reaches them.
        let pinned = chat.picking == Some(id);
        let actions = h_flex()
            .gap_1()
            .when(!pinned, |actions| {
                actions
                    .opacity(0.)
                    .group_hover("message", |style| style.opacity(1.))
            })
            .child(
                icon_button(("reply", key), "reply", "Responder").on_click(cx.listener({
                    let quote = quote.clone();
                    move |this, _, window, cx| this.reply_to(quote.clone(), window, cx)
                })),
            )
            .child(
                icon_button(("react", key), "face-slightly-smiling-plus", "Reagir").on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.update_chat(cx, |chat| {
                            chat.picking = (chat.picking != Some(id)).then_some(id);
                        });
                    }),
                ),
            )
            .child(self.message_tools(chat, message, cx));
        let edited = message
            .edited
            .then(|| div().text_xs().text_color(muted).child("(editada)"));
        // One toolbar for every row, entirely inside it: sticking out would hand the
        // pointer to the message above. The text keeps clear of it (see the column).
        let floating = div().absolute().right(px(8.)).top(px(1.)).child(
            actions
                .p(px(2.))
                .rounded_md()
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().popover)
                .shadow_md(),
        );
        let header = (!grouped).then(|| {
            h_flex()
                .gap_2()
                .items_baseline()
                .child(div().font_weight(FontWeight::BOLD).child(author))
                .child(div().text_xs().text_color(muted).child(time))
                .children(edited)
        });
        let pin_mark = message.pinned.then(|| {
            h_flex()
                .gap_1()
                .items_center()
                .text_xs()
                .text_color(muted)
                .child(icon("pin").size_3())
                .child("Fixada")
        });
        let edited_after = (grouped && message.edited)
            .then(|| div().text_xs().text_color(muted).child("(editada)"));

        let quoted = message.reply_to.as_ref().map(|quote| {
            let target = quote.id;
            h_flex().child(
                btn(("quote", key))
                    .ghost()
                    .xsmall()
                    .icon(icon("reply"))
                    .label(format!("{}: {}", quote.author, one_line(&quote.preview)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let Some(chat) = &this.chat else { return };
                        if chat.jump_to(target) {
                            this.flash(target, cx);
                        } else {
                            // Older than what is loaded: open the page that ends there.
                            let (channel, topic) = (chat.current, chat.topic);
                            this.show_at(channel, topic, Some(target), cx);
                        }
                        cx.notify();
                    })),
            )
        });

        let attachments: Vec<_> = message
            .attachments
            .iter()
            .map(|a| self.attachment(chat, a, cx))
            .collect();

        let reactions: Vec<_> = message
            .reactions
            .iter()
            .filter_map(|reaction| {
                // Only emojis from the accepted list can be toggled.
                let index = REACTIONS.iter().position(|e| *e == reaction.emoji)?;
                let emoji = REACTIONS[index];
                Some(
                    btn(("reaction", key * 16 + index as u64))
                        .outline()
                        .xsmall()
                        .label(format!("{emoji} {}", reaction.members.len()))
                        .tooltip(reaction.members.join(", "))
                        .selected(reaction.members.iter().any(|m| m == me))
                        .on_click(cx.listener(move |this, _, _, cx| this.react(id, emoji, cx))),
                )
            })
            .collect();

        let picker = (chat.picking == Some(id)).then(|| {
            h_flex()
                .gap_1()
                .children(REACTIONS.iter().enumerate().map(|(index, emoji)| {
                    let emoji: &'static str = emoji;
                    btn(("pick", index))
                        .ghost()
                        .small()
                        .label(emoji)
                        .on_click(cx.listener(move |this, _, _, cx| this.react(id, emoji, cx)))
                }))
        });

        // Read marks exist only in chat channels.
        let status = (!unsent && !message.bot && message.author == me && chat.topic.is_none())
            .then(|| receipt(id, me, chat.reads.iter(), chat.member_count))
            .flatten();

        let body = (!message.body.is_empty()).then(|| rich_text(id, &message.body, cx));
        let uploading = outgoing.and_then(|o| self.outgoing_files(o, cx));
        let failure = outgoing.and_then(|o| self.outgoing_failure(o, cx));

        // Double click anywhere on the message answers it.
        let frame = frame.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                if event.click_count == 2 && !unsent {
                    // Or the click that follows would take the focus back.
                    window.prevent_default();
                    this.reply_to(quote.clone(), window, cx);
                }
            }),
        );

        // The floating actions come last: painted after the text, a code block
        // cannot cover them.
        frame
            .child(
                column
                    .children(header)
                    .children(pin_mark)
                    .children(quoted)
                    .children(body)
                    .children(edited_after)
                    .children(uploading)
                    .children(failure)
                    .children(attachments)
                    .children(
                        (!reactions.is_empty())
                            .then(|| h_flex().gap_1().flex_wrap().children(reactions)),
                    )
                    .children(picker)
                    .children(status.map(|text| {
                        // One tick while only sent, two once someone read it.
                        let tick = if text == "Enviada" {
                            "check"
                        } else {
                            "check-check"
                        };
                        h_flex()
                            .gap_1()
                            .items_center()
                            .text_xs()
                            .text_color(muted)
                            .child(icon(tick).size_3())
                            .child(text)
                    })),
            )
            .children((!unsent).then_some(floating))
    }
}
impl Hypinu {
    /// "Editar" and "Apagar", for whoever is allowed to.
    pub fn message_tools(&self, chat: &Chat, message: &Message, cx: &mut Context<Self>) -> Div {
        let id = message.id;
        let key = id as u64;
        let mine = !message.bot && message.author == chat.member.username;
        let edit =
            mine.then(|| {
                let body = message.body.clone();
                icon_button(("edit", key), "pencil", "Editar").on_click(cx.listener(
                    move |this, _, window, cx| this.start_edit(id, body.clone(), window, cx),
                ))
            });
        let delete = (mine || chat.is_admin()).then(|| {
            let warning = Warning {
                title: format!("Apagar a mensagem de {}?", message.author),
                detail: "Ela some para todos. O texto original fica no log de auditoria.",
                verb: "Apagar",
            };
            danger_icon(("delete", key), "trash", "Apagar", cx).on_click(cx.listener(
                move |this, event: &ClickEvent, window, cx| {
                    // Holding Shift is the confirmation, for cleaning up several.
                    if event.modifiers().shift {
                        this.delete_message(id, cx);
                    } else {
                        this.confirm(warning.clone(), window, cx, move |this, _, cx| {
                            this.delete_message(id, cx)
                        });
                    }
                },
            ))
        });
        let (symbol, hint) = if message.pinned {
            ("pin-off", "Desafixar")
        } else {
            ("pin", "Fixar")
        };
        let pinned = message.pinned;
        let pin = icon_button(("pin", key), symbol, hint)
            .on_click(cx.listener(move |this, _, _, cx| this.set_pin(id, !pinned, cx)));
        h_flex().gap_1().child(pin).children(edit).children(delete)
    }
}
#[cfg(test)]
mod tests {
    use super::{day_label, receipt};
    use chrono::NaiveDate;
    use std::collections::HashMap;

    #[test]
    fn days() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
        assert_eq!(day_label(day(28), day(28)), "Hoje");
        assert_eq!(day_label(day(27), day(28)), "Ontem");
        assert_eq!(day_label(day(2), day(28)), "02/11/2026");
    }

    #[test]
    fn read_status() {
        let reads: HashMap<String, i64> = [("ana".into(), 9), ("bob".into(), 5)].into();
        let status = |id, members| receipt(id, "ana", reads.iter(), members);
        assert_eq!(status(6, 3).as_deref(), Some("Enviada"));
        assert_eq!(status(5, 3).as_deref(), Some("Lida por 1 de 2"));
        assert_eq!(status(5, 2).as_deref(), Some("Lida por todos"));
        assert_eq!(status(5, 1), None);
    }
}
