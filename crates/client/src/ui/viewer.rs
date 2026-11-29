//! Pictures in the conversation: the thumbnail, its menu and the large view.

use gpui_kit::component::{
    WindowExt,
    menu::{ContextMenuExt, PopupMenu},
    skeleton::Skeleton,
};

use super::{motion::fade_in, prelude::*, sidebar::channel_label, widgets::menu_item};
use crate::media::fit;

const ZOOM_STEP: f32 = 0.25;
const MIN_ZOOM: f32 = 0.5;
const MAX_ZOOM: f32 = 4.;

/// Largest thumbnail in the conversation.
const THUMB_WIDTH: f32 = 420.;
const THUMB_HEIGHT: f32 = 320.;

type PictureAction = fn(&mut Hypinu, &Attachment, &mut Window, &mut Context<Hypinu>);

/// Label, icon and what it does: shared by the menu and the large view.
const ACTIONS: [(&str, &str, PictureAction); 3] = [
    ("Baixar", "download", |this, a, _, cx| {
        this.save_picture(a, cx)
    }),
    ("Copiar", "copy", |this, a, _, cx| this.copy_picture(a, cx)),
    ("Encaminhar", "forward", |this, a, window, cx| {
        this.open_forward(a.clone(), window, cx)
    }),
];

impl Hypinu {
    /// The picture itself, without its file name: click to enlarge.
    pub fn thumbnail(
        &self,
        chat: &Chat,
        attachment: &Attachment,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = attachment.id;
        let Some(path) = chat.images.get(&id) else {
            return Skeleton::new()
                .w(px(240.))
                .h(px(160.))
                .rounded_lg()
                .into_any_element();
        };
        let app = cx.entity();
        let target = attachment.clone();
        let menu_target = attachment.clone();
        let picture = div()
            .id(("picture", id as u64))
            .rounded_lg()
            .overflow_hidden()
            .border_1()
            .border_color(cx.theme().border)
            .cursor_pointer()
            .hover(|frame| frame.opacity(0.9))
            .child({
                let (width, height) = chat
                    .dimensions
                    .get(&id)
                    .map_or((320., 200.), |size| fit(*size, THUMB_WIDTH, THUMB_HEIGHT));
                img(path.clone()).w(px(width)).h(px(height)).rounded_lg()
            })
            .on_click(cx.listener(move |this, _, _, cx| this.open_viewer(target.clone(), cx)))
            .context_menu(move |mut menu: PopupMenu, _, _| {
                for (label, symbol, run) in ACTIONS {
                    let (app, attachment) = (app.clone(), menu_target.clone());
                    menu = menu.item(menu_item(label, symbol, false, false).on_click(
                        move |_, window, cx| {
                            app.update(cx, |this, cx| run(this, &attachment, window, cx))
                        },
                    ));
                }
                menu
            });
        h_flex().child(picture).into_any_element()
    }

    pub fn open_viewer(&mut self, attachment: Attachment, cx: &mut Context<Self>) {
        self.notice = SharedString::default();
        self.update_chat(cx, |chat| chat.viewing = Some((attachment, 1.)));
    }

    pub fn close_viewer(&mut self, cx: &mut Context<Self>) {
        self.notice = SharedString::default();
        self.update_chat(cx, |chat| chat.viewing = None);
    }

    fn zoom(&mut self, step: f32, cx: &mut Context<Self>) {
        self.update_chat(cx, |chat| {
            if let Some((_, zoom)) = &mut chat.viewing {
                *zoom = (*zoom + step).clamp(MIN_ZOOM, MAX_ZOOM);
            }
        });
    }

    /// The large view over the conversation: the picture, a close button and a
    /// floating bar with what can be done with it.
    pub fn viewer(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat.as_ref()?;
        let (attachment, zoom) = chat.viewing.as_ref()?;
        let (path, zoom) = (chat.images.get(&attachment.id)?.clone(), *zoom);
        let view = window.viewport_size();
        // Room left after the title bar, the margins and the floating bar.
        let (max_width, max_height) = (f32::from(view.width) - 96., f32::from(view.height) - 160.);
        let (width, height) = chat
            .dimensions
            .get(&attachment.id)
            .map_or((max_width, max_height), |size| {
                fit(*size, max_width, max_height)
            });
        let theme = cx.theme();
        let (line, surface, muted) = (theme.border, theme.popover, theme.muted_foreground);

        let picture = div()
            .id("viewer-picture")
            // Clicking the picture must not close the view.
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(img(path).w(px(width * zoom)).h(px(height * zoom)));
        let stage = div()
            .id("viewer-stage")
            .size_full()
            // Zoomed past the window, the picture can be scrolled around.
            .overflow_scroll()
            .child(
                div()
                    .id("viewer-backdrop")
                    .min_w_full()
                    .min_h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .pb(px(76.))
                    .child(picture)
                    .on_click(cx.listener(|this, _, _, cx| this.close_viewer(cx))),
            );

        let close = div().absolute().top(px(16.)).right(px(16.)).child(
            btn("viewer-close")
                .secondary()
                .size(px(40.))
                .rounded_full()
                .icon(icon("x"))
                .accessibility_label("Fechar")
                .tooltip("Fechar (Esc)")
                .on_click(cx.listener(|this, _, _, cx| this.close_viewer(cx))),
        );
        let round = |id: &'static str, symbol: &str, label: &'static str| {
            btn(id)
                .ghost()
                .size(px(40.))
                .rounded_full()
                .icon(icon(symbol))
                .accessibility_label(label)
                .tooltip(label)
        };
        let [save, copy, forward] = ACTIONS.map(|(label, symbol, run)| {
            let target = attachment.clone();
            let button = if label == "Encaminhar" {
                btn(label)
                    .primary()
                    .h(px(40.))
                    .rounded_full()
                    .px_4()
                    .label(label)
            } else {
                round(label, symbol, label)
            };
            button.on_click(cx.listener(move |this, _, window, cx| run(this, &target, window, cx)))
        });
        let bar = h_flex()
            .id("viewer-bar")
            .occlude()
            .gap_1()
            .p(px(6.))
            .items_center()
            .rounded_full()
            .border_1()
            .border_color(line)
            .bg(surface)
            .shadow_lg()
            .child(
                round("zoom-out", "minus", "Diminuir")
                    .on_click(cx.listener(|this, _, _, cx| this.zoom(-ZOOM_STEP, cx))),
            )
            .child(
                div()
                    .w(px(44.))
                    .text_center()
                    .text_xs()
                    .text_color(muted)
                    .child(format!("{:.0}%", zoom * 100.)),
            )
            .child(
                round("zoom-in", "plus", "Ampliar")
                    .on_click(cx.listener(|this, _, _, cx| this.zoom(ZOOM_STEP, cx))),
            )
            .child(div().w(px(1.)).h(px(24.)).mx(px(6.)).bg(line))
            .child(save)
            .child(copy)
            .child(forward);
        let notice = (!self.notice.is_empty()).then(|| {
            div()
                .px_3()
                .py_1()
                .rounded_full()
                .bg(surface)
                .text_xs()
                .child(self.notice.clone())
        });

        let layer = div()
            .absolute()
            .inset_0()
            // Nothing underneath reacts while the picture is open.
            .occlude()
            .bg(cx.theme().overlay)
            .child(stage)
            .child(close)
            .child(
                v_flex()
                    .absolute()
                    .bottom(px(20.))
                    .left_0()
                    .right_0()
                    .gap_2()
                    .items_center()
                    .children(notice)
                    .child(bar),
            );
        Some(fade_in("viewer", layer, cx))
    }
    /// Asks which channel receives a copy of the picture.
    pub fn open_forward(
        &mut self,
        attachment: Attachment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.update_chat(cx, |chat| chat.forwarding = Some(attachment));
        let (body, footer) = (Self::forward_body, Self::forward_footer);
        self.open_form("Encaminhar para", body, footer, window, cx);
    }

    fn forward_body(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let rows: Vec<_> = chat
            .channels
            .iter()
            .filter(|c| c.kind == ChannelKind::Chat)
            .map(|c| {
                let server = chat
                    .company()
                    .and_then(|company| company.servers.iter().find(|s| Some(s.id) == c.server_id));
                let name = match server {
                    Some(server) => format!("{}  {}", channel_label(c), server.name),
                    None => channel_label(c),
                };
                let id = c.id;
                btn(("forward-to", id as u64))
                    .ghost()
                    .w_full()
                    .label(name.clone())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        window.close_all_dialogs(cx);
                        let attachment = this.chat.as_ref().and_then(|c| c.forwarding.clone());
                        if let Some(attachment) = attachment {
                            this.forward_picture(&attachment, id, &name, cx)
                        }
                    }))
            })
            .collect();
        v_flex().pt_2().gap_1().children(rows)
    }

    fn forward_footer(&self, _: &Chat, _: &mut Context<Self>) -> Div {
        h_flex().w_full().child(
            btn("cancel-forward")
                .flex_1()
                .label("Cancelar")
                .on_click(|_, window, cx| window.close_dialog(cx)),
        )
    }
}
