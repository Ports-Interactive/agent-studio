//! What the window holds of the files its chats show: a table's rows as they were read, a sound that
//! plays, a model's page. A piece of the chat is drawn only near the screen, so what it remembers
//! lives here, by what it is, for as long as its chat is on screen. The card in the chat, the viewer
//! and the panel beside the chat show the same one.
use super::shown::{self, Shown};
use crate::{
    chat::Of,
    client::Host,
    model::{Came, FileKind, HasModel, SentFile, SentFiles},
};
use base64::Engine as _;
use gpui_kit::{App, ElementId, Entity, Global, SharedString};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashMap, rc::Rc, time::Duration};
use tokio::sync::Semaphore;

/// A file a call kept: whose it is and where, among that call's of its kind.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FileId {
    pub run: SharedString,
    pub tool: SharedString,
    pub index: u64,
    /// Images, models and the other files are numbered each for themselves.
    kind: u8,
}

/// A file a reply shows, with what reading it takes.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    pub id: FileId,
    pub chat: SharedString,
    /// The account whose computer keeps it.
    pub connection: Option<SharedString>,
    pub file: SentFile,
}

impl Kept {
    pub fn new(of: &Of, group: &SentFiles, file: &SentFile, cx: &App) -> Self {
        let settings = of.read(cx).and_then(|message| message.settings.as_ref());
        Self {
            id: FileId {
                run: group.run_id.clone(),
                tool: group.tool_id.clone(),
                index: file.index,
                kind: match shown::kind(file) {
                    FileKind::Image => 0,
                    FileKind::Model => 1,
                    _ => 2,
                },
            },
            chat: of.chat_id.clone(),
            connection: settings.and_then(|settings| settings.connection_id.clone()),
            file: file.clone(),
        }
    }

    pub fn of_shown(of: &Of, shown: &Shown, cx: &App) -> Self {
        Self::new(of, &shown.group, shown.file(), cx)
    }

    /// The computer that keeps it.
    pub fn host(&self, cx: &App) -> Host {
        let workspace = cx.model().workspace.read(cx);
        workspace.host_of(self.connection.as_deref())
    }

    /// What names it to that computer, with `more`.
    pub fn arguments(&self, more: Value) -> Value {
        let mut arguments = json!({
            "runId": self.id.run, "toolId": self.id.tool, "index": self.id.index,
            "connectionId": self.connection,
        });
        if let (Some(arguments), Some(more)) = (arguments.as_object_mut(), more.as_object()) {
            arguments.extend(more.clone());
        }
        arguments
    }

    /// Its bytes and their type, by the call `name`, from another computer that has it. Two at a time:
    /// each may be tens of megabytes, which the relay holds on their way.
    pub fn bytes(
        &self,
        name: &'static str,
        cx: &App,
    ) -> impl Future<Output = Result<(Vec<u8>, String), String>> + 'static + use<> {
        static LARGE: Semaphore = Semaphore::const_new(2);
        let client = cx.model().client.clone();
        let (host, arguments) = (self.host(cx), self.arguments(json!({})));
        let background = cx.background_executor().clone();
        async move {
            let _turn = LARGE.acquire().await;
            let read: Read = client.at(&host, name, arguments).await?;
            let decode = async move {
                let bytes = base64::engine::general_purpose::STANDARD.decode(read.data);
                let bytes = bytes.map_err(|_| "This file could not be read.")?;
                Ok((bytes, read.media_type))
            };
            background.spawn(decode).await
        }
    }

    /// The id of the `part` of what shows it.
    pub fn element(&self, part: &str) -> ElementId {
        ElementId::from(SharedString::from(format!("{part}/{}", self.key())))
    }

    /// Its own name, whatever shows it.
    pub fn key(&self) -> SharedString {
        let FileId {
            run,
            tool,
            index,
            kind,
        } = &self.id;
        format!("{run}/{tool}/{kind}/{index}").into()
    }
}

/// A file as a computer answers it, in base64.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Read {
    /// A model's is known by its format.
    #[serde(default)]
    media_type: String,
    data: String,
}

/// The chat that shows it, and what it is called there: a copy of a chat shows the same files.
type Name = (SharedString, SharedString);

/// What the files of one kind keep while they show.
struct Kind<T> {
    held: HashMap<Name, Entity<T>>,
}

impl<T> Default for Kind<T> {
    fn default() -> Self {
        Self {
            held: HashMap::new(),
        }
    }
}

impl<T: 'static> Global for Kind<T> {}

/// What lets go of one kind's, for the chats that left the screen.
type LetGo = Rc<dyn Fn(&dyn Fn(&str) -> bool, &mut App)>;

#[derive(Default)]
struct Shelf {
    kinds: Vec<LetGo>,
    follows: bool,
    /// The chats something of which was drawn since the window last went to another.
    drawn: Vec<SharedString>,
}

impl Global for Shelf {}

/// How long after the window shows another chat what the last one showed is let go of. Those drawn
/// again meanwhile stay, as beside one another in a comparison of replies.
const LEAVES: Duration = Duration::from_millis(60);

/// The `T` of the chat `chat` named `key`, made by `make` the first time it shows.
pub fn held<T: 'static>(
    chat: &SharedString,
    key: &SharedString,
    make: impl FnOnce(&mut App) -> Entity<T>,
    cx: &mut App,
) -> Entity<T> {
    let shelf = cx.default_global::<Shelf>();
    if !shelf.drawn.contains(chat) {
        shelf.drawn.push(chat.clone());
    }
    if !std::mem::replace(&mut shelf.follows, true) {
        follow(cx);
    }
    if !cx.has_global::<Kind<T>>() {
        cx.set_global(Kind::<T>::default());
        let let_go: LetGo = Rc::new(|stays, cx| {
            let kind = cx.global_mut::<Kind<T>>();
            let gone: Vec<_> = kind.held.extract_if(|(chat, _), _| !stays(chat)).collect();
            drop(gone);
        });
        cx.global_mut::<Shelf>().kinds.push(let_go);
    }
    if let Some(held) = found(chat, key, cx) {
        return held;
    }
    let made = make(cx);
    let kind = cx.global_mut::<Kind<T>>();
    kind.held.insert((chat.clone(), key.clone()), made.clone());
    made
}

/// The `T` of the chat `chat` named `key`, while it is held.
pub fn found<T: 'static>(chat: &SharedString, key: &SharedString, cx: &App) -> Option<Entity<T>> {
    let kind = cx.try_global::<Kind<T>>()?;
    kind.held.get(&(chat.clone(), key.clone())).cloned()
}

/// All of one kind that are held.
pub fn all<T: 'static>(cx: &App) -> Vec<Entity<T>> {
    let kind = cx.try_global::<Kind<T>>();
    let held = kind.map(|kind| kind.held.values().cloned());
    held.into_iter().flatten().collect()
}

/// Lets go of what a chat showed once the window shows another, which is later than it goes there: its
/// last frame stands until then, with the pages in it.
fn follow(cx: &mut App) {
    let nav = cx.model().nav.clone();
    let mut last = nav.read(cx).of_chat().cloned();
    cx.observe(&nav, move |nav, cx| {
        let now = nav.read(cx).of_chat().cloned();
        if now != last {
            last = now;
            cx.global_mut::<Shelf>().drawn.clear();
        }
    })
    .detach();
    cx.subscribe(&nav, |nav, _: &Came, cx| {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(LEAVES).await;
            cx.update(|cx| {
                let shown = nav.read(cx);
                if shown.on_screen() != shown.place() {
                    // It goes on to another by now, and what shows meanwhile stays.
                    return;
                }
                let now = shown.of_chat().cloned();
                let shelf = cx.global::<Shelf>();
                let (kinds, drawn) = (shelf.kinds.clone(), shelf.drawn.clone());
                let stays = |chat: &str| {
                    now.as_deref() == Some(chat) || drawn.iter().any(|drawn| drawn == chat)
                };
                for let_go in kinds {
                    let_go(&stays, cx);
                }
            });
        })
        .detach();
    })
    .detach();
}
