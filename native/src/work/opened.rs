//! What the reader opened in the work of each message (src/lib/disclosures.ts, chat-recall.ts): the
//! calls and groups, the panel under a reply, how far a result is unrolled. It lies outside the
//! pieces that show it, which are drawn only near the screen, and lives as long as the app, so that
//! a chat shown again looks as it was left. It goes with its chat and is never saved.
//!
//! Whatever opens or closes here, or arrives for something that is open, moves the message's
//! generation: the chat asks for its pieces again once that or `Message::changes` moved.
use super::rows;
use crate::{
    chat::Of,
    model::{Model, Told},
};
use gpui_kit::{App, AppContext as _, Entity, Global, SharedString};
use std::{
    collections::{HashMap, HashSet},
    time::Instant,
};

/// Whether something is open, and since when it is so.
#[derive(Clone, Copy)]
struct Stands {
    open: bool,
    since: Instant,
}

/// What is open of one message.
#[derive(Default)]
struct Left {
    chat: SharedString,
    generation: u64,
    /// How often what is open in it brought something that had to be read or worked out first.
    arrived: u64,
    /// Whether each thing is open, by the part of the message it is in and its name there. What
    /// was closed stays known: a Work history can begin open.
    open: HashMap<SharedString, HashMap<SharedString, Stands>>,
    /// Which of several things a part of it shows.
    shows: HashMap<SharedString, (SharedString, Instant)>,
}

/// What a footer shows of the work that goes on in the background.
pub const BACKGROUND: &str = "background";

#[derive(Default)]
pub struct Opened {
    messages: HashMap<SharedString, Left>,
}

#[derive(Clone)]
struct Kept(Entity<Opened>);

impl Global for Kept {}

/// What is open, for whoever draws it: reading it has the view drawn again as something opens.
pub fn opened(cx: &mut App) -> Entity<Opened> {
    if let Some(Kept(opened)) = cx.try_global::<Kept>() {
        return opened.clone();
    }
    let opened = cx.new(|_| Opened::default());
    cx.set_global(Kept(opened.clone()));
    if let Some(model) = cx.try_global::<Model>() {
        let (workspace, background) = (model.workspace.clone(), model.background.clone());
        let kept = opened.clone();
        cx.subscribe(&workspace, move |_, told, cx| {
            if let Told::Removed(chats) = told {
                kept.update(cx, |opened, _| {
                    let messages = &mut opened.messages;
                    messages.retain(|_, left| !chats.contains(&left.chat));
                });
            }
        })
        .detach();
        // The panel of what goes on in the background comes and goes with that.
        let kept = opened.clone();
        cx.observe(&background, move |_, cx| {
            kept.update(cx, |opened, cx| {
                let shows = |left: &&mut Left| {
                    let mut shows = left.shows.values();
                    shows.any(|(shows, _)| shows == BACKGROUND)
                };
                for left in opened.messages.values_mut().filter(shows) {
                    left.generation += 1;
                }
                cx.notify();
            });
        })
        .detach();
    }
    opened
}

fn known<'a>(message: &str, cx: &'a App) -> Option<&'a Left> {
    let Kept(opened) = cx.try_global::<Kept>()?;
    opened.read(cx).messages.get(message)
}

/// A number that moves as something opens, closes or arrives in the message `id`, apart from what
/// the message itself holds.
pub fn generation(id: &str, cx: &App) -> u64 {
    known(id, cx).map_or(0, |left| left.generation)
}

/// How often what is open in the message `id` brought something that had to be read or worked out first.
pub fn arrived(id: &str, cx: &App) -> u64 {
    known(id, cx).map_or(0, |left| left.arrived)
}

fn stands(message: &str, part: &str, name: &str, cx: &App) -> Option<Stands> {
    known(message, cx)?.open.get(part)?.get(name).copied()
}

/// Whether the reader left `name` open in the part `part` of a message, if they ever touched it.
pub fn left(message: &str, part: &str, name: &str, cx: &App) -> Option<bool> {
    stands(message, part, name, cx).map(|stands| stands.open)
}

/// When the reader opened `name` in the part `part` of a message, if it is open.
pub fn since(message: &str, part: &str, name: &str, cx: &App) -> Option<Instant> {
    let stands = stands(message, part, name, cx).filter(|stands| stands.open);
    stands.map(|stands| stands.since)
}

pub fn is_open(message: &str, part: &str, name: &str, cx: &App) -> bool {
    left(message, part, name, cx) == Some(true)
}

/// What is open in the part `part` of a message of all whose names begin with `kind`, by the rest
/// of their names.
pub fn open_of(message: &str, part: &str, kind: &str, cx: &App) -> HashSet<SharedString> {
    let part = known(message, cx).and_then(|left| left.open.get(part));
    let names = part.into_iter().flatten().filter(|(_, stands)| stands.open);
    let of = names.filter_map(|(name, _)| name.strip_prefix(kind));
    of.map(|rest| rest.to_owned().into()).collect()
}

/// What the part `part` of a message shows, where the reader chose it.
pub fn shows(message: &str, part: &str, cx: &App) -> Option<SharedString> {
    let (shows, _) = known(message, cx)?.shows.get(part)?;
    Some(shows.clone())
}

/// When they chose it.
pub fn shows_since(message: &str, part: &str, cx: &App) -> Option<Instant> {
    let (_, since) = known(message, cx)?.shows.get(part)?;
    Some(*since)
}

/// Closes the rows of running replies' calls in `chat`, which shows no longer: unlike all else that is
/// open they are not found as they were left, for the calls have folded by then.
pub fn let_go(chat: &str, cx: &mut App) {
    let Some(Kept(opened)) = cx.try_global::<Kept>().cloned() else {
        return;
    };
    opened.update(cx, |opened, _| {
        let own = opened.messages.values_mut();
        for left in own.filter(|left| left.chat == chat) {
            let count = |left: &Left| left.open.values().map(HashMap::len).sum::<usize>();
            let before = count(left);
            for names in left.open.values_mut() {
                names.retain(|name, _| !name.starts_with(rows::OPENS));
            }
            left.generation += u64::from(count(left) != before);
        }
    });
}

fn change(of: &Of, cx: &mut App, change: impl FnOnce(&mut Left)) {
    let (chat, message) = (of.chat_id.clone(), of.message.clone());
    opened(cx).update(cx, |opened, cx| {
        let left = opened.messages.entry(message).or_default();
        left.chat = chat;
        left.generation += 1;
        change(left);
        cx.notify();
    });
}

pub fn set_open(of: &Of, part: &SharedString, name: &SharedString, open: bool, cx: &mut App) {
    let since = cx.background_executor().now();
    change(of, cx, |left| {
        let names = left.open.entry(part.clone()).or_default();
        names.insert(name.clone(), Stands { open, since });
    });
}

/// Shows `what` in the part `part` of a message, or nothing.
pub fn show(of: &Of, part: &SharedString, what: Option<SharedString>, cx: &mut App) {
    let since = cx.background_executor().now();
    change(of, cx, |left| match what {
        Some(what) => {
            left.shows.insert(part.clone(), (what, since));
        }
        None => {
            left.shows.remove(part);
        }
    });
}

/// Something that is open in the message changed by itself, such as a result that arrived.
pub fn moved(of: &Of, cx: &mut App) {
    change(of, cx, |left| left.arrived += 1);
}

/// Opens all there is in the work of a message, and its files under it.
#[cfg(test)]
pub fn open_everything(of: &Of, cx: &mut App) {
    let shown = super::timeline_of(of, cx, |timeline| {
        let part = |part: &super::timeline::Part| {
            let groups: Vec<_> = part.groups.iter().map(|group| group.key.clone()).collect();
            (part.key.clone(), groups)
        };
        timeline.parts.iter().map(part).collect::<Vec<_>>()
    });
    let calls: Vec<SharedString> = of.read(cx).map_or(Vec::new(), |message| {
        let names = |tool: &crate::model::Tool| [rows::call_name(tool), rows::live_name(tool)];
        message.tools().flat_map(names).collect()
    });
    for (part, groups) in shown.unwrap_or_default() {
        for view in ["live", "history"] {
            let place = format!("{part}/{view}").into();
            let names = groups.iter().chain(&calls).cloned();
            for name in names.chain(["history".into()]) {
                set_open(of, &place, &name, true, cx);
            }
        }
    }
    show(of, &"footer".into(), Some("files".into()), cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Chat, HasModel};
    use gpui_kit::TestAppContext;
    use serde_json::json;

    #[gpui_kit::test]
    fn what_is_open_moves_its_message_alone_and_goes_with_its_chat(cx: &mut TestAppContext) {
        let chat = json!({ "id": "chat", "title": "", "createdAt": "", "updatedAt": "",
            "messages": [], "settings": { "provider": "claude" } });
        cx.update(|cx| Model::stage(json!({ "conversations": [chat] }), 0, cx));
        cx.update(|cx| {
            let of = Of {
                chat: cx.new(|_| Chat::default()),
                chat_id: "chat".into(),
                message: "reply".into(),
                last: true,
                read_only: false,
            };
            let (part, name) = ("history".into(), "tools:a".into());
            assert_eq!(left("reply", "history", "tools:a", cx), None);
            set_open(&of, &part, &name, true, cx);
            assert!(is_open("reply", "history", "tools:a", cx));
            assert!(open_of("reply", "history", "tools:", cx).contains("a"));
            assert!(open_of("reply", "live", "tools:", cx).is_empty());
            assert!(since("reply", "history", "tools:a", cx).is_some());
            assert!(!is_open("reply", "live", "tools:a", cx));
            assert_eq!((generation("reply", cx), generation("other", cx)), (1, 0));
            set_open(&of, &part, &name, false, cx);
            assert_eq!(left("reply", "history", "tools:a", cx), Some(false));
            assert_eq!(since("reply", "history", "tools:a", cx), None);
            show(&of, &"footer".into(), Some("files".into()), cx);
            assert_eq!(shows("reply", "footer", cx).as_deref(), Some("files"));
            moved(&of, cx);
            assert_eq!(generation("reply", cx), 4);
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |workspace, cx| {
                workspace.remove_chats(&["chat".into()], cx)
            });
        });
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(shows("reply", "footer", cx), None));
    }
}
