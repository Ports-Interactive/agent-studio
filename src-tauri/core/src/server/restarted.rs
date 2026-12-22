//! What a server with no window changes in its chats as it starts, as the window did as it read them
//! (`restoreWorkspace` in src/lib/domain.ts and the start in src/routes/+page.svelte): a reply this
//! computer ran that its last stop left running ends as interrupted, as does one a later reply
//! followed, wherever it ran; a title still being chosen gives way to the one the chat has; and a chat
//! of an early release that names no folder gets its account's computer. The same reading tells what
//! the start lets go of: what deleted chats left (leases.rs) and the worktrees no chat works in.
use crate::{
    chats,
    folders::ChatLocation,
    relay_sync::{
        chats::{followed_past, INTERRUPTED},
        json::{list, text},
    },
    sends::places,
    workspace_file::Edited,
    App,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashSet;

/// What the start reads of each chat, the rest of it skipped as it is read.
#[derive(Deserialize)]
struct Head {
    #[serde(default)]
    id: Value,
    #[serde(default)]
    location: Value,
    #[serde(default, rename = "titleStatus")]
    title_status: Value,
    #[serde(default)]
    messages: Vec<Status>,
}

#[derive(Deserialize)]
struct Status {
    #[serde(default)]
    status: Value,
}

impl Head {
    /// Whether the start may change this chat, which `restart` then tells for certain.
    fn may_change(&self) -> bool {
        self.title_status == "pending"
            || self.location.is_null()
            || self
                .messages
                .iter()
                .any(|message| message.status == "running")
    }
}

/// What the saved chats tell the start once it changed them.
#[derive(Default)]
pub(super) struct Saved {
    /// Whether every chat could be read: only then do `ids` and `folders` name all there are,
    /// since what was not read must never pass for gone.
    pub complete: bool,
    /// The chats there are, as the list names them.
    pub ids: HashSet<String>,
    /// The folders they work in.
    pub folders: Vec<ChatLocation>,
    /// How many chats this start changed.
    pub changed: usize,
}

/// Makes the start's changes in the saved chats, one chat at a time, before the app runs anything:
/// `before` is the registry as it was saved and `after` as the start registered this computer in
/// it (fleet.rs), `host` this computer. A chat that cannot be read is left as it is.
pub(super) async fn settle(
    app: &App,
    before: Value,
    after: Value,
    host: String,
) -> Result<Saved, String> {
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Cannot locate app data")?;
    let read = crate::panics::spawn_blocking(move || {
        let mut saved = Saved::default();
        let mut changing = Vec::new();
        let rest = crate::saved::each(&root, |chat| {
            let Ok(head) = serde_json::from_str::<Head>(chat) else {
                return;
            };
            let Some(id) = head.id.as_str() else {
                return;
            };
            if head.may_change() {
                changing.push(id.to_owned());
            }
            let has_path = text(&head.location, "path").is_some_and(|path| !path.is_empty());
            if let Some(folder) = has_path
                .then(|| serde_json::from_value::<ChatLocation>(head.location).ok())
                .flatten()
            {
                saved.folders.push(folder);
            }
        });
        saved.complete = rest.is_some();
        saved.ids = crate::saved::ids(&root);
        (saved, changing)
    })
    .await
    .map_err(|_| "Cannot read the saved chats")?;
    let (mut saved, changing) = read;
    for id in changing {
        let (before, after, host, app_live) =
            (before.clone(), after.clone(), host.clone(), app.clone());
        let changed = chats::change_own(app, Some(&id), chats::By::App, move |text, _| {
            let mut chat: Value = serde_json::from_str(text).map_err(|_| "Unreadable chat")?;
            let live = |run: &str| crate::runner::live(&app_live, run);
            if !restart(&mut chat, &before, &after, &host, &live) {
                return Ok((Edited::default(), false));
            }
            let text = serde_json::to_string(&chat).map_err(|_| "Unreadable chat")?;
            Ok((
                Edited {
                    text: Some(text),
                    index: None,
                },
                true,
            ))
        })
        .await?;
        if changed == Some(true) {
            saved.changed += 1;
        }
    }
    Ok(saved)
}

/// The start's changes of one chat, as `restoreWorkspace` and the window's start made them on a
/// server, which leaves the replies of other computers running: whether it changed. `live` tells a
/// run this app holds.
pub(super) fn restart(
    chat: &mut Value,
    before: &Value,
    after: &Value,
    host: &str,
    live: &dyn Fn(&str) -> bool,
) -> bool {
    let Some(fields) = chat.as_object_mut() else {
        return false;
    };
    let mut changed = false;
    if fields.get("titleStatus").and_then(Value::as_str) == Some("pending") {
        fields.insert("titleStatus".into(), "fallback".into());
        changed = true;
    }
    let location = fields.get("location").cloned();
    let interrupted: Vec<usize> = {
        let messages = fields
            .get("messages")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        (0..messages.len())
            .filter(|&index| {
                let message = &messages[index];
                text(message, "status") == Some("running")
                    && (ran_here(before, location.as_ref(), message, host, live)
                        || followed_past(messages, index))
            })
            .collect()
    };
    if let Some(Value::Array(messages)) = fields.get_mut("messages") {
        for index in interrupted {
            if let Value::Object(message) = &mut messages[index] {
                message.insert("status".into(), "cancelled".into());
                message.insert("error".into(), INTERRUPTED.into());
                message.remove("backgroundWait");
                message.remove("resting");
                changed = true;
            }
        }
    }
    if fields.get("location").is_none_or(Value::is_null) {
        if let Some(found) = location_of(fields, after, host) {
            fields.insert("location".into(), found);
            changed = true;
        }
    }
    changed
}

/// Whether this computer ran a reply it no longer runs (`runsHere` of the window's start).
fn ran_here(
    fleet: &Value,
    location: Option<&Value>,
    message: &Value,
    host: &str,
    live: &dyn Fn(&str) -> bool,
) -> bool {
    let running = text(message, "runId").is_some_and(|run| !run.is_empty() && live(run));
    let connection = message
        .get("settings")
        .and_then(|settings| text(settings, "connectionId"));
    !running && places::runs_on(fleet, location, connection, host)
}

/// The folder a chat that names none works in: its account's computer, or this one for a chat with
/// no account (`conversationLocation` in src/lib/locations.ts).
fn location_of(chat: &Map<String, Value>, fleet: &Value, host: &str) -> Option<Value> {
    let connection = chat
        .get("settings")
        .and_then(|settings| text(settings, "connectionId"))
        .filter(|id| !id.is_empty());
    let environment = match connection {
        Some(id) => text(places::connection(fleet, id)?, "environmentId")?,
        None => host,
    };
    let found = list(fleet, "environments")
        .iter()
        .find(|candidate| text(candidate, "id") == Some(environment))?;
    Some(json!({
        "computerId": text(found, "computerId")?,
        "environmentId": text(found, "id")?,
        "path": "",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "c0000000-0000-4000-8000-00000000000a";
    const PHONE: &str = "c0000000-0000-4000-8000-00000000000b";

    fn fleet() -> Value {
        json!({
            "computers": [{"id": "computer-server", "name": "VPS"}, {"id": "computer-desk", "name": "Desk"}],
            "environments": [
                {"id": HOST, "computerId": "computer-server", "name": "Linux", "platform": "linux"},
                {"id": PHONE, "computerId": "computer-desk", "name": "Windows", "platform": "windows"},
            ],
            "accounts": [{"id": "account", "name": "Work", "provider": "claude", "purpose": "work"}],
            "connections": [
                {"id": "here", "environmentId": HOST, "accountId": "account", "profile": "existing"},
                {"id": "there", "environmentId": PHONE, "accountId": "account", "profile": "existing"},
            ],
        })
    }

    fn reply(run: &str, connection: &str, status: &str) -> Value {
        json!({
            "id": format!("reply-{run}"), "role": "assistant", "status": status, "runId": run,
            "settings": {"provider": "claude", "connectionId": connection},
            "backgroundWait": {"runs": []}, "resting": true, "blocks": [],
        })
    }

    fn chat(messages: Vec<Value>) -> Value {
        json!({
            "id": "chat", "title": "A chat", "titleStatus": "generated",
            "settings": {"provider": "claude", "connectionId": "here"},
            "location": {"computerId": "computer-server", "environmentId": HOST, "path": "/srv"},
            "messages": messages,
        })
    }

    fn none(_: &str) -> bool {
        false
    }

    #[test]
    fn ends_the_replies_this_server_ran_and_leaves_other_computers_running() {
        let mut here = chat(vec![reply("one", "here", "running")]);
        assert!(restart(&mut here, &fleet(), &fleet(), HOST, &none));
        let ended = &here["messages"][0];
        assert_eq!(ended["status"], "cancelled");
        assert_eq!(ended["error"], INTERRUPTED);
        assert!(ended.get("backgroundWait").is_none() && ended.get("resting").is_none());
        // A reply on another computer's account runs on there.
        let mut there = chat(vec![reply("two", "there", "running")]);
        let kept = there.clone();
        assert!(!restart(&mut there, &fleet(), &fleet(), HOST, &none));
        assert_eq!(there, kept);
        // One the app still holds runs on here, as one a window follows again did.
        let mut held = chat(vec![reply("three", "here", "running")]);
        assert!(!restart(&mut held, &fleet(), &fleet(), HOST, &|run| run == "three"));
        // A reply with no account runs where its chat's folder does.
        let mut folder = chat(vec![reply("four", "", "running")]);
        folder["messages"][0]["settings"] = json!({"provider": "claude"});
        assert!(restart(&mut folder, &fleet(), &fleet(), HOST, &none));
        folder["location"]["environmentId"] = PHONE.into();
        folder["messages"][0]["status"] = "running".into();
        assert!(!restart(&mut folder, &fleet(), &fleet(), HOST, &none));
    }

    #[test]
    fn a_reply_a_later_reply_followed_ends_wherever_it_ran() {
        let mut stale = chat(vec![
            reply("one", "there", "running"),
            json!({"id": "user", "role": "user", "text": "Next"}),
            reply("two", "there", "complete"),
        ]);
        assert!(restart(&mut stale, &fleet(), &fleet(), HOST, &none));
        assert_eq!(stale["messages"][0]["status"], "cancelled");
        assert_eq!(stale["messages"][2]["status"], "complete");
        // A reply that took over one waiting for background work follows it while both run.
        let mut took_over = chat(vec![
            reply("one", "there", "running"),
            reply("two", "there", "running"),
        ]);
        took_over["messages"][1]["tookOver"] = "reply-one".into();
        assert!(!restart(&mut took_over, &fleet(), &fleet(), HOST, &none));
    }

    #[test]
    fn a_title_still_chosen_falls_back_and_an_old_chat_gets_its_computer() {
        let mut titled = chat(vec![]);
        titled["titleStatus"] = "pending".into();
        assert!(restart(&mut titled, &fleet(), &fleet(), HOST, &none));
        assert_eq!(titled["titleStatus"], "fallback");
        // A chat that names no folder takes its account's computer, as the registry is after the
        // start registered this one, and one with no account this computer.
        let mut old = chat(vec![]);
        old.as_object_mut().unwrap().remove("location");
        old["settings"]["connectionId"] = "there".into();
        assert!(restart(&mut old, &Value::Null, &fleet(), HOST, &none));
        assert_eq!(
            old["location"],
            json!({"computerId": "computer-desk", "environmentId": PHONE, "path": ""})
        );
        let mut alone = chat(vec![]);
        alone["location"] = Value::Null;
        alone["settings"] = json!({"provider": "claude"});
        assert!(restart(&mut alone, &Value::Null, &fleet(), HOST, &none));
        assert_eq!(alone["location"]["environmentId"], HOST);
        // An account the registry does not hold leaves it as it was.
        let mut unknown = chat(vec![]);
        unknown.as_object_mut().unwrap().remove("location");
        unknown["settings"]["connectionId"] = "gone".into();
        assert!(!restart(&mut unknown, &fleet(), &fleet(), HOST, &none));
        assert!(unknown.get("location").is_none());
    }

    #[test]
    fn the_registry_as_saved_tells_which_replies_ran_here() {
        // Before this start registered the computer, no reply ran on it.
        let mut fresh = chat(vec![reply("one", "", "running")]);
        fresh["messages"][0]["settings"] = json!({"provider": "claude"});
        let unregistered =
            json!({"computers": [], "environments": [], "accounts": [], "connections": []});
        assert!(!restart(&mut fresh, &unregistered, &fleet(), HOST, &none));
    }
}
