//! Invites, announcements, audit and accounts.

use gpui_kit::{component::WindowExt, *};
use protocol::*;

use crate::{Hypinu, ui::Warning};

use std::fs;

use crate::media;

impl Hypinu {
    pub fn create_invite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = &self.chat else { return };
        let Some(server) = chat.server else {
            return self.fail("escolha um servidor", cx);
        };
        let api = chat.api.clone();
        let work = move || api.post::<Invite>(&format!("servers/{server}/invites"), ());
        self.request(window, cx, work, |this, invite, _, cx| {
            this.notice = "Convite para este servidor copiado".into();
            cx.write_to_clipboard(ClipboardItem::new_string(invite.code));
        });
    }

    /// Publishes what is typed in the announcement field.
    pub fn publish_announcement(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let body = self.announcement_text.read(cx).value().to_string();
        if crate::ui::Rule::Announcement.problem(&body).is_some() {
            return;
        }
        if !valid_body(&body) {
            return self.fail("escreva o comunicado", cx);
        }
        let Some(chat) = &self.chat else { return };
        let (api, company) = (chat.api.clone(), chat.company);
        let path = format!("companies/{company}/announcements");
        let work = move || api.post::<()>(&path, NewAnnouncement { body });
        self.request(window, cx, work, |this, (), window, cx| {
            this.announcement_text
                .update(cx, |field, cx| field.set_value("", window, cx));
            this.notice = "Comunicado publicado".into();
        });
    }

    pub fn confirm_announcement(&mut self, id: i64, cx: &mut Context<Self>) {
        self.background(
            cx,
            move |api| api.post::<()>(&format!("announcements/{id}/ack"), ()),
            move |this, (), _| {
                if let Some(chat) = &mut this.chat {
                    chat.announcements
                        .iter_mut()
                        .filter(|a| a.id == id)
                        .for_each(|a| a.acked = true);
                }
            },
        );
    }

    pub fn export_audit(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &self.chat else { return };
        let company = chat.company;
        self.background(
            cx,
            move |api| {
                let csv: String = api.get(&format!("companies/{company}/audit"))?;
                let path = media::download_path("hypinu-auditoria.csv");
                // The BOM makes Excel read the accents correctly.
                fs::write(&path, format!("\u{feff}{csv}"))
                    .map_err(|e| format!("falha ao salvar: {e}"))?;
                Ok(path)
            },
            |this, path, _| this.notice = format!("Salvo em {}", path.display()).into(),
        );
    }

    pub fn ask_sign_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let warning = Warning {
            title: "Sair da conta?".into(),
            detail: "Será preciso informar usuário e senha para entrar de novo.",
            verb: "Sair",
        };
        self.confirm(warning, window, cx, |this, window, cx| {
            // The account dialog would stay over the login screen.
            window.defer(cx, |window, cx| window.close_all_dialogs(cx));
            this.sign_out(cx)
        });
    }

    fn sign_out(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.chat.take() else { return };
        let api = chat.api.clone();
        self.drop_server(api.base(), cx);
        // Best effort: the local session is gone either way.
        cx.background_spawn(async move { api.post::<()>("logout", ()) })
            .detach();
        self.notice = SharedString::default();
        cx.notify();
    }
}
impl Hypinu {
    pub fn change_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.current_password.read(cx).value().to_string();
        let new = self.new_password.read(cx).value().to_string();
        if !valid_password(&new) {
            return self.fail("a nova senha precisa de 8 a 128 caracteres", cx);
        }
        let Some(chat) = &self.chat else { return };
        let api = chat.api.clone();
        let work = move || api.post::<()>("password", ChangePassword { current, new });
        self.request(window, cx, work, |this, (), window, cx| {
            for field in [&this.current_password, &this.new_password] {
                field.update(cx, |field, cx| field.set_value("", window, cx));
            }
            this.notice = "Senha alterada".into();
        });
    }

    /// Validates the typed name, asks for confirmation and then deactivates.
    pub fn disable_member(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(username) = self.typed_member(cx) else {
            return;
        };
        let warning = Warning {
            title: format!("Desativar {username}?"),
            detail: "Perde o acesso a esta org e as mensagens permanecem. É possível reativar.",
            verb: "Desativar",
        };
        self.confirm(warning, window, cx, move |this, window, cx| {
            this.change_member(username.clone(), "disable", "Membro desativado", window, cx)
        });
    }

    pub fn enable_member(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(username) = self.typed_member(cx) {
            self.change_member(username, "enable", "Membro reativado", window, cx);
        }
    }

    fn typed_member(&mut self, cx: &mut Context<Self>) -> Option<String> {
        let username = self.member_name.read(cx).value().trim().to_lowercase();
        if !valid_username(&username) {
            self.fail("informe o usuário", cx);
            return None;
        }
        Some(username)
    }

    fn change_member(
        &mut self,
        username: String,
        action: &'static str,
        done: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = &self.chat else { return };
        let (api, company) = (chat.api.clone(), chat.company);
        let path = format!("companies/{company}/members/{username}/{action}");
        let work = move || api.post::<()>(&path, ());
        self.request(window, cx, work, move |this, (), window, cx| {
            this.member_name
                .update(cx, |field, cx| field.set_value("", window, cx));
            this.notice = done.into();
        });
    }
}
