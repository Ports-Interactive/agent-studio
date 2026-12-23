//! Messages on their way back into a chat's composer: one a rewind took out, and Undo rewind takes
//! back while it is as the rewind left it (`returnToComposer` in src/routes/+page.svelte), and
//! queued ones.
use super::{
    drafts::{
        Drafts,
        saved::{Content, Key},
    },
    mentions,
    queue::{Returning, returned},
};
use crate::model::{HasModel, Message};
use gpui_kit::{App, Global, SharedString};
use std::collections::HashMap;

/// What a rewind put in a chat's composer, and what it replaced there.
#[derive(Clone, Debug)]
struct Placed {
    /// The rewind, by when it was made.
    rewind: SharedString,
    before: Content,
    after: Content,
}

#[derive(Default)]
struct Kept(HashMap<SharedString, Placed>);

impl Global for Kept {}

fn kept(cx: &mut App) -> &mut HashMap<SharedString, Placed> {
    if !cx.has_global::<Kept>() {
        cx.set_global(Kept::default());
    }
    &mut cx.global_mut::<Kept>().0
}

/// Whether a composer still holds what a rewind put there: the same text and images.
fn is_as_left(now: &Content, left: &Content) -> bool {
    let ids = |content: &Content| -> Vec<SharedString> {
        let images = content.images.iter();
        images.map(|image| image.id.clone()).collect()
    };
    now.text == left.text && ids(now) == ids(left)
}

fn content(chat: &str, cx: &mut App) -> Content {
    let drafts = Drafts::of(cx);
    drafts.read(cx).content(&Key::chat(chat))
}

fn replace(chat: &str, content: Content, cx: &mut App) {
    let drafts = Drafts::of(cx);
    drafts.update(cx, |drafts, cx| {
        drafts.replace(&Key::chat(chat), content, cx);
    });
}

/// `draft` with `message` ahead of it, in the composer of `chat`.
pub fn ahead(chat: &str, draft: Content, message: Returning, cx: &App) -> Content {
    let workspace = cx.model().workspace.read(cx);
    let row = workspace.row(chat);
    let settings = row.map(|row| row.settings.clone()).unwrap_or_default();
    let location = row.and_then(|row| row.location.as_ref());
    let scope = mentions::scope(&settings, location, Some(chat), "");
    let connection = settings.connection_id.as_ref();
    returned(draft, message, connection, scope.into())
}

/// Puts what `chat`'s composer held back, for a rewind that could not be saved.
pub struct Undo {
    chat: SharedString,
    /// What it held as this was made, and what it was left with.
    before: Content,
    after: Content,
    placed: Option<Placed>,
}

impl Undo {
    pub fn undo(self, cx: &mut App) {
        if is_as_left(&content(&self.chat, cx), &self.after) {
            replace(&self.chat, self.before, cx);
        }
        let kept = kept(cx);
        match self.placed {
            Some(placed) => kept.insert(self.chat, placed),
            None => kept.remove(&self.chat),
        };
    }
}

/// Puts the user's message `message`, which a rewind took out of `chat` with the reply it got, back
/// into the chat's composer: ahead of its draft, in place of one an earlier rewind returned there
/// that is still as it was. `last` is the rewind the chat had until then, and `rewind` this one,
/// both by when they were made.
pub fn give_back(
    chat: &SharedString,
    last: Option<&SharedString>,
    rewind: &SharedString,
    message: &Message,
    reply: Option<&Message>,
    cx: &mut App,
) -> Undo {
    let draft = content(chat, cx);
    let earlier = kept(cx).get(chat).cloned();
    let base = match &earlier {
        Some(earlier) if Some(&earlier.rewind) == last && is_as_left(&draft, &earlier.after) => {
            earlier.before.clone()
        }
        _ => draft.clone(),
    };
    let after = ahead(chat, base.clone(), Returning::sent(message, reply), cx);
    replace(chat, after.clone(), cx);
    let placed = Placed {
        rewind: rewind.clone(),
        before: base,
        after: after.clone(),
    };
    kept(cx).insert(chat.clone(), placed);
    Undo {
        chat: chat.clone(),
        before: draft,
        after,
        placed: earlier,
    }
}

/// Undo rewind takes the message it returned back out of the composer of `chat`, while it is as the
/// rewind `rewind` left it.
pub fn take_back(chat: &SharedString, rewind: &SharedString, cx: &mut App) -> Undo {
    let placed = kept(cx).remove(chat);
    let draft = content(chat, cx);
    let own = placed
        .as_ref()
        .filter(|placed| placed.rewind == *rewind && is_as_left(&draft, &placed.after));
    let after = own.map_or_else(|| draft.clone(), |placed| placed.before.clone());
    if own.is_some() {
        replace(chat, after.clone(), cx);
    }
    Undo {
        chat: chat.clone(),
        before: draft,
        after,
        placed,
    }
}

/// A message goes from the chat, which ends the chance to undo its rewind.
pub fn ends(chat: &str, cx: &mut App) {
    if cx.has_global::<Kept>() {
        kept(cx).remove(chat);
    }
}
