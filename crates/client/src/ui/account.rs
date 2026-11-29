//! "Minha conta": sections on the left, their settings on the right and a search that
//! looks through all of them.

use super::validate::Rule;
use super::widgets::glow;
use std::cell::OnceCell;

use gpui_kit::component::{
    WindowExt,
    dialog::DialogEntrance,
    menu::{DropdownMenu, PopupMenu, PopupMenuItem},
    switch::Switch,
};

use super::{
    dialog::select_button,
    motion::{appear, dialog_body_height, elastic_offset},
    prelude::*,
    sidebar::person,
};
use crate::{
    actions::status::status_name,
    settings::{self, Device},
};

const WIDTH: f32 = 880.;
const HEIGHT: f32 = 500.;
const SIDEBAR_WIDTH: f32 = 220.;
const CONTROL_WIDTH: f32 = 260.;

/// In the order of the sidebar. The first group is about the account itself.
const SECTIONS: [&str; 6] = [
    "Perfil",
    "Senha",
    "Voz e áudio",
    "Downloads",
    "Aparência",
    "Janela",
];
const PROFILE: usize = 0;
const PASSWORD: usize = 1;
const AUDIO: usize = 2;
const DOWNLOADS: usize = 3;
const APPEARANCE: usize = 4;
const WINDOW: usize = 5;

/// One line of the dialog: what it is on the left, the control on the right.
struct Setting {
    section: usize,
    title: &'static str,
    detail: String,
    control: AnyElement,
}

impl Setting {
    fn new(
        section: usize,
        title: &'static str,
        detail: impl Into<String>,
        control: impl IntoElement,
    ) -> Self {
        Self {
            section,
            title,
            detail: detail.into(),
            control: control.into_any_element(),
        }
    }

    /// `query` is already lowercase.
    fn matches(&self, query: &str) -> bool {
        [SECTIONS[self.section], self.title, &self.detail]
            .iter()
            .any(|text| text.to_lowercase().contains(query))
    }
}

impl Hypinu {
    pub fn open_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load_audio_devices(cx);
        self.account_tab = PROFILE;
        if let Some(chat) = &self.chat {
            let name = chat.member.username.clone();
            self.new_username
                .update(cx, |field, cx| field.set_value(name, window, cx));
        }
        self.notice = SharedString::default();
        self.settings_search
            .update(cx, |field, cx| field.set_value("", window, cx));
        let app = cx.entity();
        let opened = OnceCell::new();
        window.open_dialog(cx, move |dialog, window, cx| {
            let height = px(HEIGHT).min(dialog_body_height(window));
            // Built outside the app's own render, so updating it here is safe.
            let (header, body) = app.update(cx, |this, cx| {
                let header = this.account_header(cx);
                let body = this.chat.as_ref().map(|chat| this.account_body(chat, cx));
                (header, body)
            });
            dialog
                .entrance(DialogEntrance::Fade)
                .centered()
                .top(elastic_offset(&opened, window, cx))
                .p_0()
                .title(header)
                .w(px(WIDTH))
                .child(div().h(height).children(body))
        });
    }

    fn account_header(&self, cx: &mut Context<Self>) -> Div {
        h_flex()
            .w_full()
            .pl_4()
            // Room for the close button of the dialog.
            .pr_12()
            .py_2()
            .items_center()
            .bg(cx.theme().muted)
            .rounded_tl(cx.theme().radius_lg)
            .rounded_tr(cx.theme().radius_lg)
            .border_b_1()
            .border_color(cx.theme().border)
            .child(div().flex_1().child("Minha conta"))
            .child(
                div().w(px(CONTROL_WIDTH)).child(glow(
                    &self.settings_search,
                    Input::new(&self.settings_search)
                        .prefix(icon("search").size_4())
                        .aria_label("Buscar configuração"),
                )),
            )
    }

    fn account_body(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let query = self.settings_search.read(cx).value().trim().to_lowercase();
        let current = self.account_tab;
        let searching = !query.is_empty();
        let shown: Vec<_> = self
            .account_settings(chat, cx)
            .into_iter()
            .filter(|setting| {
                if searching {
                    setting.matches(&query)
                } else {
                    setting.section == current
                }
            })
            .collect();

        let mut content = v_flex().w_full().px_6().py_4();
        if !self.notice.is_empty() {
            content = content.child(
                div()
                    .p_3()
                    .mb_3()
                    .rounded_md()
                    .bg(cx.theme().muted)
                    .text_sm()
                    .child(self.notice.clone()),
            );
        }
        if shown.is_empty() {
            content = content.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("Nenhuma configuração com esse nome."),
            );
        }
        let mut heading = None;
        for setting in shown {
            if heading != Some(setting.section) {
                heading = Some(setting.section);
                content = content.child(
                    div()
                        .pt_2()
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .child(SECTIONS[setting.section]),
                );
            }
            content = content.child(
                h_flex()
                    .gap_4()
                    .py_3()
                    .items_center()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(setting.title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .truncate()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(setting.detail),
                            ),
                    )
                    .child(setting.control),
            );
        }
        // A search replays the entrance only when it starts, not at every letter.
        let place = (
            "account-section",
            if searching { SECTIONS.len() } else { current },
        );
        let content = appear(place, content, cx);

        h_flex()
            .size_full()
            .items_stretch()
            .child(self.account_sidebar(chat, searching, cx))
            .child(
                div()
                    .id("account-content")
                    .flex_1()
                    .min_w_0()
                    .overflow_y_scroll()
                    .child(content),
            )
    }

    fn account_sidebar(&self, chat: &Chat, searching: bool, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let caption = |text: &'static str| {
            div()
                .px_2()
                .pt_3()
                .pb_1()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(muted)
                .child(text)
        };
        let entries: Vec<_> = SECTIONS
            .iter()
            .enumerate()
            .map(|(section, label)| {
                btn(("account-nav", section))
                    .ghost()
                    .w_full()
                    .selected(!searching && section == self.account_tab)
                    // A full width child keeps the name on the left.
                    .child(div().w_full().child(*label))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.account_tab = section;
                        this.notice = SharedString::default();
                        this.settings_search
                            .update(cx, |field, cx| field.set_value("", window, cx));
                        cx.notify();
                    }))
            })
            .collect();
        let mut entries = entries.into_iter();
        let who = h_flex()
            .gap_3()
            .items_center()
            .px_2()
            .pb_1()
            .child(person(
                &chat.member.username,
                chat.status_of(&chat.member.username),
                36.,
                cx,
            ))
            .child(
                v_flex()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(chat.member.username.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(status_name(chat.status)),
                    ),
            );
        let switch = btn("switch-server")
            .w_full()
            .icon(icon("arrow-left-right"))
            .label("Trocar de servidor")
            .on_click(cx.listener(|this, _, window, cx| this.switch_server(window, cx)));
        let sign_out = btn("sign-out")
            .danger()
            .w_full()
            .icon(icon("log-out"))
            .label("Sair da conta")
            .on_click(cx.listener(|this, _, window, cx| this.ask_sign_out(window, cx)));
        v_flex()
            .w(px(SIDEBAR_WIDTH))
            .flex_shrink_0()
            .p_2()
            .pt_3()
            .gap(px(2.))
            .border_r_1()
            .border_color(cx.theme().border)
            .child(who)
            .child(caption("CONTA"))
            .children(entries.next())
            .children(entries.next())
            .child(caption("APLICATIVO"))
            .children(entries)
            .child(div().flex_1())
            .child(switch)
            .child(sign_out)
    }

    /// Every setting there is: the sidebar and the search pick from these.
    fn account_settings(&self, chat: &Chat, cx: &mut Context<Self>) -> Vec<Setting> {
        let saved = settings::load();
        let field = |state: &Entity<InputState>| {
            div()
                .w(px(CONTROL_WIDTH))
                .child(glow(state, Input::new(state)))
        };

        let change = self
            .action(
                "change-password",
                "key-round",
                "Trocar senha",
                cx,
                Self::change_password,
            )
            .primary()
            .w(px(CONTROL_WIDTH));

        let sounds = Switch::new("sounds")
            .cursor_pointer()
            .checked(chat.sounds)
            .on_click(cx.listener(|this, on: &bool, _, cx| this.set_sounds(*on, cx)));

        let reset = saved.download_dir.is_some().then(|| {
            btn("default-folder")
                .label("Usar padrão")
                .on_click(cx.listener(|this, _, _, cx| this.set_download_folder(None, cx)))
        });
        let folder = h_flex().gap_2().children(reset).child(
            btn("download-folder")
                .icon(icon("folder-open"))
                .label("Escolher pasta")
                .on_click(cx.listener(|this, _, _, cx| this.choose_download_folder(cx))),
        );
        let ask = Switch::new("ask-where")
            .cursor_pointer()
            .checked(saved.ask_where)
            .on_click(cx.listener(|this, on: &bool, _, cx| this.set_ask_where(*on, cx)));

        let minimize = Switch::new("minimize-on-close")
            .cursor_pointer()
            .checked(saved.minimize_on_close)
            .on_click(cx.listener(|this, on: &bool, _, cx| this.set_minimize_on_close(*on, cx)));
        // With the switch on, the close button of the window no longer quits.
        let quit = btn("quit")
            .w(px(CONTROL_WIDTH))
            .icon(icon("power"))
            .label("Fechar o app")
            .on_click(|_, _, cx| cx.quit());

        let dark = cx.theme().mode.is_dark();
        let theme = |id: &'static str, symbol: &str, label: &'static str, light: bool| {
            btn(id)
                .flex_1()
                .icon(icon(symbol))
                .label(label)
                .when(light != dark, |button| button.primary())
                .on_click(cx.listener(move |this, _, _, cx| this.set_theme(light, cx)))
        };
        let themes = h_flex()
            .w(px(CONTROL_WIDTH))
            .gap_2()
            .child(theme("theme-dark", "moon", "Escuro", false))
            .child(theme("theme-light", "sun", "Claro", true));

        let photo = h_flex()
            .w(px(CONTROL_WIDTH))
            .gap_2()
            .child(
                btn("change-avatar")
                    .flex_1()
                    .icon(icon("image-plus"))
                    .label("Trocar foto")
                    .on_click(cx.listener(|this, _, _, cx| this.choose_avatar(cx))),
            )
            .child(self.confirm_button(
                "remove-avatar",
                "trash",
                "Remover foto",
                Warning {
                    title: "Remover a sua foto?".into(),
                    detail: "Você volta a aparecer com a inicial do nome.",
                    verb: "Remover",
                },
                cx,
                |this, _, cx| this.remove_avatar(cx),
            ));

        let name = h_flex()
            .w(px(CONTROL_WIDTH))
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .child(glow(&self.new_username, Input::new(&self.new_username))),
            )
            .child(self.action("rename-me", "check", "Salvar", cx, Self::rename_me));

        let name = self.checked(Rule::Username, name, &self.new_username, cx);

        vec![
            Setting::new(
                PROFILE,
                "Nome de usuário",
                "É também o que você usa para entrar",
                name,
            ),
            Setting::new(PROFILE, "Foto", "PNG, JPEG, GIF ou WebP, até 2 MB", photo),
            Setting::new(
                PASSWORD,
                "Senha atual",
                "Confirma que é você",
                field(&self.current_password),
            ),
            Setting::new(
                PASSWORD,
                "Nova senha",
                "A que passa a valer",
                self.checked(
                    Rule::Password,
                    field(&self.new_password),
                    &self.new_password,
                    cx,
                ),
            ),
            Setting::new(PASSWORD, "Trocar senha", "Aplica a nova senha", change),
            Setting::new(
                AUDIO,
                "Microfone",
                "Usado nas salas e nas mensagens de voz",
                self.device_picker(chat, true, cx),
            ),
            Setting::new(
                AUDIO,
                "Saída de som",
                "Onde você ouve as pessoas",
                self.device_picker(chat, false, cx),
            ),
            Setting::new(AUDIO, "Sons", "De mensagens e das salas", sounds),
            Setting::new(
                DOWNLOADS,
                "Pasta de destino",
                saved.download_folder().display().to_string(),
                folder,
            ),
            Setting::new(
                DOWNLOADS,
                "Perguntar onde salvar",
                "A cada arquivo baixado",
                ask,
            ),
            Setting::new(APPEARANCE, "Tema", "Cores do aplicativo", themes),
            Setting::new(
                WINDOW,
                "Minimizar ao fechar",
                "O X mantém o app aberto na barra de tarefas",
                minimize,
            ),
            Setting::new(WINDOW, "Encerrar", "Sai sem desconectar a conta", quit),
        ]
    }

    fn device_picker(&self, chat: &Chat, input: bool, cx: &mut Context<Self>) -> Div {
        let (id, chosen, devices) = if input {
            ("microphone", &chat.devices.input, &chat.audio_devices.0)
        } else {
            ("speaker", &chat.devices.output, &chat.audio_devices.1)
        };
        let name = chosen
            .as_ref()
            .map_or_else(|| "Padrão do sistema".to_string(), |d| d.name.clone());
        let options: Vec<Device> = devices.clone();
        let selected = chosen.as_ref().map(|d| d.id.clone());
        let app = cx.entity();
        let picker = select_button(id, name).dropdown_menu(move |mut menu: PopupMenu, _, _| {
            menu = menu.min_w(px(CONTROL_WIDTH)).max_w(px(CONTROL_WIDTH));
            let default = app.clone();
            menu = menu.item(
                PopupMenuItem::new("Padrão do sistema")
                    .checked(selected.is_none())
                    .on_click(move |_, _, cx| {
                        default.update(cx, |this, cx| this.choose_device(input, None, cx))
                    }),
            );
            for device in &options {
                let (app, picked) = (app.clone(), device.clone());
                menu = menu.item(
                    PopupMenuItem::new(device.name.clone())
                        .checked(selected.as_ref() == Some(&device.id))
                        .on_click(move |_, _, cx| {
                            let picked = picked.clone();
                            app.update(cx, |this, cx| this.choose_device(input, Some(picked), cx))
                        }),
                );
            }
            menu
        });
        div().w(px(CONTROL_WIDTH)).child(picker)
    }
}
