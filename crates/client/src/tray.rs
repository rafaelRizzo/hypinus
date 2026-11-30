//! The icon beside the clock: closing the window sends the app there.

use std::sync::Arc;

use futures::{StreamExt, channel::mpsc::unbounded};
use gpui_kit::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem},
};
use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{SW_HIDE, SW_SHOW, ShowWindow},
};

const OPEN: &str = "open";
const QUIT: &str = "quit";

/// Dropped with the app, which takes the icon away.
struct Tray(#[allow(dead_code)] TrayIcon);

impl Global for Tray {}

fn visible(window: &Window, visible: bool) {
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let command = if visible { SW_SHOW } else { SW_HIDE };
    // SAFETY: the handle of a window that is alive. The result only tells whether
    // it was visible before.
    let _ = unsafe { ShowWindow(HWND(handle.hwnd.get() as *mut _), command) };
}

pub fn hide(window: &Window) {
    visible(window, false);
}

/// Brings the window back from the tray, the taskbar or behind other programs.
pub fn show(cx: &mut App) {
    for window in cx.windows() {
        let _ = window.update(cx, |_, window, _| {
            visible(window, true);
            window.activate_window();
        });
    }
}

fn build() -> Result<TrayIcon, Box<dyn std::error::Error>> {
    let menu = Menu::with_items(&[
        &MenuItem::with_id(OPEN, "Abrir Hypinus", true, None),
        &MenuItem::with_id(QUIT, "Sair", true, None),
    ])?;
    Ok(TrayIconBuilder::new()
        // The icon of the executable (see `build.rs`).
        .with_icon(Icon::from_resource(1, None)?)
        .with_tooltip("Hypinus")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()?)
}

/// Must run on the thread of the windows, which delivers the clicks.
pub fn create(cx: &mut App) {
    let (sender, mut asked) = unbounded();
    let clicked = sender.clone();
    TrayIconEvent::set_event_handler(Some(move |event| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            let _ = clicked.unbounded_send(OPEN);
        }
    }));
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let chosen = if event.id == QUIT { QUIT } else { OPEN };
        let _ = sender.unbounded_send(chosen);
    })));
    match build() {
        Ok(icon) => cx.set_global(Tray(icon)),
        // Opening the app again still brings a hidden window back.
        Err(error) => eprintln!("bandeja: {error}"),
    }
    cx.spawn(async move |cx| {
        while let Some(chosen) = asked.next().await {
            cx.update(|cx| {
                if chosen == QUIT {
                    cx.quit();
                } else {
                    show(cx);
                }
            });
        }
    })
    .detach();
}
