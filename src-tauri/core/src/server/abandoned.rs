//! Replies saved as running that this server runs but holds no run for, which nothing else would
//! ever end (`abandonedReplies` in src/lib/transport.ts, `endAbandonedReplies` in
//! src/routes/+page.svelte): a conflict copy's from a release that left it running, whose run went
//! on in the chat it was copied from, or one whose end never reached its chat. Every ten seconds,
//! while the relay that holds this computer's chats is connected, the app looks at the replies that
//! end their chats, and ends as stopped, with `ABANDONED`, one that two looks at least twenty seconds
//! apart found so, each with the relay holding no request for it that a computer still has to take
//! or finish. One its user stops ends at the first look (`stop`).
//!
//! A window held every chat in memory. The app reads a chat again only once a save gave it another
//! file, since a save never writes over one (chat_files.rs).
use crate::{
    chat_files::{Entry, Found, WORKSPACE},
    chats, light_chats,
    relay::Relay,
    relay_sync::json::text,
    sends::places,
    workflows::chat::ABANDONED,
    workspace_file::Edited,
    App,
};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

/// How often the app looks. Tests look more often.
const EVERY: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 10_000 });
/// How long a reply stays so before it counts as abandoned: another device publishes its chat before
/// it sends this computer the request for it, which then waits on the relay to be taken.
const GRACE: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 20_000 });

/// A reply that ends its chat and reads as running.
#[derive(Clone, Debug, PartialEq)]
struct Running {
    message: String,
    run: String,
    connection: Option<String>,
}

/// What ends a chat: its folder, and the running replies after its last reply that does not run.
#[derive(Debug, PartialEq)]
struct Ending {
    chat: String,
    location: Value,
    replies: Vec<Running>,
}

/// What a chat's file holds of its end, the rest skipped as it is read.
#[derive(Deserialize)]
struct Head {
    #[serde(default)]
    id: Value,
    #[serde(default)]
    location: Value,
    #[serde(default)]
    messages: Vec<Message>,
}

#[derive(Deserialize)]
struct Message {
    #[serde(default)]
    id: Value,
    #[serde(default)]
    role: Value,
    #[serde(default)]
    status: Value,
    #[serde(default, rename = "runId")]
    run_id: Value,
    #[serde(default)]
    settings: Value,
}

/// The running replies that end a chat, its queued messages after them passed over: none for a chat
/// whose last reply does not run.
fn ending(text: &str) -> Option<Ending> {
    let head: Head = serde_json::from_str(text).ok()?;
    let mut replies = Vec::new();
    for message in head.messages.iter().rev() {
        if message.role != "assistant" {
            continue;
        }
        if message.status != "running" {
            break;
        }
        let run = message.run_id.as_str().filter(|run| !run.is_empty());
        if let (Some(run), Some(id)) = (run, message.id.as_str()) {
            replies.push(Running {
                message: id.to_owned(),
                run: run.to_owned(),
                connection: message
                    .settings
                    .get("connectionId")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            });
        }
    }
    let chat = head.id.as_str()?.to_owned();
    (!replies.is_empty()).then_some(Ending {
        chat,
        location: head.location,
        replies,
    })
}

/// What tells a workspace file from the one that replaces it: its size and when it was written.
type Stamp = (u64, SystemTime);

fn stamp(root: &Path) -> Option<Stamp> {
    let file = std::fs::metadata(root.join("workspace.json")).ok()?;
    Some((file.len(), file.modified().ok()?))
}

/// The list of chats and what ends each, kept from look to look.
#[derive(Default)]
struct Read {
    stamp: Option<Stamp>,
    chats: Vec<Entry>,
    fleet: Value,
    /// What ends each chat, by its file.
    files: HashMap<String, Option<Arc<Ending>>>,
}

impl Read {
    /// What ends each chat as saved now: the list read again only once another took its place, a
    /// chat only once a save gave it another file.
    fn endings(&mut self, root: &Path) -> Vec<Arc<Ending>> {
        let now = stamp(root);
        if now.is_none() || now != self.stamp {
            if let Ok(Found::Listed(mut listed)) = WORKSPACE.read(root) {
                self.fleet = listed.rest.remove("fleet").unwrap_or_default();
                self.chats = listed.chats;
                self.stamp = now;
            }
        }
        let named: HashSet<&str> = self.chats.iter().map(|chat| chat.file.as_str()).collect();
        self.files.retain(|file, _| named.contains(file.as_str()));
        let mut found = Vec::new();
        for chat in &self.chats {
            if !self.files.contains_key(&chat.file) {
                // A chat whose file went meanwhile is read with the list that names its next one.
                let Ok(light) = light_chats::read(root, chat) else {
                    continue;
                };
                self.files
                    .insert(chat.file.clone(), ending(&light.text).map(Arc::new));
            }
            if let Some(Some(ending)) = self.files.get(&chat.file) {
                found.push(ending.clone());
            }
        }
        found
    }
}

/// What the looks keep from one to the next.
#[derive(Default)]
struct Looks {
    read: Read,
    /// The replies found with no run here and no request on the relay, by run, since when.
    unowned: HashMap<String, Instant>,
}

/// Looks for abandoned replies every ten seconds, for the app's life.
pub(super) fn keep_ending(app: &App, host: String) {
    let app = app.clone();
    crate::runtime::spawn(async move {
        let mut looks = Looks::default();
        loop {
            tokio::time::sleep(EVERY).await;
            // A look that fails or panics is followed by the next, which starts over (panics.rs).
            looks = crate::panics::caught(look(&app, &host, looks))
                .await
                .unwrap_or_default();
        }
    });
}

/// One look, which hands back what it keeps for the next.
async fn look(app: &App, host: &str, mut looks: Looks) -> Result<Looks, String> {
    let relay = app.state::<Relay>();
    let Some((_, link, _)) = relay.link() else {
        return Ok(looks);
    };
    let verified = app
        .try_state::<crate::relay_sync::Sync>()
        .is_some_and(|sync| sync.verified(link));
    if !verified {
        return Ok(looks);
    }
    let root: PathBuf = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Cannot locate app data")?;
    let mut read = std::mem::take(&mut looks.read);
    let (read, endings) = crate::panics::spawn_blocking(move || {
        let endings = read.endings(&root);
        (read, endings)
    })
    .await
    .map_err(|_| "Cannot read the saved chats")?;
    let fleet = read.fleet.clone();
    looks.read = read;
    let dead = |ending: &Ending, reply: &Running| {
        places::runs_on(
            &fleet,
            Some(&ending.location),
            reply.connection.as_deref(),
            host,
        ) && !crate::runner::live(app, &reply.run)
    };
    let found: Vec<(Arc<Ending>, Running)> = endings
        .iter()
        .flat_map(|ending| {
            ending
                .replies
                .iter()
                .filter(|reply| dead(ending, reply))
                .map(|reply| (ending.clone(), reply.clone()))
        })
        .collect();
    let mut checked = HashSet::new();
    let mut abandoned = Vec::new();
    for (ending, reply) in found {
        checked.insert(reply.run.clone());
        // A relay that does not answer leaves the replies to the next look.
        let Ok(nobody) = asked_of_nobody(&relay, &reply.run).await else {
            return Ok(looks);
        };
        if !nobody {
            looks.unowned.remove(&reply.run);
            continue;
        }
        // The relay's answer came from another pairing.
        if relay.link().map(|(_, now, _)| now) != Some(link) {
            return Ok(Looks::default());
        }
        let since = *looks
            .unowned
            .entry(reply.run.clone())
            .or_insert_with(Instant::now);
        // A reply may have begun here while the relay answered.
        if since.elapsed() < GRACE || !dead(&ending, &reply) {
            continue;
        }
        abandoned.push((ending.chat.clone(), reply.message));
    }
    looks.unowned.retain(|run, _| checked.contains(run));
    let mut ended = false;
    for (chat, message) in abandoned {
        ended |= matches!(end(app, &chat, message).await, Ok(Some(true)));
    }
    if ended {
        crate::reply_record::publish_now(app);
    }
    Ok(looks)
}

/// Ends the reply `run` of a chat, which its user stopped, where it runs nowhere: this computer
/// runs it but holds no run for it, and nobody else asked this computer for it. Answers whether it
/// did; a relay that cannot be asked whether another device did is an error, and the reply stays.
pub(crate) async fn stop(app: &App, chat: &str, run: &str) -> Result<bool, String> {
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Cannot locate app data")?;
    let (read, of) = (app.clone(), chat.to_owned());
    let found = crate::panics::spawn_blocking(move || {
        let text = crate::with_workspace(&read, |root, held| {
            crate::workspace_file::read_saved(root, held, &[of])
        })?;
        let chats: Vec<Option<Box<serde_json::value::RawValue>>> =
            serde_json::from_slice(&text).map_err(|_| "Unreadable chat")?;
        let chat = chats.into_iter().next().flatten();
        Ok::<_, String>(chat.and_then(|chat| ending(chat.get())))
    })
    .await
    .map_err(|_| "Cannot read the saved chats")??;
    let Some(ending) = found else {
        return Ok(false);
    };
    let Some(reply) = ending.replies.iter().find(|reply| reply.run == run) else {
        return Ok(false);
    };
    let unread = "The saved accounts could not be read.";
    let fleet = crate::saved::fleet(&root, unread, unread)?;
    let here = crate::profiles::installation(app)?.id;
    let dead = || {
        let (place, connection) = (Some(&ending.location), reply.connection.as_deref());
        places::runs_on(&fleet, place, connection, &here) && !crate::runner::live(app, run)
    };
    if !dead() {
        return Ok(false);
    }
    let relay = app.state::<Relay>();
    if relay.link().is_some() && !asked_of_nobody(&relay, run).await? {
        return Ok(false);
    }
    // It may have begun here while the relay answered.
    if !dead() {
        return Ok(false);
    }
    let ended = end(app, chat, reply.message.clone()).await? == Some(true);
    if ended {
        crate::reply_record::publish_now(app);
    }
    Ok(ended)
}

/// Whether the relay holds no request for the reply that a computer still has to take or finish.
async fn asked_of_nobody(relay: &Relay, run: &str) -> Result<bool, String> {
    // No request has an id a path cannot carry.
    if !run
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Ok(true);
    }
    let job = crate::relay::request(relay, "GET", &format!("v1/jobs/{run}"), None).await?;
    Ok(match job["status"].as_u64() {
        Some(200) => matches!(
            text(&job["body"], "status"),
            Some("complete" | "cancelled" | "error")
        ),
        Some(404) => true,
        _ => false,
    })
}

/// Ends the abandoned reply `message` of a chat as stopped, unless it no longer runs.
async fn end(app: &App, chat: &str, message: String) -> Result<Option<bool>, String> {
    chats::change_own(app, Some(chat), chats::By::App, move |text, _| {
        let mut whole: Value = serde_json::from_str(text).map_err(|_| "Unreadable chat")?;
        let found = whole["messages"]
            .as_array_mut()
            .and_then(|messages| {
                messages.iter_mut().find(|candidate| {
                    candidate["id"] == message.as_str() && candidate["status"] == "running"
                })
            })
            .and_then(Value::as_object_mut);
        let Some(found) = found else {
            return Ok((Edited::default(), false));
        };
        found.insert("status".into(), "cancelled".into());
        found.insert("error".into(), ABANDONED.into());
        found.remove("backgroundWait");
        found.remove("resting");
        let text = serde_json::to_string(&whole).map_err(|_| "Unreadable chat")?;
        Ok((
            Edited {
                text: Some(text),
                index: None,
            },
            true,
        ))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn reply(id: &str, status: &str, run: Option<&str>) -> Value {
        json!({"id": id, "role": "assistant", "status": status, "runId": run, "settings": {"connectionId": "here"}})
    }

    #[test]
    fn the_running_replies_that_end_a_chat_count_and_no_other() {
        let chat = |messages: Vec<Value>| {
            json!({"id": "chat", "location": {"environmentId": "server"}, "messages": messages})
                .to_string()
        };
        // A queued message after a running reply is passed over, and so is a running reply with no
        // run, which nothing names.
        let found = ending(&chat(vec![
            reply("a", "running", Some("run-a")),
            reply("b", "complete", Some("run-b")),
            reply("c", "running", None),
            reply("d", "running", Some("run-d")),
            json!({"id": "queued", "role": "user", "text": "Next"}),
        ]))
        .unwrap();
        assert_eq!(found.chat, "chat");
        assert_eq!(found.location, json!({"environmentId": "server"}));
        assert_eq!(
            found.replies,
            [Running {
                message: "d".into(),
                run: "run-d".into(),
                connection: Some("here".into())
            }]
        );
        assert_eq!(
            ending(&chat(vec![reply("b", "complete", Some("run-b"))])),
            None
        );
        assert_eq!(ending(&chat(vec![])), None);
        assert_eq!(ending("not a chat"), None);
    }
}
