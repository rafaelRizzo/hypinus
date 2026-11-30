// In debug too: a console program opens a terminal window when not started from one.
#![windows_subsystem = "windows"]

mod actions;
mod call;
#[cfg(debug_assertions)]
mod demo;
#[cfg(windows)]
mod install;
mod media;
mod net;
mod notify;
mod session;
mod settings;
mod sounds;
mod state;
mod sync;
mod ui;
mod update;

use futures::{StreamExt, channel::mpsc};
use gpui_kit::{
    component::{
        TitleBar, WindowExt,
        input::{InputEvent, InputState, TextareaState},
        slider::{SliderEvent, SliderState},
    },
    *,
};
use net::Api;
use protocol::*;
pub use state::Chat;

/// How long a notice stays on screen.
const NOTICE_TIME: std::time::Duration = std::time::Duration::from_secs(5);

pub struct Hypinu {
    pub server: Entity<InputState>,
    pub username: Entity<InputState>,
    pub password: Entity<InputState>,
    pub invite: Entity<InputState>,
    pub composer: Entity<TextareaState>,
    /// Name of a new channel.
    pub channel_name: Entity<InputState>,
    pub rename_name: Entity<InputState>,
    pub announcement_text: Entity<InputState>,
    /// Title of a new topic or card.
    pub item_title: Entity<InputState>,
    /// Name of a column or tag, for admins.
    pub label_name: Entity<InputState>,
    pub edit_title: Entity<InputState>,
    pub edit_description: Entity<InputState>,
    pub search: Entity<InputState>,
    /// Volume of the calls, from 0 to 100.
    pub volume: Entity<SliderState>,
    /// Search inside the conversation on screen.
    pub channel_search: Entity<InputState>,
    pub company_name: Entity<InputState>,
    pub server_name: Entity<InputState>,
    pub server_rename: Entity<InputState>,
    pub server_description: Entity<InputState>,
    /// Markdown, several lines.
    pub server_rules: Entity<TextareaState>,
    /// Invite code to join one more company or server.
    pub join_code: Entity<InputState>,
    /// Addresses with a saved session, offered on the first screen.
    pub saved_servers: Vec<String>,
    /// What is looked for among the settings of the account.
    pub settings_search: Entity<InputState>,
    /// Section shown by the account dialog.
    pub account_tab: usize,
    /// The name to change to, in the account.
    pub new_username: Entity<InputState>,
    pub current_password: Entity<InputState>,
    pub new_password: Entity<InputState>,
    /// Username to deactivate or reactivate, for admins.
    pub member_name: Entity<InputState>,
    /// Username to add to a private channel.
    pub channel_member: Entity<InputState>,
    /// The menu of the sidebar that is open, if any.
    pub open_menu: Option<EntityId>,
    /// The login screen is creating an account from an invite.
    pub register: bool,
    /// The company being created also has its creator inside.
    pub join_new_company: bool,
    /// Reopening the saved session.
    pub restoring: bool,
    pub chat: Option<Chat>,
    pub notice: SharedString,
    /// The notice being timed out, and the timer that clears it.
    notice_timer: (SharedString, Option<Task<()>>),
    pub busy: bool,
    /// Tag of a newer release, once one is found.
    pub update: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl Hypinu {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Escreva uma mensagem (Shift+Enter quebra a linha)")
                .auto_grow(1, 8)
                .submit_on_enter(true)
        });
        let server_rules = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Regras de convivência (aceita Markdown)")
                .auto_grow(3, 8)
        });
        let mut input = |placeholder: &'static str, value: &'static str, masked: bool| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(value)
                    .masked(masked)
            })
        };
        let server = input(
            "https://chat.suaempresa.com.br",
            // Only development starts with an address: everyone else types their own.
            if cfg!(debug_assertions) {
                "http://127.0.0.1:3333"
            } else {
                ""
            },
            false,
        );
        let username = input("ex.: ana.silva", "", false);
        let password = input("Sua senha", "", true);
        let invite = input("Cole o código do convite", "", false);
        let channel_name = input("Nome do canal", "", false);
        let rename_name = input("Novo nome do canal", "", false);
        let announcement_text = input("Texto do comunicado", "", false);
        let item_title = input("Título (Enter para criar)", "", false);
        let label_name = input("Nome da coluna ou tag", "", false);
        let edit_title = input("Título", "", false);
        let edit_description = input("Descrição", "", false);
        let search = input("Buscar mensagens", "", false);
        let channel_search = input("Buscar nesta conversa", "", false);
        let company_name = input("ex.: Acme", "", false);
        let server_name = input("ex.: Financeiro", "", false);
        let server_rename = input("Novo nome do servidor", "", false);
        let server_description = input("Para que serve este servidor", "", false);
        let join_code = input("Cole o código do convite", "", false);
        let new_username = input("Novo nome", "", false);
        let current_password = input("Senha atual", "", true);
        let new_password = input("Nova senha", "", true);
        let member_name = input("Usuário a desativar ou reativar", "", false);
        let channel_member = input("Adicionar ao canal (usuário)", "", false);
        let settings_search = input("Buscar configuração", "", false);

        let preferences = settings::load();
        if let Some(address) = preferences.server {
            server.update(cx, |field, cx| field.set_value(address, window, cx));
        }

        let mut subscriptions = Vec::new();
        for field in [&server, &username, &password, &invite] {
            subscriptions.push(on_enter(field, window, cx, |this, window, cx| {
                this.sign_in(window, cx)
            }));
        }
        // Fields with a single action: Enter runs it.
        type Action = fn(&mut Hypinu, &mut Window, &mut Context<Hypinu>);
        let forms: [(_, Action); 11] = [
            (&edit_title, Hypinu::save_topic_fields),
            (&edit_description, Hypinu::save_topic_fields),
            (&channel_name, Hypinu::create_channel),
            (&company_name, Hypinu::create_company),
            (&join_code, Hypinu::join_with_code),
            (&server_name, Hypinu::create_server),
            (&server_rename, Hypinu::save_server),
            (&rename_name, Hypinu::save_channel),
            (&new_username, Hypinu::rename_me),
            (&current_password, Hypinu::change_password),
            (&new_password, Hypinu::change_password),
        ];
        for (field, action) in forms {
            subscriptions.push(on_enter(field, window, cx, action));
        }
        // What is on screen depends on what is typed in these.
        for field in [
            &username,
            &password,
            &channel_name,
            &rename_name,
            &announcement_text,
            &item_title,
            &label_name,
            &edit_title,
            &edit_description,
            &company_name,
            &server_name,
            &server_rename,
            &settings_search,
            &server_description,
            &new_username,
            &new_password,
        ] {
            subscriptions.push(cx.subscribe(field, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }));
        }
        subscriptions.push(cx.subscribe(&server_rules, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        }));
        // The composer never waits: sending is queued.
        subscriptions.push(cx.subscribe_in(
            &composer,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { shift: false, .. } => this.send(window, cx),
                InputEvent::Change => this.announce_typing(cx),
                _ => {}
            },
        ));
        subscriptions.push(on_enter(&item_title, window, cx, |this, window, cx| {
            this.create_topic(window, cx)
        }));
        subscriptions.push(on_enter(&channel_search, window, cx, |this, _, cx| {
            this.search_here(cx)
        }));
        subscriptions.push(on_enter(&search, window, cx, |this, _, cx| {
            this.run_search(cx)
        }));
        subscriptions.push(on_enter(&channel_member, window, cx, |this, window, cx| {
            this.add_channel_member(window, cx)
        }));
        #[cfg(windows)]
        let level = call::volume().unwrap_or(1.) * 100.;
        #[cfg(not(windows))]
        let level = 100.;
        let volume = cx.new(|_| SliderState::new().default_value(level));
        #[cfg(windows)]
        subscriptions.push(cx.subscribe(&volume, |this, _, event: &SliderEvent, cx| {
            let SliderEvent::Change(value) = event else {
                return;
            };
            if let Err(error) = call::set_volume(value.end() / 100.) {
                this.notice = format!("volume: {error}").into();
                cx.notify();
            }
        }));
        // Before the focused field sees Ctrl+V: a copied picture is an attachment
        // wherever in the conversation the focus is.
        let app = cx.entity().downgrade();
        subscriptions.push(cx.intercept_keystrokes(move |event, window, cx| {
            let key = &event.keystroke;
            let paste = key.key == "v" && key.modifiers.secondary(cx) && !key.modifiers.shift;
            let escape = key.key == "escape";
            // Closes the app and opens it again, from any screen. Not under the watch:
            // the new one would be out of its reach and lock the executable.
            if key.key == "r"
                && key.modifiers.secondary(cx)
                && !key.modifiers.shift
                && std::env::var_os("HYPINUS_WATCH").is_none()
            {
                cx.restart();
                cx.stop_propagation();
                return;
            }
            let taken = app
                .update(cx, |this, cx| {
                    if paste {
                        return this.paste_attachment(window, cx);
                    }
                    // The forward dialog, on top of the picture, closes first.
                    let viewing = this.chat.as_ref().is_some_and(|c| c.viewing.is_some());
                    let close = escape && viewing && !window.has_active_dialog(cx);
                    if close {
                        this.close_viewer(cx);
                    }
                    let full = this
                        .chat
                        .as_ref()
                        .and_then(|c| c.call.as_ref())
                        .is_some_and(|c| c.fullscreen);
                    if escape && !close && full {
                        this.toggle_fullscreen(window, cx);
                        return true;
                    }
                    close
                })
                .unwrap_or(false);
            if taken {
                cx.stop_propagation();
            }
        }));
        subscriptions.push(cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.mark_read(cx);
            }
        }));

        // One place makes every notice of the conversation screens go away.
        cx.observe_self(Self::expire_notice).detach();
        Self {
            saved_servers: preferences.servers,
            server,
            username,
            password,
            invite,
            composer,
            channel_name,
            rename_name,
            announcement_text,
            item_title,
            label_name,
            edit_title,
            edit_description,
            search,
            volume,
            channel_search,
            company_name,
            server_name,
            server_rename,
            join_code,
            server_description,
            server_rules,
            settings_search,
            account_tab: 0,
            new_username,
            current_password,
            new_password,
            member_name,
            channel_member,
            open_menu: None,
            register: false,
            join_new_company: true,
            restoring: false,
            chat: None,
            notice: SharedString::default(),
            notice_timer: Default::default(),
            busy: false,
            update: None,
            _subscriptions: subscriptions,
        }
    }

    fn expire_notice(&mut self, cx: &mut Context<Self>) {
        if self.notice == self.notice_timer.0 {
            return;
        }
        let shown = self.notice.clone();
        // Sign in errors stay until the next attempt.
        let timer = (!shown.is_empty() && self.chat.is_some()).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(NOTICE_TIME).await;
                let _ = this.update(cx, |this, cx| {
                    this.notice = SharedString::default();
                    cx.notify();
                });
            })
        });
        self.notice_timer = (shown, timer);
    }

    pub fn fail(&mut self, error: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.notice = error.into();
        cx.notify();
    }

    /// Runs a blocking request off the UI thread and applies its result.
    pub fn request<T: Send + 'static>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> Result<T, String> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.busy = true;
        self.notice = SharedString::default();
        cx.notify();
        let work = cx.background_spawn(async move { work() });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            // Fails only if the window is already gone.
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(value) => done(this, value, window, cx),
                    Err(error) => this.notice = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Like `request`, for actions that must not block the composer.
    pub fn background<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce(Api) -> Result<T, String> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        let Some(chat) = &self.chat else { return };
        let api = chat.api.clone();
        let work = cx.background_spawn(async move { work(api) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(value) => done(this, value, cx),
                    Err(error) => this.notice = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.chat.is_some() {
            return;
        }
        let url = match net::server_url(&self.server.read(cx).value()) {
            Ok(url) => url,
            Err(error) => return self.fail(error, cx),
        };
        let username = self.username.read(cx).value().trim().to_lowercase();
        let password = self.password.read(cx).value().to_string();
        let invite = self.invite.read(cx).value().trim().to_string();
        if self.register && invite.is_empty() {
            return self.fail("cole o convite", cx);
        }
        if username.is_empty() || password.is_empty() {
            return self.fail("informe usuário e senha", cx);
        }
        // Signing in accepts whatever was registered before: only new accounts are checked.
        if self.register
            && (ui::Rule::Username.problem(&username).is_some()
                || ui::Rule::Password.problem(&password).is_some())
        {
            return;
        }
        let work = move || {
            let mut api = Api::new(url);
            let member = api.authenticate(invite, username, password)?;
            Ok((api, member))
        };
        self.request(window, cx, work, |this, (api, member), window, cx| {
            for field in [&this.password, &this.invite] {
                field.update(cx, |field, cx| field.set_value("", window, cx));
            }
            this.remember_server(&api, cx);
            this.start(api, member, cx);
            this.composer
                .update(cx, |composer, cx| composer.focus(window, cx));
        });
    }

    fn start(&mut self, api: Api, member: Member, cx: &mut Context<Self>) {
        let (sender, mut receiver) = mpsc::unbounded();
        api.wear(settings::load().status);
        api.listen(sender);
        let events = cx.spawn(async move |this, cx| {
            while let Some(event) = receiver.next().await {
                if this.update(cx, |this, cx| this.apply(event, cx)).is_err() {
                    break;
                }
            }
        });
        self.chat = Some(Chat::new(api, member, events));
        self.load_workspace(cx);
    }

    /// Reopens the server of the previous run.
    fn restore_session(&mut self, cx: &mut Context<Self>) {
        let last = settings::load().server;
        if let Some(url) = last.filter(|url| self.saved_servers.contains(url)) {
            self.resume(url, cx);
        }
    }
}

fn on_enter<S: EventEmitter<InputEvent> + 'static>(
    field: &Entity<S>,
    window: &mut Window,
    cx: &mut Context<Hypinu>,
    action: fn(&mut Hypinu, &mut Window, &mut Context<Hypinu>),
) -> Subscription {
    cx.subscribe_in(
        field,
        window,
        move |this, _, event: &InputEvent, window, cx| {
            // Buttons are disabled while busy: Enter must not send twice either.
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) && !this.busy {
                action(this, window, cx);
            }
        },
    )
}

fn main() {
    #[cfg(windows)]
    if install::hand_over() {
        return;
    }
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            ui::theme::apply(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(1180.), px(760.)), cx)),
                window_min_size: Some(size(px(720.), px(600.))),
                // The app draws its own title bar (see `view.rs`), the title only
                // names the window in the taskbar.
                titlebar: Some(TitlebarOptions {
                    title: Some("Hypinus".into()),
                    ..TitleBar::title_bar_options()
                }),
                ..TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                let app = cx.new(|cx| {
                    let mut app = Hypinu::new(window, cx);
                    #[cfg(debug_assertions)]
                    if app.start_demo(window, cx) {
                        return app;
                    }
                    app.watch_updates(cx);
                    app.restore_session(cx);
                    app
                });
                // Signed out there is nothing to keep running, nor a way to the quit button.
                let signed = app.downgrade();
                window.on_window_should_close(cx, move |window, cx| {
                    let stay = signed
                        .upgrade()
                        .is_some_and(|app| app.read(cx).chat.is_some())
                        && settings::load().minimize_on_close;
                    if stay {
                        window.minimize_window();
                    }
                    !stay
                });
                app
            })
            .expect("failed to open window");
            cx.activate(true);
        });
}
