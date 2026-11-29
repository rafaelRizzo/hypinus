//! The installations this computer signed in to. One is open at a time, and each
//! keeps its own session, so going from one to another asks for no password.

use gpui_kit::{component::WindowExt, *};

use crate::{Hypinu, net::Api, session};

impl Hypinu {
    /// Keeps the session of a successful sign in.
    pub fn remember_server(&mut self, api: &Api, cx: &mut Context<Self>) {
        session::save(&api.saved());
        let url = api.base().to_string();
        if !self.saved_servers.contains(&url) {
            self.saved_servers.push(url.clone());
        }
        let servers = self.saved_servers.clone();
        self.save_preference(cx, |saved| {
            saved.servers = servers;
            saved.server = Some(url);
        });
    }

    /// Enters a server with its saved session.
    pub fn open_server(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.chat.is_some() {
            return;
        }
        // Left in the form in case the session no longer works.
        self.server
            .update(cx, |field, cx| field.set_value(url.clone(), window, cx));
        self.resume(url, cx);
    }

    pub fn resume(&mut self, url: String, cx: &mut Context<Self>) {
        let Some(saved) = session::load(&url) else {
            return self.fail("entre com usuário e senha", cx);
        };
        self.busy = true;
        self.restoring = true;
        self.notice = SharedString::default();
        cx.notify();
        let work = cx.background_spawn(async move { Api::resume(saved.url, saved.token) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.restoring = false;
                match result {
                    Ok((api, member)) => {
                        this.save_preference(cx, |saved| saved.server = Some(url));
                        this.start(api, member, cx);
                    }
                    // Kept for the next try: the server may only be unreachable.
                    Err(error) => this.notice = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Back to the first screen to pick another server. The session stays saved.
    pub fn switch_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The account dialog would stay over the login screen.
        window.defer(cx, |window, cx| window.close_all_dialogs(cx));
        self.chat = None;
        self.register = false;
        self.notice = SharedString::default();
        // What was being typed belongs to the server left behind.
        self.composer
            .update(cx, |field, cx| field.set_value("", window, cx));
        for field in [&self.server, &self.username] {
            field.update(cx, |field, cx| field.set_value("", window, cx));
        }
        cx.notify();
    }

    /// Ends the session of a server and takes it off the list.
    pub fn forget_server(&mut self, url: &str, cx: &mut Context<Self>) {
        if let Some(saved) = session::load(url) {
            // Best effort: the local session is gone either way.
            cx.background_spawn(async move {
                if let Ok((api, _)) = Api::resume(saved.url, saved.token) {
                    let _ = api.post::<()>("logout", ());
                }
            })
            .detach();
        }
        self.drop_server(url, cx);
    }

    pub fn drop_server(&mut self, url: &str, cx: &mut Context<Self>) {
        session::forget(url);
        self.saved_servers.retain(|saved| saved != url);
        let servers = self.saved_servers.clone();
        self.save_preference(cx, |saved| {
            saved.servers = servers;
            saved.server = saved.server.take().filter(|last| last != url);
        });
        cx.notify();
    }
}
