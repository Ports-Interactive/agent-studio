//! What the reader opened in the work of each message (src/lib/disclosures.ts, chat-recall.ts): the
//! calls and groups, the panel under a reply, how far a result is unrolled. It lies outside the
//! pieces that show it, which are drawn only near the screen, and lives as long as the app, so that
//! a chat shown again looks as it was left. It goes with its chat and is never saved.
//!
//! Whatever opens or closes here, or arrives for something that shows, moves the message's
//! generation: the chat asks for its pieces again once that or `Message::changes` moved. What its reader
//! opened keeps its place there, and what comes by itself is followed (chat/column), so the two are
//! counted apart.
use crate::{
    chat::Of,
    model::{Model, Told},
};
use gpui_kit::{App, AppContext as _, Entity, EntityId, Global, SharedString};
use std::collections::HashMap;

/// What is open of one message.
#[derive(Default)]
struct Left {
    chat: SharedString,
    generation: u64,
    /// How often what its reader opened brought something that had to be read or worked out first, and
    /// how often what shows by itself did.
    arrived: u64,
    came: u64,
    /// How often something arrived that the entry of a call alone shows, by the call, and of all of them.
    brought: HashMap<SharedString, u64>,
    all_brought: u64,
    /// Whether each thing is open, by the part of the message it is in and its name there. What
    /// was closed stays known: a Work history can begin open.
    open: HashMap<SharedString, HashMap<SharedString, bool>>,
}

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
        let workspace = model.workspace.clone();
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
    }
    opened
}

/// What tells of everything that is opened and of all that arrives, in whichever message: whoever goes by
/// `generation_of` hears of what concerns it by that.
pub fn told_of(cx: &App) -> impl Iterator<Item = EntityId> + use<> {
    let opened = cx.try_global::<Kept>().map(|Kept(own)| own.entity_id());
    opened.into_iter().chain(super::outputs::id(cx))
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

/// The same for an entry of these `calls`: it moves with what they returned, and not with what any other did.
pub fn generation_of<'a>(id: &str, calls: impl Iterator<Item = &'a str>, cx: &App) -> u64 {
    known(id, cx).map_or(0, |left| {
        let own = calls.filter_map(|call| left.brought.get(call));
        left.generation - left.all_brought + own.sum::<u64>()
    })
}

/// How often its reader opened or closed something in the message `id`, or something they opened arrived.
pub fn opens(id: &str, cx: &App) -> u64 {
    known(id, cx).map_or(0, |left| left.generation - left.came)
}

/// How often what its reader opened in the message `id` brought something that had to be read or worked
/// out first.
pub fn arrived(id: &str, cx: &App) -> u64 {
    known(id, cx).map_or(0, |left| left.arrived)
}

/// How often what the message `id` shows by itself brought something that had to be read or worked out
/// first.
pub fn came(id: &str, cx: &App) -> u64 {
    known(id, cx).map_or(0, |left| left.came)
}

/// Whether the reader left `name` open in the part `part` of a message, if they ever touched it.
pub fn left(message: &str, part: &str, name: &str, cx: &App) -> Option<bool> {
    known(message, cx)?.open.get(part)?.get(name).copied()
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
    change(of, cx, |left| {
        let names = left.open.entry(part.clone()).or_default();
        names.insert(name.clone(), open);
    });
}

/// Something its reader opened in the message changed by itself, such as a result that arrived.
pub fn moved(of: &Of, cx: &mut App) {
    change(of, cx, |left| left.arrived += 1);
}

/// Something the message shows by itself did: nobody opened that, whatever was pressed before.
pub fn comes(of: &Of, cx: &mut App) {
    change(of, cx, |left| left.came += 1);
}

/// What the call `call` of the message returned arrived, which its own entry alone shows: as `moved` where its reader
/// opened that, and as `comes` where nobody did.
pub fn brings(of: &Of, call: &SharedString, opened: bool, cx: &mut App) {
    change(of, cx, |left| {
        match opened {
            true => left.arrived += 1,
            false => left.came += 1,
        }
        *left.brought.entry(call.clone()).or_default() += 1;
        left.all_brought += 1;
    });
}

/// Opens all there is in the work of a message, and its files under it.
#[cfg(any(test, feature = "checks"))]
pub fn open_everything(of: &Of, cx: &mut App) {
    let shown = super::timeline_of(of, cx, |timeline| {
        let part = |part: &super::timeline::Part| {
            let groups: Vec<_> = part.groups.iter().map(|group| group.key.clone()).collect();
            (part.key.clone(), groups)
        };
        timeline.parts.iter().map(part).collect::<Vec<_>>()
    });
    let calls: Vec<SharedString> = of.read(cx).map_or(Vec::new(), |message| {
        let names = |tool: &crate::model::Tool| super::lane::name_of(&tool.id);
        message.tools().map(names).collect()
    });
    for (part, groups) in shown.unwrap_or_default() {
        let place = format!("{part}/read").into();
        let names = groups.iter().chain(&calls).cloned();
        for name in names.chain(["history".into()]) {
            set_open(of, &place, &name, true, cx);
        }
    }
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
            assert_eq!(left("reply", "history", "tools:a", cx), Some(true));
            assert_eq!(left("reply", "live", "tools:a", cx), None);
            assert_eq!((generation("reply", cx), generation("other", cx)), (1, 0));
            set_open(&of, &part, &name, false, cx);
            assert_eq!(left("reply", "history", "tools:a", cx), Some(false));
            moved(&of, cx);
            assert_eq!((generation("reply", cx), arrived("reply", cx)), (3, 1));
            // What comes by itself has its pieces made again too, and is nothing its reader opened.
            comes(&of, cx);
            assert_eq!((generation("reply", cx), arrived("reply", cx)), (4, 1));
            assert_eq!((opens("reply", cx), came("reply", cx)), (3, 1));
            // What a call returned is counted as those are, and moves the entry of that call alone.
            let entry =
                |call: &'static str, cx: &App| generation_of("reply", [call].into_iter(), cx);
            let before = [entry("a", cx), entry("b", cx)];
            brings(&of, &"a".into(), false, cx);
            brings(&of, &"a".into(), true, cx);
            assert_eq!([entry("a", cx), entry("b", cx)], [before[0] + 2, before[1]]);
            let all = (
                generation("reply", cx),
                arrived("reply", cx),
                came("reply", cx),
            );
            assert_eq!(all, (6, 2, 2));
            set_open(&of, &part, &name, true, cx);
            assert_eq!(
                [entry("a", cx), entry("b", cx)],
                [before[0] + 3, before[1] + 1]
            );
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |workspace, cx| {
                workspace.remove_chats(&["chat".into()], cx)
            });
        });
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(left("reply", "history", "tools:a", cx), None));
    }
}
