//! The saved chats, as the window lists them: read by id through the app's API, a few megabytes
//! at a time and without the work of their replies (the core's light.rs), and again one by one as
//! the sync, the app or another interface changes them. Only what a list shows of each is kept.
use crate::client::Client;
use gpui_kit::{App, AppContext as _, AsyncApp, Context, Entity, SharedString, WeakEntity};
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;

/// The most one read asks for, in bytes of chats as they are saved.
const READ: usize = 8 << 20;
/// How often a save may move the chats between two reads before opening them fails.
const ATTEMPTS: usize = 5;
/// What a read answers once the chats were saved since they were opened (the core's `parts::MOVED`).
const MOVED: &str = agent_studio_core::parts::MOVED;

/// What a list shows of a chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: SharedString,
    pub title: SharedString,
    pub archived: bool,
    /// When it last changed, as the chat holds it: times of one form, which sort as they read.
    pub updated_at: String,
    pub state: State,
}

/// What a chat does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Running,
    /// Its reply waits for the user to answer it.
    Waiting,
}

impl Row {
    /// Whether it waits for the user, by the first rule of 1.x's `pendingChatCount`. What the
    /// sidebar's rows add to it, such as comparisons and chats agents started, comes with them
    /// (docs/MIGRATION-2.0.md, ticket 6).
    fn pending(&self) -> bool {
        !self.archived && self.state != State::Running
    }
}

#[derive(Default)]
pub struct Chats {
    rows: Vec<Row>,
    pub loaded: bool,
    pub error: Option<SharedString>,
    opening: bool,
    /// What changed while the chats were being read, read again after.
    missed: Vec<String>,
}

/// A chat as it is saved, but for what no list shows.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    messages: Vec<Message>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Message {
    #[serde(default)]
    role: String,
    #[serde(default)]
    status: String,
    /// A compaction the app ran while the chat was idle leaves it waiting for the user.
    #[serde(default)]
    idle_compact: Option<serde::de::IgnoredAny>,
    #[serde(default)]
    questions: Vec<Asked>,
    #[serde(default)]
    elicitations: Vec<Asked>,
}

#[derive(Deserialize)]
struct Asked {
    #[serde(default)]
    status: String,
}

/// A chat read without the work of its replies.
#[derive(Deserialize)]
struct Light {
    chat: Saved,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Opened {
    /// A file of an earlier version, whole.
    Whole(Option<Workspace>),
    #[allow(dead_code)]
    Fresh(serde::de::IgnoredAny),
    Parts {
        chats: Vec<(String, usize)>,
        read: u64,
    },
}

#[derive(Deserialize)]
struct Workspace {
    #[serde(default)]
    conversations: Vec<Saved>,
}

/// What a save by the sync, the app or another interface changed (the core's `studio-sync`).
#[derive(Deserialize)]
struct Changed {
    #[serde(default)]
    chats: Vec<String>,
    #[serde(default)]
    removed: Vec<String>,
}

impl From<Saved> for Row {
    fn from(chat: Saved) -> Self {
        let running = |message: &&Message| {
            message.role == "assistant"
                && message.status == "running"
                && message.idle_compact.is_none()
        };
        let asks = |message: &Message| {
            let mut asked = message.questions.iter().chain(&message.elicitations);
            asked.any(|asked| asked.status == "pending")
        };
        let state = match chat.messages.iter().rfind(running) {
            Some(message) if asks(message) => State::Waiting,
            Some(_) => State::Running,
            None => State::Idle,
        };
        Self {
            id: chat.id.into(),
            title: chat.title.into(),
            archived: chat.archived,
            updated_at: chat.updated_at,
            state,
        }
    }
}

/// The ids to read together, in order: as many as `READ` holds, and at least one.
fn reads(chats: Vec<(String, usize)>) -> Vec<Vec<String>> {
    let mut reads: Vec<Vec<String>> = Vec::new();
    let mut size = 0;
    for (id, bytes) in chats {
        match reads.last_mut() {
            Some(read) if size + bytes <= READ => {
                read.push(id);
                size += bytes;
            }
            _ => {
                reads.push(vec![id]);
                size = bytes;
            }
        }
    }
    reads
}

async fn read_all(client: &Client) -> Result<Vec<Row>, String> {
    let mut attempt = 0;
    'opening: loop {
        attempt += 1;
        let opened: Opened = client.call("open_workspace", json!({})).await?;
        let (chats, read) = match opened {
            Opened::Parts { chats, read } => (chats, read),
            Opened::Fresh(_) | Opened::Whole(None) => return Ok(Vec::new()),
            Opened::Whole(Some(workspace)) => {
                return Ok(workspace.conversations.into_iter().map(Row::from).collect());
            }
        };
        let mut rows = Vec::with_capacity(chats.len());
        for ids in reads(chats) {
            let arguments = json!({ "read": read, "ids": ids, "light": true });
            match client
                .call::<Vec<Light>>("read_workspace_chats", arguments)
                .await
            {
                Ok(chats) => rows.extend(chats.into_iter().map(|light| Row::from(light.chat))),
                // A save changed what is kept between two reads.
                Err(error) if error.contains(MOVED) && attempt < ATTEMPTS => continue 'opening,
                Err(error) => return Err(error),
            }
        }
        return Ok(rows);
    }
}

impl Chats {
    /// The chats, read from now on.
    pub fn new(client: &Client, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let heard = client.clone();
            cx.subscribe(client.events(), move |chats, _, told, cx| {
                if &*told.event == "studio-sync"
                    && let Some(changed) = told.read::<Changed>()
                {
                    chats.follow(&heard, changed, cx);
                }
            })
            .detach();
            let mut chats = Self::default();
            chats.open(client, cx);
            chats
        })
    }

    /// Reads every chat again.
    pub fn open(&mut self, client: &Client, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.opening, true) {
            return;
        }
        let client = client.clone();
        cx.spawn(async move |chats, cx| {
            let read = read_all(&client).await;
            let _ = chats.update(cx, |chats, cx| {
                chats.opening = false;
                match read {
                    Ok(rows) => {
                        chats.rows = rows;
                        chats.sort();
                        chats.loaded = true;
                        chats.error = None;
                    }
                    Err(error) => chats.error = Some(error.into()),
                }
                let missed = std::mem::take(&mut chats.missed);
                chats.read_again(&client, missed, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Reads again what a save changed.
    fn follow(&mut self, client: &Client, changed: Changed, cx: &mut Context<Self>) {
        let mut ids = changed.chats;
        ids.extend(changed.removed);
        if self.opening {
            self.missed.extend(ids);
        } else {
            self.read_again(client, ids, cx);
        }
    }

    /// Reads these chats as they are saved now, and lets go of those that are not.
    fn read_again(&mut self, client: &Client, ids: Vec<String>, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        let read =
            client.call::<Vec<Option<Saved>>>("read_saved_chats", json!({ "ids": ids.clone() }));
        cx.spawn(async move |chats: WeakEntity<Self>, cx: &mut AsyncApp| {
            let Ok(read) = read.await else { return };
            let _ = chats.update(cx, |chats, cx| {
                let gone = ids.iter().zip(&read).filter(|(_, chat)| chat.is_none());
                let gone: Vec<_> = gone.map(|(id, _)| id.as_str()).collect();
                chats.rows.retain(|row| !gone.contains(&row.id.as_ref()));
                chats.take(read.into_iter().flatten().map(Row::from));
                cx.notify();
            });
        })
        .detach();
    }

    fn take(&mut self, rows: impl IntoIterator<Item = Row>) {
        let mut new: BTreeMap<_, _> = rows.into_iter().map(|row| (row.id.clone(), row)).collect();
        for row in &mut self.rows {
            if let Some(changed) = new.remove(&row.id) {
                *row = changed;
            }
        }
        self.rows.extend(new.into_values());
        self.sort();
    }

    /// The chat that changed last comes first.
    fn sort(&mut self) {
        self.rows.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    }

    /// The chats a list shows: those in History, or the others.
    pub fn listed(&self, archived: bool) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(move |row| row.archived == archived)
    }

    pub fn row(&self, id: &str) -> Option<&Row> {
        self.rows.iter().find(|row| row.id == id)
    }

    /// How many chats wait for the user.
    pub fn pending(&self) -> usize {
        self.rows.iter().filter(|row| row.pending()).count()
    }

    #[cfg(any(test, feature = "pictures", feature = "checks"))]
    pub fn of(rows: Vec<Row>) -> Self {
        let mut chats = Self {
            rows,
            loaded: true,
            ..Self::default()
        };
        chats.sort();
        chats
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn row(chat: Value) -> Row {
        serde_json::from_value::<Saved>(chat).unwrap().into()
    }

    fn reply(more: Value) -> Value {
        let mut reply = json!({ "role": "assistant", "status": "running", "content": "…" });
        let more = more.as_object().unwrap().clone();
        reply.as_object_mut().unwrap().extend(more);
        reply
    }

    #[test]
    fn a_chat_shows_what_its_reply_does() {
        let state = |messages: Value| row(json!({ "id": "a", "messages": messages })).state;
        assert_eq!(state(json!([])), State::Idle);
        assert_eq!(state(json!([reply(json!({}))])), State::Running);
        let done = json!({ "status": "complete" });
        assert_eq!(state(json!([reply(done)])), State::Idle);
        let asks = json!({ "questions": [{ "status": "answered" }, { "status": "pending" }] });
        assert_eq!(state(json!([reply(asks)])), State::Waiting);
        let form = json!({ "elicitations": [{ "status": "pending" }] });
        assert_eq!(state(json!([reply(form)])), State::Waiting);
        // The app's own compaction is no reply.
        let compact = json!({ "idleCompact": {} });
        assert_eq!(state(json!([reply(compact)])), State::Idle);
    }

    #[test]
    fn active_chats_without_a_working_reply_are_pending() {
        let chats = Chats::of(vec![
            row(json!({ "id": "idle", "updatedAt": "2026-12-22T01:00:00.000Z" })),
            row(json!({ "id": "busy", "messages": [reply(json!({}))] })),
            row(json!({ "id": "asks", "messages": [
                reply(json!({ "questions": [{ "status": "pending" }] })),
            ] })),
            row(json!({ "id": "old", "archived": true })),
        ]);
        assert_eq!(chats.pending(), 2);
        assert_eq!(chats.listed(false).count(), 3);
        assert_eq!(chats.listed(false).next().unwrap().id, "idle");
        assert_eq!(chats.listed(true).next().unwrap().id, "old");
    }

    #[test]
    fn a_change_takes_its_chats_place_and_a_new_one_is_added() {
        let at = |id: &str, time: &str| row(json!({ "id": id, "title": time, "updatedAt": time }));
        let mut chats = Chats::of(vec![at("a", "1"), at("b", "2")]);
        chats.take([at("a", "3"), at("c", "0")]);
        let order: Vec<_> = chats.listed(false).map(|row| row.id.as_ref()).collect();
        assert_eq!(order, ["a", "b", "c"]);
        assert_eq!(chats.row("a").unwrap().title, "3");
    }

    #[test]
    fn reads_hold_a_few_megabytes_each() {
        let chats = [
            ("a", 5),
            ("b", READ),
            ("c", READ - 1),
            ("d", 1),
            ("e", 2 * READ),
            ("f", 1),
        ];
        let chats = chats.map(|(id, bytes)| (id.to_string(), bytes)).to_vec();
        let reads = reads(chats);
        assert_eq!(
            reads,
            [vec!["a"], vec!["b"], vec!["c", "d"], vec!["e"], vec!["f"]]
        );
        assert!(super::reads(Vec::new()).is_empty());
    }
}
