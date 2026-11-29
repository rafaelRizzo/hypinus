//! What the user does, grouped by subject.

pub mod calls;
mod channels;
mod company;
pub mod downloads;
pub mod icons;
mod images;
mod messages;
pub mod muting;
pub mod outbox;
mod paste;
mod pins;
mod profile;
mod servers;
pub mod status;
mod topics;
mod typing;
mod voice;
mod workspace;

use gpui_kit::Context;

use crate::{Hypinu, net::Api};

impl Hypinu {
    /// Runs a change to channels or their members and refreshes what it may affect.
    pub fn change(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce(Api) -> Result<(), String> + Send + 'static,
    ) {
        self.background(cx, work, |this, (), cx| {
            this.load_workspace(cx);
            this.load_board(cx);
            this.load_people(cx);
        });
    }
}
