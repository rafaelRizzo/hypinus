//! Placeholders shaped like what is about to arrive.

use gpui_kit::component::skeleton::Skeleton;

use super::prelude::*;

fn bar(width: f32, height: f32) -> Skeleton {
    Skeleton::new().w(px(width)).h(px(height)).rounded_md()
}

pub fn sidebar_skeleton() -> Div {
    let widths = [150., 110., 130., 90., 140.];
    v_flex()
        .gap_3()
        .p_2()
        .children(widths.map(|width| bar(width, 16.)))
}

pub fn messages_skeleton() -> Div {
    let widths = [360., 220., 440., 280., 320.];
    v_flex()
        .flex_1()
        .min_h_0()
        .justify_end()
        .gap_5()
        .children(widths.map(|width| {
            h_flex()
                .gap_3()
                .items_start()
                .child(bar(36., 36.).rounded_full())
                .child(
                    v_flex()
                        .gap_2()
                        .child(bar(120., 12.))
                        .child(bar(width, 16.)),
                )
        }))
}

/// Three columns of cards, or the rows of a forum.
pub fn board_skeleton(kanban: bool) -> Div {
    if kanban {
        h_flex()
            .flex_1()
            .items_start()
            .gap_3()
            .children([3, 2, 1].map(|cards| {
                v_flex()
                    .flex_1()
                    .gap_3()
                    .child(bar(90., 14.))
                    .children((0..cards).map(|_| Skeleton::new().h(px(72.)).rounded_md()))
            }))
    } else {
        v_flex()
            .flex_1()
            .gap_3()
            .children((0..4).map(|_| Skeleton::new().h(px(56.)).rounded_md()))
    }
}
