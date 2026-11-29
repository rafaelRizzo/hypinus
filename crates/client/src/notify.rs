//! Operating system notifications.

use gpui_kit::{AppContext, Context};

pub fn send<T>(title: String, body: String, cx: &mut Context<T>) {
    // Off the UI thread: some platforms block while talking to the notification service.
    cx.background_spawn(async move {
        let result = notify_rust::Notification::new()
            .appname("Hypinus")
            .summary(&title)
            .body(&body)
            .show();
        if let Err(error) = result {
            eprintln!("notificação: {error}");
        }
    })
    .detach();
}
