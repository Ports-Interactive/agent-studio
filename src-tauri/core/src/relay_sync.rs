//! Sync with the relay, done by the app (docs/decisions/one-core.md): this computer's chats
//! and the relay's are kept the same, and the changes two devices made to one chat are merged by the
//! rules the window's TypeScript follows (src/lib/sync.ts), which the Viewer still runs itself.
//!
//! The app polls the relay, merges what moved on either side with the copy both last agreed on (the
//! checkpoint), sends what changed here and saves what changed there (poll.rs, store.rs). The
//! window's poll asks it to (`poll`); with no window polling, the app polls by itself
//! (`keep_synced`). The window hears what the sync saved (`EVENT`) and takes the app's copies
//! (`adopt`), and a change it asks for meanwhile is merged with the sync's (window.rs). That this
//! computer is online, and what the other devices ask of it, is the app's too (devices.rs).
pub mod chats;
pub(crate) mod json;
mod pieces;
mod poll;
pub(crate) mod reply;
pub mod schema;
pub mod settings;
mod store;
pub mod undone;
pub mod window;

#[cfg(test)]
mod differential_tests;
#[cfg(test)]
pub(crate) mod tests;

pub use store::Told;

use crate::chat_files::{Found, WORKSPACE};
use crate::App;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex,
};
use std::time::{Duration, Instant};

/// What the window hears when the sync saved chats or settings (`Told`).
pub const EVENT: &str = "studio-sync";
/// Told when the relay's data was replaced since this computer last agreed with it.
pub const RELAY_REPLACED: &str = "Relay data was replaced. Restore the original relay data, or use a separate installation for a new private workspace.";
/// How often the app polls when no window does.
const POLL_EVERY: Duration = Duration::from_millis(2500);

/// What changed here that the relay may not hold yet: the chats, or all of them when that is not
/// known, as after a start, and whether the replicated settings changed.
#[derive(Clone, Debug)]
pub(crate) struct Marks {
    pub chats: Option<HashSet<String>>,
    pub meta: bool,
}
impl Default for Marks {
    fn default() -> Self {
        Self {
            chats: None,
            meta: true,
        }
    }
}
impl Marks {
    fn none() -> Self {
        Self {
            chats: Some(HashSet::new()),
            meta: false,
        }
    }
}

/// The sync's state, kept for the app's life.
#[derive(Default)]
pub struct Sync {
    poller: tokio::sync::Mutex<poll::Poller>,
    marks: Mutex<Marks>,
    /// What each interface that holds the chats holds of those the sync, the app or another
    /// interface changed.
    pub views: Mutex<window::Views>,
    /// When a poll last ended, and how the last one the window did not ask for went.
    last: Mutex<Option<Instant>>,
    unattended: Mutex<Option<Result<Outcome, String>>>,
    /// The pairing whose relay holds the workspace this computer syncs, as a poll found.
    verified: AtomicU64,
}

/// What a poll did, for the window that asked for it.
#[derive(Serialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    /// How many conversations are left for the next poll.
    pub left: usize,
    /// What the sync could not do while it synced everything else, or an empty text.
    pub notice: String,
    /// The chats it saved or added here, those it removed, and whether it changed the settings.
    pub changed: Vec<String>,
    pub removed: Vec<String>,
    pub meta: bool,
    /// The relay's revision answer, which names the stores of workflows and drafts.
    pub probe: Option<Value>,
    /// The relay has no per-conversation routes: the window syncs with it itself.
    pub whole: bool,
}

impl Sync {
    /// Chats changed here, by the window or by the app: the next poll publishes them.
    pub fn mark_chats<'a>(&self, ids: impl IntoIterator<Item = &'a str>, meta: bool) {
        if let Ok(mut marks) = self.marks.lock() {
            if let Some(chats) = &mut marks.chats {
                chats.extend(ids.into_iter().map(str::to_owned));
            }
            marks.meta |= meta;
        }
    }
    pub(crate) fn mark(&self, id: &str) {
        self.mark_chats([id], false);
    }
    fn take(&self) -> Marks {
        self.marks
            .lock()
            .map(|mut marks| std::mem::replace(&mut *marks, Marks::none()))
            .unwrap_or_default()
    }
    fn restore(&self, taken: Marks) {
        if let Ok(mut marks) = self.marks.lock() {
            match (taken.chats, &mut marks.chats) {
                (None, _) => marks.chats = None,
                (Some(ids), Some(chats)) => chats.extend(ids),
                (Some(_), None) => {}
            }
            marks.meta |= taken.meta;
        }
    }
    /// Whether the relay of the pairing `link` holds the workspace this computer syncs, which no
    /// other relay, nor one whose data was replaced, is told anything of.
    pub fn verified(&self, link: u64) -> bool {
        self.verified.load(Ordering::SeqCst) == link
    }
    fn settle(&self) {
        if let Ok(mut last) = self.last.lock() {
            *last = Some(Instant::now());
        }
    }
}

/// The workspace of a computer that has none yet, as the window starts one (`initialWorkspace` in
/// src/lib/domain.ts): a computer that never opened a window takes in chats into it.
pub(crate) fn initial_index() -> serde_json::Map<String, Value> {
    match serde_json::json!({
        "version": 3,
        "fleet": {"computers": [], "environments": [], "accounts": [], "connections": []},
        "preferences": {"lastProvider": "codex", "modelByProvider": {}, "reasoningByProvider": {}},
    }) {
        Value::Object(index) => index,
        _ => serde_json::Map::new(),
    }
}

/// Whether a chat's text in the sync checkpoint names pieces (pieces.rs).
pub(crate) fn names_pieces(chat: &str) -> bool {
    // Most that do not are told without taking them apart.
    chat.contains(r#""piece":""#)
        && serde_json::from_str(chat).is_ok_and(|chat| !pieces::names(&chat).is_empty())
}
/// Whether the copy of a chat that names its pieces stands for the chat of this text.
pub(crate) fn stands_for(copy: &str, chat: &str) -> bool {
    let (Ok(copy), Ok(chat)) = (serde_json::from_str(copy), serde_json::from_str(chat)) else {
        return false;
    };
    let chat = pieces::cut(chat, &[Some(&copy)], &mut pieces::Pieces::default());
    json::same(&copy, &chat)
}

/// Whether two chats or settings hold the same data, as the window compares them.
pub fn json_same(a: &Value, b: &Value) -> bool {
    json::same(a, b)
}

/// Polls the relay now, after any poll under way: what changed here goes out, what changed there
/// is saved. `urgent` sends what changed without waiting for a conversation's turn.
pub async fn poll(app: &App, urgent: bool) -> Result<Outcome, String> {
    let sync = app.state::<Sync>();
    caught_poll(app, &sync, urgent).await
}

/// A poll whose panic is its error (panics.rs), as a window's call's is: the app polls by itself
/// from every start, and after a reply's question or end, so a chat it cannot merge would otherwise
/// end the app at each start, and a server at each restart of its service.
async fn caught_poll(app: &App, sync: &Sync, urgent: bool) -> Result<Outcome, String> {
    crate::panics::caught(poll::poll(app, sync, urgent)).await
}

/// How the last poll no window asked for went, for a window that opens.
pub fn unattended(app: &App) -> Option<Result<Outcome, String>> {
    app.try_state::<Sync>()?.unattended.lock().ok()?.clone()
}

/// Keeps this computer's chats synced while no window polls: every few seconds, unless a poll
/// ran meanwhile, as the window's do.
pub fn keep_synced(app: &App) {
    let app = app.clone();
    crate::runtime::handle().spawn(async move {
        loop {
            tokio::time::sleep(POLL_EVERY).await;
            let sync = app.state::<Sync>();
            let recent = sync
                .last
                .lock()
                .ok()
                .and_then(|last| *last)
                .is_some_and(|at| at.elapsed() < POLL_EVERY);
            let relay = app.state::<crate::relay::Relay>();
            if recent || relay.link().is_none() {
                continue;
            }
            let outcome = caught_poll(&app, &sync, false).await;
            if let Ok(mut last) = sync.unattended.lock() {
                *last = Some(outcome);
            };
        }
    });
}

/// The app's copies of these chats for the window to take, each whole or without the work of its
/// replies (light.rs), and the settings with `meta`: the bytes of a JSON object holding `chats`,
/// each `{"id", "file", "chat", "kept"}` with `chat` null for one that is not saved, and `index`,
/// the workspace without its conversations. The window names those it took, by `file`, what the save
/// of each is called, in its next change (chats.rs), and builds on them from then on. `interface` is
/// the one that takes them.
pub fn adopt(
    app: &App,
    interface: u64,
    whole: &[String],
    light: &[String],
    meta: bool,
) -> Result<Vec<u8>, String> {
    let sync = app.state::<Sync>();
    crate::with_workspace(app, |root, _| {
        let Found::Listed(listed) = WORKSPACE
            .read(root)
            .map_err(|_| "Cannot read the saved workspace")?
        else {
            return Err("Cannot read the saved workspace".into());
        };
        let mut out = String::from(r#"{"chats":["#);
        let mut first = true;
        for (id, light) in whole
            .iter()
            .map(|id| (id, false))
            .chain(light.iter().map(|id| (id, true)))
        {
            if !first {
                out.push(',');
            }
            first = false;
            let entry = listed.chats.iter().find(|chat| &chat.id == id);
            let id_text = serde_json::to_string(id).map_err(|_| "Invalid workspace")?;
            let mut views = sync.views.lock().map_err(|_| "Sync state failed")?;
            let view = views.of(interface);
            match entry {
                None => {
                    view.remember(id, None, None);
                    out.push_str(&format!(r#"{{"id":{id_text},"file":null,"chat":null}}"#))
                }
                Some(entry) => {
                    let text = WORKSPACE
                        .text(root, entry)
                        .map_err(|_| "Cannot read the saved workspace")?;
                    view.remember(id, Some(&entry.name()), Some(&text));
                    let file =
                        serde_json::to_string(&entry.name()).map_err(|_| "Invalid workspace")?;
                    if light {
                        let light = crate::light::light(text);
                        let kept =
                            serde_json::to_string(&light.kept).map_err(|_| "Invalid workspace")?;
                        out.push_str(&format!(
                            r#"{{"id":{id_text},"file":{file},"chat":{},"kept":{kept}}}"#,
                            light.text
                        ));
                    } else {
                        out.push_str(&format!(
                            r#"{{"id":{id_text},"file":{file},"chat":{text},"kept":[]}}"#
                        ));
                    }
                }
            }
        }
        out.push(']');
        if meta {
            out.push_str(r#","index":"#);
            out.push_str(&serde_json::to_string(&listed.rest).map_err(|_| "Invalid workspace")?);
            let read = sync
                .views
                .lock()
                .map_err(|_| "Sync state failed")?
                .of(interface)
                .remember_meta(&window::shared(&listed.rest));
            out.push_str(&format!(r#","read":{read}"#));
        }
        out.push('}');
        Ok(out.into_bytes())
    })
}
