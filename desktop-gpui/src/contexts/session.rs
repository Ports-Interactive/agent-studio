//! Selection-scoped request processing for the inspector. This module has no UI,
//! IPC, clock or filesystem dependency. Tests can advance a clock, return replies
//! out of order and exercise cancellation without authenticating a provider.
use super::{
    Key, Kind, NativePrompt, Selection, Snapshot, Warning,
    actions::{Mcp, McpResult, Plugin, PluginResult, Stage},
    inventory::{Inventory, Read, ticket},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
};
use studio_domain::Provider;

mod management;
mod plugins;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Instructions,
    Native,
    Skills,
    Plugins,
    Memories,
    Mcps,
    Hooks,
}

impl Tab {
    pub const ALL: [Self; 7] = [
        Self::Instructions,
        Self::Native,
        Self::Skills,
        Self::Plugins,
        Self::Memories,
        Self::Mcps,
        Self::Hooks,
    ];
    pub fn kind(self) -> Option<Kind> {
        Some(match self {
            Self::Instructions => Kind::Instructions,
            Self::Skills => Kind::Skills,
            Self::Memories => Kind::Memories,
            Self::Mcps => Kind::Mcps,
            Self::Hooks => Kind::Hooks,
            Self::Native | Self::Plugins => return None,
        })
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Instructions => "Instructions",
            Self::Native => "Native prompt",
            Self::Skills => "Skills",
            Self::Plugins => "Plugins",
            Self::Memories => "Memories",
            Self::Mcps => "MCPs",
            Self::Hooks => "Hooks",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            Self::Instructions | Self::Native => "file-text",
            Self::Skills => "sparkles",
            Self::Plugins | Self::Mcps => "plug",
            Self::Memories => "brain",
            Self::Hooks => "webhook",
        }
    }
}

pub(super) struct Request {
    pub id: u64,
    pub method: &'static str,
    pub args: Value,
    pub connection_id: Option<String>,
}

pub(super) enum Effect {
    Send(Request),
    Poll { token: u64, ms: u64 },
    SourcesChanged,
    Dismissed(Value),
    PluginFields,
    ClearInstall,
    ForgetCallback,
}

enum PluginTask {
    List { fill: bool },
    Details(String),
    Skill,
    Change,
    Evaluate,
    Cancel,
}
enum McpTask {
    SignIn(Key),
    Manage,
    Poll(String),
    Callback(String),
    Cancel(String),
}
enum Task {
    Native,
    Plugins(PluginTask),
    Mcps(McpTask),
}
struct Pending {
    epoch: u64,
    task: Task,
}

#[derive(Default)]
pub(super) struct Plugins {
    pub result: Option<PluginResult>,
    pub notice: String,
    pub error: String,
    pub details: Option<(String, Vec<String>)>,
    pub busy: bool,
    pub changing: String,
    pub evaluation: Option<String>,
    pub cancelling: bool,
}

#[derive(Default)]
pub(super) struct Servers {
    pub result: Option<McpResult>,
    pub error: String,
    pub busy: bool,
    pub adding: bool,
    pub logout: String,
    pub callback: bool,
    poll: Option<u64>,
    polling: bool,
    // The host requires serial access to its sign-in process. A pending
    // automatic status check must not eat a tap on Complete or Cancel.
    deferred: Option<Mcp>,
}

#[derive(Default)]
pub(super) struct Native {
    pub prompt: Option<NativePrompt>,
    pub busy: bool,
    pub error: String,
    pub expanded: BTreeSet<usize>,
}

pub(super) struct Session {
    pub selection: Selection,
    key: Key,
    pub tab: Tab,
    pub visible: bool,
    pub error: String,
    pub native: Native,
    pub plugins: Plugins,
    pub servers: Servers,
    pub warnings: Vec<Warning>,
    dismissed: BTreeSet<String>,
    inventory: Inventory,
    epoch: u64,
    pending: HashMap<u64, Pending>,
    content_revision: u64,
    pub effects: Vec<Effect>,
}

impl Default for Session {
    fn default() -> Self {
        let selection = Selection::default();
        Self {
            key: selection.key(),
            selection,
            tab: Tab::default(),
            visible: false,
            error: String::new(),
            native: Native::default(),
            plugins: Plugins::default(),
            servers: Servers::default(),
            warnings: vec![],
            dismissed: BTreeSet::new(),
            inventory: Inventory::default(),
            epoch: 0,
            pending: HashMap::new(),
            content_revision: 0,
            effects: vec![],
        }
    }
}

impl Session {
    pub fn peek(&self) -> Option<&Arc<Snapshot>> {
        self.inventory.peek(&self.key)
    }
    pub fn busy(&self) -> bool {
        self.inventory.busy(&self.key)
    }
    // Buttons use positional indices for entries. Never apply an old click
    // to a new entry if a response landed before the next frame.
    pub fn source_key(&self) -> (u64, u64) {
        (self.epoch, self.content_revision)
    }
    fn note_warnings(&mut self) {
        self.warnings = self
            .inventory
            .warnings(&self.key, self.selection.context_window);
        self.warnings
            .retain(|w| w.cut.is_some() || !self.dismissed.contains(&w.key));
    }
    pub fn dismissals(&mut self, value: Value) {
        self.dismissed = value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s.as_str().map(str::to_owned))
            .collect();
        self.note_warnings();
    }
    pub fn dismiss(&mut self) {
        let n = self.dismissed.len();
        self.dismissed.extend(
            self.warnings
                .iter()
                .filter(|w| w.cut.is_none())
                .map(|w| w.key.clone()),
        );
        if n != self.dismissed.len() {
            self.effects.push(Effect::Dismissed(json!(self.dismissed)));
            self.note_warnings();
        }
    }
    /// Selecting a local saved chat checks only file sizes until the user asks
    /// for context. A Viewer and WSL never start a background host request.
    pub fn set(&mut self, selection: Selection, show: bool, now: u64) -> bool {
        let key = selection.key();
        let changed = self.key != key;
        let opening = show && !self.visible;
        let local = selection.local && !self.selection.local;
        let window = selection.context_window != self.selection.context_window;
        if changed || opening {
            self.reset_views()
        }
        self.key = key;
        self.selection = selection;
        if opening {
            self.tab = Tab::default();
            self.visible = true;
        }
        if changed || opening || window {
            self.inventory.touch(&self.key);
            self.note_warnings();
        }
        if self.visible {
            if changed || opening {
                self.refresh(now);
                self.load_tab();
            } else if show {
                self.refresh(now);
            }
        } else if changed || local {
            self.sizes(now)
        }
        changed || opening
    }
    pub fn close(&mut self) {
        self.reset_views();
        self.visible = false;
        self.tab = Tab::default();
    }
    pub fn goto(&mut self, tab: Tab) {
        if !self.visible || tab == self.tab {
            return;
        }
        self.reset_views();
        self.tab = tab;
        self.load_tab()
    }
    fn load_tab(&mut self) {
        match self.tab {
            Tab::Native => self.read_prompt(),
            Tab::Plugins if self.key.provider != Provider::Gemini => self.list(true),
            _ => {}
        }
    }
    fn reset_views(&mut self) {
        self.cancel_owned();
        self.cancel_evaluation(true);
        self.epoch = ticket();
        self.servers = Servers::default();
        self.plugins = Plugins::default();
        self.native = Native::default();
        // Keep only mutations needing cache invalidation and sign-ins whose
        // eventual handle still needs cancelling on their original host.
        self.pending.retain(|_, p| {
            matches!(
                p.task,
                Task::Mcps(McpTask::SignIn(_) | McpTask::Manage)
                    | Task::Plugins(PluginTask::Change | PluginTask::Skill)
            )
        });
    }
    pub fn invalidate(&mut self, now: u64) {
        self.inventory.clear();
        self.content_revision = ticket();
        self.warnings.clear();
        if self.visible {
            self.refresh(now)
        } else {
            self.sizes(now)
        }
    }
    fn sources_changed(&mut self, now: u64) {
        self.invalidate(now);
        self.effects.push(Effect::SourcesChanged);
    }
    fn sizes(&mut self, now: u64) {
        if self.selection.local
            && (self.key.conversation_id.is_some() || self.selection.location.is_some())
        {
            self.scan(Read::Sizes, now);
        }
    }
    pub fn refresh(&mut self, now: u64) {
        self.error.clear();
        self.scan(Read::Inventory, now);
    }
    fn scan(&mut self, which: Read, now: u64) {
        if let Some(id) = self.inventory.request(&self.key, which, now) {
            self.effects.push(Effect::Send(Request {
                id,
                method: which.method(),
                args: self.key.context_args(),
                connection_id: self.key.connection_id.clone(),
            }));
        }
    }
    fn send(&mut self, method: &'static str, args: Value, task: Task) {
        let id = ticket();
        self.pending.insert(
            id,
            Pending {
                epoch: self.epoch,
                task,
            },
        );
        self.effects.push(Effect::Send(Request {
            id,
            method,
            args,
            connection_id: self.key.connection_id.clone(),
        }));
    }
    fn cleanup(&mut self, key: &Key, method: &'static str, operation: &str) {
        self.effects.push(Effect::Send(Request {
            id: ticket(),
            method,
            connection_id: key.connection_id.clone(),
            args: key.management_args(json!({"kind":"cancel","operationId":operation})),
        }));
    }
    pub fn read_prompt(&mut self) {
        if !self.visible
            || self.tab != Tab::Native
            || self.native.busy
            || self.key.conversation_id.is_none()
        {
            return;
        }
        self.native.error.clear();
        self.native.busy = true;
        self.send(
            "read_native_instructions",
            self.key.native_args(),
            Task::Native,
        );
    }
    fn receive_prompt(&mut self, result: Result<Value, String>) {
        self.native.busy = false;
        let response = result
            .and_then(|v| {
                serde_json::from_value::<NativePrompt>(v)
                    .map_err(|_| "Unsupported native response.".to_owned())
            })
            .and_then(|prompt| {
                if prompt.provider == self.key.provider {
                    Ok(prompt)
                } else {
                    Err("The recorded instructions belong to another agent.".into())
                }
            });
        self.native.expanded.clear();
        self.content_revision = ticket();
        match response {
            Ok(data) => self.native.prompt = Some(data),
            Err(message) => {
                self.native.prompt = None;
                self.native.error = format!("Native instructions could not be read. {message}");
            }
        }
    }
    pub fn accept(&mut self, id: u64, result: Result<Value, String>, now: u64) -> bool {
        if self.inventory.expects(id) {
            if let Some((key, which, error)) = self.inventory.finish(id, result, now)
                && key == self.key
            {
                self.note_warnings();
                if which == Read::Inventory {
                    if error.is_none() {
                        self.content_revision = id;
                    }
                    self.error = error.unwrap_or_default()
                }
                return true;
            }
            return false;
        }
        let Some(pending) = self.pending.remove(&id) else {
            return false;
        };
        if pending.epoch != self.epoch {
            match pending.task {
                Task::Mcps(McpTask::SignIn(key)) => {
                    if let Ok(value) = result
                        && let Ok(response) = serde_json::from_value::<McpResult>(value)
                        && let Some(op) = response.pending()
                    {
                        self.cleanup(&key, "manage_mcp", op)
                    }
                }
                Task::Plugins(PluginTask::Change | PluginTask::Skill)
                | Task::Mcps(McpTask::Manage) => self.sources_changed(now),
                _ => {}
            }
            return !self.effects.is_empty();
        }
        match pending.task {
            Task::Native => self.receive_prompt(result),
            Task::Plugins(task) => self.receive_plugin(task, result, now),
            Task::Mcps(task) => self.receive_server(task, result, now),
        }
        true
    }
    fn authorized(&self) -> Result<(), String> {
        if self.key.provider == Provider::Gemini {
            return Err("Unavailable for this agent.".into());
        }
        if self.key.connection_id.as_ref().is_none_or(|s| s.is_empty()) {
            return Err("Select an account connection first.".into());
        }
        Ok(())
    }
}
