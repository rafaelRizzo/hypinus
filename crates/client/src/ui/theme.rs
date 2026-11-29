//! Dark first, with a light mode, on Tailwind's `neutral` scale. No brand accent yet.

use std::time::Duration;

use gpui_kit::{
    component::{Theme, ThemeMode, tooltip::TooltipDefaults},
    *,
};

use crate::{Hypinu, settings};

struct Palette {
    background: u32,
    text: u32,
    line: u32,
    /// Floating panels of the main screen, a step above the background.
    panel: u32,
    /// Cards, blocks and the bands of dialogs.
    surface: u32,
    dim: u32,
    popover: u32,
    ring: u32,
    primary: [u32; 3],
    on_primary: u32,
    secondary: [u32; 2],
    /// Under the mouse.
    accent: u32,
    /// Chosen: the same shade the mouse leaves, so both read alike.
    chosen: u32,
    sidebar_text: u32,
    /// Failures and destructive actions only.
    danger: u32,
    overlay: f32,
}

const DARK: Palette = Palette {
    background: 0x0A0A0A,
    panel: 0x111111,
    text: 0xF5F5F5,
    line: 0x262626,
    surface: 0x171717,
    dim: 0xA3A3A3,
    popover: 0x262626,
    ring: 0xA3A3A3,
    primary: [0xF5F5F5, 0xE5E5E5, 0xD4D4D4],
    on_primary: 0x0A0A0A,
    secondary: [0x262626, 0x404040],
    accent: 0x404040,
    // Ghost hover is the accent at half strength on dark: this is that shade.
    chosen: 0x252525,
    sidebar_text: 0xD4D4D4,
    danger: 0xF87171,
    overlay: 0.55,
};

const LIGHT: Palette = Palette {
    background: 0xFFFFFF,
    panel: 0xFAFAFA,
    text: 0x171717,
    line: 0xE5E5E5,
    surface: 0xF5F5F5,
    dim: 0x737373,
    popover: 0xFFFFFF,
    ring: 0xA3A3A3,
    primary: [0x171717, 0x262626, 0x404040],
    on_primary: 0xFAFAFA,
    secondary: [0xF0F0F0, 0xF2F2F2],
    accent: 0xF2F2F2,
    chosen: 0xF2F2F2,
    sidebar_text: 0x404040,
    danger: 0xDC2626,
    overlay: 0.35,
};

fn color(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn apply(cx: &mut App) {
    TooltipDefaults::new()
        .with_show_delay(Duration::from_millis(150))
        .install(cx);
    let (mode, palette) = if settings::load().light {
        (ThemeMode::Light, &LIGHT)
    } else {
        (ThemeMode::Dark, &DARK)
    };
    // Loading a mode replaces every color, so the overrides come in a second step.
    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| {
        let text = color(palette.text);
        let line = color(palette.line);
        let background = color(palette.background);
        let [primary, primary_hover, primary_active] = palette.primary.map(color);
        let on_primary = color(palette.on_primary);
        let [secondary, secondary_hover] = palette.secondary.map(color);

        theme.radius = px(6.);
        // The base of every size in rem: the library default of 16 reads large here.
        theme.font_size = px(15.);

        theme.background = background;
        theme.foreground = text;
        theme.border = line;
        theme.input = line;
        theme.muted = color(palette.surface);
        theme.muted_foreground = color(palette.dim);
        // GPUI has no backdrop blur: a plain dim separates dialogs from the app.
        theme.overlay = hsla(0., 0., 0., palette.overlay);
        theme.popover = color(palette.popover);
        theme.popover_foreground = text;
        theme.caret = text;
        theme.ring = color(palette.ring);
        // `widgets::glow` draws the ring, animated.
        theme.focus_ring = false;

        theme.primary = primary;
        theme.primary_hover = primary_hover;
        theme.primary_active = primary_active;
        theme.primary_foreground = on_primary;
        theme.button_primary = primary;
        theme.button_primary_hover = primary_hover;
        theme.button_primary_active = primary_active;
        theme.button_primary_foreground = on_primary;

        theme.secondary = secondary;
        theme.secondary_hover = secondary_hover;
        theme.secondary_active = color(palette.chosen);
        theme.secondary_foreground = text;
        theme.accent = color(palette.accent);
        theme.accent_foreground = text;

        theme.title_bar = background;
        theme.title_bar_border = line;

        theme.sidebar = color(palette.panel);
        theme.sidebar_foreground = color(palette.sidebar_text);
        theme.sidebar_border = line;

        theme.danger = color(palette.danger);
        theme.danger_foreground = background;
    });
}

impl Hypinu {
    /// Changes the theme and remembers the choice on this computer.
    pub fn set_theme(&mut self, light: bool, cx: &mut Context<Self>) {
        self.save_preference(cx, |saved| saved.light = light);
        apply(cx);
        cx.refresh_windows();
    }
}
