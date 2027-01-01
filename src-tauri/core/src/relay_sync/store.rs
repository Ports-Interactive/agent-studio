//! Saving what a poll merged into this computer's chats, beside the changes the window asks for.
//!
//! The merge read each chat's saved copy before its requests went out. One the window saved again
//! since is merged again over that save, with the copy the merge read as their base, as the window
//! merged a reply that finished meanwhile; the result goes out with the next poll.
use super::{
    chats,
    json::{same, same_opt},
    settings, window, Sync, EVENT,
};
use crate::chat_files::{Found, WORKSPACE};
use crate::App;
use serde_json::{value::RawValue, Value};
use std::collections::{HashMap, HashSet};

/// What a poll saved: the chats it wrote and removed, whether it changed the settings, whether a chat
/// got others for its next message, the chats it merged again over a save of the window's, which the
/// next poll publishes, and the files of the others.
#[derive(Default, Clone)]
pub(super) struct Saved {
    pub written: Vec<String>,
    pub removed: Vec<String>,
    pub meta: bool,
    pub chosen: bool,
    pub again: Vec<String>,
    /// The marks of the files that hold the chats just as the poll merged them (`Entry::mark`).
    pub marks: HashMap<String, Value>,
}

/// What the window hears of a save of the sync's: the chats it changed or added, those it removed,
/// and whether it changed the settings.
#[derive(serde::Serialize, Clone, Default, Debug)]
pub struct Told {
    pub chats: Vec<String>,
    pub removed: Vec<String>,
    pub meta: bool,
}

/// Saves `apply` and removes `forget`, as the merge gave them over `read`, the copies it read, and
/// the settings `meta` over `read_meta`.
#[allow(clippy::too_many_arguments)]
pub(super) async fn apply(
    app: &App,
    sync: &Sync,
    read: &HashMap<String, Value>,
    apply: Vec<(String, Value)>,
    forget: Vec<String>,
    meta: Option<Value>,
    read_meta: &Value,
) -> Result<Saved, String> {
    if apply.is_empty() && forget.is_empty() && meta.is_none() {
        return Ok(Saved::default());
    }
    let app = app.clone();
    let read: HashMap<String, Value> = apply
        .iter()
        .map(|(id, _)| id)
        .chain(&forget)
        .filter_map(|id| read.get(id).map(|copy| (id.clone(), copy.clone())))
        .collect();
    let read_meta = read_meta.clone();
    let _ = sync;
    let saved = crate::panics::spawn_blocking(move || {
        let sync = app.state::<Sync>();
        save(&app, &sync.views, &read, apply, forget, meta, &read_meta)
    })
    .await
    .map_err(|_| "Cannot save the workspace")??;
    Ok(saved)
}

fn save(
    app: &App,
    views: &std::sync::Mutex<window::Views>,
    read: &HashMap<String, Value>,
    apply: Vec<(String, Value)>,
    forget: Vec<String>,
    meta: Option<Value>,
    read_meta: &Value,
) -> Result<Saved, String> {
    let told = crate::with_workspace(app, |root, held| {
        let listed = match WORKSPACE
            .read(root)
            .map_err(|_| "Cannot read the saved workspace")?
        {
            Found::Listed(listed) => listed,
            // A computer that never saved a workspace starts one with what the sync takes in, but
            // not one whose list is gone beside its chats (`fresh_list`).
            Found::Nothing => crate::workspace_file::fresh_list(root)?,
            Found::Whole => return Err("Cannot read the saved workspace".into()),
        };
        let entries: HashMap<&str, &crate::chat_files::Entry> = listed
            .chats
            .iter()
            .map(|chat| (chat.id.as_str(), chat))
            .collect();
        let current = |id: &str| -> Result<Option<(String, Value)>, String> {
            let Some(entry) = entries.get(id) else {
                return Ok(None);
            };
            let text = WORKSPACE
                .text(root, entry)
                .map_err(|_| "Cannot read the saved workspace")?;
            let value =
                serde_json::from_str(&text).map_err(|_| "Cannot read the saved workspace")?;
            Ok(Some((text, value)))
        };
        let mut saved = Saved::default();
        // Those that are saved as the poll merged them.
        let mut exact: HashSet<String> = HashSet::new();
        // The texts to write, by id, and those that go.
        let mut texts: HashMap<String, Box<RawValue>> = HashMap::new();
        let mut gone: HashSet<String> = HashSet::new();
        let mut before: HashMap<String, Option<String>> = HashMap::new();
        let put =
            |chat: &Value, texts: &mut HashMap<String, Box<RawValue>>| -> Result<(), String> {
                let id = chat
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or("Invalid workspace")?
                    .to_owned();
                let text = serde_json::value::to_raw_value(chat)
                    .map_err(|_| "Cannot serialize workspace")?;
                texts.insert(id, text);
                Ok(())
            };
        let again = |id: &str,
                     now: Option<&Value>,
                     merged: Option<Value>,
                     texts: &mut HashMap<String, Box<RawValue>>,
                     gone: &mut HashSet<String>|
         -> Result<Vec<String>, String> {
            // The copy the merge read is the base of the window's save and of the merge.
            let base: Vec<&Value> = read.get(id).into_iter().collect();
            let local: Vec<&Value> = now.into_iter().collect();
            let remote: Vec<&Value> = merged.iter().collect();
            let results = chats::merge_since(&base, &local, &remote);
            let mut ids = Vec::new();
            let mut kept = false;
            for chat in &results {
                if let Some(problem) = super::schema::conversation_problem(chat) {
                    return Err(format!("A merged chat is not valid ({problem})."));
                }
                kept |= chat.get("id").and_then(Value::as_str) == Some(id);
                put(chat, texts)?;
                if let Some(result) = chat.get("id").and_then(Value::as_str) {
                    ids.push(result.to_owned());
                }
            }
            if !kept {
                gone.insert(id.to_owned());
            }
            Ok(ids)
        };
        for (id, merged) in apply {
            let now = current(&id)?;
            // Also where the same were chosen again, which a message that waits goes with from then on.
            saved.chosen |= ["settings", "chosenAt"].iter().any(|name| {
                let own = now.as_ref().and_then(|(_, chat)| chat.get(*name));
                !same_opt(own, merged.get(*name))
            });
            before.insert(id.clone(), now.as_ref().map(|(text, _)| text.clone()));
            let unchanged = match (read.get(&id), &now) {
                (Some(copy), Some((_, value))) => same(copy, value),
                (None, None) => true,
                _ => false,
            };
            if unchanged {
                put(&merged, &mut texts)?;
                exact.insert(id);
            } else {
                let ids = again(
                    &id,
                    now.as_ref().map(|(_, v)| v),
                    Some(merged),
                    &mut texts,
                    &mut gone,
                )?;
                saved.again.extend(ids);
            }
        }
        for id in forget {
            let now = current(&id)?;
            let Some((text, value)) = now else {
                continue;
            };
            before.insert(id.clone(), Some(text));
            if read.get(&id).is_some_and(|copy| same(copy, &value)) {
                gone.insert(id);
            } else {
                let ids = again(&id, Some(&value), None, &mut texts, &mut gone)?;
                saved.again.extend(ids);
            }
        }
        // The settings, merged again over the window's where it changed them meanwhile.
        let saved_meta = window::shared(&listed.rest);
        let mut index = listed.rest.clone();
        if let Some(meta) = meta {
            let next = if settings::same_meta(&saved_meta, read_meta) {
                meta
            } else {
                saved.meta = true;
                Value::Object(settings::merge_since(read_meta, &saved_meta, &meta)?)
            };
            if !settings::same_meta(&saved_meta, &next) {
                index = window::with_shared(&listed.rest, &next);
                saved.meta = true;
            }
        }
        // Nothing changed: the merge gave what is saved.
        texts.retain(|id, text| {
            before
                .get(id)
                .and_then(Option::as_ref)
                .is_none_or(|was| was != text.get())
        });
        if texts.is_empty() && gone.is_empty() && !saved.meta {
            return Ok(None);
        }
        let mut order: Vec<&str> = listed
            .chats
            .iter()
            .map(|chat| chat.id.as_str())
            .filter(|id| !gone.contains(*id))
            .collect();
        let listed_ids: HashSet<&str> = order.iter().copied().collect();
        let mut added: Vec<&String> = texts
            .keys()
            .filter(|id| !listed_ids.contains(id.as_str()) && !gone.contains(*id))
            .collect();
        added.sort();
        order.extend(added.iter().map(|id| id.as_str()));
        let chats: Vec<(&str, Option<&RawValue>)> = order
            .iter()
            .map(|id| (*id, texts.get(*id).map(|text| &**text)))
            .collect();
        let index = crate::workspace_file::index_of(Value::Object(index))?;
        // A window reading the chats as it opens goes on, as with a reply's record (reply_record.rs).
        crate::workspace_file::save_keeping_reads(root, held, &index, &chats)?;
        if let Ok(Found::Listed(now)) = WORKSPACE.read(root) {
            let exact = now.chats.iter().filter(|chat| exact.contains(&chat.id));
            saved.marks = exact.map(|chat| (chat.id.clone(), chat.mark())).collect();
        }
        // Each interface builds on what it holds, until it takes these.
        let mut views = views.lock().map_err(|_| "Sync state failed")?;
        for view in views.others(None) {
            for id in texts.keys() {
                let was = before.get(id).cloned().flatten();
                view.synced(id, was.as_deref());
            }
            for id in &gone {
                if let Some(Some(was)) = before.get(id) {
                    view.unsaved(id, was);
                }
            }
            if saved.meta {
                view.meta_synced(&saved_meta);
            }
        }
        let mut written: Vec<String> = texts.keys().cloned().collect();
        written.sort();
        let mut removed: Vec<String> = gone.into_iter().collect();
        removed.sort();
        saved.written = written;
        saved.removed = removed;
        Ok(Some(saved))
    })?;
    let Some(saved) = told else {
        return Ok(Saved::default());
    };
    // What another device changed may have something to send: a message it queued, one that waits in a
    // chat that got an account of this computer, or a plan to go on after a usage limit that it
    // cancelled.
    crate::sends::changed(app, &saved.written, saved.meta || saved.chosen);
    crate::worktrees::tending::synced(app, &saved.written);
    if let Some(records) = app.try_state::<crate::reply_record::Records>() {
        records.arrived(&saved.written);
    }
    // A chat deleted on another device lets its CLI go here, and what its work held.
    for chat in &saved.removed {
        let (app, chat) = (app.clone(), chat.clone());
        crate::runtime::spawn(async move {
            let release = crate::requests::release(&app, &chat, true);
            let _ = crate::panics::caught(release).await;
        });
    }
    let _ = app.emit(
        EVENT,
        Told {
            chats: saved.written.clone(),
            removed: saved.removed.clone(),
            meta: saved.meta,
        },
    );
    Ok(saved)
}
