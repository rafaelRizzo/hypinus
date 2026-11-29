//! How the member wants to be seen. The server enforces what others get to know.

use gpui_kit::Context;
use protocol::*;

use crate::Hypinu;

/// Name and meaning of each choice, in the order they are offered.
pub const STATUSES: [(Status, &str, &str); 4] = [
    (Status::Online, "Disponível", ""),
    (Status::Away, "Ausente", ""),
    (
        Status::Dnd,
        "Não perturbar",
        "Você não receberá sons nem notificações",
    ),
    (Status::Invisible, "Invisível", "Você vai aparecer offline"),
];

pub fn status_name(status: Status) -> &'static str {
    STATUSES
        .iter()
        .find(|(s, _, _)| *s == status)
        .map_or("Disponível", |(_, name, _)| name)
}

impl Hypinu {
    pub fn set_status(&mut self, status: Status, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        chat.status = status;
        // The next reconnection already arrives with it.
        chat.api.wear(status);
        self.save_preference(cx, |saved| saved.status = status);
        self.background(
            cx,
            move |api| {
                let sent = api.post::<()>("status", SetStatus { status });
                // The next reconnection carries the status anyway. Only invisibility
                // that did not take is worth saying: the member would be exposed.
                match sent {
                    Err(_) if status == Status::Invisible => {
                        Err("O servidor não aceitou: você ainda aparece online".into())
                    }
                    _ => Ok(()),
                }
            },
            |_, (), _| {},
        );
        cx.notify();
    }
}
