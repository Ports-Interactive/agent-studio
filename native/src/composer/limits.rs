//! The context and the limits of the account under the message box: a line, or bars, that lead to all
//! that is known of them.
use super::view::Composer;
use crate::{
    customize,
    frame::{self, At},
    kit::{El, el, meter},
    look::{
        HasLook,
        arranged::{Fable, Limits, Tab},
    },
    model::HasModel,
    usage::{self, Share},
};
use gpui_kit::{App, Context};

/// Leads to the limits: beside the chat the window shows, or on their page.
pub(super) fn open(cx: &mut App) {
    match cx.model().nav.read(cx).of_chat().is_some() {
        true => frame::show_in_panel(Tab::Work, Some(At::new("limits")), cx),
        false => frame::go_usage("limits", cx),
    }
}

fn share(own: &Share, guided: bool) -> El {
    let even = own.even.filter(|_| guided);
    el("span")
        .attr("data-tone", own.tone.word())
        .child(el("small").child(own.name.clone()))
        .child(meter(own.used.unwrap_or(0.), even, own.tone))
        .child(el("b").child(own.percent()))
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
        let all: Vec<Share> = self.context.clone().into_iter().chain(limits).collect();
        let says: Vec<&str> = all.iter().map(|own| &*own.says).collect();
        let button = el("button.limits").key("limits").class(how.word());
        let button = customize::part(button, "limits", 0, true);
        // Nothing is known of the account, and the room stays for what comes.
        if all.is_empty() {
            return Some(el("div.limits").class(how.word()).key("limits"));
        }
        let title = says.join("\n");
        Some(
            button
                .says(format!("Limits: {}", says.join("; ")))
                .title(title)
                .children(all.iter().map(|own| share(own, how == Limits::Bars)))
                .press(|_, _, cx| open(cx)),
        )
    }
}
