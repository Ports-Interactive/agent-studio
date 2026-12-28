//! What the chat's agent knew (asked for on 2026-12-27: "I would like to see when a skill was used and
//! which memories where consulted and written"): the skills a reply used, the memories it wrote and
//! opened, and apart from these what its model was given without its agent asking, or the same of all the
//! chat. `work::known` tells them of the reply. A memory or a skill opens inside with its text, read
//! where the chat runs, and there a memory is changed or forgotten.
use super::{Inside, Of, Side, changes, finds};
use crate::{
    chat::go_to_moment,
    client::Host,
    frame::At,
    kit::{self, Child, El, area, el, field, go, ib_of, icon, many, sure, tabs, time},
    look::{HasLook as _, arranged::Tab},
    model::HasModel,
    panels,
    text::{markdown, selectable},
    ui::made_of,
    work::{
        changes::{ChangeKind, native_path, path_key, relative_path},
        known::{self, Given, Known, Memory, Skill, Used, Whole, Written},
    },
};
use agent_studio_core::memories;
use gpui_kit::{
    App, AppContext as _, Entity, SharedString, Window,
    base::input::{InputState, TextareaState},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
};

/// From how many skills and memories on the chat's have a field to find by.
const LONG: usize = 9;
/// What stands in the panel for all of a chat.
const WHOLE: &str = "whole";
/// How long what was read stands before it is read again as it shows, in milliseconds: another chat may
/// write the same memory.
const AGAIN: i64 = 30_000;

/// A file as the chat's computer has it (`File` in the core's memories/files.rs).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct File {
    path: SharedString,
    /// Where it lies, as its own system writes that. An app of before says nothing of it.
    lies: Option<SharedString>,
    about: Option<SharedString>,
    text: Option<SharedString>,
    version: Option<SharedString>,
    error: Option<SharedString>,
}

/// A file by the environment that has it and what tells it from the others there: accounts that share no
/// folder may each have one of the same name.
type Key = (SharedString, SharedString);

/// A memory its reader is changing. What they wrote stays until it is saved or let go of, wherever they
/// go meanwhile.
struct Edit {
    area: Entity<TextareaState>,
    path: SharedString,
    /// The version it began from.
    was: SharedString,
    /// Its lines end as Windows ends them.
    crlf: bool,
    saving: bool,
    trouble: Option<SharedString>,
}

#[derive(Default)]
pub struct Shows {
    /// All of the chat's rather than those of one reply.
    whole: bool,
    /// The reply that was chosen in a chat before all of that showed.
    from: Option<(SharedString, At)>,
    find: Option<Entity<InputState>>,
    files: HashMap<Key, File>,
    /// How many questions and changes there were, and which of them told of each file last: an answer may
    /// come after that of a later question.
    turn: u64,
    told: HashMap<Key, u64>,
    /// What each place had read last, by what it showed, and when.
    asked: HashMap<SharedString, (u64, i64)>,
    /// What could not be read, by the place that asked.
    troubles: HashMap<SharedString, SharedString>,
    edits: HashMap<Key, Edit>,
    /// The memory that is changed once its text is there.
    next: Option<Key>,
    /// Those its reader forgot here, until one is there again.
    forgotten: HashSet<Key>,
    /// What a press led to in a chat, a link or an entry of all it knew, and from where.
    trail: Vec<(SharedString, At, At)>,
}

// ── Where they lie ──────────────────────────────────────────────────────

/// What has the files a reply names: a computer, and which of its environments, none where nothing tells.
#[derive(Clone)]
struct Home {
    host: Host,
    environment: SharedString,
    /// Whether it is Windows, where Git Bash calls a drive by a folder.
    is_windows: bool,
}

impl Home {
    /// Where `account` runs, which wrote a reply: a chat may go on with one of WSL, which has memories of
    /// its own. Where that account is gone, what runs the chat's CLIs.
    fn of(of: &Of, account: Option<&str>, cx: &App) -> Self {
        let chat = of.chat.read(cx);
        let workspace = cx.model().workspace.read(cx);
        let runs = |account: Option<&str>| {
            let own = workspace.settings().fleet.connection(account?)?;
            Some(own.environment_id.clone())
        };
        let folder = chat.location.as_ref().map(|own| own.execution().clone());
        let own = runs(account).or(folder);
        let own = own.or_else(|| runs(chat.settings.connection_id.as_deref()));
        let environment = own.unwrap_or_default();
        let host = workspace.host_of_environment(&environment);
        let mut places = workspace.settings().fleet.environments.iter();
        let place = places.find(|own| own.id == environment);
        Self {
            host,
            is_windows: place.is_none_or(|own| own.platform == "windows"),
            environment,
        }
    }

    fn of_reply(of: &Of, reply: &str, cx: &App) -> Self {
        let message = of.chat.read(cx).message(reply);
        let settings = message.and_then(|own| own.settings.as_ref());
        let account = settings.and_then(|own| own.connection_id.clone());
        Self::of(of, account.as_deref(), cx)
    }

    fn key(&self, path: &str) -> Key {
        let path = match self.is_windows {
            true => memories::watch::from_git_bash(path),
            false => path.to_owned(),
        };
        (self.environment.clone(), path_key(&path).into())
    }

    /// One a reply named by its file goes by that, and another by where its chat looks for it.
    fn key_of_skill(&self, own: &Skill, folder: Option<&str>) -> Key {
        match &own.path {
            Some(path) => self.key(path),
            None => {
                let place = format!("skill:{}:{}", folder.unwrap_or_default(), own.name);
                (self.environment.clone(), place.into())
            }
        }
    }

    /// What is said of a file nothing has: the chat has no folder, and the accounts it had are gone.
    fn lacks(&self) -> Option<SharedString> {
        let none = self.environment.is_empty();
        none.then(|| "The account that had it is gone.".into())
    }

    /// Asks it about its memories.
    fn call<T: serde::de::DeserializeOwned + Send + 'static>(
        &self,
        request: Value,
        cx: &App,
    ) -> futures::future::BoxFuture<'static, Result<T, String>> {
        let args = json!({ "environmentId": self.environment, "request": request });
        cx.model()
            .client
            .at::<T>(&self.host, "manage_memories", args)
    }
}

/// Whether a memory is one of a folder agents keep theirs in, which its reader may change here. A
/// project's own instructions are changed with the project.
fn is_kept(path: &str) -> bool {
    memories::folder_of(&path.replace('\\', "/")).is_some()
}

fn can_forget(path: &str) -> bool {
    is_kept(path) && !memories::is_list(path)
}

/// Has the files `keys` name read by `request`, once for each `version` of what `shown` shows, and again
/// where that was a while ago.
fn read(
    of: &Of,
    home: &Home,
    (shown, version): (SharedString, u64),
    keys: Vec<Key>,
    request: Value,
    cx: &mut App,
) {
    if keys.is_empty() || home.environment.is_empty() {
        return;
    }
    let now = cx.now();
    let known = of.side.read(cx).memory.asked.get(&shown);
    if known.is_some_and(|(was, at)| *was == version && now - at < AGAIN) {
        return;
    }
    let asked = home.call::<Vec<File>>(request, cx);
    of.side.update(cx, |side, cx| {
        side.memory.asked.insert(shown.clone(), (version, now));
        let turn = side.memory.next_turn();
        cx.spawn(async move |side, cx| {
            let answer = asked.await.map_err(SharedString::from);
            let _ = side.update(cx, |side, cx| {
                if side.memory.takes(turn, shown, keys, answer) {
                    cx.notify();
                }
            });
        })
        .detach();
    });
}

impl Shows {
    fn next_turn(&mut self) -> u64 {
        self.turn += 1;
        self.turn
    }

    /// Takes a file as a change of it left it, which no question asked before that knows.
    fn is_now(&mut self, own: Key, file: File) {
        let turn = self.next_turn();
        self.told.insert(own.clone(), turn);
        self.files.insert(own, file);
    }

    /// Takes what the question `turn` read. Answers whether anything of it is new.
    fn takes(
        &mut self,
        turn: u64,
        shown: SharedString,
        keys: Vec<Key>,
        answer: Result<Vec<File>, SharedString>,
    ) -> bool {
        let files = match answer {
            Ok(files) => files,
            Err(error) => {
                let before = self.troubles.insert(shown, error.clone());
                return before != Some(error);
            }
        };
        let mut new = self.troubles.remove(&shown).is_some();
        for (key, mut file) in keys.into_iter().zip(files) {
            if self.told.get(&key).is_some_and(|last| *last > turn) {
                // The later answer said less of the very same.
                let known = self.files.get_mut(&key);
                let same = known.filter(|own| own.version.is_some() && own.version == file.version);
                if let Some(known) = same.filter(|own| own.text.is_none() && file.text.is_some()) {
                    known.text = file.text;
                    new = true;
                }
                continue;
            }
            self.told.insert(key.clone(), turn);
            let known = self.files.get(&key);
            // What was read without its text keeps that while it is the same version.
            if let Some(known) = known.filter(|own| own.version == file.version) {
                file.text = file.text.or(known.text.clone());
            }
            // An agent may write one anew that was forgotten here.
            if file.error.is_none() {
                new |= self.forgotten.remove(&key);
            }
            if known != Some(&file) {
                new = true;
                self.files.insert(key, file);
            }
        }
        new
    }
}

/// Has what each of these files is about read, as `shown` shows them.
fn read_abouts(of: &Of, home: &Home, shown: &str, paths: Vec<SharedString>, cx: &mut App) {
    let keys = paths.iter().map(|path| home.key(path)).collect();
    let shown = format!("{}/{shown}", home.environment).into();
    let version = made_of(&paths);
    let request = json!({ "op": "read", "paths": paths });
    read(of, home, (shown, version), keys, request, cx);
}

/// Has the skills `skills` read: those a reply named by their files there, and the others where the
/// chat's agent finds them.
fn read_skills(of: &Of, home: &Home, shown: &str, skills: &[&Skill], cx: &mut App) {
    let paths = skills.iter().filter_map(|own| own.path.clone()).collect();
    read_abouts(of, home, &format!("{shown}/files"), paths, cx);
    let folder = changes::folder(of, cx);
    let named = skills.iter().filter(|own| own.path.is_none());
    let (names, keys): (Vec<&SharedString>, Vec<Key>) = named
        .map(|own| (&own.name, home.key_of_skill(own, folder.as_deref())))
        .unzip();
    let shown = format!("{}/{shown}", home.environment).into();
    let version = made_of(&names);
    let mut request = json!({ "op": "skills", "names": names });
    if let Some(folder) = folder {
        request["folder"] = json!(folder);
    }
    read(of, home, (shown, version), keys, request, cx);
}

// ── What a press does ───────────────────────────────────────────────────

/// What stands in the panel for a memory a reply knew, or a skill.
pub fn at_memory(reply: &SharedString, path: &str) -> At {
    At::of("memory", format!("{reply}/{path}"))
}

pub fn at_skill(reply: &SharedString, name: &str) -> At {
    At::of("skill", format!("{reply}/{name}"))
}

fn show(chat: &SharedString, at: At, cx: &mut App) {
    panels::show(chat, Tab::Memory, Some(at), cx);
}

/// Shows it, to go back to `from`.
fn leads(of: &Of, at: At, from: At, cx: &mut App) {
    let step = (of.id.clone(), at.clone(), from);
    of.side.update(cx, |side, _| side.memory.trail.push(step));
    show(&of.id, at, cx);
}

/// What going back from `at` shows: what a press led there from, or what the reply it is of knew. None
/// where that is the tab itself.
pub fn before(side: &Entity<Side>, chat: &SharedString, at: &At, cx: &mut App) -> Option<At> {
    if !matches!(at.kind, "memory" | "skill") {
        return None;
    }
    side.update(cx, |side, _| {
        let trail = &mut side.memory.trail;
        let place = trail.iter().rposition(|(of, to, _)| of == chat && to == at);
        if let Some(place) = place {
            return Some(trail.remove(place).2);
        }
        let (reply, _) = at.id.split_once('/')?;
        Some(At::of("reply", reply.to_owned()))
    })
}

/// Has the memory that shows at `at` changed once its text is there, or, from a list, opens it for that.
fn edit(of: &Of, own: Key, (at, from): (At, Option<At>), cx: &mut App) {
    Side::change(&of.side, cx, |side| side.memory.next = Some(own));
    if let Some(from) = from {
        leads(of, at, from, cx);
    }
}

/// Asks before the memory is deleted as it is at the version `was`, and offers it back after.
fn forget(
    of: &Of,
    home: &Home,
    (memory, was): (&Memory, &SharedString),
    window: &mut Window,
    cx: &mut App,
) {
    let project = memory.path.replace('\\', "/").contains("/projects/");
    let whose = if project { "project" } else { "agent" };
    let text = format!(
        "\u{201c}{}\u{201d} is deleted from the memories of its {whose}.",
        memory.name
    );
    let (of, home) = (of.clone(), home.clone());
    let (path, was) = (memory.path.clone(), was.clone());
    let forgets = move |_: &mut Window, cx: &mut App| forgets(&of, &home, &path, &was, cx);
    sure("Forget this memory?", "Forget")
        .text(text)
        .danger()
        .ask(forgets, window, cx);
}

#[derive(Deserialize)]
struct Forgotten {
    text: SharedString,
    /// The lines of its folder's list that named it.
    #[serde(default)]
    listed: Value,
    /// What went otherwise than it should.
    trouble: Option<SharedString>,
    /// What its reader had typed over it, which comes back with it.
    #[serde(skip)]
    edit: RefCell<Option<Edit>>,
}

fn forgets(of: &Of, home: &Home, path: &SharedString, was: &SharedString, cx: &mut App) {
    let own = home.key(path);
    let request = json!({ "op": "forget", "path": path, "was": was });
    let asked = home.call::<Forgotten>(request, cx);
    let (of, home, path) = (of.clone(), home.clone(), path.clone());
    cx.spawn(async move |cx| {
        let answer = asked.await;
        cx.update(|cx| match answer {
            Ok(gone) => {
                Side::change(&of.side, cx, |side| {
                    let shows = &mut side.memory;
                    let turn = shows.next_turn();
                    shows.told.insert(own.clone(), turn);
                    shows.files.remove(&own);
                    gone.edit.replace(shows.edits.remove(&own));
                    shows.asked.clear();
                    shows.forgotten.insert(own.clone());
                });
                let shown = cx.model().frame.read(cx).panel(&of.id, cx).at;
                let shown = shown.filter(|at| at.kind == "memory" && at.id.ends_with(&*path));
                if let Some(at) = shown {
                    goes_back(&of.side, &of.id, &at, cx);
                }
                let says = match &gone.trouble {
                    Some(trouble) => format!("Forgotten. {trouble}").into(),
                    None => SharedString::from("Forgotten."),
                };
                let gone = Rc::new(gone);
                let back = move |_: &mut Window, cx: &mut App| {
                    brings_back(&of, &home, &path, own.clone(), &gone, cx);
                };
                kit::tell_with(says, "Undo", back, cx);
            }
            Err(error) => {
                // What it is now shows, for it to be forgotten as that.
                Side::change(&of.side, cx, |side| side.memory.asked.clear());
                kit::tell(error, cx);
            }
        });
    })
    .detach();
}

/// A memory that came back, and what went otherwise than it should.
#[derive(Deserialize)]
struct Back {
    #[serde(flatten)]
    file: File,
    trouble: Option<SharedString>,
}

fn brings_back(
    of: &Of,
    home: &Home,
    path: &SharedString,
    own: Key,
    gone: &Rc<Forgotten>,
    cx: &mut App,
) {
    let mut request = json!({ "op": "restore", "path": path, "text": gone.text });
    if !gone.listed.is_null() {
        request["listed"] = gone.listed.clone();
    }
    let asked = home.call::<Back>(request, cx);
    let (side, gone) = (of.side.clone(), gone.clone());
    cx.spawn(async move |cx| {
        let answer = asked.await;
        cx.update(|cx| match answer {
            Ok(back) => {
                Side::change(&side, cx, |side| {
                    let shows = &mut side.memory;
                    if let Some(edit) = gone.edit.take() {
                        shows.edits.insert(own.clone(), edit);
                    }
                    shows.forgotten.remove(&own);
                    shows.is_now(own, back.file);
                });
                if let Some(trouble) = back.trouble {
                    kit::tell(trouble, cx);
                }
            }
            Err(error) => kit::tell(error, cx),
        });
    })
    .detach();
}

/// Goes back from `at`, as the arrow over it does.
pub fn goes_back(side: &Entity<Side>, chat: &SharedString, at: &At, cx: &mut App) {
    match before(side, chat, at, cx) {
        Some(before) => show(chat, before, cx),
        None => panels::close(chat, cx),
    }
}

/// Saves what was made of a memory in its place, unless that is another by now. What its reader types while
/// that is under way stays theirs to save.
fn saves(of: &Of, home: &Home, own: &Key, cx: &mut App) {
    let shows = &of.side.read(cx).memory;
    let Some(edit) = shows.edits.get(own).filter(|edit| !edit.saving) else {
        return;
    };
    let typed = edit.area.clone();
    let sent = typed.read(cx).value();
    let text = match edit.crlf {
        true => sent.replace("\r\n", "\n").replace('\n', "\r\n"),
        false => sent.to_string(),
    };
    let request = json!({ "op": "write", "path": edit.path, "text": text, "was": edit.was });
    let path = edit.path.clone();
    let asked = home.call::<File>(request, cx);
    let (of, home, own) = (of.clone(), home.clone(), own.clone());
    let set = own.clone();
    Side::change(&of.side, cx, |side| {
        if let Some(edit) = side.memory.edits.get_mut(&set) {
            (edit.saving, edit.trouble) = (true, None);
        }
    });
    cx.spawn(async move |cx| {
        let answer = asked.await;
        // One that was changed meanwhile is saved over that by a second press.
        let now = match &answer {
            Ok(_) => None,
            Err(_) => {
                let request = json!({ "op": "read", "paths": [path], "whole": true });
                let asked = cx.update(|cx| home.call::<Vec<File>>(request, cx));
                asked.await.ok().and_then(|files| files.into_iter().next())
            }
        };
        cx.update(|cx| {
            let saved = answer.is_ok();
            let went_on = typed.read(cx).value() != sent;
            Side::change(&of.side, cx, |side| {
                let shows = &mut side.memory;
                let edit = shows.edits.get_mut(&own);
                match (answer, edit) {
                    (Ok(file), Some(edit)) if went_on => {
                        edit.saving = false;
                        edit.was = file.version.clone().unwrap_or_default();
                        shows.is_now(own, file);
                    }
                    (Ok(file), _) => {
                        shows.edits.remove(&own);
                        shows.is_now(own, file);
                    }
                    (Err(_), None) => {}
                    (Err(error), Some(edit)) => {
                        edit.saving = false;
                        let version = now.as_ref().and_then(|file| file.version.clone());
                        let newer = version.filter(|version| *version != edit.was);
                        edit.trouble = Some(match newer {
                            Some(version) => {
                                edit.was = version;
                                format!("{error} Save puts yours in its place.").into()
                            }
                            None => error.into(),
                        });
                        if let Some(file) = now {
                            shows.is_now(own, file);
                        }
                    }
                }
            });
            if saved {
                kit::tell("Saved.", cx);
            }
        });
    })
    .detach();
}

// ── Lists ───────────────────────────────────────────────────────────────

/// How far into the reply something was, as a way to that moment of its work.
fn when(of: &Of, reply: &SharedString, name: &str, at: u64) -> El {
    let own = of.message(reply);
    el("button.when")
        .key(SharedString::from(format!("knew/{name}/when")))
        .title("Go to that moment")
        .child(ago(at))
        .press(move |_, _, cx| go_to_moment(&own, at, cx))
}

/// How far into its reply something began: 9s in.
pub fn ago(at: u64) -> String {
    format!("{} in", time((at as f64 / 1000.).max(1.)))
}

/// A skill or a memory: what it is called, what it is about, and what can be done with it.
struct Line {
    key: SharedString,
    name: SharedString,
    icon: Option<&'static str>,
    about: Option<SharedString>,
    acts: Option<El>,
    right: Option<El>,
}

fn line(own: Line, opens: impl Fn(&mut App) + 'static) -> El {
    let says = match &own.about {
        Some(about) => SharedString::from(format!("{}, {about}", own.name)),
        None => own.name.clone(),
    };
    let press = el("button.kl")
        .key(own.key)
        .says(says)
        .children(own.icon.map(|name| icon(name, 15.)))
        .child(
            el("span.name")
                .child(el("span").child(own.name))
                .children(own.about.map(|about| el("small").child(about))),
        )
        .press(move |_, _, cx| opens(cx));
    el("div.line.knew-line")
        .child(press)
        .children(own.acts)
        .children(own.right)
}

/// What a file says it is about, or that it is gone.
fn about(of: &Of, own: &Key, cx: &App) -> Option<SharedString> {
    let shows = &of.side.read(cx).memory;
    if shows.forgotten.contains(own) {
        return Some("Deleted".into());
    }
    let file = shows.files.get(own)?;
    // One that is there and cannot be read says why once it is opened.
    let is_gone = file.error.as_deref() == Some(memories::files::GONE);
    let gone = is_gone.then(|| "Deleted".into());
    file.about.clone().or(gone)
}

/// Where an entry stands: which reply used it, what has the files that one names, and what shows there.
struct Row<'a> {
    home: &'a Home,
    reply: &'a SharedString,
    from: At,
}

fn acts(of: &Of, row: &Row, memory: &Memory, cx: &App) -> Option<El> {
    let key = row.home.key(&memory.path);
    let shows = &of.side.read(cx).memory;
    // What goes is the version that is known as its reader is asked.
    let was = shows.files.get(&key)?.version.clone()?;
    if shows.forgotten.contains(&key) || !can_forget(&memory.path) {
        return None;
    }
    // Which memory each is of only the row beside them shows.
    let act = |name: &str, says: &'static str, part: &str| {
        ib_of(name, 14., says)
            .says(format!("{says} {}", memory.name))
            .key(SharedString::from(format!("knew/{}/{part}", memory.name)))
    };
    let (edits, forgets, home) = (of.clone(), of.clone(), row.home.clone());
    let (at, own) = (at_memory(row.reply, &memory.path), memory.clone());
    let to = (at, Some(row.from.clone()));
    Some(
        el("span.knew-acts")
            .child(
                act("pencil", "Edit", "edit")
                    .press(move |_, _, cx| edit(&edits, key.clone(), to.clone(), cx)),
            )
            .child(
                act("trash", "Forget", "forget")
                    .press(move |_, window, cx| forget(&forgets, &home, (&own, &was), window, cx)),
            ),
    )
}

fn heading(name: &'static str, count: usize) -> Child {
    let count = el("small").child(count.to_string());
    el("h4").child(name).child(count).into()
}

fn skill(of: &Of, row: &Row, own: &Skill, right: Option<El>, cx: &App) -> El {
    let (at, from) = (at_skill(row.reply, &own.name), row.from.clone());
    let folder = changes::folder(of, cx);
    let shown = Line {
        key: format!("knew/skill/{}", own.name).into(),
        name: own.name.clone(),
        icon: Some("sparkles"),
        about: about(of, &row.home.key_of_skill(own, folder.as_deref()), cx),
        acts: None,
        right,
    };
    let of = of.clone();
    line(shown, move |cx| leads(&of, at.clone(), from.clone(), cx))
}

fn memory(of: &Of, row: &Row, own: &Memory, right: Option<El>, cx: &App) -> El {
    let (at, from) = (at_memory(row.reply, &own.path), row.from.clone());
    // A project's own instructions say nothing of themselves: where they lie tells which they are.
    let lies = || {
        let folder = changes::folder(of, cx);
        SharedString::from(relative_path(&own.path, folder.as_deref()))
    };
    let about = about(of, &row.home.key(&own.path), cx);
    let shown = Line {
        key: format!("knew/{}", own.name).into(),
        name: own.name.clone(),
        icon: None,
        about: about.or_else(|| (!is_kept(&own.path)).then(lies)),
        acts: acts(of, row, own, cx),
        right,
    };
    let of = of.clone();
    line(shown, move |cx| leads(&of, at.clone(), from.clone(), cx))
}

/// What was given, each by its name: its path, how much of the context it takes and what had it come show
/// as the pointer rests on it.
fn given(files: &[Given]) -> El {
    let names = files.iter().map(|own| {
        let tokens = own.file.tokens.map(|count| {
            let word = if count == 1 { "token" } else { "tokens" };
            format!("{} {word}", kit::tokens(count as f64))
        });
        let by = own.file.by.as_ref().map(|by| format!("With {by}"));
        let facts = [Some(own.file.path.to_string()), tokens, by];
        let facts: Vec<String> = facts.into_iter().flatten().collect();
        el("span").title(facts.join("\n")).child(own.name.clone())
    });
    el("p.given").children(names)
}

/// What one reply knew.
fn of_reply(of: &Of, reply: &SharedString, window: &mut Window, cx: &mut App) -> Vec<Child> {
    let message = of.message(reply);
    let known = known::of_reply(&message, cx);
    let had = known::given(&message, cx);
    let mut all: Vec<Child> = Vec::new();
    if known.is_empty() {
        all.push(el("p.none").child("No skill or memory was used.").into());
    }
    let home = Home::of_reply(of, reply, cx);
    let row = Row {
        home: &home,
        reply,
        from: At::of("reply", reply.clone()),
    };
    let paths = known.read.iter().map(|own| own.path.clone()).collect();
    read_abouts(of, &home, &format!("reply/{reply}"), paths, cx);
    if !known.skills.is_empty() {
        let skills: Vec<&Skill> = known.skills.iter().collect();
        read_skills(of, &home, &format!("skills/{reply}"), &skills, cx);
        all.push(heading("Skills", known.skills.len()));
        for own in &known.skills {
            let name = format!("skill/{}", own.name);
            let right = own.at.map(|at| when(of, reply, &name, at));
            all.push(skill(of, &row, own, right, cx).into());
        }
    }
    let wrote: Vec<&Written> = known.wrote.iter().chain(&known.lists).collect();
    if !wrote.is_empty() {
        all.push(heading("Written", wrote.len()));
        for (at, own) in wrote.into_iter().enumerate() {
            all.push(written(of, reply, own, (&known, at), window, cx).into());
        }
    }
    if !known.read.is_empty() {
        all.push(heading("Read", known.read.len()));
        // Several are read at once: only the first of these says when.
        let mut last = None;
        let rows = known.read.iter().map(|own| {
            let at = own.at.filter(|at| last != Some(at / 1000));
            last = own.at.map(|at| at / 1000);
            let right = at.map(|at| when(of, reply, &own.name, at));
            memory(of, &row, own, right, cx)
        });
        all.push(
            el("div.knew-list")
                .children(rows.collect::<Vec<_>>())
                .into(),
        );
    }
    if !had.is_empty() {
        all.push(heading("Given", had.len()));
        all.push(given(&had).into());
    }
    all
}

/// One that was written, folded to its name or with its lines, as the files of the project show.
fn written(
    of: &Of,
    reply: &SharedString,
    own: &Written,
    (known, at): (&Rc<Known>, usize),
    window: &mut Window,
    cx: &mut App,
) -> El {
    let gone = own.file.kind == ChangeKind::Deleted;
    let shown = changes::Shown {
        file: &own.file,
        version: (Rc::as_ptr(known).addr(), at),
        first: false,
        whole: (!gone).then(|| at_memory(reply, &own.memory.path)),
        called: Some((own.memory.name.clone(), "Whole memory")),
    };
    changes::file(of, shown, window, cx)
}

/// Each of these with what has its files, and all that one has together, to be read at once.
type Homes<'a, T> = (Vec<(Home, &'a Used<T>)>, Vec<(Home, Vec<&'a T>)>);

fn homes<'a, T>(of: &Of, all: &'a [Used<T>], cx: &App) -> Homes<'a, T> {
    let mut each: Vec<(Home, &'a Used<T>)> = Vec::new();
    let mut together: Vec<(Home, Vec<&'a T>)> = Vec::new();
    for used in all {
        let home = Home::of(of, used.account.as_deref(), cx);
        let mut known = together.iter_mut();
        match known.find(|(other, _)| other.environment == home.environment) {
            Some((_, all)) => all.push(&used.own),
            None => together.push((home.clone(), vec![&used.own])),
        }
        each.push((home, used));
    }
    (each, together)
}

/// What all replies of the chat knew.
fn of_chat(of: &Of, whole: &Whole, window: &mut Window, cx: &mut App) -> Vec<Child> {
    let mut all: Vec<Child> = Vec::new();
    let long = whole.skills.len() + whole.memories() >= LONG;
    let mut sought = String::new();
    if long {
        let find = match of.side.read(cx).memory.find.clone() {
            Some(find) => find,
            None => {
                let find = finds(&of.side, "Find", window, cx);
                of.side
                    .update(cx, |side, _| side.memory.find = Some(find.clone()));
                find
            }
        };
        sought = find.read(cx).value().trim().to_lowercase();
        all.push(field(&find, "Find a skill or memory").into());
    }
    let is_sought = |name: &str, about: Option<SharedString>| {
        let about = about.unwrap_or_default();
        sought.is_empty() || format!("{name} {about}").to_lowercase().contains(&sought)
    };
    let times = |replies: usize| {
        let says = (replies > 1).then(|| many(replies, "reply", "replies"));
        says.map(|says| el("small").child(says))
    };
    fn row<'a, T>(home: &'a Home, used: &'a Used<T>) -> Row<'a> {
        Row {
            home,
            reply: &used.reply,
            from: At::new(WHOLE),
        }
    }
    let folder = changes::folder(of, cx);
    let mut rows: Vec<El> = Vec::new();
    let (each, together) = homes(of, &whole.skills, cx);
    for (home, skills) in &together {
        read_skills(of, home, &format!("chat-skills/{}", of.id), skills, cx);
    }
    for (home, used) in &each {
        let key = home.key_of_skill(&used.own, folder.as_deref());
        if is_sought(&used.own.name, about(of, &key, cx)) {
            let right = times(used.replies);
            rows.push(skill(of, &row(home, used), &used.own, right, cx));
        }
    }
    if !rows.is_empty() {
        all.push(heading("Skills", rows.len()));
        all.extend(rows.drain(..).map(Child::from));
    }
    for (name, used) in [("Written", &whole.wrote), ("Read", &whole.read)] {
        let (each, together) = homes(of, used, cx);
        for (home, own) in &together {
            let paths = own.iter().map(|own| own.path.clone()).collect();
            read_abouts(of, home, &format!("chat/{name}/{}", of.id), paths, cx);
        }
        for (home, used) in &each {
            let key = home.key(&used.own.path);
            let gone = of.side.read(cx).memory.forgotten.contains(&key);
            if !gone && is_sought(&used.own.name, about(of, &key, cx)) {
                let right = times(used.replies);
                rows.push(memory(of, &row(home, used), &used.own, right, cx));
            }
        }
        if !rows.is_empty() {
            all.push(heading(name, rows.len()));
            all.push(el("div.knew-list").children(rows.drain(..)).into());
        }
    }
    if all.len() == usize::from(long) {
        let says = match sought.is_empty() {
            true => "No skill or memory was used.",
            false => "Nothing found.",
        };
        all.push(el("p.none").child(says).into());
    }
    all
}

/// Any message of the chat, for what is told of all of them.
fn some(of: &Of, cx: &App) -> Option<crate::chat::Of> {
    let first = of.chat.read(cx).messages.first()?.id.clone();
    Some(of.message(&first))
}

fn whole_of(of: &Of, cx: &mut App) -> Rc<Whole> {
    match some(of, cx) {
        Some(any) => known::of_chat(&any, cx),
        None => Rc::default(),
    }
}

/// How many memories the replies of the chat wrote or opened.
pub fn count(of: &Of, cx: &mut App) -> usize {
    whole_of(of, cx).memories()
}

/// The last reply of the chat.
fn last(of: &Of, cx: &App) -> Option<SharedString> {
    let mut messages = of.chat.read(cx).messages.iter().rev();
    let last = messages.find(|message| message.is_reply())?;
    Some(last.id.clone())
}

/// What the reply `at` names knew, the last one where it names none, or all of the chat.
pub fn draw(of: &Of, at: Option<&At>, window: &mut Window, cx: &mut App) -> Vec<Child> {
    let id = of.id.clone();
    of.side.update(cx, |side, _| {
        side.memory.trail.retain(|(chat, ..)| *chat != id);
        // Its reader went on before its text was there.
        side.memory.next = None;
    });
    let whole = match at {
        Some(at) => at.kind == WHOLE,
        None => of.side.read(cx).memory.whole,
    };
    let (side, chosen) = (of.side.clone(), at.filter(|_| !whole).cloned());
    // Without its tab only what is named shows here.
    let hidden = !cx.own().tabs.contains(&Tab::Memory);
    let ends = last(of, cx).filter(|_| hidden);
    let list = vec![
        (false, "This reply".into(), None),
        (true, "Whole chat".into(), None),
    ];
    let scopes = tabs("Which memories", &whole, list, move |to, _, cx| {
        if to == whole {
            return;
        }
        // The reply that was chosen shows again after all of the chat.
        let from = chosen.clone().map(|at| (id.clone(), at));
        let from = Side::change(&side, cx, |side| {
            side.memory.whole = to;
            std::mem::replace(&mut side.memory.from, from)
        });
        let back = from.filter(|(chat, _)| *chat == id).map(|(_, at)| at);
        let at = match to {
            true => Some(At::new(WHOLE)),
            false => back.or_else(|| Some(At::of("reply", ends.clone()?))),
        };
        panels::show(&id, Tab::Memory, at, cx);
    });
    let mut all: Vec<Child> = vec![el("div.between").child(scopes).into()];
    if whole {
        let whole = whole_of(of, cx);
        all.extend(of_chat(of, &whole, window, cx));
        return all;
    }
    let chosen = at.map(|at| at.id.clone());
    let chosen = chosen.filter(|id| of.chat.read(cx).message(id).is_some());
    match chosen.or_else(|| last(of, cx)) {
        Some(reply) => all.extend(of_reply(of, &reply, window, cx)),
        None => all.push(el("p.none").child("No skill or memory was used.").into()),
    }
    all
}

// ── One of them, with its text ──────────────────────────────────────────

/// The names of a text's links to other memories: `[[its-name]]`, and `[words](its-name.md)` as a list of
/// memories has them. None of what stands in code.
pub fn each_link(text: &str, mut take: impl FnMut(&str, Option<&str>) -> Option<String>) -> String {
    let is_name = |name: &str| {
        let own = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
        !name.is_empty() && name.chars().all(own)
    };
    let mut out = String::with_capacity(text.len());
    let mut fence: Option<&str> = None;
    for line in text.split_inclusive('\n') {
        let own = line.trim_start();
        let marks = ["```", "~~~"]
            .into_iter()
            .find(|marks| own.starts_with(marks));
        match (fence, marks) {
            (None, Some(marks)) => fence = Some(marks),
            (Some(open), Some(marks)) if open == marks => fence = None,
            _ if fence.is_none() => {
                let mut rest = line;
                while let Some(at) = rest.find(['`', '[']) {
                    out.push_str(&rest[..at]);
                    rest = &rest[at..];
                    if rest.starts_with('`') {
                        // Code goes on to as many marks as it began with.
                        let marks = rest.len() - rest.trim_start_matches('`').len();
                        let (ticks, inner) = rest.split_at(marks);
                        let ends = inner.find(ticks).map(|at| marks + at + marks);
                        let (code, after) = rest.split_at(ends.unwrap_or(marks));
                        out.push_str(code);
                        rest = after;
                        continue;
                    }
                    let wiki = rest.strip_prefix("[[").and_then(|own| own.split_once("]]"));
                    if let Some((name, after)) = wiki.filter(|(name, _)| is_name(name)) {
                        out.push_str(&take(name, None).unwrap_or_else(|| name.to_owned()));
                        rest = after;
                        continue;
                    }
                    let named = rest[1..].split_once("](").and_then(|(words, after)| {
                        let (path, after) = after.split_once(')')?;
                        let name = path.strip_suffix(".md").filter(|name| is_name(name))?;
                        (!words.contains(['[', ']'])).then_some((words, name, after))
                    });
                    if let Some((words, name, after)) = named {
                        let put = take(name, Some(words)).unwrap_or_else(|| words.to_owned());
                        out.push_str(&put);
                        rest = after;
                        continue;
                    }
                    out.push('[');
                    rest = &rest[1..];
                }
                out.push_str(rest);
                continue;
            }
            _ => {}
        }
        out.push_str(line);
    }
    out
}

/// The memory `name` beside the one at `path`.
fn beside(path: &str, name: &str) -> SharedString {
    let folder = path.rfind(['/', '\\']).map_or("", |at| &path[..=at]);
    format!("{folder}{name}.md").into()
}

/// `text` with its links to memories that are there, each telling what it is about as the pointer rests
/// on it.
fn linked(of: &Of, home: &Home, path: &str, text: &str, cx: &mut App) -> String {
    let mut names: Vec<String> = Vec::new();
    each_link(text, |name, _| {
        if !names.iter().any(|own| own == name) {
            names.push(name.to_owned());
        }
        None
    });
    let paths: Vec<SharedString> = names.iter().map(|name| beside(path, name)).collect();
    read_abouts(of, home, &format!("links/{path}"), paths, cx);
    each_link(text, |name, words| {
        let own = home.key(&beside(path, name));
        let shows = &of.side.read(cx).memory;
        let there = shows.files.get(&own).filter(|file| file.error.is_none())?;
        if shows.forgotten.contains(&own) {
            return None;
        }
        let about = there.about.as_deref().unwrap_or_default();
        let about = about.replace('"', "\u{2033}").replace(['\\', '\n'], " ");
        let title = match about.is_empty() {
            true => String::new(),
            false => format!(" \"{about}\""),
        };
        Some(format!("[{}](memory:{name}{title})", words.unwrap_or(name)))
    })
}

/// The text of a memory, without its head, whose links lead to the others beside it.
fn text_of(of: &Of, row: &Row, (path, text): (&str, &str), cx: &mut App) -> El {
    let (_, body) = memories::told(text);
    let body = linked(of, row.home, path, body, cx);
    let id = SharedString::from(format!("memory/{path}"));
    let (of, from) = (of.clone(), row.from.clone());
    let (reply, path) = (row.reply.clone(), path.to_owned());
    let goes = move |name: SharedString, _: &mut Window, cx: &mut App| {
        let to = at_memory(&reply, &beside(&path, &name));
        leads(&of, to, from.clone(), cx);
    };
    el("div.knew-text").put(markdown(id, body).plain().leads(goes))
}

/// What is typed over the text of a memory.
fn editor(of: &Of, home: &Home, own: &Key, name: &SharedString, cx: &App) -> Option<Vec<Child>> {
    let edit = of.side.read(cx).memory.edits.get(own)?;
    let typed = area(&edit.area, format!("Text of {name}"), 18).key("memory/text");
    let trouble = edit.trouble.clone().map(crate::context::trouble);
    let (saved, home, kept) = (of.clone(), home.clone(), own.clone());
    let save = go(if edit.saving {
        "Saving\u{2026}"
    } else {
        "Save"
    })
    .key("memory/save")
    .disabled(edit.saving)
    .press(move |_, _, cx| saves(&saved, &home, &kept, cx));
    let (side, kept) = (of.side.clone(), own.clone());
    let cancel = el("button.soft")
        .key("memory/cancel")
        .disabled(edit.saving)
        .child("Cancel")
        .press(move |_, _, cx| {
            Side::change(&side, cx, |side| side.memory.edits.remove(&kept));
        });
    let mut all: Vec<Child> = vec![typed.into()];
    all.extend(trouble.map(Child::from));
    all.push(el("div.acts").child(save).child(cancel).into());
    Some(all)
}

/// Begins to change a memory whose text is there.
fn begins(of: &Of, own: &Key, window: &mut Window, cx: &mut App) {
    let shows = &of.side.read(cx).memory;
    let Some(file) = shows.files.get(own).cloned() else {
        return;
    };
    let (Some(text), Some(was)) = (file.text, file.version) else {
        return;
    };
    let area = cx.new(|cx| {
        let mut area = TextareaState::new(window, cx);
        area.set_value(text.replace("\r\n", "\n"), window, cx);
        area
    });
    let edit = Edit {
        crlf: text.contains("\r\n"),
        path: file.path,
        area,
        was,
        saving: false,
        trouble: None,
    };
    let own = own.clone();
    of.side.update(cx, |side, _| {
        side.memory.next = None;
        side.memory.edits.insert(own, edit);
    });
}

/// What a file says it is about, and where it lies in full, above its text: to be chosen and copied as
/// that is. A reply names it by `path`, which may lead there through an account's own folder, and shows
/// where nothing says better.
fn heads(file: &File, path: &str) -> Vec<Child> {
    let part = |name: &str, own: El, text: SharedString| {
        let id = SharedString::from(format!("memory/{name}/{path}"));
        Child::from(own.put(selectable(id, text)))
    };
    let lies = file.lies.clone();
    let lies = lies.unwrap_or_else(|| native_path(path).into());
    let lies = (!lies.is_empty()).then(|| part("path", el("p.knew-path"), lies));
    let about = file.about.clone();
    let about = about.map(|about| part("about", el("p.knew-about"), about));
    about.into_iter().chain(lies).collect()
}

/// The version a file is known to have of which nothing was read but what it is about: the text there was
/// is of another.
fn lacks(of: &Of, own: &Key, cx: &App) -> Option<SharedString> {
    let known = of.side.read(cx).memory.files.get(own)?;
    known.version.clone().filter(|_| known.text.is_none())
}

fn inside_memory(of: &Of, at: &At, window: &mut Window, cx: &mut App) -> Option<Inside> {
    let (reply, path) = at.id.split_once('/')?;
    let (reply, path) = (
        SharedString::from(reply.to_owned()),
        SharedString::from(path.to_owned()),
    );
    // Where all chats have the one panel it may be of another, whose files another computer has.
    of.chat.read(cx).message(&reply)?;
    let home = Home::of_reply(of, &reply, cx);
    let own = home.key(&path);
    let shown = SharedString::from(format!("{}/memory/{path}", home.environment));
    let request = json!({ "op": "read", "paths": [path], "whole": true });
    let lacks = lacks(of, &own, cx);
    // Read again as the chat writes it.
    let version = made_of((Rc::as_ptr(&whole_of(of, cx)).addr(), lacks.as_deref()));
    let asks = (shown.clone(), version);
    read(of, &home, asks, vec![own.clone()], request, cx);
    let file = changes::file_name(&path).to_owned();
    let plain = is_kept(&path) && !memories::is_list(&path);
    let name: SharedString = match file.strip_suffix(".md").filter(|_| plain) {
        Some(name) => name.to_owned().into(),
        None => file.into(),
    };
    let shows = &of.side.read(cx).memory;
    let known = shows.files.get(&own).cloned().unwrap_or_default();
    let (wants, has) = (
        shows.next.as_ref() == Some(&own),
        shows.edits.contains_key(&own),
    );
    let trouble = shows.troubles.get(&shown).cloned().or(known.error.clone());
    let trouble = trouble.or_else(|| home.lacks());
    if wants && !has && known.text.is_some() {
        begins(of, &own, window, cx);
    }
    let mut all: Vec<Child> = Vec::new();
    if let Some(typed) = editor(of, &home, &own, &name, cx) {
        all.extend(typed);
    } else if let Some(text) = &known.text {
        all.extend(heads(&known, &path));
        let row = Row {
            home: &home,
            reply: &reply,
            from: at.clone(),
        };
        all.push(text_of(of, &row, (&path, text), cx).into());
        if is_kept(&path) {
            let memory = Memory {
                key: own.1.clone(),
                name: name.clone(),
                path: path.clone(),
                at: None,
            };
            let was = known.version.clone().unwrap_or_default();
            let (edits, forgets, to) = (of.clone(), of.clone(), (at.clone(), None));
            let change = el("button.soft")
                .key("memory/edit")
                .child(icon("pencil", 14.))
                .child("Edit")
                .press(move |_, _, cx| edit(&edits, own.clone(), to.clone(), cx));
            let forget = can_forget(&path).then(|| {
                el("button.soft")
                    .key("memory/forget")
                    .child(icon("trash", 14.))
                    .child("Forget")
                    .press(move |_, window, cx| {
                        forget(&forgets, &home, (&memory, &was), window, cx)
                    })
            });
            all.push(el("div.acts").child(change).children(forget).into());
        }
    } else {
        // One that is gone, or that nobody can read, is still told by where it lies.
        if trouble.is_some() {
            all.extend(heads(&known, &path));
        }
        let says = trouble.unwrap_or("Reading\u{2026}".into());
        all.push(el("p.none").child(says).into());
    }
    Some(Inside {
        name,
        bare: false,
        children: all,
    })
}

fn inside_skill(of: &Of, at: &At, cx: &mut App) -> Option<Inside> {
    let (reply, name) = at.id.split_once('/')?;
    let (reply, name) = (
        SharedString::from(reply.to_owned()),
        SharedString::from(name.to_owned()),
    );
    let known = known::of_reply(&of.message(&reply), cx);
    let skill = known.skills.iter().find(|own| own.name == name)?.clone();
    let home = Home::of_reply(of, &reply, cx);
    let own = home.key_of_skill(&skill, changes::folder(of, cx).as_deref());
    let place = format!("skill/{}/{}", of.id, own.1);
    let shown = SharedString::from(format!("{}/{place}", home.environment));
    match &skill.path {
        // The very file it read.
        Some(path) => {
            let request = json!({ "op": "read", "paths": [path], "whole": true });
            let version = made_of(lacks(of, &own, cx));
            let asks = (shown.clone(), version);
            read(of, &home, asks, vec![own.clone()], request, cx);
        }
        None => read_skills(of, &home, &place, &[&skill], cx),
    }
    let shows = &of.side.read(cx).memory;
    let file = shows.files.get(&own).cloned();
    let trouble = shows.troubles.get(&shown).cloned().or_else(|| home.lacks());
    let mut all: Vec<Child> = Vec::new();
    let told = file.is_some() || trouble.is_some();
    let file = file.unwrap_or_default();
    if told {
        all.extend(heads(&file, skill.path.as_deref().unwrap_or(&file.path)));
    }
    if let Some(at) = skill.at {
        let when = when(of, &reply, &name, at);
        let head = el("h4").child("Used").child(el("span.gap")).child(when);
        all.push(head.into());
    }
    let text = file
        .text
        .as_deref()
        .map(|text| memories::told(text).1.to_owned());
    match text {
        Some(text) => {
            let id = SharedString::from(format!("skill/{name}"));
            all.push(el("div.knew-text").put(markdown(id, text).plain()).into());
        }
        None => {
            let asked = of.side.read(cx).memory.files.contains_key(&own);
            let says = trouble.or(file.error).unwrap_or(match asked {
                true => "No file of it was found.".into(),
                false => "Reading\u{2026}".into(),
            });
            all.push(el("p.none").child(says).into());
        }
    }
    Some(Inside {
        name,
        bare: false,
        children: all,
    })
}

pub fn inside(of: &Of, at: &At, window: &mut Window, cx: &mut App) -> Option<Inside> {
    match at.kind {
        "skill" => inside_skill(of, at, cx),
        _ => inside_memory(of, at, window, cx),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_that_comes_late_changes_nothing() {
        let mut shows = Shows::default();
        let key: Key = ("here".into(), "/m/a.md".into());
        let file = |version: &'static str, text: Option<&'static str>| File {
            version: Some(version.into()),
            text: text.map(Into::into),
            ..File::default()
        };
        let answers = |shows: &mut Shows, turn: u64, file: File| {
            shows.takes(turn, "tab".into(), vec![key.clone()], Ok(vec![file]))
        };
        let (about, whole) = (shows.next_turn(), shows.next_turn());
        assert!(answers(&mut shows, whole, file("2", Some("Two."))));
        assert!(!answers(&mut shows, about, file("1", None)));
        assert_eq!(shows.files[&key], file("2", Some("Two.")));
        // What was read without its text keeps that while it is the same, and has none once it is not.
        let about = shows.next_turn();
        assert!(!answers(&mut shows, about, file("2", None)));
        let about = shows.next_turn();
        assert!(answers(&mut shows, about, file("3", None)));
        assert_eq!(shows.files[&key], file("3", None));
        // Nor does what was asked before a change of it know that.
        let about = shows.next_turn();
        shows.is_now(key.clone(), file("4", Some("Four.")));
        assert!(!answers(&mut shows, about, file("3", None)));
        assert_eq!(shows.files[&key], file("4", Some("Four.")));
    }

    #[test]
    fn a_folder_of_one_letter_is_a_drive_on_windows_alone() {
        let key = |is_windows: bool, path: &str| {
            let home = Home {
                host: Host::Here,
                environment: "here".into(),
                is_windows,
            };
            home.key(path)
        };
        // Two files that differ by their case alone, as Linux has them.
        assert_ne!(key(false, "/p/QA/a.md"), key(false, "/p/qa/a.md"));
        if cfg!(windows) {
            assert_eq!(key(true, "/c/Me/a.md"), key(true, "C:\\me\\A.md"));
        }
    }

    #[test]
    fn links_of_a_memory_are_told_from_its_code() {
        let mut seen: Vec<(String, Option<String>)> = Vec::new();
        let text = "See [[one]], [Two](two.md) and [a page](https://x.dev/three.md).\n\
            `[[four]]` and ``a ` [[five]]`` [[ -f x ]] [x\n```bash\n[[six]]\n```\n[[seven.v2]]";
        let made = each_link(text, |name, words| {
            seen.push((name.to_owned(), words.map(str::to_owned)));
            (name != "one").then(|| format!("<{name}>"))
        });
        assert_eq!(
            made,
            "See one, <two> and [a page](https://x.dev/three.md).\n\
            `[[four]]` and ``a ` [[five]]`` [[ -f x ]] [x\n```bash\n[[six]]\n```\n<seven.v2>"
        );
        let names: Vec<_> = seen.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["one", "two", "seven.v2"]);
        assert_eq!(seen[1].1.as_deref(), Some("Two"));
        assert_eq!(beside("C:\\m\\a.md", "b"), "C:\\m\\b.md");
        assert_eq!(beside("/m/a.md", "b"), "/m/b.md");
    }
}
