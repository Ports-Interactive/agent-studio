//! What agents are given, as the computer that runs each says (the core's context.rs): its instruction
//! files, skills, memories, MCP servers and hooks, and the commands a message can begin with. Model
//! context shows an inventory and the composer offers its commands, so each is asked for once and kept
//! while the app runs (`createContextCache` in src/lib/context.ts). It holds names, places and sizes,
//! never what a file says.
//!
//! The instruction files of the chat the window shows are measured apart, without starting its CLI, for
//! the badge of Model context's button.
use super::{
    events::Event,
    message::{Location, Provider},
    nav::Nav,
    next::Next,
    read::{each, maybe},
    replies::{Replies, ReplyTold},
    workspace::{Told, Workspace},
};
use crate::{
    client::Client,
    format::{self, Millis},
};
use futures::{FutureExt, future::Shared};
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, SharedString, Task};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;

/// How many inventories are kept, the last read or shown.
const KEPT: usize = 32;
/// How long the sizes of a chat's instruction files hold: the files can change.
const MEASURED: Millis = 2 * 60_000;
const MOVED: &str = "Shared context changed during inspection. Open Model context again.";

/// What an inventory lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Instructions,
    Skills,
    Memories,
    Mcps,
    Hooks,
}

/// How something stands in the profile of the CLI that reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Standing {
    /// Found where the CLI looks, which has not said that it read it.
    Discovered,
    /// Named by the CLI itself.
    Reported,
    Disabled,
    Shadowed,
    Reference,
    Configured,
    Connected,
    Failed,
    Pending,
    NeedsAuth,
    NeedsReview,
    #[default]
    #[serde(other)]
    Unknown,
}

impl Standing {
    pub fn name(self) -> &'static str {
        match self {
            Self::Discovered => "Discovered",
            Self::Reported => "Reported",
            Self::Disabled => "Disabled",
            Self::Shadowed => "Overridden",
            Self::Reference => "Reference",
            Self::Configured => "Configured",
            Self::Connected => "Connected",
            Self::Failed => "Failed",
            Self::Pending => "Connecting",
            Self::NeedsAuth => "Sign-in required",
            Self::NeedsReview => "Review required",
            Self::Unknown => "Unknown",
        }
    }
}

/// One of the things an agent is given (`ContextEntry`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub name: SharedString,
    #[serde(default)]
    pub path: SharedString,
    pub kind: Kind,
    #[serde(default)]
    pub scope: SharedString,
    #[serde(default)]
    pub status: Standing,
    #[serde(default)]
    pub detail: SharedString,
    /// An instruction file's size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chars: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<u64>,
    /// A rule its `paths` scope, which Claude Code reads only as it comes to need it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scoped: Option<bool>,
}

/// A command of the agent's CLI that a message can begin with.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeCommand {
    pub name: SharedString,
    #[serde(default)]
    pub description: SharedString,
    #[serde(default)]
    pub argument_hint: SharedString,
}

/// What a computer says an agent is given (`ContextSnapshot`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Inventory {
    pub provider: Provider,
    #[serde(default)]
    pub model: SharedString,
    #[serde(default)]
    pub checked_at: Millis,
    #[serde(default)]
    pub execution: SharedString,
    #[serde(default)]
    pub folder: SharedString,
    #[serde(default)]
    pub profile: SharedString,
    #[serde(default, deserialize_with = "each")]
    pub entries: Vec<Source>,
    #[serde(default)]
    pub notes: Vec<SharedString>,
    #[serde(default)]
    pub truncated: bool,
    /// None from a computer whose release does not list them.
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub commands: Option<Vec<NativeCommand>>,
    /// The bytes of project instructions Codex reads (`project_doc_max_bytes`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instruction_limit: Option<u64>,
    /// The model's context window as Claude Code reports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
}

impl Inventory {
    pub fn of(&self, kind: Kind) -> impl Iterator<Item = &Source> {
        self.entries.iter().filter(move |entry| entry.kind == kind)
    }
}

/// What an inventory is of: an account with a model in a folder, and one chat's own sources beside.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Selection {
    pub provider: Provider,
    pub model: SharedString,
    pub connection: Option<SharedString>,
    /// Only one with a folder: without one it is the chat's own.
    pub location: Option<Location>,
    pub chat: Option<SharedString>,
    pub forked: bool,
}

impl Selection {
    /// Of what the next message goes with, once it is known where.
    pub fn next(workspace: &Workspace, next: &Next, cx: &App) -> Option<Self> {
        let chat = next.chat(cx);
        let location = next.location(cx);
        if chat.is_none() && location.is_none() {
            return None;
        }
        let settings = next.settings(cx);
        let row = chat.as_ref().and_then(|chat| workspace.row(chat));
        Some(Self {
            provider: settings.provider,
            model: settings.model,
            connection: settings.connection_id,
            location: location.filter(Location::has_folder).map(plain),
            forked: row.is_some_and(|row| row.forked),
            chat,
        })
    }

    /// The arguments its host takes, by the names of the interface API.
    fn arguments(&self) -> Value {
        json!({
            "provider": self.provider.id(), "model": self.model, "connectionId": self.connection,
            "location": self.location, "conversationId": self.chat, "forked": self.forked,
        })
    }
}

/// A folder that names the environment of its CLI only where that is another than its own.
fn plain(location: Location) -> Location {
    let own = location.environment_id.clone();
    Location {
        execution_environment_id: location.execution_environment_id.filter(|id| *id != own),
        ..location
    }
}

/// An inventory being read, which whoever asks for the same waits for too.
pub type Reading = Shared<Task<Result<Arc<Inventory>, SharedString>>>;

/// What was read may no longer hold: a plugin, a skill or a server was changed. Whoever shows an
/// inventory reads it again.
pub struct Changed;

impl EventEmitter<Changed> for Sources {}

pub struct Sources {
    client: Client,
    workspace: Entity<Workspace>,
    next: Entity<Next>,
    /// The last read or shown first.
    known: Vec<(Selection, Arc<Inventory>)>,
    pending: Vec<(Selection, Reading)>,
    /// Counts the changes that made what was read before them out of date.
    generation: u64,
    /// Which context each account shares, which decides what it is given.
    shared: Vec<(SharedString, SharedString)>,
    /// Counts the changes of that.
    scope: u64,
    /// The instruction files of the chats shown lately and their sizes, by when each was measured.
    measured: Vec<(Selection, Arc<Inventory>, Millis)>,
    /// What the window shows.
    shown: Option<Selection>,
}

impl Sources {
    pub fn new(
        client: &Client,
        workspace: &Entity<Workspace>,
        next: &Entity<Next>,
        nav: &Entity<Nav>,
        replies: &Entity<Replies>,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            cx.subscribe(client.events(), |sources, _, told, cx| {
                // An agent here, or another device, changed what one of the accounts has.
                if &*told.event == "studio-sources" {
                    sources.forget(cx);
                }
            })
            .detach();
            cx.subscribe(replies, |sources, _, told, cx| {
                // A reply's own CLI found other skills.
                if let ReplyTold::Heard { events, .. } = told
                    && events.contains(&Event::SkillsChanged)
                {
                    sources.forget(cx);
                }
            })
            .detach();
            cx.subscribe(workspace, |sources, _, told, cx| {
                if matches!(told, Told::Opened | Told::Settings) {
                    sources.follow_shared(cx);
                }
            })
            .detach();
            cx.observe(workspace, |sources, _, cx| sources.measure_shown(cx))
                .detach();
            cx.observe(next, |sources, _, cx| sources.measure_shown(cx))
                .detach();
            cx.observe(nav, |sources, _, cx| sources.measure_shown(cx))
                .detach();
            Self {
                client: client.clone(),
                workspace: workspace.clone(),
                next: next.clone(),
                known: Vec::new(),
                pending: Vec::new(),
                generation: 0,
                shared: Vec::new(),
                scope: 0,
                measured: Vec::new(),
                shown: None,
            }
        })
    }

    /// What was last read of `selection`.
    pub fn known(&self, selection: &Selection) -> Option<Arc<Inventory>> {
        let mut known = self.known.iter();
        let found = known.find(|(known, _)| known == selection);
        found.map(|(_, inventory)| inventory.clone())
    }

    fn remember(&mut self, selection: Selection, inventory: Arc<Inventory>) {
        self.known.retain(|(known, _)| *known != selection);
        self.known.insert(0, (selection, inventory));
        self.known.truncate(KEPT);
    }

    /// Reads the inventory of `selection` on the computer that has it, or joins a reading of it under
    /// way. What was read before stays known until then, and after one that fails.
    pub fn read(&mut self, selection: &Selection, cx: &mut Context<Self>) -> Reading {
        if let Some((_, reading)) = self.pending.iter().find(|(asked, _)| asked == selection) {
            return reading.clone();
        }
        // One shown now is kept the longest.
        if let Some(inventory) = self.known(selection) {
            self.remember(selection.clone(), inventory);
        }
        let host = self.workspace.read(cx);
        let host = host.host_of(selection.connection.as_deref());
        let asked = self
            .client
            .at::<Inventory>(&host, "read_context", selection.arguments());
        let (generation, scope) = (self.generation, self.scope);
        let of = selection.clone();
        let reading = cx.spawn(async move |sources, cx| {
            let read = asked.await;
            let settled = sources.update(cx, |sources: &mut Self, cx| {
                // Another reading may stand in its place since.
                if generation == sources.generation && scope == sources.scope {
                    sources.pending.retain(|(asked, _)| *asked != of);
                }
                let inventory = Arc::new(read?);
                if scope != sources.scope {
                    return Err(MOVED.into());
                }
                if generation == sources.generation {
                    sources.remember(of.clone(), inventory.clone());
                }
                sources.note(of, inventory.clone(), cx);
                cx.notify();
                Ok(inventory)
            });
            settled.unwrap_or_else(|_| Err("The window has closed.".into()))
        });
        let reading = reading.shared();
        self.pending.push((selection.clone(), reading.clone()));
        reading
    }

    /// Lets go of what was read, as after a plugin, a skill or a server was changed.
    pub fn forget(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        self.known.clear();
        self.pending.clear();
        cx.emit(Changed);
        cx.notify();
    }

    /// An account that takes another's context, or no longer does, is given other things.
    fn follow_shared(&mut self, cx: &mut Context<Self>) {
        let fleet = &self.workspace.read(cx).settings().fleet;
        let shared = fleet.connections.iter().map(|connection| {
            let choice = match &connection.shared_context_connection_id {
                Some(from) => from.clone(),
                None if connection.shared_context.as_deref() == Some("none") => "".into(),
                None => "computer".into(),
            };
            (connection.id.clone(), choice)
        });
        let shared: Vec<_> = shared.collect();
        if shared != self.shared {
            let first = std::mem::replace(&mut self.shared, shared).is_empty();
            self.scope += 1;
            self.known.clear();
            self.pending.clear();
            if !first {
                cx.emit(Changed);
                cx.notify();
            }
        }
    }

    /// The instruction files of `selection` as they were last measured.
    pub fn measured(&self, selection: &Selection) -> Option<&Arc<Inventory>> {
        let mut measured = self.measured.iter();
        let found = measured.find(|(known, _, _)| known == selection);
        found.map(|(_, inventory, _)| inventory)
    }

    fn note(&mut self, selection: Selection, inventory: Arc<Inventory>, cx: &mut Context<Self>) {
        self.measured.retain(|(known, _, _)| *known != selection);
        self.measured
            .insert(0, (selection, inventory, format::now()));
        self.measured.truncate(KEPT);
        cx.notify();
    }

    /// Measures the instruction files of the chat the window shows once it shows another, or goes with
    /// another account, model or folder: here, without its CLI. Those of a chat another computer
    /// runs, or a WSL distribution, are measured as Model context reads them, so that nothing goes
    /// through the relay and no distribution starts for a badge.
    fn measure_shown(&mut self, cx: &mut Context<Self>) {
        let workspace = self.workspace.read(cx);
        if !workspace.is_ready() {
            return;
        }
        let shown = Selection::next(workspace, self.next.read(cx), cx);
        if shown == self.shown {
            return;
        }
        let here = shown
            .as_ref()
            .is_some_and(|shown| workspace.runs_here(shown.connection.as_deref()));
        self.shown = shown.clone();
        let Some(selection) = shown.filter(|_| here) else {
            return;
        };
        let mut measured = self.measured.iter();
        let fresh = measured.any(|(known, _, at)| {
            *known == selection && format::now().saturating_sub(*at) < MEASURED
        });
        if fresh {
            return;
        }
        let asked = self
            .client
            .call::<Option<Inventory>>("read_instruction_files", selection.arguments());
        cx.spawn(async move |sources, cx| {
            if let Ok(Some(inventory)) = asked.await {
                let _ = sources.update(cx, |sources, cx| {
                    sources.note(selection, Arc::new(inventory), cx);
                });
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{HasModel, Model, Place, staged::Staged};
    use gpui_kit::TestAppContext;

    const CHAT: &str = "00000000-0000-4000-8000-000000000001";

    fn stage(cx: &mut TestAppContext) -> (Staged, Entity<Sources>) {
        let folder = json!({ "computerId": "pc", "environmentId": "win", "path": "C:\\atlas" });
        let settings = |connection: &str| {
            json!({ "provider": "claude", "model": "opus", "reasoning": "", "instructions": "",
                "connectionId": connection })
        };
        let chat = |id: &str, connection: &str| {
            json!({ "id": id, "title": "A chat", "messages": [], "location": folder,
                "settings": settings(connection) })
        };
        let connection = |id: &str, environment: &str| json!({ "id": id, "accountId": "a", "environmentId": environment, "profile": "existing" });
        let workspace = json!({
            "installation": { "id": "win", "computerId": "pc", "name": "PC", "platform": "windows" },
            "fleet": {
                "computers": [{ "id": "pc", "name": "PC" }, { "id": "vps", "name": "VPS" }],
                "environments": [
                    { "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" },
                    { "id": "lin", "computerId": "vps", "name": "Linux", "platform": "linux" },
                ],
                "accounts": [{ "id": "a", "name": "Work", "provider": "claude", "purpose": "work" }],
                "connections": [connection("c1", "win"), connection("c2", "lin")],
            },
            "conversations": [chat(CHAT, "c1"), chat("remote", "c2")],
        });
        let staged = cx.update(|cx| Model::stage(workspace, 0, cx));
        let sources = cx.update(|cx| cx.model().sources.clone());
        cx.run_until_parked();
        (staged, sources)
    }

    fn inventory(checked_at: i64) -> Value {
        json!({ "provider": "claude", "model": "opus", "checkedAt": checked_at,
            "entries": [
                { "name": "CLAUDE.md", "path": "C:\\atlas\\CLAUDE.md", "kind": "instructions",
                    "scope": "Project", "status": "reported", "detail": "", "bytes": 900 },
                { "name": "later", "kind": "somethingNew", "status": "reported" },
            ] })
    }

    fn of(chat: Option<&str>) -> Selection {
        Selection {
            provider: Provider::Claude,
            model: "opus".into(),
            connection: Some("c1".into()),
            chat: chat.map(|chat| chat.to_owned().into()),
            ..Selection::default()
        }
    }

    fn read(
        sources: &Entity<Sources>,
        selection: &Selection,
        cx: &mut TestAppContext,
    ) -> Result<Arc<Inventory>, SharedString> {
        let reading = sources.update(cx, |sources, cx| sources.read(selection, cx));
        cx.run_until_parked();
        reading.now_or_never().expect("it was read")
    }

    #[gpui_kit::test]
    fn an_inventory_stays_known_while_it_is_read_again_and_after_that_failed(
        cx: &mut TestAppContext,
    ) {
        let (staged, sources) = stage(cx);
        let selection = of(Some(CHAT));
        staged.answers("read_context", |_| Ok(inventory(1)));
        let first = read(&sources, &selection, cx).unwrap();
        assert_eq!(first.entries.len(), 1, "a later release's kind is left out");
        assert_eq!(first.entries[0].status, Standing::Reported);
        // Two who ask for the same wait for one reading.
        let (one, other) = sources.update(cx, |sources, cx| {
            (sources.read(&selection, cx), sources.read(&selection, cx))
        });
        assert!(one.ptr_eq(&other));
        cx.run_until_parked();
        assert_eq!(staged.asked("read_context").len(), 2);
        staged.answers("read_context", |_| Err("Offline".into()));
        assert_eq!(read(&sources, &selection, cx), Err("Offline".into()));
        let known = sources.read_with(cx, |sources, _| sources.known(&selection));
        assert_eq!(known.unwrap().checked_at, 1);
        // Another chat's may have sources of its own, and a fork of it does.
        sources.read_with(cx, |sources, _| {
            assert!(sources.known(&of(None)).is_none());
            assert!(sources.known(&of(Some("another"))).is_none());
            let forked = Selection {
                forked: true,
                ..selection.clone()
            };
            assert!(sources.known(&forked).is_none());
        });
    }

    #[gpui_kit::test]
    fn what_was_read_before_a_change_is_not_kept(cx: &mut TestAppContext) {
        let (staged, sources) = stage(cx);
        let selection = of(None);
        staged.answers("read_context", |_| Ok(inventory(1)));
        let old = sources.update(cx, |sources, cx| {
            let old = sources.read(&selection, cx);
            sources.forget(cx);
            old
        });
        staged.answers("read_context", |_| Ok(inventory(2)));
        let new = sources.update(cx, |sources, cx| sources.read(&selection, cx));
        assert!(!old.ptr_eq(&new));
        cx.run_until_parked();
        // Whoever asked for the old one has it, and the newer stays.
        assert_eq!(old.now_or_never().unwrap().unwrap().checked_at, 1);
        let known = sources.read_with(cx, |sources, _| sources.known(&selection));
        assert_eq!(known.unwrap().checked_at, 2);
        // An account that shares another's context since is given something else.
        let reading = sources.update(cx, |sources, cx| sources.read(&selection, cx));
        let workspace = cx.update(|cx| cx.model().workspace.clone());
        workspace.update(cx, |workspace, cx| {
            let share = |raw: &mut serde_json::Map<String, Value>| {
                raw["fleet"]["connections"][0]["sharedContextConnectionId"] = "c2".into();
            };
            workspace.change_settings(share, cx);
        });
        cx.run_until_parked();
        assert_eq!(reading.now_or_never().unwrap(), Err(MOVED.into()));
        assert!(sources.read_with(cx, |sources, _| sources.known(&selection).is_none()));
    }

    #[gpui_kit::test]
    fn only_so_many_are_kept_those_shown_lately_among_them(cx: &mut TestAppContext) {
        let (staged, sources) = stage(cx);
        staged.answers("read_context", |_| Ok(inventory(1)));
        let named = |at: usize| of(Some(&format!("chat {at}")));
        for at in 0..KEPT {
            read(&sources, &named(at), cx).unwrap();
        }
        read(&sources, &named(0), cx).unwrap();
        read(&sources, &named(KEPT), cx).unwrap();
        sources.read_with(cx, |sources, _| {
            assert!(sources.known(&named(0)).is_some());
            assert!(sources.known(&named(1)).is_none());
        });
    }

    #[gpui_kit::test]
    fn the_files_of_the_chat_shown_are_measured_here_alone(cx: &mut TestAppContext) {
        let (staged, sources) = stage(cx);
        staged.answers("read_instruction_files", |_| Ok(inventory(1)));
        let nav = cx.update(|cx| cx.model().nav.clone());
        let go = |chat: &str, cx: &mut TestAppContext| {
            nav.update(cx, |nav, cx| {
                nav.go(Place::Chat(chat.to_owned().into()), cx)
            });
            cx.run_until_parked();
        };
        assert!(staged.asked("read_instruction_files").is_empty());
        go(CHAT, cx);
        let asked = staged.asked("read_instruction_files");
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0]["conversationId"], CHAT);
        assert_eq!(asked[0]["location"]["path"], "C:\\atlas");
        // Another computer's are read as Model context shows them, and these are fresh a while.
        go("remote", cx);
        go(CHAT, cx);
        assert_eq!(staged.asked("read_instruction_files").len(), 1);
        let selection = sources.read_with(cx, |sources, _| sources.shown.clone().unwrap());
        let measured = sources.read_with(cx, |sources, _| sources.measured(&selection).cloned());
        assert_eq!(measured.unwrap().entries[0].bytes, Some(900));
    }
}
