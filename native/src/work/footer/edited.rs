//! What the edits of a reply, and of its whole chat, came to, for the footer that counts them and the
//! panel that lists them. Many edits are added up off the window's thread, and kept while the
//! replies that made them stay the same.
use crate::{
    chat::Of,
    model::{Chat, Message},
    ui::{made_of, made_of as made_of_all},
    work::{
        changes::{Changes, Edits, summarized},
        opened,
    },
};
use gpui_kit::{App, AppContext as _, Entity, Global, SharedString};
use std::{collections::HashMap, rc::Rc};

/// Edits that tell of no more lines than this are added up at once.
const FEW: usize = 4000;

/// What some edits came to: files, and the agent's own memories.
#[derive(Default)]
pub struct Parted {
    pub files: Changes,
    pub memories: Changes,
}

impl Parted {
    fn of(replies: &[Edits]) -> (Changes, Changes) {
        summarized(replies).parted()
    }

    fn new((files, memories): (Changes, Changes)) -> Rc<Self> {
        Rc::new(Self { files, memories })
    }
}

/// What was added up last, and of what.
#[derive(Default)]
struct Kept {
    of: u64,
    parted: Rc<Parted>,
    /// The one being added up now.
    next: Option<u64>,
}

#[derive(Default)]
struct Sums(HashMap<SharedString, Kept>);

impl Global for Sums {}

/// Lets go of what the replies of `chat` came to, which shows no longer: it holds every line they
/// changed, and is added up again once they show.
pub fn let_go(chat: &Entity<Chat>, cx: &mut App) {
    let chat = chat.read(cx);
    let of_chat = SharedString::from(format!("chat/{}", chat.id));
    let replies = chat.messages.iter().map(|message| message.id.clone());
    let names: Vec<SharedString> = replies.chain([of_chat]).collect();
    if cx.has_global::<Sums>() {
        let sums = &mut cx.global_mut::<Sums>().0;
        names.iter().for_each(|name| {
            sums.remove(name);
        });
    }
}

/// What the edits of the reply are known by, and which of them are undone.
fn edits_of(message: &Message) -> (u64, Option<u64>, bool) {
    let recorded = message.file_changes.as_ref();
    let revision = recorded.map_or(message.changes, |changes| changes.revision);
    let undone = message.undone_edits.as_ref().map(|edits| edits.revision);
    (revision, undone, message.files_undone)
}

/// What the edits of the reply came to. While many of them are added up the last sum stands.
pub fn of_reply(of: &Of, cx: &mut App) -> Rc<Parted> {
    let Some(message) = of.read(cx) else {
        return Rc::default();
    };
    let made_of = made_of((edits_of(message), message.is_running()));
    if let Some(known) = known(&of.message, made_of, cx) {
        return known;
    }
    let Some(message) = of.read(cx) else {
        return Rc::default();
    };
    let edits = vec![Edits::of(message)];
    add_up(of, of.message.clone(), made_of, edits, cx)
}

/// What the edits of every reply of its chat came to, with the files whose edits are all undone.
pub fn of_chat(of: &Of, cx: &mut App) -> Rc<Parted> {
    let messages = &of.chat.read(cx).messages;
    let made_of = messages.iter().filter(|message| message.is_reply());
    let made_of: Vec<_> = made_of
        .map(|message| (message.id.as_ref() as &str, edits_of(message)))
        .collect();
    let made_of = made_of_all(made_of);
    let name: SharedString = format!("chat/{}", of.chat_id).into();
    if let Some(known) = known(&name, made_of, cx) {
        return known;
    }
    let messages = &of.chat.read(cx).messages;
    let replies = messages.iter().filter(|message| message.is_reply());
    let edits: Vec<Edits> = replies.map(Edits::of).collect();
    add_up(of, name, made_of, edits, cx)
}

/// The sum of `made_of`, or the one before it while that is added up.
fn known(name: &SharedString, made_of: u64, cx: &mut App) -> Option<Rc<Parted>> {
    if !cx.has_global::<Sums>() {
        cx.set_global(Sums::default());
    }
    let kept = cx.global::<Sums>().0.get(name)?;
    (kept.of == made_of || kept.next == Some(made_of)).then(|| kept.parted.clone())
}

fn add_up(
    of: &Of,
    name: SharedString,
    made_of: u64,
    edits: Vec<Edits>,
    cx: &mut App,
) -> Rc<Parted> {
    let few = edits.iter().map(Edits::lines).sum::<usize>() <= FEW;
    if few {
        let parted = Parted::new(Parted::of(&edits));
        let kept = Kept {
            of: made_of,
            parted: parted.clone(),
            next: None,
        };
        cx.global_mut::<Sums>().0.insert(name, kept);
        return parted;
    }
    let kept = cx.global_mut::<Sums>().0.entry(name.clone()).or_default();
    kept.next = Some(made_of);
    let before = kept.parted.clone();
    let of = of.clone();
    let sum = cx.background_spawn(async move { Parted::of(&edits) });
    cx.spawn(async move |cx| {
        let sum = sum.await;
        cx.update(|cx| {
            let kept = cx.global_mut::<Sums>().0.entry(name).or_default();
            // Only the newest counts, whichever ends last.
            if kept.next == Some(made_of) {
                let next = Kept {
                    of: made_of,
                    parted: Parted::new(sum),
                    next: None,
                };
                // Every line the chat changed goes with the sum before.
                if let Ok(before) = Rc::try_unwrap(std::mem::replace(kept, next).parted) {
                    cx.background_spawn(async move { drop(before) }).detach();
                }
            }
            opened::moved(&of, cx);
        });
    })
    .detach();
    before
}
