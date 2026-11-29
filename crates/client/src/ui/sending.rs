//! How a message still on its way looks: its files with progress, or why it failed.

use std::path::Path;

use super::{message::size_label, prelude::*, widgets::spinner};
use crate::actions::outbox::Outgoing;

fn is_picture(path: &Path) -> bool {
    mime_guess::from_path(path)
        .first_raw()
        .is_some_and(|mime| mime.starts_with("image/"))
}

/// A round badge over a preview or beside a file: working, or something went wrong.
fn state_badge(failed: bool, cx: &App) -> Div {
    div()
        .size(px(36.))
        .flex_shrink_0()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(cx.theme().background.opacity(0.8))
        .child(if failed {
            icon("circle-alert")
                .size_4()
                .text_color(cx.theme().danger)
                .into_any_element()
        } else {
            spinner().into_any_element()
        })
}

fn picture(path: &Path, failed: bool, cx: &App) -> Div {
    div()
        .relative()
        .rounded_lg()
        .overflow_hidden()
        .border_1()
        .border_color(cx.theme().border)
        .child(
            img(path.to_path_buf())
                .max_w(px(320.))
                .max_h(px(240.))
                .rounded_lg()
                .opacity(0.55),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(state_badge(failed, cx)),
        )
}

fn file_card(path: &Path, failed: bool, cx: &App) -> Div {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    // Read once per frame at most for the few files of an unsent message.
    let size = path
        .metadata()
        .map(|m| size_label(m.len()))
        .unwrap_or_default();
    h_flex()
        .w(px(320.))
        .gap_3()
        .p_2()
        .items_center()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().muted)
        .child(
            icon("file")
                .size_6()
                .text_color(cx.theme().muted_foreground),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().truncate().text_sm().child(name.into_owned()))
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(size),
                ),
        )
        .child(state_badge(failed, cx))
}

impl Hypinu {
    /// One file waiting in the composer, with the way to take it out.
    pub fn draft_file(&self, index: usize, path: &Path, cx: &mut Context<Self>) -> Div {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let remove = div().absolute().top(px(2.)).right(px(2.)).child(
            btn(("pending", index))
                .xsmall()
                .danger()
                .icon(icon("x"))
                .accessibility_label("Remover anexo")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.update_chat(cx, |chat| {
                        if index < chat.pending.len() {
                            chat.pending.remove(index);
                        }
                    })
                })),
        );
        let theme = cx.theme();
        let content = if is_picture(path) {
            div().child(
                img(path.to_path_buf())
                    .size(px(96.))
                    .rounded_lg()
                    .object_fit(ObjectFit::Cover),
            )
        } else {
            let size = path
                .metadata()
                .map(|m| size_label(m.len()))
                .unwrap_or_default();
            v_flex()
                .w(px(180.))
                .h(px(96.))
                .p_2()
                .justify_end()
                .gap_1()
                .bg(theme.muted)
                .child(icon("file").size_6().text_color(theme.muted_foreground))
                .child(div().truncate().text_xs().child(name.clone()))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(size),
                )
        };
        div()
            .relative()
            .rounded_lg()
            .overflow_hidden()
            .border_1()
            .border_color(theme.border)
            .child(content)
            .child(remove)
    }

    /// The files of a message that the server has not accepted yet.
    pub fn outgoing_files(&self, outgoing: &Outgoing, cx: &App) -> Option<Div> {
        if outgoing.files.is_empty() {
            return None;
        }
        let failed = outgoing.error.is_some();
        let waves = self.chat.as_ref().map(|chat| &chat.draft_waves);
        let files = outgoing.files.iter().map(|path| {
            if let Some(wave) = waves.and_then(|waves| waves.get(path)) {
                self.voice_outgoing(wave, state_badge(failed, cx), cx)
            } else if is_picture(path) {
                picture(path, failed, cx)
            } else {
                file_card(path, failed, cx)
            }
        });
        Some(v_flex().items_start().gap_2().children(files))
    }

    /// Only a failure is put into words, with a way out.
    pub fn outgoing_failure(&self, outgoing: &Outgoing, cx: &mut Context<Self>) -> Option<Div> {
        let error = outgoing.error.as_ref()?;
        let id = outgoing.id;
        let key = id as u64;
        Some(
            h_flex()
                .gap_2()
                .flex_wrap()
                .items_center()
                .text_xs()
                .text_color(cx.theme().danger)
                .child(icon("circle-alert").size_3())
                .child(format!("Não enviada: {error}"))
                .child(
                    btn(("retry", key))
                        .xsmall()
                        .outline()
                        .icon(icon("refresh-cw"))
                        .label("Tentar de novo")
                        .on_click(cx.listener(move |this, _, _, cx| this.retry_send(id, cx))),
                )
                .child(
                    btn(("discard", key))
                        .xsmall()
                        .danger()
                        .icon(icon("trash"))
                        .label("Descartar")
                        .on_click(cx.listener(move |this, _, _, cx| this.discard_send(id, cx))),
                ),
        )
    }
}
