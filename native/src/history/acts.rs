//! Changing what a chat holds, each time in the chat as it is saved, which the window then shows. One
//! change of a chat is under way at a time, whoever asked for it.
use super::{
    forks,
    rewinds::{self, Marked},
    tell,
};
use crate::{
    chat,
    client::Client,
    composer, format,
    model::{HasModel, Message, Place, Workspace},
    sidebar,
    work::within,
};
use futures::channel::oneshot;
use gpui_kit::{App, AppContext as _, AsyncApp, Entity, Global, SharedString, Task};
use serde_json::{Value, json, value::RawValue};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Doing {
    Changes,
    Copies,
    /// Its last message is answered again: the reply that failed goes, and another comes.
    Answers,
}

/// The chats whose history changes now, and those being copied: one may be both, each for itself.
#[derive(Default)]
struct Busy(HashMap<SharedString, Vec<Doing>>);

impl Global for Busy {}

fn doing<'a>(chat: &str, cx: &'a App) -> &'a [Doing] {
    let busy = cx.try_global::<Busy>().and_then(|busy| busy.0.get(chat));
    busy.map_or(&[], Vec::as_slice)
}

pub fn is_busy(chat: &str, cx: &App) -> bool {
    !doing(chat, cx).is_empty()
}

pub fn is_changing(chat: &str, cx: &App) -> bool {
    let mut doing = doing(chat, cx).iter();
    doing.any(|own| matches!(own, Doing::Changes | Doing::Answers))
}

pub fn is_answering(chat: &str, cx: &App) -> bool {
    doing(chat, cx).contains(&Doing::Answers)
}

pub fn answers(chat: &SharedString, cx: &mut App) {
    begin(chat, Doing::Answers, cx);
}

pub fn answered(chat: &SharedString, cx: &mut App) {
    end(chat, Doing::Answers, cx);
}

fn begin(chat: &SharedString, doing: Doing, cx: &mut App) {
    let busy = &mut cx.default_global::<Busy>().0;
    busy.entry(chat.clone()).or_default().push(doing);
    changed(cx);
}

fn end(chat: &str, doing: Doing, cx: &mut App) {
    let busy = &mut cx.default_global::<Busy>().0;
    if let Some(own) = busy.get_mut(chat) {
        if let Some(at) = own.iter().position(|own| *own == doing) {
            own.swap_remove(at);
        }
        if own.is_empty() {
            busy.remove(chat);
        }
    }
    changed(cx);
}

/// What shows the chat is drawn again: it offers other things while its history changes.
fn changed(cx: &mut App) {
    let workspace = cx.model().workspace.clone();
    workspace.update(cx, |_, cx| cx.notify());
}

/// Whether the chat's history stays as it is for now: a reply runs, messages wait to be sent, or it
/// changes already.
pub fn is_held(chat: &str, cx: &App) -> bool {
    let workspace = cx.model().workspace.read(cx);
    let runs = workspace.row(chat);
    let runs = runs.is_some_and(|row| row.running().is_some());
    let mut queued = workspace.settings().queued_messages.iter();
    let waits = queued.any(|queued| queued.conversation_id == chat && queued.held != Some(true));
    runs || waits || is_busy(chat, cx)
}

type Done = Task<Result<(), SharedString>>;

/// Says why `done` failed, once it did.
pub fn told(done: Done, cx: &mut App) {
    cx.spawn(async move |cx| {
        if let Err(error) = done.await {
            cx.update(|cx| tell(error, cx));
        }
    })
    .detach();
}

/// The images of `message` neither this computer nor the relay has, by their ids.
fn lost(chat: &str, message: &str, cx: &App) -> Task<HashSet<SharedString>> {
    let model = cx.model();
    let held = model.workspace.read(cx).held(chat);
    let message = held
        .as_ref()
        .and_then(|chat| chat.read(cx).message(message));
    let images = message.into_iter().flat_map(|message| &message.images);
    let read = images.map(|image| {
        let hash = json!({ "hash": image.hash });
        (image.id.clone(), model.client.read("read_chat_image", hash))
    });
    let read: Vec<_> = read.collect();
    cx.background_spawn(async move {
        let mut lost = HashSet::new();
        for (id, read) in read {
            if read.await.map_or(true, |bytes| bytes.is_empty()) {
                lost.insert(id);
            }
        }
        lost
    })
}

/// Edits the chat as it is saved, and gives what `edit` answered.
async fn edited<T: Send + 'static>(
    workspace: &Entity<Workspace>,
    chat: &SharedString,
    edit: impl FnOnce(&mut Value, &str) -> Result<T, String> + Send + 'static,
    cx: &mut AsyncApp,
) -> Result<T, SharedString> {
    let (gives, given) = oneshot::channel();
    let edit = move |saved: &mut Value| {
        let _ = gives.send(edit(saved, &format::iso(format::now()))?);
        Ok(())
    };
    let saved = workspace.update(cx, |workspace, _| workspace.edit_chat(chat, edit));
    saved.await.map_err(SharedString::from)?;
    let answer = given.await;
    answer.map_err(|_| "This chat could not be changed.".into())
}

/// A sub-agent whose reply `chat` has no more is open in no tab, and nobody goes back to it.
fn forgets_agents(chat: &SharedString, cx: &mut App) {
    let model = cx.model();
    let Some(held) = model.workspace.read(cx).held(chat) else {
        return;
    };
    let is_gone = |place: &&Place| {
        let own = matches!(place, Place::Agent { chat: of, .. } if of == chat);
        own && matches!(place, Place::Agent { id, .. } if within::known(held.read(cx), id).is_none())
    };
    let gone = model.nav.read(cx).places().filter(is_gone);
    let gone: HashSet<Place> = gone.cloned().collect();
    let nav = model.nav.clone();
    nav.update(cx, |nav, cx| {
        nav.forget(|place| gone.contains(place), cx);
    });
}

/// The chat `chat` was changed: its CLI is let go, since its session has another history, and the user
/// goes on writing. What they have beside it stays as it is.
fn went_back(chat: &SharedString, cx: &mut App) {
    let model = cx.model().clone();
    let workspace = model.workspace.read(cx);
    let row = workspace.row(chat);
    let connection = row.and_then(|row| row.settings.connection_id.clone());
    if workspace.runs_here(connection.as_deref()) {
        let asked = json!({ "conversationId": chat, "closed": false });
        // It is asked as it is made, and one that has gone already answers with an error.
        drop(model.client.call::<Value>("release_conversation", asked));
    }
    chat::show_end(chat, cx);
    if model.nav.read(cx).chat() == Some(chat) {
        composer::focus(cx);
    }
    forgets_agents(chat, cx);
}

/// Rewinds the chat to before the user's message `message`, which returns to its composer.
pub fn rewind(chat: &SharedString, message: &SharedString, cx: &mut App) -> Done {
    begin(chat, Doing::Changes, cx);
    let lost = lost(chat, message, cx);
    let workspace = cx.model().workspace.clone();
    let (chat, message) = (chat.clone(), message.clone());
    cx.spawn(async move |cx| {
        let lost = lost.await;
        let edit = move |saved: &mut Value, now: &str| rewinds::rewind(saved, &message, now);
        let returned = edited(&workspace, &chat, edit, cx).await;
        cx.update(|cx| {
            end(&chat, Doing::Changes, cx);
            let returned = returned?;
            went_back(&chat, cx);
            let mut message = returned.message;
            message.images.retain(|image| !lost.contains(&image.id));
            let (last, reply) = (returned.last.as_ref(), returned.reply.as_ref());
            composer::give_back(&chat, last, &returned.rewind, &message, reply, cx);
            if !lost.is_empty() {
                let (images, them) = match lost.len() {
                    1 => ("image", "it"),
                    _ => ("images", "them"),
                };
                let count = lost.len();
                tell(
                    format!(
                        "{count} {images} of the rewound message could not be read. Undo rewind restores the message with {them}."
                    ),
                    cx,
                );
            }
            Ok(())
        })
    })
}

/// Puts back what the chat's rewind took out, and takes the message it returned from the composer.
pub fn undo_rewind(chat: &SharedString, cx: &mut App) -> Done {
    begin(chat, Doing::Changes, cx);
    let workspace = cx.model().workspace.clone();
    let chat = chat.clone();
    cx.spawn(async move |cx| {
        let undone = edited(&workspace, &chat, rewinds::undo, cx).await;
        cx.update(|cx| {
            end(&chat, Doing::Changes, cx);
            let rewind = undone?;
            went_back(&chat, cx);
            composer::take_back(&chat, &rewind, cx);
            Ok(())
        })
    })
}

/// Marks what is undone in the chat as it is saved, which the app has done already for one that runs here.
pub fn mark_undone(chat: &SharedString, marks: Vec<Marked>, cx: &mut App) -> Done {
    let workspace = cx.model().workspace.clone();
    let chat = chat.clone();
    cx.spawn(async move |cx| {
        let edit = move |saved: &mut Value, now: &str| rewinds::mark_undone(saved, &marks, now);
        edited(&workspace, &chat, edit, cx).await?;
        workspace.update(cx, |workspace, _| workspace.read_again(&chat));
        Ok(())
    })
}

/// The chat `chat` as it is saved, whole.
async fn saved(client: &Client, chat: &str) -> Result<Box<RawValue>, String> {
    let read = client
        .call::<Vec<Option<Box<RawValue>>>>("read_saved_chats", json!({ "ids": [chat] }))
        .await?;
    let read = read.into_iter().next().flatten();
    read.ok_or_else(|| "This chat is not saved on this computer.".into())
}

/// Copies the chat up to its reply `message`, or whole. The copy opens unless the user went on
/// elsewhere, or began writing in a new chat.
pub fn fork(chat: &SharedString, message: Option<&SharedString>, cx: &mut App) {
    if is_busy(chat, cx) {
        return;
    }
    begin(chat, Doing::Copies, cx);
    let model = cx.model().clone();
    let place = model.nav.read(cx).place().clone();
    let written = model.workspace.read(cx).saved();
    let (chat, message) = (chat.clone(), message.cloned());
    cx.spawn(async move |cx| {
        let copied = async {
            written.await;
            let source = saved(&model.client, &chat).await?;
            let copy = cx.background_spawn(async move {
                let source: Value = serde_json::from_str(source.get())
                    .map_err(|_| "This chat could not be read.")?;
                forks::fork(&source, message.as_deref(), &format::iso(format::now()))
            });
            let copy = copy.await?;
            let text = |name: &str| copy[name].as_str().unwrap_or_default().to_owned();
            let (id, title) = (SharedString::from(text("id")), text("title"));
            let added = model
                .workspace
                .update(cx, |workspace, _| workspace.add_whole(copy));
            added.await?;
            Ok::<_, String>((id, title))
        }
        .await;
        cx.update(|cx| {
            end(&chat, Doing::Copies, cx);
            match copied {
                Ok((id, title)) => {
                    sidebar::show(&id, cx);
                    let stays = *model.nav.read(cx).place() == place;
                    let writes = place == Place::NewChat && !composer::is_empty(cx);
                    if !stays || writes {
                        return tell(format!("“{title}” created in Active."), cx);
                    }
                    model.nav.update(cx, |nav, cx| nav.go(Place::Chat(id), cx));
                    composer::focus(cx);
                }
                Err(error) => tell(format!("Could not fork conversation: {error}"), cx),
            }
        });
    })
    .detach();
}

/// The user's own messages of the chat, for as long as it is held whole.
pub fn yours(chat: &[Message]) -> impl DoubleEndedIterator<Item = &Message> {
    chat.iter().filter(|message| rewinds::is_yours(message))
}
