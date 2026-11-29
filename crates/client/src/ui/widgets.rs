//! Behaviour shared by several screens.

use std::{
    cell::OnceCell,
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, RwLock},
};

use gpui_kit::component::{
    WindowExt, button::ButtonCustomVariant, dialog::DialogEntrance, menu::PopupMenuItem,
    spinner::Spinner,
};

use super::{
    motion::{elastic_offset, focus_ring},
    prelude::*,
};

/// Space around and between the floating panels.
pub const GAP: f32 = 10.;

/// Height of the top of the sidebar and of the channel, so their lines meet.
pub const HEADER_HEIGHT: f32 = 56.;

/// What a destructive action asks before running.
#[derive(Clone)]
pub struct Warning {
    pub title: String,
    /// What is lost and what is kept.
    pub detail: &'static str,
    /// The verb on the confirm button.
    pub verb: &'static str,
}

impl Hypinu {
    /// Changes the signed in state and redraws.
    pub fn update_chat(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Chat)) {
        if let Some(chat) = &mut self.chat {
            change(chat);
        }
        cx.notify();
    }

    /// Every destructive action goes through here: nothing runs until confirmed.
    pub fn confirm(
        &mut self,
        warning: Warning,
        window: &mut Window,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let app = cx.entity();
        let action = Rc::new(action);
        let opened = OnceCell::new();
        window.open_alert_dialog(cx, move |alert, window, cx| {
            let (app, action) = (app.clone(), action.clone());
            let run = Rc::new(move |window: &mut Window, cx: &mut App| {
                app.update(cx, |this, cx| action(this, window, cx));
            });
            let clicked = run.clone();
            // The footer of every dialog: two buttons of equal width.
            let buttons = h_flex()
                .w_full()
                .gap_2()
                .child(
                    btn("cancel-action")
                        .flex_1()
                        .label("Cancelar")
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                )
                .child(
                    btn("confirm-action")
                        .flex_1()
                        .danger()
                        .label(warning.verb)
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            clicked(window, cx);
                        }),
                );
            alert
                .entrance(DialogEntrance::Fade)
                .centered()
                .top(elastic_offset(&opened, window, cx))
                .title(warning.title.clone())
                .description(warning.detail)
                .footer(buttons)
                // Enter still confirms.
                .on_ok(move |_, window, cx| {
                    run(window, cx);
                    true
                })
        });
    }

    /// A labeled red button that asks for confirmation before running `action`.
    pub fn danger_button(
        &self,
        id: impl Into<ElementId>,
        symbol: &str,
        label: &'static str,
        warning: Warning,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + Clone + 'static,
    ) -> Button {
        btn(id)
            .danger()
            .icon(icon(symbol))
            .label(label)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.confirm(warning.clone(), window, cx, action.clone());
            }))
    }

    /// An icon button that asks for confirmation before running `action`.
    pub fn confirm_button(
        &self,
        id: impl Into<ElementId>,
        symbol: &str,
        label: &'static str,
        warning: Warning,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + Clone + 'static,
    ) -> Button {
        danger_icon(id, symbol, label, cx).on_click(cx.listener(move |this, _, window, cx| {
            this.confirm(warning.clone(), window, cx, action.clone());
        }))
    }
}

/// A text field whose ring is animated when it takes the focus.
#[derive(IntoElement)]
pub struct Glow<S: Focusable + 'static> {
    state: Entity<S>,
    field: AnyElement,
}

pub fn glow<S: Focusable + 'static>(state: &Entity<S>, field: impl IntoElement) -> Glow<S> {
    Glow {
        state: state.clone(),
        field: field.into_any_element(),
    }
}

impl<S: Focusable + 'static> RenderOnce for Glow<S> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focused = self.state.read(cx).focus_handle(cx).is_focused(window);
        let id = ("focus-ring", self.state.entity_id());
        div()
            .relative()
            .w_full()
            .min_w_0()
            .child(self.field)
            .children(focused.then(|| focus_ring(id, cx)))
    }
}

/// Turns at a constant speed: the library default speeds up and slows down.
pub fn spinner() -> Spinner {
    Spinner::new().ease(|delta| delta)
}

/// The mark of the app: the same spiral as the icon of the executable.
pub fn brand_mark(size: f32) -> Img {
    svg_picture(include_str!("../../assets/hypinu.svg"), size)
}

/// Filled and golden: marks the owner.
pub fn crown(size: f32) -> Img {
    svg_picture(include_str!("../../assets/crown.svg"), size)
}

/// A drawing that keeps its own colors, which an icon would not. Rasterized for the
/// size it is shown at: scaling a larger picture down leaves jagged edges.
fn svg_picture(svg: &str, size: f32) -> Img {
    let sized = svg.replacen(
        "<svg ",
        &format!("<svg width=\"{size}\" height=\"{size}\" "),
        1,
    );
    let picture = Image::from_bytes(ImageFormat::Svg, sized.into_bytes());
    img(Arc::new(picture)).size(px(size))
}

/// Local copies of the pictures members chose, by username. Global because every
/// avatar of the app needs it, deep inside the screens.
static PICTURES: RwLock<Option<HashMap<String, PathBuf>>> = RwLock::new(None);

pub fn set_pictures(pictures: HashMap<String, PathBuf>) {
    *PICTURES.write().unwrap_or_else(|e| e.into_inner()) = Some(pictures);
}

fn picture_of(name: &str) -> Option<PathBuf> {
    let pictures = PICTURES.read().unwrap_or_else(|e| e.into_inner());
    pictures.as_ref()?.get(name).cloned()
}

/// A round initial, colored by the name so that people are told apart at a glance.
pub fn avatar(name: &str, size: f32) -> Div {
    if let Some(path) = picture_of(name) {
        let picture = img(path)
            .size(px(size))
            .rounded_full()
            .object_fit(ObjectFit::Cover);
        return div().size(px(size)).flex_shrink_0().child(picture);
    }
    let hue = name
        .bytes()
        .fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)))
        % 360;
    let initial: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
    div()
        .size(px(size))
        .flex_shrink_0()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(hsla(hue as f32 / 360., 0.5, 0.45, 1.))
        .text_color(white())
        .text_size(px(size * 0.45))
        .font_weight(FontWeight::BOLD)
        .child(initial)
}

/// An icon only button that stays red, with a red tint under the pointer.
pub fn danger_icon(id: impl Into<ElementId>, name: &str, label: &'static str, cx: &App) -> Button {
    let red = cx.theme().danger;
    let style = ButtonCustomVariant::new(cx)
        .foreground(red)
        .hover(red.opacity(0.18))
        .active(red.opacity(0.28));
    icon_button(id, name, label).custom(style)
}

/// A bundled Lucide icon by file name.
pub fn icon(name: &str) -> Icon {
    Icon::default().path(format!("icons/{name}.svg"))
}

/// A compact icon only button. The label is its tooltip and accessible name.
pub fn icon_button(id: impl Into<ElementId>, name: &str, label: &'static str) -> Button {
    btn(id)
        .xsmall()
        .ghost()
        .icon(icon(name))
        .tooltip(label)
        .accessibility_label(label)
}

/// Every button of the app: the hand shows that it takes a click.
pub fn btn(id: impl Into<ElementId>) -> Button {
    Button::new(id).cursor_pointer()
}

pub trait Inactive: Sized {
    /// `disabled`, giving the hand back to the arrow.
    fn inactive(self, off: bool) -> Self;
}

impl Inactive for Button {
    fn inactive(self, off: bool) -> Self {
        self.disabled(off)
            .when(off, |button| button.cursor_default())
    }
}

/// A line of a menu. The library leaves 4 px between icon and text: too tight.
pub fn menu_item(
    label: impl Into<SharedString>,
    symbol: &'static str,
    destructive: bool,
    checked: bool,
) -> PopupMenuItem {
    let label = label.into();
    PopupMenuItem::element(move |_, cx| {
        h_flex()
            .w_full()
            .gap_2()
            .items_center()
            .cursor_pointer()
            .when(destructive, |row| row.text_color(cx.theme().danger))
            .child(icon(symbol).size_4())
            .child(div().flex_1().child(label.clone()))
            .children(checked.then(|| icon("check").size_4()))
    })
}

/// The mark of a status: shape and color. `None` is offline, which is also how
/// invisible looks to others.
pub fn status_dot(status: Option<Status>, size: f32) -> Img {
    let drawing = match status {
        Some(Status::Online) => include_str!("../../assets/status-online.svg"),
        Some(Status::Away) => include_str!("../../assets/status-away.svg"),
        Some(Status::Dnd) => include_str!("../../assets/status-dnd.svg"),
        Some(Status::Invisible) | None => include_str!("../../assets/status-offline.svg"),
    };
    svg_picture(drawing, size)
}

/// One of the floating blocks of the main screen.
pub fn panel(cx: &App) -> Div {
    v_flex()
        .h_full()
        .min_h_0()
        .overflow_hidden()
        .rounded(px(12.))
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().sidebar)
}
