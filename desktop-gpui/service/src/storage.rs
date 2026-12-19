//! Shared native storage and current installation identity. Run these calls
//! on a worker, never the GPUI thread.
use serde_json::{Value, json};
use std::collections::HashSet;
use studio_domain::{
    Chat, Computer, Environment, Fields, Fleet, Meta, Patch, PatchWriter, Properties, Store,
    decode, uuid,
};
use studio_host::{Client, Reply};

pub const CLOSED: &str = "The Agent Studio host stopped answering.";
const BATCH_BYTES: u64 = 16 * 1024 * 1024;

pub fn call(client: &Client, name: &str, args: Value) -> Result<Value, String> {
    for reply in client.request(name, args) {
        if let Reply::Done(result) = reply {
            return result;
        }
    }
    Err(CLOSED.into())
}

// A parked process may have received mail while this window was reloading.
// Attach recorded turns in conversation order first, then deliver just the
// unrecorded turns through the same ownership checks as a new host event.
pub fn missed_replies(runs: Value, followed: &[String]) -> Vec<Value> {
    let Value::Array(items) = runs else {
        return vec![];
    };
    let known = followed.iter().map(String::as_str).collect::<HashSet<_>>();
    items
        .into_iter()
        .filter(|run| {
            run["job"] != true
                && (run["peer"].is_object() || run["report"].is_object())
                && run["conversationId"].is_string()
                && run["runId"].as_str().is_some_and(|id| !known.contains(id))
        })
        .collect()
}
// A local restart interrupts detached local turns, including v1/v2 workspaces
// from before connection ids existed. Preserve replies owned by another host.
// Only the historical message knows which connection issued this reply. A
// folder's execution environment can differ from the folder's own environment.
pub fn owned_here(
    fleet: &Fleet,
    environment: &str,
    server: bool,
    connection: Option<&str>,
    location: Option<&str>,
    fallback: Option<&str>,
) -> bool {
    let target = |id| fleet.connection(id).map(|c| c.environment_id.as_str());
    let owner = connection
        .and_then(target)
        .or(location)
        .or_else(|| fallback.and_then(target));
    match owner.and_then(|id| fleet.environment(id)) {
        Some(owner) => fleet.host_of(&owner.id) == environment,
        None => !server,
    }
}

pub fn recover(
    store: &mut Store,
    host: &Client,
    environment: &str,
    server: bool,
) -> Result<(Vec<String>, Vec<Value>), String> {
    let runs = call(host, "live_runs", json!({}))?;
    recover_snapshot(store, environment, server, runs, |id| saved_chat(host, id))
}

fn recover_snapshot(
    store: &mut Store,
    environment: &str,
    server: bool,
    runs: Value,
    mut read: impl FnMut(&str) -> Result<Chat, String>,
) -> Result<(Vec<String>, Vec<Value>), String> {
    let attached: HashSet<(&str, &str)> = runs
        .as_array()
        .ok_or("Invalid reply feed.")?
        .iter()
        .filter_map(|run| Some((run["conversationId"].as_str()?, run["runId"].as_str()?)))
        .collect();
    let pending = store
        .chats()
        .filter(|c| c.string("titleStatus") == "pending" || c.running().is_some())
        .map(|c| c.id.clone())
        .collect::<Vec<_>>();
    let mut follow = Vec::new();
    let meta = store.meta.clone();
    for id in pending {
        let mut chat = store.get(&id).expect("pending").clone();
        let fallback = chat.settings.connection_id.clone();
        let location = chat.location.as_ref().map(|l| l.target().to_owned());
        // Recover can change only a pending title, or clean an orphaned
        // reply before a completed one. In either case the next queued
        // message still follows that successful reply.
        let awaiting_reply = chat.messages.last().is_some_and(|m| m.running());
        let changed = chat.recover(|message| {
            let connection = message
                .settings
                .as_ref()
                .and_then(|s| s.connection_id.as_deref());
            owned_here(
                &meta.fleet,
                environment,
                server,
                connection,
                location.as_deref(),
                fallback.as_deref(),
            ) && !message
                .run_id
                .as_deref()
                .is_some_and(|run| attached.contains(&(id.as_str(), run)))
        });
        if changed {
            if awaiting_reply && chat.running().is_none() {
                store.hold(&id);
            }
            *store.edit(&id).expect("pending") = chat;
        }
        let active = store
            .get(&id)
            .expect("pending")
            .messages
            .iter()
            .filter(|m| m.running())
            .filter_map(|m| m.run_id.clone())
            .collect::<Vec<_>>();
        for run in active {
            if attached.contains(&(id.as_str(), &run)) {
                if store.is_light(&id) {
                    store.hydrate(read(&id)?)?;
                }
                store.follow(&id, &run)?;
                follow.push(run);
            }
        }
    }
    let missed = missed_replies(runs, &follow);
    Ok((follow, missed))
}

pub fn saved_chat(client: &Client, id: &str) -> Result<Chat, String> {
    let mut values = call(client, "read_saved_chats", json!({"ids":[id]}))?;
    let value = values.get_mut(0).ok_or("Saved chat unavailable.")?.take();
    let chat: Chat = decode(value)?;
    if chat.id != id {
        return Err("Saved conversation changed.".into());
    }
    chat.validate()?;
    Ok(chat)
}

/// A missing manifest is not evidence of deletion. Only a complete index,
/// including an explicitly empty one, can identify abandoned local claims.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Index {
    Fresh,
    Missing(u64),
    Complete,
}

impl Index {
    pub fn warning(self) -> Option<String> {
        if let Self::Missing(n) = self {
            Some(format!(
                "{n} missing chats. Check the disk and sync checkpoint."
            ))
        } else {
            None
        }
    }

    pub fn reconcile(self, client: &Client, store: &Store) {
        if self == Self::Complete {
            client.reconcile_chats(store.order(), folders(store));
        }
    }
}

// This includes archived, snoozed and light rows. A folder keeps its own
// environment even if a different environment executes the chat.
fn folders(store: &Store) -> impl Iterator<Item = Value> + '_ {
    store.chats().filter_map(|chat| {
        let location = chat.location.as_ref()?;
        (!location.path.is_empty()).then(|| {
            json!({
                "computerId": location.computer_id,
                "environmentId": location.environment_id,
                "executionEnvironmentId": location.execution_environment_id,
                "path": location.path,
            })
        })
    })
}

pub fn read_workspace(client: &Client) -> Result<(Store, Index), String> {
    let mut file = call(client, "open_workspace", json!({}))?;
    if file.get("fresh").is_some() {
        return Ok((Store::default(), Index::Fresh));
    }
    if let Some(whole) = file.get_mut("whole") {
        if whole.is_null() {
            return Ok((Store::default(), Index::Fresh));
        }
        let mut workspace = Store::open(whole.take())?;
        workspace.mark_all();
        return Ok((workspace, Index::Complete));
    }
    let parts = file
        .get_mut("parts")
        .ok_or("Unrecognized workspace response.")?;
    let meta: Meta = decode(parts["rest"].take())?;
    let mut store = Store::from_meta(meta)?;
    let records: Vec<(String, u64)> = decode(parts["chats"].take())?;
    let light = parts["light"] == true;
    let mut start = 0;
    while start < records.len() {
        // Batches control temporary copies, never the size or number of chats.
        let mut end = start;
        let mut bytes = 0u64;
        while end < records.len()
            && (start == end || bytes.saturating_add(records[end].1) <= BATCH_BYTES)
        {
            bytes = bytes.saturating_add(records[end].1);
            end += 1;
        }
        let ids = records[start..end]
            .iter()
            .map(|(id, _)| id)
            .collect::<Vec<_>>();
        let mut list = call(
            client,
            "read_workspace_chats",
            json!({"read":parts["read"],"ids":ids,"light":light}),
        )?;
        let rows = list
            .as_array_mut()
            .filter(|r| r.len() == ids.len())
            .ok_or("The saved chat list changed. Reload the workspace.")?;
        for (mut row, expected) in rows.drain(..).zip(ids) {
            let (chat, kept): (Chat, Vec<String>) = if light {
                (decode(row["chat"].take())?, decode(row["kept"].take())?)
            } else {
                (decode(row)?, Vec::new())
            };
            if &chat.id != expected {
                return Err("The saved chat order changed.".into());
            }
            store.load(chat, kept)?;
        }
        start = end;
    }
    let index = parts["lost"]
        .as_u64()
        .filter(|n| *n > 0)
        .map_or(Index::Complete, Index::Missing);
    Ok((store, index))
}

pub fn install(store: &mut Store, record: &Value) -> Result<String, String> {
    let id = record["id"].as_str().ok_or("Missing installation ID.")?;
    let computer = record["computerId"]
        .as_str()
        .ok_or("Missing computer ID.")?;
    uuid(id)?;
    uuid(computer)?;
    let name = record["name"]
        .as_str()
        .filter(|n| !n.is_empty())
        .unwrap_or("This computer");
    let platform = record["platform"].as_str().ok_or("Missing platform.")?;
    // A rejected identity must not mutate the working copy or mark it dirty.
    let known = store.meta.fleet.environment(id);
    // The immutable installation ID owns the execution environment. A user
    // can group it under another *display* computer in Connections. In that
    // case the original and selected computer must both remain in this fleet.
    let registered = |id: &str| store.meta.fleet.computers.iter().any(|c| c.id == id);
    if known.is_some_and(|env| {
        env.platform != platform
            || !env.string("discoveredOn").is_empty()
            || (env.computer_id != computer
                && !(registered(computer) && registered(&env.computer_id)))
    }) {
        return Err("This installation belongs to a different computer.".into());
    }
    let missing = known.is_none();
    if !registered(computer) {
        store.meta_mut().fleet.computers.push(Computer {
            id: computer.into(),
            name: name.into(),
            extra: Fields::new(),
        });
    }
    if missing {
        let mut extra = Fields::new();
        if let Some(distribution) = record.get("distribution") {
            extra.insert("distribution".into(), distribution.clone());
        }
        store.meta_mut().fleet.environments.push(Environment {
            id: id.into(),
            name: name.into(),
            computer_id: computer.into(),
            platform: platform.into(),
            extra,
        });
    }
    Ok(id.to_owned())
}

pub fn save(client: &Client, writer: &mut PatchWriter, patch: &Patch) -> Result<(), String> {
    writer.encode(patch, BATCH_BYTES as usize, |name, bytes| {
        for reply in client.request_json(name, bytes) {
            if let Reply::Done(result) = reply {
                return result.map(|_| ());
            }
        }
        Err(CLOSED.into())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use studio_domain::new_id;

    #[test]
    fn startup_keeps_original_environment_and_history_without_loading_full_chats() {
        use studio_domain::{Location, Settings};
        let mut store = Store::default();
        let location = Location {
            computer_id: new_id(),
            environment_id: new_id(),
            execution_environment_id: Some(new_id()),
            path: "/home/fixture/studio/app".into(),
            ..Default::default()
        };
        let mut history = Chat::new(Settings::default(), Some(location.clone()), 1);
        history.extra.insert("archived".into(), json!(true));
        let id = history.id.clone();
        store.load(history, vec![new_id()]).unwrap();
        let mut empty = location.clone();
        empty.path.clear();
        for where_ in [Some(empty), None] {
            store
                .load(Chat::new(Settings::default(), where_, 2), vec![])
                .unwrap();
        }
        assert_eq!(store.order().len(), 3);
        assert_eq!(folders(&store).collect::<Vec<_>>(), [json!(location)]);
        assert!(store.is_light(&id));
    }

    #[test]
    fn interrupted_naming_must_not_hold_the_queue_of_a_successful_turn() {
        use studio_domain::{Input, Message, QueueOwner, Settings, Status};

        // Metadata generation can still be running when the reply completes.
        // A crash at this point leaves the title pending in both cases.
        for status in [Status::Complete, Status::Running] {
            let mut store = Store::default();
            let desktop = new_id();
            let mut chat = Chat::new(Settings::default(), None, 1);
            let id = chat.id.clone();
            chat.title = "First message".into();
            chat.extra.insert("titleStatus".into(), json!("pending"));
            chat.messages
                .push(Message::user(chat.title.clone(), 1).into());
            let mut reply = Message::reply(chat.settings.clone(), 2);
            reply.status = status;
            chat.messages.push(reply.into());
            store.load(chat, vec![]).unwrap();
            let item = store
                .enqueue(&id, Input::from("Follow up"), &desktop, 3)
                .unwrap();
            let run = |s: &mut Store| {
                recover_snapshot(s, &desktop, false, json!([]), |_| {
                    panic!("Unexpected conversation read")
                })
                .unwrap()
            };
            assert_eq!(run(&mut store), (vec![], vec![]));
            let saved = store.get(&id).unwrap();
            assert_eq!(saved.string("titleStatus"), "fallback");
            assert_eq!(saved.title, "First message");
            assert_eq!(saved.messages.len(), 2);
            let interrupted = status == Status::Running;
            assert_eq!(
                saved.messages[1].status,
                if interrupted {
                    Status::Cancelled
                } else {
                    Status::Complete
                }
            );
            assert_eq!(store.queue(&id).next().unwrap().flag("held"), interrupted);
            let actions = store.queue_actions(|_| QueueOwner::All);
            assert!(actions.hold.is_empty());
            assert_eq!(
                actions.send,
                if interrupted {
                    vec![]
                } else {
                    vec![(id, item)]
                }
            );
            let revision = store.revision();
            run(&mut store);
            assert_eq!(store.revision(), revision);
        }
    }

    #[test]
    fn server_recovers_only_positively_identified_local_turns() {
        let mut workspace = Store::default();
        let id = new_id();
        let machine = new_id();
        let remote = new_id();
        let record = json!({
            "id":id, "computerId":machine, "name":"Service", "platform":"linux", "server":true
        });
        assert_eq!(install(&mut workspace, &record).unwrap(), id);
        let fleet = &workspace.meta.fleet;
        assert!(owned_here(fleet, &id, true, None, Some(&id), None));
        assert!(!owned_here(fleet, &id, true, None, Some(&remote), None));
        assert!(!owned_here(fleet, &id, true, None, None, None));
        assert!(owned_here(fleet, &id, false, None, None, None));
    }

    #[test]
    fn display_groups_survive_reload_but_invalid_or_discovered_environments_do_not() {
        let mut workspace = Store::default();
        let record =
            json!({"id":new_id(),"computerId":new_id(),"name":"Laptop","platform":"windows"});
        let id = install(&mut workspace, &record).unwrap();
        let group = new_id();
        workspace.meta_mut().fleet.environments[0].computer_id = group.clone();
        let orphan = workspace.meta.fleet.clone();
        assert!(install(&mut workspace, &record).is_err());
        assert_eq!(workspace.meta.fleet, orphan);
        workspace.meta_mut().fleet.computers.push(Computer {
            id: group,
            name: "Group".into(),
            extra: Fields::new(),
        });
        let before = workspace.meta.fleet.clone();
        assert_eq!(install(&mut workspace, &record).unwrap(), id);
        assert_eq!(workspace.meta.fleet, before);
        workspace.meta_mut().fleet.environments[0]
            .extra
            .insert("discoveredOn".into(), json!(new_id()));
        let discovered = workspace.meta.fleet.clone();
        assert!(install(&mut workspace, &record).is_err());
        assert_eq!(workspace.meta.fleet, discovered);
    }

    #[test]
    fn an_existing_installation_cannot_move_to_another_computer() {
        let mut workspace = Store::default();
        let mut record =
            json!({"id":new_id(),"computerId":new_id(),"name":"Service","platform":"linux"});
        let environment = install(&mut workspace, &record).unwrap();
        assert_eq!(install(&mut workspace, &record).unwrap(), environment);
        assert_eq!(workspace.meta.fleet.computers.len(), 1);
        let original = workspace.meta.fleet.clone();
        record["computerId"] = json!(new_id());
        assert!(install(&mut workspace, &record).is_err());
        assert_eq!(workspace.meta.fleet, original);
        record["computerId"] = json!(original.computers[0].id);
        record["platform"] = json!("windows");
        assert!(install(&mut workspace, &record).is_err());
        assert_eq!(workspace.meta.fleet, original);
    }
}
