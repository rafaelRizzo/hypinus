//! Creating a server: its picture and name together, with the decision in the footer.

use super::validate::Rule;
use gpui_kit::component::WindowExt;

use super::{dialog::field, prelude::*, widgets::spinner};

impl Hypinu {
    pub fn open_new_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        chat.new_icon = None;
        self.fill_about(String::new(), String::new(), window, cx);
        self.server_name
            .update(cx, |field, cx| field.set_value("", window, cx));
        self.open_form(
            "Criar servidor",
            Hypinu::new_server_body,
            Hypinu::new_server_footer,
            window,
            cx,
        );
    }

    fn new_server_body(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let (line, muted, surface) = (theme.border, theme.muted_foreground, theme.muted);
        let picture = match &chat.new_icon {
            Some(path) => div().child(
                img(path.clone())
                    .size(px(80.))
                    .rounded(px(18.))
                    .object_fit(ObjectFit::Cover),
            ),
            None => div()
                .size(px(80.))
                .rounded(px(18.))
                .border_2()
                .border_dashed()
                .border_color(line)
                .bg(surface)
                .flex()
                .items_center()
                .justify_center()
                .child(icon("image-plus").size_6().text_color(muted)),
        };
        let choose = div()
            .id("choose-server-icon")
            .cursor_pointer()
            .rounded(px(18.))
            .hover(|frame| frame.opacity(0.85))
            .child(picture)
            .on_click(cx.listener(|this, _, _, cx| this.choose_new_icon(cx)));
        let remove = chat.new_icon.as_ref().map(|_| {
            btn("remove-new-icon")
                .xsmall()
                .link()
                .label("Remover foto")
                .on_click(
                    cx.listener(|this, _, _, cx| this.update_chat(cx, |chat| chat.new_icon = None)),
                )
        });
        v_flex()
            .gap_4()
            .child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child("Só quem for adicionado vê o servidor."),
            )
            .child(
                v_flex()
                    .items_center()
                    .gap_1()
                    .child(choose)
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child("Foto opcional, até 2 MB"),
                    )
                    .children(remove),
            )
            .child(self.checked(
                Rule::Name,
                field("Nome do servidor", &self.server_name),
                &self.server_name,
                cx,
            ))
            .child(self.about_fields(cx))
    }

    fn new_server_footer(&self, _: &Chat, cx: &mut Context<Self>) -> Div {
        let unnamed = self.server_name.read(cx).value().trim().is_empty();
        let refused = self.problem(Rule::Name, &self.server_name, cx).is_some();
        h_flex()
            .w_full()
            .gap_2()
            .child(
                btn("cancel-server")
                    .flex_1()
                    .label("Cancelar")
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
                btn("create-server")
                    .flex_1()
                    .primary()
                    .label("Criar servidor")
                    .when(self.busy, |button| button.child(spinner()))
                    .inactive(self.busy || unnamed || refused || self.about_refused(cx))
                    .on_click(cx.listener(|this, _, window, cx| this.create_server(window, cx))),
            )
    }
}
