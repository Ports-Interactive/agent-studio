//! Messages on their way back into a chat's composer: one a rewind took out, and Undo rewind takes
//! back while it is as the rewind left it (`returnToComposer` in src/routes/+page.svelte), and
//! queued ones.
use super::{
    drafts::{
        Drafts,
        saved::{Content, Key},
    },
    images::Attached,
    mentions,
    queue::{Returning, returned},
};
use crate::model::{HasModel, Message};
use gpui_kit::{App, Global, SharedString};
use std::{collections::HashMap, ops::Range};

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

/// The places of `text` in `draft` where it stands as what came back into that does (`returned`): a paragraph by
/// itself. None for no text.
fn places(draft: &str, text: &str) -> Vec<Range<usize>> {
    let (text, blank) = (text.trim(), [' ', '\t']);
    if text.is_empty() {
        return Vec::new();
    }
    let found = draft.match_indices(text).map(|(at, _)| at..at + text.len());
    let alone = |at: &Range<usize>| {
        let before = draft[..at.start].trim_end_matches(blank);
        let after = draft[at.end..].trim_start_matches(blank);
        let begins = before.trim().is_empty() || before.ends_with("\n\n");
        begins && (after.trim().is_empty() || after.starts_with("\n\n"))
    };
    found.filter(alone).collect()
}

/// How often `text` stands in `draft` so.
pub fn stands(draft: &str, text: &str) -> usize {
    places(draft, text).len()
}

/// `draft` without the first of `text` that stands in it, and without the images called `ids`.
pub fn without(draft: Content, text: &str, ids: &[SharedString]) -> Content {
    let rest = match places(&draft.text, text).into_iter().next() {
        None => draft.text.to_string(),
        Some(at) => {
            let around = [
                draft.text[..at.start].trim_end(),
                draft.text[at.end..].trim_start(),
            ];
            let left: Vec<&str> = around.into_iter().filter(|own| !own.is_empty()).collect();
            left.join("\n\n")
        }
    };
    let is_other = |own: &Attached| !ids.contains(&own.id);
    let content = Content {
        images: draft.images.into_iter().filter(is_other).collect(),
        text: rest.into(),
        ..draft
    };
    content.kept()
}

/// `message` whole, with what `draft` still has of it, as it came back into that before or was sent from it, and
/// `draft` without that. Its images are `named` so there, and stay so.
pub fn whole(
    draft: Content,
    mut message: Returning,
    named: &[SharedString],
) -> (Content, Returning) {
    for (image, name) in message.images.iter_mut().zip(named) {
        if let Some(there) = draft.images.iter().find(|own| own.id == *name) {
            *image = there.clone();
        }
    }
    (without(draft, &message.text, named), message)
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
) {
    let draft = content(chat, cx);
    let earlier = kept(cx).get(chat).cloned();
    let base = match &earlier {
        Some(earlier) if Some(&earlier.rewind) == last && is_as_left(&draft, &earlier.after) => {
            earlier.before.clone()
        }
        _ => draft,
    };
    let after = ahead(chat, base.clone(), Returning::sent(message, reply), cx);
    replace(chat, after.clone(), cx);
    let placed = Placed {
        rewind: rewind.clone(),
        before: base,
        after,
    };
    kept(cx).insert(chat.clone(), placed);
}

/// Undo rewind takes the message it returned back out of the composer of `chat`, while it is as the
/// rewind `rewind` left it.
pub fn take_back(chat: &SharedString, rewind: &SharedString, cx: &mut App) {
    let placed = kept(cx).remove(chat);
    let own = placed.filter(|placed| placed.rewind == *rewind);
    if let Some(own) = own.filter(|own| is_as_left(&content(chat, cx), &own.after)) {
        replace(chat, own.before, cx);
    }
}

/// A message goes from the chat, which ends the chance to undo its rewind.
pub fn ends(chat: &str, cx: &mut App) {
    if cx.has_global::<Kept>() {
        kept(cx).remove(chat);
    }
}
