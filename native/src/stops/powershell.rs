//! A command that waits for PowerShell, which does not start on this computer: what its chat shows below
//! it, with the restart that alone helps, or the command stopped for its agent to go on without.
use super::{
    restart::{ask_to_restart, restart, says},
    tell,
};
use crate::{
    chat::{Of, Piece, said_at},
    format::{self, Millis},
    kit::{El, el, soft},
    model::HasModel,
    text::Said,
    ui::made_of,
};
use gpui_kit::{App, IntoElement as _, SharedString};
use serde_json::json;

/// What a command that waits is told by, and one that was left behind once PowerShell starts again.
pub const HANGS: &str = "PowerShell does not start";
pub const STARTS: &str = "PowerShell starts again";

/// Stops what the chat `id` runs that waits for PowerShell, whose agent hears why.
pub fn stop_waiting(id: &SharedString, cx: &mut App) {
    let client = cx.model().client.clone();
    let stopped = client.call::<()>("stop_waiting_command", json!({ "conversationId": id }));
    cx.spawn(async move |cx| {
        if let Err(error) = stopped.await {
            cx.update(|cx| tell(error, cx));
        }
    })
    .detach();
}

/// The button that stops the command of the chat `id`, by the name `key`.
fn stops(key: &str, id: &SharedString) -> El {
    let chat = id.clone();
    soft("Stop the command")
        .key(SharedString::from(format!("{key}/stop")))
        .press(move |_, _, cx| stop_waiting(&chat, cx))
}

/// What the chat `id` offers where its command waits, beside its card, by the name `key`: nothing helps but
/// the restart, for as long as PowerShell does not start, and once it does the command alone is left behind.
pub fn acts_of(key: &str, id: &SharedString, cx: &mut App) -> El {
    let computer = cx.model().computer.read(cx);
    match computer.hangs_for(id) || computer.restart().is_some() {
        true => acts(key, cx),
        false => el("div.acts").child(stops(key, id)),
    }
}

/// The buttons for a computer whose PowerShell does not start, by the name `key`: the restart, or what is
/// left to say while that is on its way.
fn acts(key: &str, cx: &mut App) -> El {
    let going = cx.model().computer.read(cx).restart().cloned();
    let named = |part: &str| SharedString::from(format!("{key}/{part}"));
    let acts = el("div.acts");
    let Some(going) = going else {
        return acts.child(
            el("button.go")
                .key(named("restart"))
                .child("Restart…")
                .press(|_, _, cx| ask_to_restart(cx)),
        );
    };
    let watch = restart(cx);
    let held = going.now || watch.read(cx).is_called_off();
    let (now, cancel) = (watch.clone(), watch);
    acts.child(
        soft("Restart now")
            .key(named("now"))
            .disabled(held)
            .press(move |_, _, cx| now.update(cx, |own, cx| own.now(cx))),
    )
    .child(
        soft("Cancel")
            .key(named("cancel"))
            .disabled(held)
            .press(move |_, _, cx| cancel.update(cx, |own, cx| own.cancel(cx))),
    )
}

/// What the card of a command of the chat `id` that has waited since `since` says, in a title and a sentence.
fn words(id: &str, since: Millis, cx: &mut App) -> (&'static str, String) {
    let at = said_at(&format::iso(since), cx.now()).unwrap_or_default();
    let computer = cx.model().computer.read(cx);
    if let Some(going) = computer.restart().cloned() {
        return ("Restarts soon", says(&going, cx));
    }
    match computer.hangs_for(id) {
        true => (
            HANGS,
            format!(
                "This command has waited for it since {at}. Only a restart of the computer helps."
            ),
        ),
        false => (STARTS, format!("This command waits on, since {at}.")),
    }
}

/// The card below the command of a running reply that waits.
pub fn pieces(of: &Of, cx: &mut App) -> Vec<Piece> {
    if !of.read(cx).is_some_and(|reply| reply.is_running()) {
        return Vec::new();
    }
    let computer = cx.model().computer.read(cx);
    let Some(since) = computer.waits_since(&of.chat_id) else {
        return Vec::new();
    };
    let restarts = computer.restart().cloned();
    let hangs = computer.hangs_for(&of.chat_id);
    let (title, more) = words(&of.chat_id, since, cx);
    let (key, chat) = (of.key("powershell"), of.chat_id.clone());
    let state = restarts.map(|going| (going.now, going.is_ready()));
    let version = made_of((title, &more, state));
    let (name, said) = (key.clone(), format!("{title}. {more}"));
    let draw = move |_: &mut gpui_kit::Window, cx: &mut App| {
        let stops = state.is_none().then(|| stops(&name, &chat));
        let own = match hangs || state.is_some() {
            true => acts(&name, cx),
            false => el("div.acts"),
        };
        el("div.ask.pc-ask")
            .key(name.clone())
            .role("alert")
            .child(
                el("p")
                    .child(el("b").child(title))
                    .child(el("span").child(more.clone())),
            )
            .child(own.children(stops))
            .into_any_element()
    };
    vec![Piece::new(key, version, draw).says(move |_| Said::one(said.clone()))]
}
