//! The work that goes on beside the replies: the commands and Monitors that the chats' CLIs still
//! run on this computer, as its app lists them (the core's background_work.rs), and the chats that
//! Monitors keep at work, here and on the other computers (src/lib/monitored-chats.ts). A reply can
//! end while a Monitor it armed goes on watching, and what that reports begins a turn of the CLI's
//! own: until that is over its chat has not finished, though its reply completed.
use super::{
    Accounts, Event, HasModel as _, NativeWorkflows, Tool,
    accounts::Presence,
    workspace::{Told, Workspace},
};
use crate::{client::Client, format::Millis};
use agent_studio_core::background_work::{EVENT, OwnTurns};
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString, Task};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

/// How long a computer's last word on its Monitors stands once it falls silent, so that a lost
/// connection finishes nothing, and a computer turned off with a Monitor running does not keep its
/// chats from finishing for good.
const SILENCE: Duration = Duration::from_secs(5 * 60);
/// How long a chat waits for the word of the computer that completed its reply.
const AWAITED: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunKind {
    Command,
    Monitor,
}

/// Work this computer still runs for a chat.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostRun {
    /// The call that launched it.
    pub id: SharedString,
    /// The reply it belongs to.
    pub run_id: SharedString,
    pub kind: RunKind,
    pub label: SharedString,
    pub elapsed_ms: Millis,
}

/// What this computer runs for a chat, as its app last listed it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Host {
    pub runs: Vec<HostRun>,
    /// When it did.
    pub at: Millis,
    /// The chat goes on by itself once its reply ended: a Monitor runs, or its agent acts on what
    /// one reported.
    pub monitored: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    conversation_id: SharedString,
    runs: Vec<HostRun>,
    #[serde(default)]
    monitored: bool,
    #[serde(default)]
    own: Option<Own>,
}

/// `OwnTurns` as the app tells of them.
#[derive(Deserialize)]
struct Own {
    running: bool,
    #[serde(default)]
    requested: Option<String>,
    #[serde(default)]
    ttl: Option<u64>,
    #[serde(default)]
    compacted: bool,
}

/// What the app tells of background work.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Heard {
    Snapshot(Snapshot),
    /// How a task that outlived its reply ended, or how a sub-agent of a reply that handed its
    /// process to the next one gets on: the app records it in that reply.
    #[serde(rename_all = "camelCase")]
    Tool {
        conversation_id: SharedString,
        run_id: SharedString,
        tool: Box<Tool>,
    },
    #[serde(rename_all = "camelCase")]
    Workflow {
        conversation_id: SharedString,
        run_id: SharedString,
        native_workflows: Box<NativeWorkflows>,
    },
}

/// What another computer last said of the chats its Monitors keep at work.
#[derive(Default)]
struct Word {
    chats: HashSet<SharedString>,
    /// Lets its word lapse, from when nothing is heard of it any more.
    silent: Option<Task<()>>,
}

pub struct Background {
    workspace: Entity<Workspace>,
    hosts: HashMap<SharedString, Host>,
    own: HashMap<SharedString, OwnTurns>,
    words: HashMap<SharedString, Word>,
    /// What the other computers said last.
    peers: Vec<Presence>,
    /// Chats whose reply another computer completed, until it says whether a Monitor goes on.
    awaited: HashMap<SharedString, Task<()>>,
}

impl Background {
    pub(super) fn new(
        client: &Client,
        workspace: &Entity<Workspace>,
        accounts: &Entity<Accounts>,
        cx: &mut App,
    ) -> Entity<Self> {
        let listed = client.call::<Vec<Snapshot>>("background_work", json!({}));
        cx.new(|cx: &mut Context<Self>| {
            cx.subscribe(client.events(), |background, _, told, cx| {
                if &*told.event == EVENT
                    && let Some(heard) = told.read::<Heard>()
                {
                    background.hear(heard, cx);
                }
            })
            .detach();
            cx.subscribe(workspace, |background, _, told, cx| {
                if let Told::Removed(chats) = told {
                    background.hosts.retain(|chat, _| !chats.contains(chat));
                    background.own.retain(|chat, _| !chats.contains(chat));
                    cx.notify();
                }
            })
            .detach();
            cx.observe(accounts, |background, accounts, cx| {
                // They tell of much else, as of each reading of their usage.
                let peers = accounts.read(cx).presence();
                if background.peers != peers {
                    let peers = peers.to_vec();
                    background.peers(&peers, cx);
                    background.peers = peers;
                }
            })
            .detach();
            cx.spawn(async move |background, cx| {
                let Ok(listed) = listed.await else { return };
                let _ = background.update(cx, |background, cx| {
                    for snapshot in listed {
                        background.list(snapshot, cx);
                    }
                });
            })
            .detach();
            Self {
                workspace: workspace.clone(),
                hosts: HashMap::new(),
                own: HashMap::new(),
                words: HashMap::new(),
                peers: Vec::new(),
                awaited: HashMap::new(),
            }
        })
    }

    fn hear(&mut self, heard: Heard, cx: &mut Context<Self>) {
        let (chat, run, event) = match heard {
            Heard::Snapshot(snapshot) => return self.list(snapshot, cx),
            Heard::Tool {
                conversation_id,
                run_id,
                tool,
            } => (conversation_id, run_id, Event::Tool(tool)),
            Heard::Workflow {
                conversation_id,
                run_id,
                native_workflows,
            } => (
                conversation_id,
                run_id,
                Event::NativeWorkflows(native_workflows),
            ),
        };
        // One the window does not hold whole reads it as the app saved it.
        if let Some(chat) = self.workspace.read(cx).held(&chat) {
            chat.update(cx, |chat, cx| {
                if chat.hear(&run, vec![event]).is_some() {
                    cx.notify();
                }
            });
        }
    }

    fn list(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        let chat = snapshot.conversation_id;
        let monitor = |run: &HostRun| run.kind == RunKind::Monitor;
        let monitored = snapshot.monitored || snapshot.runs.iter().any(monitor);
        if snapshot.runs.is_empty() && !monitored {
            self.hosts.remove(&chat);
        } else {
            let host = Host {
                runs: snapshot.runs,
                at: cx.now(),
                monitored,
            };
            self.hosts.insert(chat.clone(), host);
        }
        match snapshot.own {
            Some(own) => {
                let own = OwnTurns {
                    running: own.running,
                    requested: own.requested,
                    ttl: own.ttl,
                    compacted: own.compacted,
                };
                self.own.insert(chat, own);
            }
            None => {
                self.own.remove(&chat);
            }
        }
        cx.notify();
    }

    /// Takes in what the other computers say.
    fn peers(&mut self, peers: &[Presence], cx: &mut Context<Self>) {
        let here = self.workspace.read(cx).installation();
        let here = here.map(|here| here.id.clone());
        let mut spoke: HashSet<&SharedString> = HashSet::new();
        for peer in peers.iter().filter(|peer| peer.online) {
            if Some(&peer.environment_id) == here.as_ref() {
                continue;
            }
            spoke.insert(&peer.environment_id);
            let word = Word {
                chats: peer.monitoring.iter().cloned().collect(),
                silent: None,
            };
            self.words.insert(peer.environment_id.clone(), word);
        }
        for (computer, word) in &mut self.words {
            if spoke.contains(computer) || word.silent.is_some() {
                continue;
            }
            let computer = computer.clone();
            word.silent = Some(cx.spawn(async move |background, cx| {
                cx.background_executor().timer(SILENCE).await;
                let _ = background.update(cx, |background, cx| {
                    background.words.remove(&computer);
                    cx.notify();
                });
            }));
        }
        // A device reads it after the chats of the same poll.
        self.awaited.clear();
        cx.notify();
    }

    /// What this computer still runs for the chat `id`.
    pub fn of(&self, id: &str) -> Option<&Host> {
        self.hosts.get(id)
    }

    /// The turns the CLI of the chat `id` began by itself since its last reply, for what its
    /// background work reported.
    pub fn own_turns(&self, id: &str) -> Option<&OwnTurns> {
        self.own.get(id)
    }

    /// Whether Monitors of another computer keep the chat `id` at work.
    pub fn is_kept_elsewhere(&self, id: &str) -> bool {
        self.words.values().any(|word| word.chats.contains(id))
    }

    /// Whether Monitors keep the chat `id` at work, or nothing while the computer that completed
    /// its reply has yet to say.
    pub fn keeps(&self, id: &str) -> Option<bool> {
        if self.awaited.contains_key(id) {
            return None;
        }
        let here = self.of(id).is_some_and(|host| host.monitored);
        Some(here || self.is_kept_elsewhere(id))
    }

    /// The chats this computer's Monitors keep at work, which its heartbeat names.
    pub fn kept_here(&self) -> impl Iterator<Item = &SharedString> {
        let kept = self.hosts.iter().filter(|(_, host)| host.monitored);
        kept.map(|(chat, _)| chat)
    }

    /// The chats whose computer has yet to say whether it does (`keeps`).
    pub fn awaited(&self) -> impl Iterator<Item = &SharedString> {
        self.awaited.keys()
    }

    /// Every chat that Monitors keep at work.
    pub fn kept(&self) -> HashSet<SharedString> {
        let elsewhere = self.words.values().flat_map(|word| &word.chats);
        self.kept_here().chain(elsewhere).cloned().collect()
    }

    /// The other computers said how they stand now, after their chats: what they did not name is not
    /// kept at work, though nothing they say changed.
    pub fn heard(&mut self, cx: &mut Context<Self>) {
        if !self.awaited.is_empty() {
            self.awaited.clear();
            cx.notify();
        }
    }

    /// Another computer completed the reply of the chat `id`: its next word tells whether a Monitor
    /// goes on there. No word that stays out keeps a chat from finishing.
    pub fn await_word(&mut self, id: SharedString, cx: &mut Context<Self>) {
        let chat = id.clone();
        let over = cx.spawn(async move |background, cx| {
            cx.background_executor().timer(AWAITED).await;
            let _ = background.update(cx, |background, cx| {
                background.awaited.remove(&chat);
                cx.notify();
            });
        });
        self.awaited.insert(id, over);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{HasModel, Model, Status};
    use gpui_kit::TestAppContext;
    use serde_json::{Value, json};

    fn snapshot(runs: &[&str], monitored: bool) -> Value {
        let runs = runs.iter().map(|kind| {
            json!({ "id": kind, "runId": "run", "kind": kind, "label": kind, "elapsedMs": 1 })
        });
        json!({ "kind": "snapshot", "conversationId": "chat", "runs": runs.collect::<Value>(),
            "monitored": monitored })
    }

    fn tell(payload: Value, cx: &mut TestAppContext) {
        cx.update(|cx| {
            let client = cx.model().client.clone();
            client.tell(EVENT, &payload, cx);
        });
        cx.run_until_parked();
    }

    fn keeps(cx: &mut TestAppContext) -> Option<bool> {
        cx.update(|cx| cx.model().background.read(cx).keeps("chat"))
    }

    fn staged(cx: &mut TestAppContext) {
        let chat = json!({ "id": "chat", "title": "Chat", "createdAt": "", "updatedAt": "",
            "settings": { "provider": "claude" }, "messages": [{ "id": "reply",
                "role": "assistant", "status": "complete", "createdAt": "", "runId": "run",
                "blocks": [{ "type": "activity", "text": "Run", "tool": { "id": "build",
                    "revision": 1, "category": "tool", "name": "Run command",
                    "status": "running", "background": true } }] }] });
        let workspace = json!({ "conversations": [chat], "installation": { "id": "here",
            "name": "PC" }, "answers": { "background_work": [snapshot(&["command"], false)] } });
        cx.update(|cx| Model::stage(workspace, 0, cx));
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn a_chat_is_kept_at_work_while_a_monitor_runs_or_its_agent_acts_on_one(
        cx: &mut TestAppContext,
    ) {
        staged(cx);
        // A command left running, such as a server, keeps no chat from finishing.
        let listed = cx.update(|cx| cx.model().background.read(cx).of("chat").cloned());
        assert_eq!(listed.unwrap().runs[0].kind, RunKind::Command);
        assert_eq!(keeps(cx), Some(false));
        tell(snapshot(&["monitor"], false), cx);
        assert_eq!(keeps(cx), Some(true));
        // A turn the CLI began for what a Monitor reported, with nothing left to list.
        tell(snapshot(&[], true), cx);
        assert_eq!(keeps(cx), Some(true));
        tell(snapshot(&[], false), cx);
        assert_eq!(keeps(cx), Some(false));
        assert!(cx.update(|cx| cx.model().background.read(cx).of("chat").is_none()));
    }

    #[gpui_kit::test]
    fn what_ended_after_its_reply_shows_in_a_chat_held_whole(cx: &mut TestAppContext) {
        staged(cx);
        let workspace = cx.update(|cx| cx.model().workspace.clone());
        let chat = workspace.update(cx, |workspace, cx| workspace.hold("chat", cx));
        let chat = chat.unwrap();
        cx.run_until_parked();
        tell(
            json!({ "kind": "tool", "conversationId": "chat", "runId": "run", "tool": {
                "id": "build", "revision": 2, "category": "tool", "name": "Run command",
                "status": "complete", "background": true } }),
            cx,
        );
        chat.read_with(cx, |chat, _| {
            let reply = chat.latest_reply().unwrap();
            assert_eq!(reply.status, Status::Complete);
            let status = reply.tools().next().unwrap().status;
            assert_eq!(status, crate::model::ActivityStatus::Complete);
        });
    }

    #[gpui_kit::test]
    fn the_word_of_another_computer_stands_through_a_short_silence(cx: &mut TestAppContext) {
        staged(cx);
        let background = cx.update(|cx| cx.model().background.clone());
        let peers = |online: bool, monitoring: &[&str], cx: &mut TestAppContext| {
            let peer: Presence = serde_json::from_value(json!({ "environmentId": "server",
                "online": online, "monitoring": monitoring }))
            .unwrap();
            background.update(cx, |background, cx| background.peers(&[peer], cx));
        };
        background.update(cx, |background, cx| {
            background.await_word("chat".into(), cx)
        });
        assert_eq!(keeps(cx), None, "its computer has yet to say");
        peers(true, &["chat"], cx);
        assert_eq!(keeps(cx), Some(true));
        peers(false, &["chat"], cx);
        assert_eq!(keeps(cx), Some(true));
        cx.executor().advance_clock(SILENCE);
        cx.run_until_parked();
        assert_eq!(keeps(cx), Some(false));
        // One first met silent says nothing.
        peers(false, &["chat"], cx);
        assert_eq!(keeps(cx), Some(false));
        background.update(cx, |background, cx| {
            background.await_word("chat".into(), cx)
        });
        cx.executor().advance_clock(AWAITED);
        cx.run_until_parked();
        assert_eq!(keeps(cx), Some(false), "no word that stays out holds it");
    }

    /// Has the other computers say this, as the accounts hear it.
    fn say(peers: Value, cx: &mut TestAppContext) {
        let accounts = cx.update(|cx| cx.model().accounts.clone());
        accounts.update(cx, |accounts, cx| {
            accounts.stage(&json!({ "presence": peers }), cx);
        });
        cx.run_until_parked();
    }

    /// The accounts told something of their own, such as a reading of their usage.
    fn read_usage(cx: &mut TestAppContext) {
        let accounts = cx.update(|cx| cx.model().accounts.clone());
        accounts.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn the_word_of_a_silent_computer_lapses_whatever_the_accounts_tell(cx: &mut TestAppContext) {
        staged(cx);
        let server = |online: bool| json!({ "environmentId": "server", "online": online, "monitoring": ["chat"] });
        let laptop =
            |cli: &str| json!({ "environmentId": "laptop", "online": true, "monitoring": [cli] });
        say(json!([server(true), laptop("one")]), cx);
        assert_eq!(keeps(cx), Some(true));
        say(json!([server(false), laptop("one")]), cx);
        for minute in 0..5 {
            assert_eq!(keeps(cx), Some(true), "after {minute} minutes");
            read_usage(cx);
            // Another computer goes on speaking.
            say(
                json!([server(false), laptop(&format!("chat {minute}"))]),
                cx,
            );
            cx.executor().advance_clock(Duration::from_secs(60));
            cx.run_until_parked();
        }
        assert_eq!(keeps(cx), Some(false));
    }

    #[gpui_kit::test]
    fn a_reading_of_usage_is_no_word_on_a_chat(cx: &mut TestAppContext) {
        staged(cx);
        let server = |monitoring: Value| json!([{ "environmentId": "server", "online": true, "monitoring": monitoring }]);
        say(server(json!([])), cx);
        let background = cx.update(|cx| cx.model().background.clone());
        background.update(cx, |background, cx| {
            background.await_word("chat".into(), cx)
        });
        read_usage(cx);
        assert_eq!(keeps(cx), None, "its computer has yet to say");
        say(server(json!(["chat"])), cx);
        assert_eq!(keeps(cx), Some(true));
    }
}
