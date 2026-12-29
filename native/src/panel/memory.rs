//! The files of what a chat's agent knew, its memories and skills and what its model was given: read where the
//! chat runs, and there a memory is changed or forgotten. The tab Context shows them (`context/`), and one of
//! them opens with its text (opened.rs).
use super::{Of, Side, changes};
use crate::{
    client::Host,
    frame::At,
    kit::{self, Child, El, area, el, go, sure, time},
    look::arranged::Tab,
    model::HasModel,
    panels,
    text::markdown,
    ui::made_of,
    work::{changes::path_key, known::Skill},
};
use agent_studio_core::memories;
use gpui_kit::{App, AppContext as _, Entity, SharedString, Window, base::input::TextareaState};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
};

/// How long what was read stands before it is read again as it shows, in milliseconds: another chat may
/// write the same memory.
const AGAIN: i64 = 30_000;

/// A file as the chat's computer has it (`File` in the core's memories/files.rs).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct File {
    pub path: SharedString,
    /// Where it lies, as its own system writes that. An app of before says nothing of it, nor of the four
    /// below.
    pub lies: Option<SharedString>,
    pub about: Option<SharedString>,
    pub text: Option<SharedString>,
    /// How its text begins, where all of that was not asked for.
    begins: Option<SharedString>,
    pub tokens: Option<u64>,
    /// How many memories its folder has, and which of them lead to it.
    pub among: Option<usize>,
    pub named: Option<Vec<SharedString>>,
    pub version: Option<SharedString>,
    pub error: Option<SharedString>,
}

impl File {
    /// How it begins, below what it says it is about, as one sees it from afar: without the marks of Markdown.
    pub fn begins(&self) -> SharedString {
        let text = self.text.as_deref().map(|text| memories::told(text).1);
        let text = text.or(self.begins.as_deref()).unwrap_or_default();
        // Its links by their words.
        let text = each_link(text.trim_start(), |_, _| None);
        let lines = text.lines().map(|line| {
            let line = line.trim_start_matches('#').trim_start();
            line.replace("**", "").replace('`', "")
        });
        let text: Vec<String> = lines.collect();
        let text = text.join("\n");
        let about = self.about.as_deref().map(|about| format!("{about}\n\n"));
        let text = about.unwrap_or_default() + &text;
        // More of it than its page has room for is never seen.
        text.chars().take(700).collect::<String>().into()
    }
}

/// A file by the environment that has it and what tells it from the others there: accounts that share no
/// folder may each have one of the same name.
pub type Key = (SharedString, SharedString);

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
    files: HashMap<Key, File>,
    /// How often what is known of any of them became another.
    changes: u64,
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
    /// What a link led to in a chat, and from where, each by its kind and its path or name.
    trail: Vec<(SharedString, Named, Named)>,
}

/// What is opened, whichever reply is lit beside it.
type Named = (&'static str, SharedString);

fn named(at: &At) -> Named {
    let rest = at.id.split_once('/').map(|(_, rest)| rest.to_owned());
    (at.kind, rest.map_or(at.id.clone(), Into::into))
}

// ── Where they lie ──────────────────────────────────────────────────────

/// What has the files a reply names: a computer, and which of its environments, none where nothing tells.
#[derive(Clone)]
pub struct Home {
    pub host: Host,
    pub environment: SharedString,
    /// Whether it is Windows, where Git Bash calls a drive by a folder.
    is_windows: bool,
}

impl Home {
    /// Where `account` runs, which wrote a reply: a chat may go on with one of WSL, which has memories of
    /// its own. Where that account is gone, what runs the chat's CLIs.
    pub fn of(of: &Of, account: Option<&str>, cx: &App) -> Self {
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

    pub fn of_reply(of: &Of, reply: &str, cx: &App) -> Self {
        let message = of.chat.read(cx).message(reply);
        let settings = message.and_then(|own| own.settings.as_ref());
        let account = settings.and_then(|own| own.connection_id.clone());
        Self::of(of, account.as_deref(), cx)
    }

    /// Whether the system of this window has its files, by the paths it writes itself.
    pub fn is_here(&self) -> bool {
        self.host == Host::Here && self.is_windows == cfg!(windows)
    }

    pub fn key(&self, path: &str) -> Key {
        let path = match self.is_windows {
            true => memories::watch::from_git_bash(path),
            false => path.to_owned(),
        };
        (self.environment.clone(), path_key(&path).into())
    }

    /// One a reply named by its file goes by that, and another by where its chat looks for it.
    pub fn key_of_skill(&self, own: &Skill, folder: Option<&str>) -> Key {
        match &own.path {
            Some(path) => self.key(path),
            None => {
                let place = format!("skill:{}:{}", folder.unwrap_or_default(), own.name);
                (self.environment.clone(), place.into())
            }
        }
    }

    /// What is said of a file nothing has: the chat has no folder, and the accounts it had are gone.
    pub fn lacks(&self) -> Option<SharedString> {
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
pub fn is_kept(path: &str) -> bool {
    memories::folder_of(&path.replace('\\', "/")).is_some()
}

pub fn can_forget(path: &str) -> bool {
    is_kept(path) && !memories::is_list(path)
}

/// Has the files `keys` name read by `request`, once for each `version` of what `shown` shows, and again
/// where that was a while ago.
pub fn read(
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
    /// What is known of the file `key`.
    pub fn known(&self, key: &Key) -> Option<&File> {
        self.files.get(key)
    }

    /// Whether its reader changes it.
    pub fn is_edited(&self, key: &Key) -> bool {
        self.edits.contains_key(key)
    }

    /// Whether it is to be changed once its text is there.
    pub fn waits_for(&self, key: &Key) -> bool {
        self.next.as_ref() == Some(key)
    }

    /// What was wrong as `shown` was read.
    pub fn trouble(&self, shown: &str) -> Option<SharedString> {
        self.troubles.get(shown).cloned()
    }

    /// Whether it is there, and may be led to.
    pub fn is_there(&self, key: &Key) -> bool {
        let known = self.files.get(key).filter(|file| file.error.is_none());
        known.is_some() && !self.forgotten.contains(key)
    }

    /// A number that is another once anything is known otherwise, for what is drawn from the files alone.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    fn next_turn(&mut self) -> u64 {
        self.turn += 1;
        self.turn
    }

    /// Takes a file as a change of it left it, which no question asked before that knows.
    fn is_now(&mut self, own: Key, file: File) {
        let turn = self.next_turn();
        self.changes += 1;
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
                file.begins = file.begins.or(known.begins.clone());
                file.named = file.named.or(known.named.clone());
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
        self.changes += u64::from(new);
        new
    }
}

/// Has what each of these files is about read, as `shown` shows them.
pub fn read_abouts(of: &Of, home: &Home, shown: &str, paths: Vec<SharedString>, cx: &mut App) {
    let keys = paths.iter().map(|path| home.key(path)).collect();
    let shown = format!("{}/{shown}", home.environment).into();
    let version = made_of(&paths);
    let request = json!({ "op": "read", "paths": paths });
    read(of, home, (shown, version), keys, request, cx);
}

/// Has the skills `skills` read: those a reply named by their files there, and the others where the
/// chat's agent finds them.
pub fn read_skills(of: &Of, home: &Home, shown: &str, skills: &[&Skill], cx: &mut App) {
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

/// The same for a skill, by what that is asked for by (`Skill::named`, `Along::skill`).
pub fn at_skill(reply: &SharedString, named: &str) -> At {
    At::of("skill", format!("{reply}/{named}"))
}

fn show(chat: &SharedString, at: At, cx: &mut App) {
    panels::show(chat, Tab::Context, Some(at), cx);
}

/// Shows it, to go back to `from`.
pub fn leads(of: &Of, at: At, from: &At, cx: &mut App) {
    let step = (of.id.clone(), named(&at), named(from));
    of.side.update(cx, |side, _| side.memory.trail.push(step));
    show(&of.id, at, cx);
}

/// What going back from `at` shows: what a link led there from, or the reply that is lit. None where that is
/// the tab itself.
fn before(side: &Entity<Side>, chat: &SharedString, at: &At, cx: &mut App) -> Option<At> {
    if !matches!(at.kind, "memory" | "skill") {
        return None;
    }
    let (reply, _) = at.id.split_once('/')?;
    let own = named(at);
    side.update(cx, |side, _| {
        let trail = &mut side.memory.trail;
        let place = trail
            .iter()
            .rposition(|(of, to, _)| of == chat && *to == own);
        let from = place.map(|place| trail.remove(place).2);
        Some(match from {
            Some((kind, rest)) => At::of(kind, format!("{reply}/{rest}")),
            None => At::of("reply", reply.to_owned()),
        })
    })
}

/// Whether a link led to what is opened at `at`, which goes back to where that stands.
pub fn is_led_to(side: &Side, chat: &str, at: &At) -> bool {
    let own = named(at);
    side.memory
        .trail
        .iter()
        .any(|(of, to, _)| of == chat && *to == own)
}

/// Puts away what is opened at `at`, whatever led there: the reply that is lit stays so.
pub fn closes(side: &Entity<Side>, chat: &SharedString, at: &At, cx: &mut App) {
    side.update(cx, |side, _| {
        side.memory.trail.retain(|(of, ..)| of != chat);
        // Its reader went on before its text was there.
        side.memory.next = None;
    });
    match at.id.split_once('/') {
        Some((reply, _)) => show(chat, At::of("reply", reply.to_owned()), cx),
        None => panels::close(chat, cx),
    }
}

/// Has a memory changed as soon as its text is there.
pub fn edit(of: &Of, own: Key, cx: &mut App) {
    Side::change(&of.side, cx, |side| side.memory.next = Some(own));
}

/// Asks before the memory is deleted as it is at the version `was`, and offers it back after.
pub fn forget(
    of: &Of,
    home: &Home,
    (name, path, was): (&SharedString, &SharedString, &SharedString),
    window: &mut Window,
    cx: &mut App,
) {
    let project = path.replace('\\', "/").contains("/projects/");
    let whose = if project { "project" } else { "agent" };
    let text = format!("\u{201c}{name}\u{201d} is deleted from the memories of its {whose}.");
    let (of, home) = (of.clone(), home.clone());
    let (path, was) = (path.clone(), was.clone());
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
                    shows.changes += 1;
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

/// How far into its reply something began: 9s in.
pub fn ago(at: u64) -> String {
    format!("{} in", time((at as f64 / 1000.).max(1.)))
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

/// Shows the memory at `path` in place of the one that shows `from`, whose reply stays lit.
pub fn to_beside(of: &Of, from: &At, path: &str, cx: &mut App) {
    let reply = from.id.split_once('/').map(|(reply, _)| reply.to_owned());
    let to = at_memory(&reply.unwrap_or_default().into(), path);
    leads(of, to, from, cx);
}

/// The memory `name` beside the one at `path`.
pub fn beside(path: &str, name: &str) -> SharedString {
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
        let there = shows.files.get(&own).filter(|_| shows.is_there(&own))?;
        let about = there.about.as_deref().unwrap_or_default();
        let about = about.replace('"', "\u{2033}").replace(['\\', '\n'], " ");
        let title = match about.is_empty() {
            true => String::new(),
            false => format!(" \"{about}\""),
        };
        Some(format!("[{}](memory:{name}{title})", words.unwrap_or(name)))
    })
}

/// The memories beside the one at `path` that its text leads to and that are there, each once.
pub fn led_to(of: &Of, home: &Home, path: &str, text: &str, cx: &App) -> Vec<SharedString> {
    let mut names: Vec<SharedString> = Vec::new();
    each_link(memories::told(text).1, |name, _| {
        let is_there = of
            .side
            .read(cx)
            .memory
            .is_there(&home.key(&beside(path, name)));
        if is_there && !names.iter().any(|own| *own == name) {
            names.push(name.to_owned().into());
        }
        None
    });
    names
}

/// The text of the memory `at` shows, without its head, whose links lead to the others beside it.
pub fn text_of(of: &Of, home: &Home, at: &At, (path, text): (&str, &str), cx: &mut App) -> El {
    let (_, body) = memories::told(text);
    let body = linked(of, home, path, body, cx);
    let id = SharedString::from(format!("memory/{path}"));
    let (of, from) = (of.clone(), at.clone());
    let path = path.to_owned();
    let goes = move |name: SharedString, _: &mut Window, cx: &mut App| {
        to_beside(&of, &from, &beside(&path, &name), cx);
    };
    el("div.knew-text").put(markdown(id, body).plain().leads(goes))
}

/// What is typed over the text of a memory.
pub fn editor(
    of: &Of,
    home: &Home,
    own: &Key,
    name: &SharedString,
    cx: &App,
) -> Option<Vec<Child>> {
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
pub fn begins(of: &Of, own: &Key, window: &mut Window, cx: &mut App) {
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

    /// As one sees it from afar: its words, below what it says of itself.
    #[test]
    fn a_file_begins_with_its_words_alone() {
        let file = File {
            about: Some("Where it blows".into()),
            text: Some(
                "---\ndescription: x\n---\n# The **wind**\n\n- [Gusts](gusts.md), [[tides]]".into(),
            ),
            ..File::default()
        };
        assert_eq!(
            file.begins(),
            "Where it blows\n\nThe wind\n\n- Gusts, tides"
        );
        let some = File {
            begins: Some("Use `rg` here.".into()),
            ..File::default()
        };
        assert_eq!(some.begins(), "Use rg here.");
        assert_eq!(File::default().begins(), "");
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
