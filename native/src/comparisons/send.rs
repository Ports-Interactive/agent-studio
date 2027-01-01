//! Sending the task of a comparison (`sendComparison` in src/routes/+page.svelte): a chat per run,
//! each in a git worktree of the folder made from one snapshot of it, or without a folder in a
//! Standalone folder of its own. Runs that share nothing start together, or one after another, where
//! the app starts each next one itself (the core's sends/watch.rs).
use super::{
    dialog,
    draft::{Comparing, Draft, cannot_run},
    list,
};
use crate::{
    client::Host,
    composer, format,
    model::{
        ChatSettings, HasModel, Image, Letter, Location, Place, names, naming, new_id,
        settings::{Comparison, ComparisonRun},
        user_message,
    },
};
use gpui_kit::{App, AsyncApp, SharedString, Task};
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// How much of its task a comparison goes by until it is named.
const WORDS: usize = 80;

#[derive(Deserialize)]
struct Made {
    worktrees: Vec<MadeWorktree>,
}

#[derive(Deserialize)]
struct MadeWorktree {
    path: SharedString,
    branch: SharedString,
}

/// What goes: the task, and how it is run.
struct Order {
    scratch: SharedString,
    text: String,
    images: Vec<Image>,
    location: Option<Location>,
    draft: Draft,
}

/// Sends the task of the new chat shown to its runs. Answers whether they began, after which nothing
/// written there is needed any more; why they did not shows over the composer's tools.
pub(super) fn send(text: &str, images: Vec<Image>, cx: &mut App) -> Task<bool> {
    let comparing = Comparing::of(cx);
    let scratch = Comparing::scratch(cx);
    let draft = Comparing::draft(cx).cloned();
    let Some((scratch, draft)) = scratch.zip(draft) else {
        return Task::ready(false);
    };
    let text = text.trim().to_owned();
    let is_preparing = comparing.read(cx).preparing.is_some();
    if is_preparing || (text.is_empty() && images.is_empty()) {
        return Task::ready(false);
    }
    let location = cx.model().next.read(cx).location(cx);
    let trouble = match draft.total() {
        0 | 1 => Some("Add another run.".to_owned()),
        _ => {
            let choices: Vec<ChatSettings> = draft
                .choices
                .iter()
                .map(|choice| choice.settings.clone())
                .collect();
            let mut choices = choices.iter();
            choices.find_map(|settings| cannot_run(settings, location.as_ref(), cx))
        }
    };
    if let Some(trouble) = trouble {
        comparing.update(cx, |comparing, cx| {
            comparing.say(Some((scratch, trouble.into())), cx)
        });
        return Task::ready(false);
    }
    comparing.update(cx, |comparing, cx| {
        comparing.preparing = Some(scratch.clone());
        comparing.say(None, cx);
    });
    let order = Order {
        scratch: scratch.clone(),
        text,
        images,
        location,
        draft,
    };
    cx.spawn(async move |cx| {
        let id = new_id();
        let began = match worktrees(&order, &id, cx).await {
            Ok(made) => {
                let folders = made.is_some();
                let began = begin(order, id.clone(), made, cx).await;
                if began.is_err() && folders {
                    // Nothing works in them.
                    let _ = cx.update(|cx| dialog::remove(&id, cx)).await;
                }
                began
            }
            Err(error) => Err(error),
        };
        cx.update(|cx| {
            comparing.update(cx, |comparing, cx| {
                comparing.preparing = None;
                let trouble = began.as_ref().err();
                let trouble = trouble.map(|trouble| (scratch, trouble.clone().into()));
                comparing.say(trouble, cx);
            });
            began.is_ok()
        })
    })
}

/// Makes a worktree of the task's folder for each run, or none where it has no folder.
async fn worktrees(
    order: &Order,
    id: &str,
    cx: &mut AsyncApp,
) -> Result<Option<Vec<MadeWorktree>>, String> {
    let folder = order.location.as_ref().filter(|it| it.has_folder());
    let Some(folder) = folder else {
        return Ok(None);
    };
    let count = order.draft.total();
    let asked = cx.update(|cx| {
        let model = cx.model();
        let environment = &folder.environment_id;
        if model.workspace.read(cx).host_of_environment(environment) != Host::Here {
            return Err("Compare in a project folder from Agent Studio on its computer.");
        }
        let asked = json!({ "environmentId": environment, "path": folder.path,
            "comparisonId": id, "count": count });
        Ok(model
            .client
            .call::<Made>("create_comparison_worktrees", asked))
    });
    let made = asked?.await?.worktrees;
    if made.len() != count {
        return Err("The worktrees of these runs were not made.".into());
    }
    Ok(Some(made))
}

/// Adds the chats of the runs, each holding the task, and their comparison, goes there, and starts
/// them. Where they cannot be saved none of them is, and the task stays where it was written.
async fn begin(
    order: Order,
    id: SharedString,
    made: Option<Vec<MadeWorktree>>,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let now = format::iso(format::now());
    let words: String = order.text.chars().take(WORDS).collect();
    let title = match words.as_str() {
        "" => "Image conversation",
        words => words,
    };
    let message = || {
        let mut message = user_message(&order.text);
        if !order.images.is_empty() {
            message.insert("images".into(), json!(order.images));
        }
        Value::Object(message)
    };
    let chats: Vec<(SharedString, ChatSettings, Value)> = order
        .draft
        .runs()
        .enumerate()
        .map(|(at, settings)| {
            let chat = new_id();
            let mut whole = json!({
                "id": chat, "settings": settings, "title": title, "titleStatus": "pending",
                "createdAt": now, "updatedAt": now, "messages": [message()],
            });
            if let Some(location) = &order.location {
                let mut location = location.clone();
                if let Some(made) = made.as_ref().and_then(|made| made.get(at)) {
                    location.path = made.path.clone();
                }
                whole["location"] = json!(location);
            }
            (chat, settings.clone(), whole)
        })
        .collect();
    let runs = chats.iter().enumerate().map(|(at, (chat, ..))| {
        let made = made.as_ref().and_then(|made| made.get(at));
        ComparisonRun {
            conversation_id: chat.clone(),
            worktree: made.map(|_| at as u64),
            branch: made.map(|made| made.branch.clone()),
        }
    });
    let comparison = Comparison {
        id,
        created_at: now.clone().into(),
        location: order.location.clone(),
        isolation: if made.is_some() {
            "worktree"
        } else {
            "standalone"
        }
        .into(),
        runs: runs.collect(),
        one_at_a_time: order.draft.one_at_a_time.then_some(true),
        at: now.into(),
        ..Comparison::default()
    };
    let whole = chats.iter().map(|(.., whole)| whole.clone()).collect();
    let saved = cx.update(|cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, _| {
            workspace.add_all(whole, move |raw| list::add(raw, &comparison))
        })
    });
    saved.await?;
    cx.update(|cx| start(order, chats, cx));
    Ok(())
}

/// Starts the runs whose turn it is and goes to them.
fn start(order: Order, chats: Vec<(SharedString, ChatSettings, Value)>, cx: &mut App) {
    let model = cx.model().clone();
    // One that waits for its turn holds the task alone, which its start then answers.
    let started = if order.draft.one_at_a_time {
        1
    } else {
        chats.len()
    };
    for (chat, settings, whole) in &chats[..started] {
        let letter = Letter {
            message: Some(whole["messages"][0].clone()),
            model_name: names::sent_model_name(settings, cx),
            ..Letter::default()
        };
        let sending = model
            .replies
            .update(cx, |replies, cx| replies.send(chat, letter, cx));
        composer::says(sending, cx);
    }
    let Some((lead, ..)) = chats.first() else {
        return;
    };
    // Its user may have gone elsewhere while the worktrees were made.
    let shown = Comparing::scratch(cx).as_ref() == Some(&order.scratch);
    if shown {
        model
            .nav
            .update(cx, |nav, cx| nav.becomes(Place::Chat(lead.clone()), cx));
    }
    model
        .next
        .update(cx, |next, cx| next.drop_scratch(&order.scratch, cx));
    let runs = chats.iter().map(|(chat, ..)| chat.clone()).collect();
    name(runs, order.location, order.text, cx);
}

/// Names a comparison: its first run by its agent, whose title the others take
/// (`nameComparison`).
fn name(runs: Vec<SharedString>, folder: Option<Location>, text: String, cx: &mut App) {
    let Some(lead) = runs.first().cloned() else {
        return;
    };
    let named = naming::name(&lead, &text, cx);
    cx.spawn(async move |cx| {
        named.await;
        cx.update(|cx| {
            let workspace = cx.model().workspace.clone();
            let named = workspace.read(cx).row(&lead).cloned();
            let status = named.as_ref().and_then(|named| named.title_status.clone());
            let (Some(named), Some(status)) = (named, status) else {
                return;
            };
            if status == "pending" {
                return;
            }
            let source = named.field("titleSource").cloned();
            workspace.update(cx, |workspace, cx| {
                for run in &runs[1..] {
                    let row = workspace.row(run);
                    let waits = row.and_then(|row| row.title_status.as_deref());
                    if waits != Some("pending") {
                        continue;
                    }
                    let change = |raw: &mut Map<String, Value>| {
                        raw.insert("title".into(), named.title.to_string().into());
                        raw.insert("titleStatus".into(), status.to_string().into());
                        if let Some(source) = &source {
                            raw.insert("titleSource".into(), source.clone());
                        }
                    };
                    workspace.change_chat(run, change, cx);
                }
            });
            naming::choose_icon(&lead, folder, &text, cx);
        });
    })
    .detach();
}

/// Starts a run that waits for its turn, now (`startWaitingRun`).
pub(super) fn start_waiting(chat: &SharedString, cx: &mut App) {
    let model = cx.model().clone();
    let workspace = model.workspace.read(cx);
    let row = workspace.row(chat).filter(|row| {
        let mut messages = row.tail();
        !messages.any(|message| message.is_reply())
    });
    let Some(settings) = row.map(|row| row.settings.clone()) else {
        return;
    };
    let letter = Letter {
        model_name: names::sent_model_name(&settings, cx),
        ..Letter::default()
    };
    let sending = model
        .replies
        .update(cx, |replies, cx| replies.send(chat, letter, cx));
    composer::says(sending, cx);
}
