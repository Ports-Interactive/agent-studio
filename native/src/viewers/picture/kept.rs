//! The pictures the window holds, each once whatever shows it: read as its place comes near the
//! screen, away from the window's thread, no finer than what shows it needs, and let go once nothing
//! has for a while.
use super::{
    decode,
    draw::Pieces,
    levels::{self, Picture},
};
use crate::{client::Host, model::HasModel};
use agent_studio_core::{panics, runtime, tool_output};
use base64::Engine as _;
use futures::{FutureExt, SinkExt, StreamExt, channel::mpsc, future::BoxFuture};
use gpui_kit::{
    App, AppContext as _, Context, Entity, EntityId, Global, SharedString, Task, WeakEntity,
};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    sync::Arc,
    time::{Duration, Instant},
};

/// How many pictures are read at once: more would only fill the memory.
const AT_ONCE: usize = 3;
/// How much of what nothing shows any more stays, in bytes: the pixels, and the files they came
/// from.
const SPARE_PIXELS: usize = 128 << 20;
const SPARE_FILES: usize = 96 << 20;
/// A picture that takes no more than this stays as fine as it was read.
const SMALL: usize = 8 << 20;
/// How long after a picture was left it is looked at whether it can go.
const SETTLES: Duration = Duration::from_secs(3);
/// How long what nothing shows stays at most: going back to a chat finds its pictures, and one left
/// for good gives their memory back.
const RESTS: Duration = Duration::from_secs(60);

/// What names a picture, wherever it shows.
#[derive(Clone, Debug)]
pub enum Source {
    /// One a call kept, on the computer that ran it, by its place among the call's images.
    Kept {
        run: SharedString,
        tool: SharedString,
        index: u64,
        /// The account whose computer that is.
        connection: Option<SharedString>,
    },
    /// An image of a message, by its hash in the image store.
    Stored(SharedString),
    /// One its message carries, by its id, as base64.
    Carried {
        id: SharedString,
        data: SharedString,
    },
    /// A file of the window's own, with a number that changes as it does.
    File { path: SharedString, stamp: u64 },
}

impl Source {
    fn name(&self) -> (&str, &str, u64) {
        match self {
            Self::Kept {
                run, tool, index, ..
            } => (run, tool, *index),
            Self::Stored(hash) => (hash, "", 0),
            Self::Carried { id, .. } => (id, "carried", 0),
            Self::File { path, stamp } => (path, "file", *stamp),
        }
    }
}

impl PartialEq for Source {
    fn eq(&self, other: &Self) -> bool {
        self.name() == other.name()
    }
}

impl Eq for Source {}

impl Hash for Source {
    fn hash<H: Hasher>(&self, into: &mut H) {
        self.name().hash(into);
    }
}

/// How large something shows a picture, in the display's pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Need {
    pub width: f64,
    pub height: f64,
}

/// The half of a picture of `size` that is fine enough for all of `needs`.
fn enough(needs: &[Need], size: (u32, u32)) -> usize {
    let levels = needs
        .iter()
        .map(|need| levels::needed(size, need.width, need.height));
    levels.min().unwrap_or_else(|| levels::last(size))
}

/// A picture, as far as it was read.
pub struct Kept {
    source: Source,
    file: Option<Arc<[u8]>>,
    size: Option<(u32, u32)>,
    picture: Option<Arc<Picture>>,
    error: Option<SharedString>,
    /// Those that show it, and how large.
    shown: HashMap<EntityId, Need>,
    /// When the last of them left.
    left: Instant,
    /// It is being read, or waits to be.
    reading: bool,
    /// Whether it moves, once that was looked at, and what plays it while something shows it.
    moves: Option<bool>,
    plays: Option<Task<()>>,
    /// Its own pixels as squares, for who looks closely.
    pieces: Entity<Pieces>,
}

/// All of them.
#[derive(Default)]
struct Pictures {
    held: HashMap<Source, Entity<Kept>>,
    reading: usize,
    /// Those that wait for their turn: the one asked for last comes first, being what the reader
    /// looks at.
    waiting: Vec<WeakEntity<Kept>>,
    trims: bool,
    /// What nothing shows is looked at again once it has rested.
    rests: bool,
    /// It hears of the relay being reached.
    follows: bool,
}

impl Global for Pictures {}

/// The picture `source`, which is read once something shows it.
pub fn kept(source: &Source, cx: &mut App) -> Entity<Kept> {
    if let Some(kept) = cx.default_global::<Pictures>().held.get(source) {
        return kept.clone();
    }
    let left = cx.background_executor().now();
    let kept = cx.new(|cx| Kept {
        source: source.clone(),
        file: None,
        size: None,
        picture: None,
        error: None,
        shown: HashMap::new(),
        left,
        reading: false,
        moves: None,
        plays: None,
        pieces: cx.new(|_| Pieces::default()),
    });
    let pictures = cx.default_global::<Pictures>();
    pictures.held.insert(source.clone(), kept.clone());
    kept
}

/// The picture `source`, if anything showed it yet.
pub fn known(source: &Source, cx: &App) -> Option<Entity<Kept>> {
    let pictures = cx.try_global::<Pictures>()?;
    pictures.held.get(source).cloned()
}

/// Reads those that wait, as far as there is room.
fn read_next(cx: &mut App) {
    loop {
        let pictures = cx.default_global::<Pictures>();
        if pictures.reading >= AT_ONCE {
            return;
        }
        let Some(next) = pictures.waiting.pop() else {
            return;
        };
        let Some(kept) = next.upgrade() else { continue };
        kept.update(cx, Kept::read);
    }
}

impl Kept {
    /// How large the picture is, upright, once it was read.
    pub fn size(&self) -> Option<(u32, u32)> {
        self.size
    }

    /// The picture as far as it was read: a small one first, where only that was needed.
    pub fn picture(&self) -> Option<&Arc<Picture>> {
        self.picture.as_ref()
    }

    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    pub fn pieces(&self) -> &Entity<Pieces> {
        &self.pieces
    }

    /// The half that is fine enough for all that show it, once its size is known.
    fn needed(&self) -> Option<usize> {
        let needs: Vec<Need> = self.shown.values().copied().collect();
        let size = self.size.filter(|_| !needs.is_empty())?;
        Some(enough(&needs, size))
    }

    /// `place` shows it as large as `need`.
    pub fn show(&mut self, place: EntityId, need: Need, cx: &mut Context<Self>) {
        let known = self.shown.insert(place, need);
        if known != Some(need) {
            self.ask(cx);
            self.play(cx);
        }
    }

    /// `place` shows it no more.
    pub fn leave(&mut self, place: EntityId, cx: &mut Context<Self>) {
        self.shown.remove(&place);
        if self.shown.is_empty() {
            self.left = cx.background_executor().now();
            self.plays = None;
        }
        trim_soon(cx);
    }

    /// Reads it again, after that failed.
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.ask(cx);
        cx.notify();
    }

    /// Whether what was read is as fine as what shows it needs.
    pub fn is_enough(&self) -> bool {
        if self.shown.is_empty() {
            return true;
        }
        let read = self.picture.as_ref().zip(self.needed());
        read.is_some_and(|(picture, needed)| picture.first() <= needed)
    }

    /// Asks for it to be read as fine as it is needed.
    fn ask(&mut self, cx: &mut Context<Self>) {
        if self.reading || self.error.is_some() || self.is_enough() {
            return;
        }
        self.reading = true;
        let own = cx.weak_entity();
        cx.default_global::<Pictures>().waiting.push(own);
        cx.defer(read_next);
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        // Scrolled past before its turn came.
        if self.is_enough() {
            self.reading = false;
            return;
        }
        cx.default_global::<Pictures>().reading += 1;
        let needs: Vec<Need> = self.shown.values().copied().collect();
        let file = match self.file.clone() {
            Some(file) => futures::future::ready(Ok(file)).boxed(),
            None => fetch(&self.source, cx),
        };
        let looks = self.moves.is_none();
        cx.spawn(async move |kept, cx| {
            let read = async {
                let file = file.await?;
                let from = file.clone();
                let read = cx.background_spawn(async move {
                    let picture = decode::read(&from, |size| enough(&needs, size))?;
                    Ok::<_, String>((picture, looks && decode::moves(&from)))
                });
                let (picture, moves) = read.await?;
                Ok::<_, String>((file, picture, moves))
            };
            let read = read.await;
            let _ = kept.update(cx, |kept, cx| kept.take(read, cx));
            cx.update(|cx| {
                cx.default_global::<Pictures>().reading -= 1;
                read_next(cx);
            });
        })
        .detach();
    }

    fn take(&mut self, read: Result<(Arc<[u8]>, Picture, bool), String>, cx: &mut Context<Self>) {
        self.reading = false;
        match read {
            Ok((file, picture, moves)) => {
                self.size = Some(picture.size());
                self.file = Some(file);
                // One that moves shows the frame it is at.
                if self.plays.is_none() {
                    self.picture = Some(Arc::new(picture));
                }
                self.moves.get_or_insert(moves);
                self.play(cx);
            }
            Err(error) => {
                self.error = Some(error.into());
                if matches!(self.source, Source::Stored(_)) {
                    follow_relay(cx);
                }
            }
        }
        // Something that needs more of it may have come meanwhile.
        self.ask(cx);
        trim_soon(cx);
        cx.notify();
    }

    /// Plays one that moves while something shows it: its frames are made one ahead on a thread of
    /// their own, and shown when they are due.
    fn play(&mut self, cx: &mut Context<Self>) {
        let (Some(level), Some(true), Some(file)) = (self.needed(), self.moves, &self.file) else {
            return;
        };
        let current = self.picture.as_ref().map(|picture| picture.first());
        let as_fine = current.is_some_and(|first| first <= level);
        if self.plays.is_some() && as_fine {
            return;
        }
        let (mut send, mut frames) = mpsc::channel(1);
        let file = file.clone();
        panics::spawn_blocking(move || {
            let mut played = 0;
            while let Some((plays, frames)) = decode::frames(&file, level) {
                for frame in frames {
                    // Nothing hears it once nothing shows it.
                    if futures::executor::block_on(send.send(frame)).is_err() {
                        return;
                    }
                }
                played += 1;
                if plays.is_some_and(|plays| played >= plays) {
                    break;
                }
            }
        });
        self.plays = Some(cx.spawn(async move |kept, cx| {
            let mut due = cx.background_executor().now();
            while let Some(frame) = frames.next().await {
                let now = cx.background_executor().now();
                if due > now {
                    cx.background_executor().timer(due - now).await;
                } else {
                    // Behind, it goes on from here rather than hurry.
                    due = now;
                }
                due += frame.shows;
                let shown = kept.update(cx, |kept, cx| {
                    kept.picture = Some(Arc::new(frame.picture));
                    cx.notify();
                });
                if shown.is_err() {
                    break;
                }
            }
        }));
    }

    /// Its file, read again if it went.
    pub fn file(&self, cx: &App) -> BoxFuture<'static, Result<Arc<[u8]>, String>> {
        match &self.file {
            Some(file) => futures::future::ready(Ok(file.clone())).boxed(),
            None => fetch(&self.source, cx),
        }
    }

    fn pixels(&self) -> usize {
        self.picture.as_ref().map_or(0, |picture| picture.bytes())
    }
}

/// Reads the images of messages that this computer lacks again once the relay, which may have them, is
/// reached: the app starts before that.
fn follow_relay(cx: &mut App) {
    if std::mem::replace(&mut cx.default_global::<Pictures>().follows, true) {
        return;
    }
    let accounts = cx.model().accounts.clone();
    let mut reached = !accounts.read(cx).presence().is_empty();
    cx.observe(&accounts, move |accounts, cx| {
        let now = !accounts.read(cx).presence().is_empty();
        if std::mem::replace(&mut reached, now) || !now {
            return;
        }
        let held = cx.default_global::<Pictures>().held.values();
        let held: Vec<Entity<Kept>> = held.cloned().collect();
        for kept in held {
            let state = kept.read(cx);
            if state.error.is_some() && matches!(state.source, Source::Stored(_)) {
                kept.update(cx, |kept, cx| kept.retry(cx));
            }
        }
    })
    .detach();
}

/// Lets go, in a while, of what nothing shows any more, as far as it takes much memory.
fn trim_soon(cx: &mut App) {
    if std::mem::replace(&mut cx.default_global::<Pictures>().trims, true) {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(SETTLES).await;
        cx.update(trim);
    })
    .detach();
}

fn trim(cx: &mut App) {
    let pictures = cx.default_global::<Pictures>();
    pictures.trims = false;
    let held: Vec<Entity<Kept>> = pictures.held.values().cloned().collect();
    let mut spare = Vec::new();
    for kept in &held {
        let state = kept.read(cx);
        if state.shown.is_empty() {
            spare.push(kept.clone());
            continue;
        }
        // The halves only the viewer needed, before it closed.
        let finer = state.picture.as_ref().zip(state.needed());
        let finer = finer.filter(|(picture, needed)| {
            state.plays.is_none() && picture.first() < *needed && picture.bytes() > SMALL
        });
        if let Some(less) = finer.map(|(picture, needed)| Arc::new(picture.coarser(needed))) {
            kept.update(cx, |kept, _| kept.picture = Some(less));
        }
    }
    spare.sort_by_key(|kept| std::cmp::Reverse(kept.read(cx).left));
    let (any, now) = (!spare.is_empty(), cx.background_executor().now());
    let (mut pixels, mut files) = (0, 0);
    let mut gone = Vec::new();
    for kept in spare {
        let rested = now.saturating_duration_since(kept.read(cx).left) >= RESTS;
        kept.update(cx, |kept, _| {
            pixels += kept.pixels();
            if rested || pixels > SPARE_PIXELS {
                kept.picture = None;
            }
            files += kept.file.as_ref().map_or(0, |file| file.len());
            if rested || files > SPARE_FILES {
                kept.file = None;
            }
            if kept.picture.is_none() && kept.file.is_none() && !kept.reading {
                gone.push(kept.source.clone());
            }
        });
    }
    let pictures = cx.default_global::<Pictures>();
    for source in gone {
        pictures.held.remove(&source);
    }
    if any && !std::mem::replace(&mut pictures.rests, true) {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(RESTS).await;
            cx.update(|cx| {
                cx.default_global::<Pictures>().rests = false;
                trim(cx);
            });
        })
        .detach();
    }
}

/// An image as another computer, or this one, answers it.
#[derive(Deserialize)]
struct Read {
    data: String,
}

fn decoded(data: &str) -> Result<Arc<[u8]>, String> {
    let read = base64::engine::general_purpose::STANDARD.decode(data);
    let read = read.map_err(|_| "This image could not be read.")?;
    Ok(read.into())
}

/// The file of `source`, from where it is kept.
fn fetch(source: &Source, cx: &App) -> BoxFuture<'static, Result<Arc<[u8]>, String>> {
    let model = cx.model();
    let client = model.client.clone();
    match source.clone() {
        Source::Kept {
            run,
            tool,
            index,
            connection,
        } => {
            let host = model.workspace.read(cx).host_of(connection.as_deref());
            if let (Host::Here, Some(core)) = (&host, client.core().cloned()) {
                // As 1.x's window loads it: the file itself, from this computer's own store.
                let path = format!("image/{run}/{index}/{}", tool.replace('%', "%25"));
                let read = runtime::spawn(async move {
                    let answer = tool_output::serve_other(&core, &path, None).await;
                    let ok = answer.status().is_success();
                    let bytes = answer.into_body();
                    match ok {
                        true => Ok(bytes.into()),
                        false => Err(String::from_utf8_lossy(&bytes).into_owned()),
                    }
                });
                return async move { read.await.map_err(|error| error.to_string())? }.boxed();
            }
            let arguments = json!({
                "runId": run, "toolId": tool, "index": index, "connectionId": connection,
            });
            let read = client.at::<Read>(&host, "read_tool_output_image", arguments);
            async move { decoded(&read.await?.data) }.boxed()
        }
        Source::Stored(hash) => {
            let read = client.read("read_chat_image", json!({ "hash": hash }));
            async move { Ok(read.await?.into()) }.boxed()
        }
        Source::Carried { data, .. } => async move { decoded(&data) }.boxed(),
        Source::File { path, .. } => {
            let read = cx.background_spawn(async move { std::fs::read(&*path) });
            async move { Ok(read.await.map_err(|error| error.to_string())?.into()) }.boxed()
        }
    }
}

/// A place that shows a picture, for as long as something keeps it: an element, or the viewer for
/// those beside the one it shows, which are then there at once.
pub struct Showing {
    kept: Entity<Kept>,
}

impl Showing {
    pub fn new(kept: Entity<Kept>, cx: &mut Context<Self>) -> Self {
        let place = cx.entity_id();
        cx.on_release(move |this, cx| {
            this.kept.update(cx, |kept, cx| kept.leave(place, cx));
        })
        .detach();
        Self { kept }
    }

    /// Shows another picture in the same place.
    pub fn change(&mut self, kept: &Entity<Kept>, cx: &mut Context<Self>) {
        if self.kept != *kept {
            let place = cx.entity_id();
            self.kept.update(cx, |kept, cx| kept.leave(place, cx));
            self.kept = kept.clone();
        }
    }

    pub fn needs(&self, need: Need, cx: &mut Context<Self>) {
        let place = cx.entity_id();
        self.kept.update(cx, |kept, cx| kept.show(place, need, cx));
    }
}
