//! Moving between companies and servers, and creating or joining them.

use crate::ui::Rule;
use gpui_kit::{component::WindowExt, *};
use protocol::*;

use crate::{Hypinu, actions::icons::read_icon, state::Loading, ui::Warning};

impl Hypinu {
    pub fn select_company(&mut self, company: i64, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        if chat.company == company {
            return;
        }
        chat.company = company;
        chat.server = None;
        chat.direct = false;
        chat.current = 0;
        chat.channels.clear();
        chat.announcements.clear();
        chat.people.clear();
        chat.server_people.clear();
        chat.members.clear();
        chat.results = None;
        chat.topic = None;
        chat.editing = None;
        chat.replying = None;
        chat.pending.clear();
        chat.clear_messages();
        chat.cache.clear();
        chat.loading = Loading {
            workspace: true,
            ..Loading::default()
        };
        // Nothing typed for one company is left to be sent to another.
        self.notice = SharedString::default();
        self.load_workspace(cx);
        cx.notify();
    }

    pub fn select_server(&mut self, server: i64, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        chat.server = Some(server);
        chat.direct = false;
        chat.server_people.clear();
        let first = chat.first_channel(Some(server)).unwrap_or(0);
        self.show(first, None, cx);
    }

    /// Opens the direct messages, on the one with something to read when there is one.
    pub fn select_direct(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        chat.direct = true;
        let first = chat
            .channels
            .iter()
            .find(|c| c.dm && c.unread > 0)
            .or_else(|| chat.channels.iter().find(|c| c.dm))
            .map_or(0, |c| c.id);
        self.show(first, None, cx);
    }

    /// Creates a company. The owner either takes part or gets an invite for its admin.
    pub fn create_company(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.company_name.read(cx).value().trim().to_string();
        if name.is_empty() {
            return self.fail("informe o nome da org", cx);
        }
        if Rule::Name.problem(&name).is_some() {
            return;
        }
        let Some(chat) = &self.chat else { return };
        let api = chat.api.clone();
        let join = self.join_new_company || chat.companies.is_empty();
        let work = move || api.post::<CreatedCompany>("companies", NewCompany { name, join });
        self.request(window, cx, work, |this, created, window, cx| {
            this.company_name
                .update(cx, |field, cx| field.set_value("", window, cx));
            match created.invite {
                Some(code) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(code));
                    this.notice = "Org criada. Convite do administrador copiado".into();
                }
                None => {
                    window.close_all_dialogs(cx);
                    this.select_company(created.id, cx);
                }
            }
        });
    }

    /// Joins a company or a server with an invite code.
    pub fn join_with_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let code = self.join_code.read(cx).value().trim().to_string();
        if code.is_empty() {
            return self.fail("cole o convite", cx);
        }
        let Some(chat) = &self.chat else { return };
        let api = chat.api.clone();
        let work = move || api.post::<i64>("join", Invite { code });
        self.request(window, cx, work, |this, company, window, cx| {
            this.join_code
                .update(cx, |field, cx| field.set_value("", window, cx));
            window.close_all_dialogs(cx);
            if this.chat.as_ref().is_some_and(|c| c.company == company) {
                this.load_workspace(cx);
            } else {
                this.select_company(company, cx);
            }
        });
    }

    pub fn create_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.server_name.read(cx).value().trim().to_string();
        if name.is_empty() {
            return self.fail("informe o nome do servidor", cx);
        }
        if Rule::Name.problem(&name).is_some() {
            return;
        }
        let Some(about) = self.typed_about(cx) else {
            return;
        };
        let Some(chat) = &self.chat else { return };
        let (api, company) = (chat.api.clone(), chat.company);
        let path = format!("companies/{company}/servers");
        let picture = chat.new_icon.clone();
        let work = move || {
            // Read first: a bad picture must not leave a server behind.
            let bytes = picture.as_deref().map(read_icon).transpose()?;
            let server = api.post::<i64>(&path, Rename { name })?;
            // The server exists even if what comes next is refused: say so, keep it.
            let mut refused = bytes.and_then(|bytes| {
                api.send_bytes(&format!("servers/{server}/icon"), &bytes)
                    .err()
            });
            if !about.description.is_empty() || !about.rules.is_empty() {
                let described = api.put::<()>(&format!("servers/{server}/about"), about);
                refused = refused.or(described.err());
            }
            Ok((server, refused))
        };
        self.request(window, cx, work, |this, (server, refused), window, cx| {
            this.server_name
                .update(cx, |field, cx| field.set_value("", window, cx));
            window.close_all_dialogs(cx);
            if let Some(error) = refused {
                this.notice = format!("Servidor criado, mas incompleto: {error}").into();
            }
            if let Some(chat) = &mut this.chat {
                chat.server = Some(server);
                chat.current = 0;
            }
            this.load_workspace(cx);
        });
    }

    pub fn rename_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.server_rename.read(cx).value().trim().to_string();
        if name.is_empty() {
            return self.fail("digite o novo nome do servidor", cx);
        }
        let Some(server) = self.chat.as_ref().and_then(|c| c.server) else {
            return;
        };
        self.server_rename
            .update(cx, |field, cx| field.set_value("", window, cx));
        self.change(cx, move |api| {
            api.put(&format!("servers/{server}"), Rename { name })
        });
    }

    /// Description and rules as typed, unless one of them is too long to be accepted.
    fn typed_about(&self, cx: &Context<Self>) -> Option<ServerAbout> {
        let description = self.server_description.read(cx).value().trim().to_string();
        let rules = self.server_rules.read(cx).value().trim().to_string();
        let fits =
            Rule::About.problem(&description).is_none() && Rule::Rules.problem(&rules).is_none();
        fits.then_some(ServerAbout { description, rules })
    }

    /// Sends description and rules if they changed. `false`: they cannot be sent as typed.
    pub fn save_about(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(about) = self.typed_about(cx) else {
            return false;
        };
        let Some(server) = self.chat.as_ref().and_then(|c| c.server()) else {
            return true;
        };
        if server.description != about.description || server.rules != about.rules {
            let path = format!("servers/{}/about", server.id);
            self.change(cx, move |api| api.put(&path, about));
        }
        true
    }

    pub fn ask_delete_current_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(server) = self.chat.as_ref().and_then(|c| c.server) {
            self.ask_delete_server(server, window, cx);
        }
    }

    fn server_name_of(&self, id: i64) -> Option<String> {
        let company = self.chat.as_ref()?.company()?;
        let server = company.servers.iter().find(|s| s.id == id)?;
        Some(server.name.clone())
    }

    pub fn ask_leave_server(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.server_name_of(id) else {
            return;
        };
        let warning = Warning {
            title: format!("Sair do servidor {name}?"),
            detail: "Você deixa de vê-lo. Só um administrador pode adicionar de novo.",
            verb: "Sair",
        };
        self.confirm(warning, window, cx, move |this, _, cx| {
            let Some(chat) = &this.chat else { return };
            let me = chat.member.username.clone();
            this.change(cx, move |api| {
                api.delete(&format!("servers/{id}/members/{me}"))
            });
        });
    }

    pub fn ask_delete_server(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.server_name_of(id) else {
            return;
        };
        let warning = Warning {
            title: format!("Excluir o servidor {name}?"),
            detail: "Ele e seus canais somem para todos. O histórico fica no banco.",
            verb: "Excluir servidor",
        };
        self.confirm(warning, window, cx, move |this, window, cx| {
            window.close_all_dialogs(cx);
            this.change(cx, move |api| api.delete(&format!("servers/{id}")));
        });
    }

    pub fn add_server_member(&mut self, username: String, cx: &mut Context<Self>) {
        let Some(server) = self.chat.as_ref().and_then(|c| c.server) else {
            return;
        };
        self.change(cx, move |api| {
            api.post(&format!("servers/{server}/members/{username}"), ())
        });
    }

    pub fn remove_server_member(&mut self, username: String, cx: &mut Context<Self>) {
        let Some(server) = self.chat.as_ref().and_then(|c| c.server) else {
            return;
        };
        self.change(cx, move |api| {
            api.delete(&format!("servers/{server}/members/{username}"))
        });
    }
}
