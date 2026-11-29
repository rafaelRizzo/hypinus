//! Entrances. Screens fade in and rise. GPUI cannot scale a whole element, so
//! dialogs, instead of zooming, rise, overshoot a little and settle.

use gpui_kit::component::ActiveTheme;
use std::{
    cell::OnceCell,
    time::{Duration, Instant},
};

use gpui_kit::*;

const ENTRANCE: Duration = Duration::from_millis(240);
const RISE: f32 = 12.;

/// Runs once each time `id` shows up after not being on screen.
fn entrance<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
    cx: &App,
    step: fn(E, f32) -> E,
) -> AnyElement {
    if cx.reduce_motion() {
        return element.into_any_element();
    }
    let animation = Animation::new(ENTRANCE).with_easing(ease_out_quint());
    element
        .with_animation(id, animation, step)
        .into_any_element()
}

/// A screen, or what takes its place: fades in while rising.
pub fn appear(id: impl Into<ElementId>, screen: Div, cx: &App) -> AnyElement {
    entrance(id, screen, cx, |screen, delta| {
        screen
            .opacity(delta)
            .relative()
            .top(px(RISE * (1. - delta)))
    })
}

/// How far past what it marks a ring starts. Whatever clips around it leaves this room.
pub const SETTLE_SPREAD: f32 = 5.;

/// A selection ring, closing in on what it marks. `ring` is absolute.
pub fn settle(id: impl Into<ElementId>, ring: Div, cx: &App) -> AnyElement {
    // Over the border of the slot, which absolute positions start inside of.
    fn around(ring: Div, spread: f32) -> Div {
        let out = px(-2. - spread);
        ring.top(out).left(out).right(out).bottom(out)
    }
    entrance(id, around(ring, 0.), cx, |ring, delta| {
        around(ring, SETTLE_SPREAD * (1. - delta)).opacity(delta)
    })
}

/// The ring of a focused field, closing in on its edge.
pub fn focus_ring(id: impl Into<ElementId>, cx: &App) -> AnyElement {
    fn around(ring: Div, spread: f32) -> Div {
        let out = px(-2. - spread);
        ring.top(out).left(out).right(out).bottom(out)
    }
    let theme = cx.theme();
    let ring = div()
        .absolute()
        .border_2()
        .rounded(theme.radius + px(2.))
        .border_color(theme.ring.opacity(0.5));
    entrance(id, around(ring, 0.), cx, |ring, delta| {
        around(ring, 3. * (1. - delta)).opacity(delta)
    })
}

/// For layers placed over the screen, which must not move.
pub fn fade_in(id: impl Into<ElementId>, layer: Div, cx: &App) -> AnyElement {
    entrance(id, layer, cx, |layer, delta| layer.opacity(delta))
}

const SECONDS: f32 = 0.4;
const TRAVEL: f32 = 24.;

/// Goes past 1 by about 10% before settling on it.
fn ease_out_back(t: f32) -> f32 {
    const PULL: f32 = 1.70158;
    let t = t - 1.;
    1. + (PULL + 1.) * t * t * t + PULL * t * t
}

/// Tallest the middle of a dialog can be, so title and footer stay in the window.
pub fn dialog_body_height(window: &Window) -> Pixels {
    // The title and footer bands, and a little air above and below.
    window.viewport_size().height - px(160.)
}

/// How far below its centered place a dialog is on this frame. The clock in `opened`
/// starts on the first one: building a dialog takes long enough to swallow the entrance.
pub fn elastic_offset(opened: &OnceCell<Instant>, window: &mut Window, cx: &App) -> Pixels {
    if cx.reduce_motion() {
        return px(0.);
    }
    let t = (opened.get_or_init(Instant::now).elapsed().as_secs_f32() / SECONDS).min(1.);
    if t < 1. {
        window.on_next_frame(|window, _| window.refresh());
    }
    px(TRAVEL * (1. - ease_out_back(t)))
}

#[cfg(test)]
mod tests {
    use super::ease_out_back;

    #[test]
    fn overshoots_and_settles() {
        assert!(ease_out_back(0.).abs() < 1e-5);
        assert!(ease_out_back(0.7) > 1.);
        assert!((ease_out_back(1.) - 1.).abs() < 1e-5);
    }
}
