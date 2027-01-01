//! The context and the limits of the account under the message box: a line, or bars, that lead to all
//! that is known of them.
use super::view::Composer;
use crate::{
    frame::{self, At},
    kit::{El, el},
    look::{
        HasLook,
        arranged::{Fable, Limits, Tab},
    },
    model::HasModel,
    usage::{self, Filled, Share},
};
use gpui_kit::{App, Context};

/// Leads to the limits: beside the chat the window shows, or on their page.
pub(super) fn open(cx: &mut App) {
    match cx.model().nav.read(cx).of_chat().is_some() {
        true => frame::show_in_panel(Tab::Work, Some(At::new("limits")), cx),
        false => frame::go_usage("limits", cx),
    }
}

impl Composer {
    pub(super) fn limits(&self, cx: &mut Context<Self>) -> Option<El> {
        let own = cx.own();
        let how = own.limits;
        if matches!(how, Limits::Off | Limits::Ring) {
            return None;
        }
        // Those of the account are its chat's to tell.
        let standing = self.standing.as_ref().filter(|own| own.talk.is_none())?;
        let settings = standing.settings.clone();
        let limits = usage::limits_of(&settings, own.fable == Fable::Always, cx);
        let context = self.context.iter();
        let says = context.clone().map(|own| &*own.says);
        let says: Vec<&str> = says.chain(limits.iter().map(|own| &*own.says)).collect();
        let button = el("button.limits").key("limits").class(how.word());
        // Nothing is known of the account, and the room stays for what comes.
        if says.is_empty() {
            return Some(el("div.limits").class(how.word()).key("limits"));
        }
        let title = says.join("\n");
        Some(
            button
                .says(format!("Limits: {}", says.join("; ")))
                .title(title)
                .children(context.map(Filled::line))
                .children(limits.iter().map(Share::line))
                .press(|_, _, cx| open(cx)),
        )
    }
}
