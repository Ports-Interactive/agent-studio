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
    look::arranged::Tab,
    model::HasModel,
    panels,
    text::markdown,
    ui::made_of,
    work::{
        changes::{ChangeKind, relative_path},
        known::{self, Given, Known, Memory, Skill, Whole, Written},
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
    collections::{HashMap, HashSet},
    rc::Rc,
};

/// From how many memories on the chat's have a field to find by.
const LONG: usize = 9;
/// How long what was read stands before it is read again as it shows, in milliseconds: another chat may
/// write the same memory.
const AGAIN: i64 = 30_000;

/// A file as the chat's computer has it (`File` in the core's memories/files.rs).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct File {
    path: SharedString,
    about: Option<SharedString>,
    text: Option<SharedString>,
    version: Option<SharedString>,
    error: Option<SharedString>,
}

/// A file by the computer it lies on and what tells it from the others there.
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
    find: Option<Entity<InputState>>,
    files: HashMap<Key, File>,
    /// What each place had read last, by what it showed, and when.
    asked: HashMap<SharedString, (u64, i64)>,
    /// What could not be read, by the place that asked.
    troubles: HashMap<SharedString, SharedString>,
    edits: HashMap<Key, Edit>,
    /// The memory that is changed once its text is there.
    next: Option<Key>,
    /// Those its reader forgot here.
    forgotten: HashSet<Key>,
    /// What a link led to in a chat, and from where.
    trail: Vec<(SharedString, At, At)>,
}

// ── Where they lie ──────────────────────────────────────────────────────

/// The computer that has the chat's memories, and which of its environments.
fn place(of: &Of, cx: &App) -> Option<(Host, SharedString)> {
    let chat = of.chat.read(cx);
    let workspace = cx.model().workspace.read(cx);
    let environment = match &chat.location {
        Some(location) => location.environment_id.clone(),
        None => {
            let id = chat.settings.connection_id.as_deref()?;
            let connection = workspace.settings().fleet.connection(id)?;
            connection.environment_id.clone()
        }
    };
    Some((workspace.host_of_environment(&environment), environment))
}

fn key(of: &Of, path: &str, cx: &App) -> Option<Key> {
    let (_, environment) = place(of, cx)?;
    Some((environment, memories::key_of(path).into()))
}

fn key_of_skill(of: &Of, name: &str, cx: &App) -> Option<Key> {
    let (_, environment) = place(of, cx)?;
    Some((environment, format!("skill:{name}").into()))
}

/// Whether a memory is one of a folder agents keep theirs in, which its reader may change here. A
/// project's own instructions are changed with the project.
fn is_kept(path: &str) -> bool {
    memories::folder_of(&path.replace('\\', "/")).is_some()
}

fn can_forget(path: &str) -> bool {
    is_kept(path) && !memories::is_list(path)
}

/// Asks the chat's computer about its memories.
fn call<T: serde::de::DeserializeOwned + Send + 'static>(
    of: &Of,
    request: Value,
    cx: &App,
) -> Option<futures::future::BoxFuture<'static, Result<T, String>>> {
    let (host, environment) = place(of, cx)?;
    let args = json!({ "environmentId": environment, "request": request });
    Some(cx.model().client.at::<T>(&host, "manage_memories", args))
}

/// Has the files `keys` name read by `request`, once for each `version` of what `shown` shows, and again
/// where that was a while ago.
fn read(of: &Of, shown: SharedString, version: u64, keys: Vec<Key>, request: Value, cx: &mut App) {
    if keys.is_empty() {
        return;
    }
    let now = cx.now();
    let known = of.side.read(cx).memory.asked.get(&shown);
    if known.is_some_and(|(was, at)| *was == version && now - at < AGAIN) {
        return;
    }
    let Some(asked) = call::<Vec<File>>(of, request, cx) else {
        return;
    };
    of.side.update(cx, |side, cx| {
        side.memory.asked.insert(shown.clone(), (version, now));
        cx.spawn(async move |side, cx| {
            let answer = asked.await.map_err(SharedString::from);
            let _ = side.update(cx, |side, cx| {
                if side.memory.takes(shown, keys, answer) {
                    cx.notify();
                }
            });
        })
        .detach();
    });
}

impl Shows {
    /// Takes what was read. Answers whether anything of it is new.
    fn takes(
        &mut self,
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
            let known = self.files.get(&key);
            // What was read without its text keeps that while it is the same version.
            if let Some(known) = known.filter(|own| own.version == file.version) {
                file.text = file.text.or(known.text.clone());
            }
            if known != Some(&file) {
                new = true;
                self.files.insert(key, file);
            }
        }
        new
    }
}

/// Has what each of these memories is about read, as `shown` shows them.
fn read_abouts(of: &Of, shown: SharedString, paths: Vec<SharedString>, cx: &mut App) {
    let keys = paths.iter().filter_map(|path| key(of, path, cx)).collect();
    let version = made_of(&paths);
    let request = json!({ "op": "read", "paths": paths });
    read(of, shown, version, keys, request, cx);
}

/// Has the skills `skills` found and read.
fn read_skills(of: &Of, shown: SharedString, skills: &[Skill], cx: &mut App) {
    let names: Vec<&SharedString> = skills.iter().map(|own| &own.name).collect();
    let keys = names
        .iter()
        .filter_map(|name| key_of_skill(of, name, cx))
        .collect();
    let version = made_of(&names);
    let mut request = json!({ "op": "skills", "names": names });
    if let Some(folder) = changes::folder(of, cx) {
        request["folder"] = json!(folder);
    }
    read(of, shown, version, keys, request, cx);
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

/// What going back from `at` shows: what a link led there from, or what the reply it is of knew. None
/// where that is the tab itself.
pub fn before(side: &Entity<Side>, chat: &SharedString, at: &At, cx: &mut App) -> Option<At> {
    if !matches!(at.kind, "memory" | "skill") {
        return None;
    }
    side.update(cx, |side, _| {
        let shows = &mut side.memory;
        let own = shows.trail.iter();
        let place = own.clone().rposition(|(of, to, _)| of == chat && to == at);
        if let Some(place) = place {
            return Some(shows.trail.remove(place).2);
        }
        let (reply, _) = at.id.split_once('/')?;
        (!shows.whole).then(|| At::of("reply", reply.to_owned()))
    })
}

/// Has the memory at `path` changed, once its text is there.
fn edit(of: &Of, reply: &SharedString, path: &SharedString, cx: &mut App) {
    let own = key(of, path, cx);
    Side::change(&of.side, cx, |side| side.memory.next = own);
    show(&of.id, at_memory(reply, path), cx);
}

/// Asks before the memory is deleted, and offers it back after.
fn forget(of: &Of, memory: &Memory, window: &mut Window, cx: &mut App) {
    let project = memory.path.replace('\\', "/").contains("/projects/");
    let whose = if project { "project" } else { "agent" };
    let text = format!(
        "\u{201c}{}\u{201d} is deleted from the memories of its {whose}.",
        memory.name
    );
    let (of, path) = (of.clone(), memory.path.clone());
    sure("Forget this memory?", "Forget")
        .text(text)
        .danger()
        .ask(move |_, cx| forgets(&of, &path, cx), window, cx);
}

#[derive(Deserialize)]
struct Forgotten {
    text: SharedString,
    #[serde(default)]
    listed: Value,
}

fn forgets(of: &Of, path: &SharedString, cx: &mut App) {
    let Some(own) = key(of, path, cx) else {
        return;
    };
    let known = of.side.read(cx).memory.files.get(&own);
    let was = known.and_then(|file| file.version.clone());
    let (of, path) = (of.clone(), path.clone());
    cx.spawn(async move |cx| {
        let was = match was {
            Some(was) => Ok(was),
            None => {
                let request = json!({ "op": "read", "paths": [path] });
                let asked = cx.update(|cx| call::<Vec<File>>(&of, request, cx));
                let Some(asked) = asked else { return };
                let read = asked.await.map(|files| files.into_iter().next());
                read.and_then(|file| {
                    let file = file.unwrap_or_default();
                    let gone = file.error.unwrap_or_default();
                    file.version.ok_or(gone.to_string())
                })
            }
        };
        let answer = match was {
            Ok(was) => {
                let request = json!({ "op": "forget", "path": path, "was": was });
                let asked = cx.update(|cx| call::<Forgotten>(&of, request, cx));
                let Some(asked) = asked else { return };
                asked.await
            }
            Err(error) => Err(error),
        };
        cx.update(|cx| match answer {
            Ok(gone) => {
                Side::change(&of.side, cx, |side| {
                    let shows = &mut side.memory;
                    shows.files.remove(&own);
                    shows.edits.remove(&own);
                    shows.asked.clear();
                    shows.forgotten.insert(own.clone());
                });
                let shown = cx.model().frame.read(cx).panel(&of.id, cx).at;
                let shown = shown.filter(|at| at.kind == "memory" && at.id.ends_with(&*path));
                if let Some(at) = shown {
                    goes_back(&of.side, &of.id, &at, cx);
                }
                let gone = Rc::new(gone);
                let back = move |_: &mut Window, cx: &mut App| {
                    brings_back(&of, &path, own.clone(), &gone, cx);
                };
                kit::tell_with("Forgotten.", "Undo", back, cx);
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

fn brings_back(of: &Of, path: &SharedString, own: Key, gone: &Forgotten, cx: &mut App) {
    let mut request = json!({ "op": "restore", "path": path, "text": gone.text });
    if !gone.listed.is_null() {
        request["listed"] = gone.listed.clone();
    }
    let Some(asked) = call::<File>(of, request, cx) else {
        return;
    };
    let side = of.side.clone();
    cx.spawn(async move |cx| {
        let answer = asked.await;
        cx.update(|cx| match answer {
            Ok(file) => Side::change(&side, cx, |side| {
                side.memory.forgotten.remove(&own);
                side.memory.files.insert(own, file);
            }),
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

/// Saves what was made of a memory in its place, unless that is another by now.
fn saves(of: &Of, own: &Key, cx: &mut App) {
    let shows = &of.side.read(cx).memory;
    let Some(edit) = shows.edits.get(own).filter(|edit| !edit.saving) else {
        return;
    };
    let text = edit.area.read(cx).value().to_string();
    let text = match edit.crlf {
        true => text.replace("\r\n", "\n").replace('\n', "\r\n"),
        false => text,
    };
    let request = json!({ "op": "write", "path": edit.path, "text": text, "was": edit.was });
    let path = edit.path.clone();
    let Some(asked) = call::<File>(of, request, cx) else {
        return;
    };
    let (of, own) = (of.clone(), own.clone());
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
                let asked = cx.update(|cx| call::<Vec<File>>(&of, request, cx));
                match asked {
                    Some(asked) => asked.await.ok().and_then(|files| files.into_iter().next()),
                    None => None,
                }
            }
        };
        cx.update(|cx| {
            let saved = answer.is_ok();
            Side::change(&of.side, cx, |side| {
                let shows = &mut side.memory;
                match answer {
                    Ok(file) => {
                        shows.edits.remove(&own);
                        shows.files.insert(own, file);
                    }
                    Err(error) => {
                        let Some(edit) = shows.edits.get_mut(&own) else {
                            return;
                        };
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
                            shows.files.insert(own, file);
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
        .key(SharedString::from(format!("knew/{}", own.name)))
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
fn about(of: &Of, own: Option<Key>, cx: &App) -> Option<SharedString> {
    let shows = &of.side.read(cx).memory;
    let own = own?;
    if shows.forgotten.contains(&own) {
        return Some("Deleted".into());
    }
    let file = shows.files.get(&own)?;
    let gone = file.error.is_some().then(|| "Deleted".into());
    file.about.clone().or(gone)
}

fn acts(of: &Of, reply: &SharedString, memory: &Memory, cx: &App) -> Option<El> {
    let own = key(of, &memory.path, cx)?;
    let shows = &of.side.read(cx).memory;
    let gone = shows.forgotten.contains(&own)
        || (shows.files.get(&own)).is_some_and(|file| file.error.is_some());
    if gone || !can_forget(&memory.path) {
        return None;
    }
    let named = |part: &str| SharedString::from(format!("knew/{}/{part}", memory.name));
    let (edits, forgets) = (of.clone(), of.clone());
    let (reply, path, own) = (reply.clone(), memory.path.clone(), memory.clone());
    Some(
        el("span.knew-acts")
            .child(
                ib_of("pencil", 14., "Edit")
                    .key(named("edit"))
                    .press(move |_, _, cx| edit(&edits, &reply, &path, cx)),
            )
            .child(
                ib_of("trash", 14., "Forget")
                    .key(named("forget"))
                    .press(move |_, window, cx| forget(&forgets, &own, window, cx)),
            ),
    )
}

fn heading(name: &'static str, count: usize) -> Child {
    let count = el("small").child(count.to_string());
    el("h4").child(name).child(count).into()
}

fn skill(of: &Of, reply: &SharedString, own: &Skill, right: Option<El>, cx: &App) -> El {
    let (id, at) = (of.id.clone(), at_skill(reply, &own.name));
    let shown = Line {
        name: own.name.clone(),
        icon: Some("sparkles"),
        about: about(of, key_of_skill(of, &own.name, cx), cx),
        acts: None,
        right,
    };
    line(shown, move |cx| show(&id, at.clone(), cx))
}

fn memory(of: &Of, reply: &SharedString, own: &Memory, right: Option<El>, cx: &App) -> El {
    let (id, at) = (of.id.clone(), at_memory(reply, &own.path));
    // A project's own instructions say nothing of themselves: where they lie tells which they are.
    let lies = || {
        let folder = changes::folder(of, cx);
        SharedString::from(relative_path(&own.path, folder.as_deref()))
    };
    let about = about(of, key(of, &own.path, cx), cx);
    let shown = Line {
        name: own.name.clone(),
        icon: None,
        about: about.or_else(|| (!is_kept(&own.path)).then(lies)),
        acts: acts(of, reply, own, cx),
        right,
    };
    line(shown, move |cx| show(&id, at.clone(), cx))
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
    if known.is_empty() && had.is_empty() {
        all.push(el("p.none").child("No skill or memory was used.").into());
        return all;
    }
    let paths = known.read.iter().map(|own| own.path.clone()).collect();
    read_abouts(of, format!("reply/{reply}").into(), paths, cx);
    if !known.skills.is_empty() {
        read_skills(of, format!("skills/{reply}").into(), &known.skills, cx);
        all.push(heading("Skills", known.skills.len()));
        for own in &known.skills {
            let right = own.at.map(|at| when(of, reply, &own.name, at));
            all.push(skill(of, reply, own, right, cx).into());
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
            memory(of, reply, own, right, cx)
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

/// What all replies of the chat knew.
fn of_chat(of: &Of, whole: &Whole, window: &mut Window, cx: &mut App) -> Vec<Child> {
    let mut all: Vec<Child> = Vec::new();
    let long = whole.memories.len() >= LONG;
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
        all.push(field(&find, "Find a memory").into());
    }
    let paths = whole.memories.iter().map(|own| own.memory.path.clone());
    read_abouts(of, format!("chat/{}", of.id).into(), paths.collect(), cx);
    if !whole.skills.is_empty() && sought.is_empty() {
        let skills: Vec<Skill> = whole.skills.iter().map(|(own, _)| own.clone()).collect();
        read_skills(of, format!("chat-skills/{}", of.id).into(), &skills, cx);
        all.push(heading("Skills", skills.len()));
        for (own, reply) in &whole.skills {
            all.push(skill(of, reply, own, None, cx).into());
        }
    }
    let shown = whole.memories.iter().filter(|own| {
        let own = &own.memory;
        let place = key(of, &own.path, cx);
        let shows = &of.side.read(cx).memory;
        if place
            .as_ref()
            .is_some_and(|own| shows.forgotten.contains(own))
        {
            return false;
        }
        let about = about(of, place, cx).unwrap_or_default();
        sought.is_empty()
            || format!("{} {about}", own.name)
                .to_lowercase()
                .contains(&sought)
    });
    let shown: Vec<_> = shown.collect();
    for (name, wrote) in [("Written", true), ("Read", false)] {
        let own: Vec<_> = shown.iter().filter(|own| own.wrote == wrote).collect();
        if own.is_empty() {
            continue;
        }
        all.push(heading(name, own.len()));
        let rows = own.into_iter().map(|own| {
            let right =
                (own.replies > 1).then(|| el("small").child(many(own.replies, "reply", "replies")));
            memory(of, &own.reply, &own.memory, right, cx)
        });
        all.push(
            el("div.knew-list")
                .children(rows.collect::<Vec<_>>())
                .into(),
        );
    }
    if shown.is_empty() && (whole.skills.is_empty() || !sought.is_empty()) {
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
    whole_of(of, cx).memories.len()
}

/// The last reply of the chat that used something, or its last one.
fn last(of: &Of, cx: &mut App) -> Option<SharedString> {
    let messages = of.chat.read(cx).messages.iter().rev();
    let replies = messages.filter(|message| message.is_reply());
    let replies: Vec<SharedString> = replies.map(|message| message.id.clone()).collect();
    let uses = replies
        .iter()
        .find(|id| !known::of_reply(&of.message(id), cx).is_empty());
    uses.or(replies.first()).cloned()
}

/// What the reply `at` names knew, the last one that knew something where it names none, or all of the
/// chat.
pub fn draw(of: &Of, at: Option<&At>, window: &mut Window, cx: &mut App) -> Vec<Child> {
    let id = of.id.clone();
    of.side.update(cx, |side, _| {
        side.memory.trail.retain(|(chat, ..)| *chat != id);
    });
    let whole = at.is_none() && of.side.read(cx).memory.whole;
    let side = of.side.clone();
    let list = vec![
        (false, "This reply".into(), None),
        (true, "Whole chat".into(), None),
    ];
    let scopes = tabs("Which memories", &whole, list, move |whole, _, cx| {
        Side::change(&side, cx, |side| side.memory.whole = whole);
        panels::show(&id, Tab::Memory, None, cx);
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
fn each_link(text: &str, mut take: impl FnMut(&str, Option<&str>) -> Option<String>) -> String {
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
fn linked(of: &Of, path: &str, text: &str, cx: &mut App) -> String {
    let mut names: Vec<String> = Vec::new();
    each_link(text, |name, _| {
        if !names.iter().any(|own| own == name) {
            names.push(name.to_owned());
        }
        None
    });
    let paths: Vec<SharedString> = names.iter().map(|name| beside(path, name)).collect();
    read_abouts(of, format!("links/{path}").into(), paths, cx);
    each_link(text, |name, words| {
        let own = key(of, &beside(path, name), cx)?;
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
fn text_of(of: &Of, at: &At, reply: &SharedString, path: &str, text: &str, cx: &mut App) -> El {
    let (_, body) = memories::told(text);
    let body = linked(of, path, body, cx);
    let id = SharedString::from(format!("memory/{path}"));
    let (chat, side) = (of.id.clone(), of.side.clone());
    let (from, reply, path) = (at.clone(), reply.clone(), path.to_owned());
    let leads = move |name: SharedString, _: &mut Window, cx: &mut App| {
        let to = at_memory(&reply, &beside(&path, &name));
        let step = (chat.clone(), to.clone(), from.clone());
        side.update(cx, |side, _| side.memory.trail.push(step));
        show(&chat, to, cx);
    };
    el("div.knew-text").put(markdown(id, body).plain().leads(leads))
}

/// What is typed over the text of a memory.
fn editor(of: &Of, own: &Key, name: &SharedString, cx: &App) -> Option<Vec<Child>> {
    let edit = of.side.read(cx).memory.edits.get(own)?;
    let typed = area(&edit.area, format!("Text of {name}"), 18).key("memory/text");
    let trouble = edit.trouble.clone().map(crate::context::trouble);
    let (saved, kept) = (of.clone(), own.clone());
    let save = go(if edit.saving {
        "Saving\u{2026}"
    } else {
        "Save"
    })
    .key("memory/save")
    .disabled(edit.saving)
    .press(move |_, _, cx| saves(&saved, &kept, cx));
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

fn inside_memory(of: &Of, at: &At, window: &mut Window, cx: &mut App) -> Option<Inside> {
    let (reply, path) = at.id.split_once('/')?;
    let (reply, path) = (
        SharedString::from(reply.to_owned()),
        SharedString::from(path.to_owned()),
    );
    let own = key(of, &path, cx)?;
    let shown = SharedString::from(format!("memory/{path}"));
    let request = json!({ "op": "read", "paths": [path], "whole": true });
    // Read again as the chat writes it.
    let version = made_of(Rc::as_ptr(&whole_of(of, cx)).addr());
    read(of, shown.clone(), version, vec![own.clone()], request, cx);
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
    if wants && !has && known.text.is_some() {
        begins(of, &own, window, cx);
    }
    let mut all: Vec<Child> = Vec::new();
    if let Some(typed) = editor(of, &own, &name, cx) {
        all.extend(typed);
    } else if let Some(text) = &known.text {
        all.extend(
            known
                .about
                .map(|about| Child::from(el("p.knew-about").child(about))),
        );
        all.push(text_of(of, at, &reply, &path, text, cx).into());
        if is_kept(&path) {
            let memory = Memory {
                key: own.1.clone(),
                name: name.clone(),
                path: path.clone(),
                at: None,
            };
            let (edits, forgets, edited) = (of.clone(), of.clone(), path.clone());
            let change = el("button.soft")
                .key("memory/edit")
                .child(icon("pencil", 14.))
                .child("Edit")
                .press(move |_, _, cx| edit(&edits, &reply, &edited, cx));
            let forget = can_forget(&path).then(|| {
                el("button.soft")
                    .key("memory/forget")
                    .child(icon("trash", 14.))
                    .child("Forget")
                    .press(move |_, window, cx| forget(&forgets, &memory, window, cx))
            });
            all.push(el("div.acts").child(change).children(forget).into());
        }
    } else {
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
    let own = key_of_skill(of, &name, cx)?;
    let shown = SharedString::from(format!("skill/{name}"));
    match &skill.path {
        // The very file it read.
        Some(path) => {
            let request = json!({ "op": "read", "paths": [path], "whole": true });
            read(of, shown.clone(), 0, vec![own.clone()], request, cx);
        }
        None => read_skills(of, shown.clone(), std::slice::from_ref(&skill), cx),
    }
    let shows = &of.side.read(cx).memory;
    let file = shows.files.get(&own).cloned();
    let trouble = shows.troubles.get(&shown).cloned();
    let mut all: Vec<Child> = Vec::new();
    let file = file.unwrap_or_default();
    all.extend(
        file.about
            .map(|about| Child::from(el("p.knew-about").child(about))),
    );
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
                true => "It has no file on this computer.".into(),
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
