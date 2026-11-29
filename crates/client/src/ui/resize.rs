//! Side panels the member can widen: drag the edge, double click to go back to the
//! default. The widths are remembered on this computer.

use super::{prelude::*, widgets::GAP};

/// What is left for the conversation when a panel is dragged wide.
const CONTENT_MIN: f32 = 360.;

#[derive(Clone, Copy, PartialEq)]
pub enum Panel {
    Sidebar,
    Members,
}

impl Panel {
    /// Smallest and largest width.
    fn limits(self) -> (f32, f32) {
        match self {
            Panel::Sidebar => (240., 460.),
            Panel::Members => (180., 420.),
        }
    }

    pub const fn default_width(self) -> f32 {
        match self {
            Panel::Sidebar => 300.,
            Panel::Members => 240.,
        }
    }
}

/// What travels with the pointer while an edge is dragged.
pub struct ResizeDrag(pub Panel);

/// The grip on the inner edge of a panel, which must be `relative`.
pub fn resize_handle(panel: Panel, cx: &mut Context<Hypinu>) -> Stateful<Div> {
    let hover = cx.theme().primary.opacity(0.4);
    div()
        .id(("resize", panel as usize))
        .absolute()
        .top_0()
        .bottom_0()
        .w(px(5.))
        .map(|grip| match panel {
            Panel::Sidebar => grip.right_0(),
            Panel::Members => grip.left_0(),
        })
        .cursor_col_resize()
        .hover(move |style| style.bg(hover))
        .on_drag(ResizeDrag(panel), |_, _, _, cx| cx.new(|_| Empty))
        .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
            if event.click_count() == 2 {
                this.set_width(panel, panel.default_width(), cx);
                this.save_widths(cx);
            }
        }))
}

impl Hypinu {
    /// The pointer is at `x` while dragging the edge of `panel`.
    pub fn drag_panel(&mut self, panel: Panel, x: f32, window: f32, cx: &mut Context<Self>) {
        let Some(chat) = &self.chat else { return };
        let (width, other) = match panel {
            Panel::Sidebar => (
                x - GAP,
                if chat.members_open {
                    chat.members_width
                } else {
                    0.
                },
            ),
            Panel::Members => (window - x - GAP, chat.sidebar_width),
        };
        let (min, max) = panel.limits();
        let max = max.min(window - other - CONTENT_MIN).max(min);
        self.set_width(panel, width.clamp(min, max), cx);
    }

    fn set_width(&mut self, panel: Panel, width: f32, cx: &mut Context<Self>) {
        self.update_chat(cx, |chat| match panel {
            Panel::Sidebar => chat.sidebar_width = width,
            Panel::Members => chat.members_width = width,
        });
    }

    /// Once, when the edge is let go: not on every movement.
    pub fn save_widths(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &self.chat else { return };
        let (sidebar, members) = (chat.sidebar_width, chat.members_width);
        self.save_preference(cx, |saved| {
            saved.sidebar_width = sidebar;
            saved.members_width = members;
        });
    }
}
