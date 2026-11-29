//! The one dialog of the app: title and footer stay put, the middle scrolls.

use std::cell::OnceCell;

use gpui_kit::component::{WindowExt, dialog::DialogEntrance, menu::PopupMenu};

use super::{
    motion::{dialog_body_height, elastic_offset},
    prelude::*,
    widgets::spinner,
};

const DIALOG_WIDTH: f32 = 480.;
/// Width of a field of a dialog: the dialog without its side padding and border.
const SELECT_WIDTH: f32 = DIALOG_WIDTH - 34.;

/// What a dialog shows between its title and footer, rebuilt on every change.
pub type Body = fn(&Hypinu, &Chat, &mut Context<Hypinu>) -> Div;

impl Hypinu {
    pub fn open_panel(
        &mut self,
        title: &'static str,
        body: Body,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_form(title, body, Hypinu::close_footer, window, cx);
    }

    /// The footer of dialogs that only need to be closed.
    fn close_footer(&self, _: &Chat, _: &mut Context<Self>) -> Div {
        h_flex().w_full().child(
            btn("close-dialog")
                .flex_1()
                .label("Fechar")
                .on_click(|_, window, cx| window.close_dialog(cx)),
        )
    }

    /// "Cancelar" and the action of the form, of equal widths.
    pub(super) fn form_footer(
        &self,
        label: &'static str,
        run: fn(&mut Self, &mut Window, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> Div {
        h_flex()
            .w_full()
            .gap_2()
            .child(
                btn("cancel-form")
                    .flex_1()
                    .label("Cancelar")
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
                btn("submit-form")
                    .flex_1()
                    .primary()
                    .label(label)
                    .when(self.busy, |button| button.child(spinner()))
                    .inactive(self.busy)
                    .on_click(cx.listener(move |this, _, window, cx| run(this, window, cx))),
            )
    }

    /// A dialog with its own actions in the footer.
    pub fn open_form(
        &mut self,
        title: &'static str,
        body: Body,
        actions: Body,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Feedback from earlier actions does not belong to this dialog.
        self.notice = SharedString::default();
        let app = cx.entity();
        let opened = OnceCell::new();
        window.open_dialog(cx, move |dialog, window, cx| {
            // Built outside the app's own render, so updating it here is safe.
            let content = app.update(cx, |this, cx| {
                let body = this.chat.as_ref().map(|chat| body(this, chat, cx));
                let notice = (!this.notice.is_empty()).then(|| {
                    div()
                        .p_3()
                        .rounded_md()
                        .border_1()
                        .border_color(cx.theme().border)
                        .text_sm()
                        .child(this.notice.clone())
                });
                v_flex().gap_6().pb_2().children(body).children(notice)
            });
            // Header and footer are bands of another shade, edge to edge, so the dialog
            // gives up its padding and each part brings its own. The library does not
            // clip children, hence the matching rounded corners.
            let (line, band, radius) = (cx.theme().border, cx.theme().muted, cx.theme().radius_lg);
            let header = div()
                .w_full()
                .px_4()
                .py_3()
                .bg(band)
                .rounded_tl(radius)
                .rounded_tr(radius)
                .border_b_1()
                .border_color(line)
                .child(title);
            let buttons = app.update(cx, |this, cx| {
                this.chat.as_ref().map(|chat| actions(this, chat, cx))
            });
            let footer = div()
                .w_full()
                .px_4()
                .py_3()
                .bg(band)
                .rounded_bl(radius)
                .rounded_br(radius)
                .border_t_1()
                .border_color(line)
                .children(buttons);
            dialog
                .entrance(DialogEntrance::Fade)
                .centered()
                .top(elastic_offset(&opened, window, cx))
                .p_0()
                .title(header)
                .w(px(DIALOG_WIDTH))
                .child(
                    content
                        .px_4()
                        .pt_2()
                        .id("dialog-body")
                        .max_h(dialog_body_height(window))
                        .overflow_y_scroll(),
                )
                .footer(footer)
        });
    }
}

/// A titled group of controls, with room to breathe.
pub fn group(title: &'static str, _: &App) -> Div {
    v_flex().gap_2().child(field_label(title))
}

/// The label above a control.
pub fn field_label(text: &'static str) -> Div {
    div().text_sm().font_weight(FontWeight::MEDIUM).child(text)
}

/// A field with its label above.
pub fn field(label: &'static str, state: &Entity<InputState>) -> Div {
    v_flex()
        .gap_1()
        .child(field_label(label))
        .child(Input::new(state).aria_label(label))
}

/// A field that opens a list: the value on the left, the arrow on the right. Its menu
/// goes through `select_menu`, to line up with it.
pub fn select_button(id: &'static str, value: impl Into<SharedString>) -> Button {
    btn(id).w_full().outline().label(value).dropdown_caret(true)
}

/// Exactly as wide as the field that opened it: never narrower, never past it.
pub fn select_menu(menu: PopupMenu) -> PopupMenu {
    menu.min_w(px(SELECT_WIDTH)).max_w(px(SELECT_WIDTH))
}
