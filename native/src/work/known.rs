//! What a reply knew (asked for on 2026-12-27: "I would like to see when a skill was used and which
//! memories where consulted and written as first-class features which I can see at the end / on the
//! summary of the reply"): the skills it used, the memories it opened and wrote, and what its model was
//! given of instructions without its agent asking. The line under a reply names them, and the Memory tab
//! of the side panel lists them for the reply or for all of its chat.
//!
//! Its calls and its edits tell them, of older replies too. What only its computer saw comes with the
//! reply (`Message::memory`): what was given, what a command wrote and the skills its user named. The
//! commands of a long chat are read once, away from the window's thread.
#[cfg(test)]
mod tests;

use super::changes::{Changed, Edits, path_key, summarized};
use crate::{
    chat::Of,
    model::{ActivityStatus, Category, Chat, GivenFile, HasModel, Message, Provider, Tool, fleet},
    ui::made_of,
};
use agent_studio_core::{
    command_reads::{self, Act},
    memories,
};
use gpui_kit::{App, AppContext as _, Entity, Global, SharedString};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

/// Commands that say no more than this together are read at once.
const FEW: usize = 32_000;

/// A skill a reply used: its agent called it or read its file, or its user named it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skill {
    pub name: SharedString,
    /// Its file, where that was named.
    pub path: Option<SharedString>,
    /// How far into the reply, in milliseconds.
    pub at: Option<u64>,
}

/// A memory a reply opened or wrote.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Memory {
    /// What tells it from every other, however its file is named.
    pub key: SharedString,
    pub name: SharedString,
    pub path: SharedString,
    pub at: Option<u64>,
}

/// One that was written, with what became of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Written {
    pub memory: Memory,
    pub file: Changed,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    pub skills: Vec<Skill>,
    /// Those it only opened, each once.
    pub read: Vec<Memory>,
    pub wrote: Vec<Written>,
    /// The lists of their memories agents keep beside them, brought up to date: they count for none.
    pub lists: Vec<Written>,
}

/// Something its model had without its agent asking.
#[derive(Clone, Debug, PartialEq)]
pub struct Given {
    pub name: SharedString,
    pub file: GivenFile,
}

/// A skill or a memory as the replies of a chat used it.
#[derive(Clone, Debug, PartialEq)]
pub struct Used<T> {
    pub own: T,
    /// The last of them, the account that ran it, and how many they are.
    pub reply: SharedString,
    pub account: Option<SharedString>,
    pub replies: usize,
}

/// What all replies of a chat knew, the newest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Whole {
    pub skills: Vec<Used<Skill>>,
    pub wrote: Vec<Used<Memory>>,
    /// Those that were only opened.
    pub read: Vec<Used<Memory>>,
}

impl Known {
    /// Whether the line under the reply has a name to say.
    pub fn is_named(&self) -> bool {
        !self.skills.is_empty() || self.named().next().is_some()
    }

    /// Those that were written and stand, or the lists where nothing else was.
    pub fn named(&self) -> impl Iterator<Item = &Written> {
        let stands = |own: &&Written| !own.file.undone;
        let none = !self.wrote.iter().any(|own| stands(&own));
        let lists = self.lists.iter().filter(move |_| none);
        self.wrote.iter().chain(lists).filter(stands)
    }

    pub fn is_empty(&self) -> bool {
        self.skills.is_empty()
            && self.read.is_empty()
            && self.wrote.is_empty()
            && self.lists.is_empty()
    }
}

// ── What each is called ─────────────────────────────────────────────────

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Whether a path names one Markdown file, and none that a shell has yet to work out.
fn is_text(path: &str) -> bool {
    let name = file_name(path);
    let end = name.len().checked_sub(3);
    let end = end.filter(|at| *at > 0 && name.is_char_boundary(*at));
    end.is_some_and(|at| name[at..].eq_ignore_ascii_case(".md"))
        && !name.contains(['*', '?', '$', '{', '[', '<'])
}

/// Whether a memory lies in a folder agents keep theirs in, rather than being a project's CLAUDE.md.
fn is_kept(path: &str) -> bool {
    memories::folder_of(&path.replace('\\', "/")).is_some()
}

/// What the paths a reply names are told apart by.
#[derive(Clone, Debug, Default)]
pub struct Place {
    /// The folder its chat works in, from which its commands' paths begin.
    folder: Option<SharedString>,
    /// The account whose memories its own has. None where they are the computer's, as those of all are
    /// that do not keep to themselves.
    root: Option<SharedString>,
}

impl Place {
    fn of(chat: &Chat, message: &Message, cx: &App) -> Self {
        Self {
            folder: folder_of(chat),
            root: root_of(message, cx),
        }
    }

    /// What tells a memory from the others. A project's own instructions go by their place in it.
    fn key(&self, path: &str) -> String {
        let path = at_home(&self.whole(path));
        let of = memories::folder_of(&path);
        let key = match of {
            Some(_) => memories::key_of(&path),
            None => command_reads::path_key(&path, None),
        };
        let is_drive = |path: &str| path.get(1..2) == Some(":");
        // Windows names a file alike in any case.
        let key = match self.folder.as_deref().is_some_and(is_drive) {
            true => key.to_lowercase(),
            false => key,
        };
        // What Claude keeps of a project lies with the account, and what a sub-agent does in the project.
        let own = of.is_some_and(|of| of.ends_with("/memory"));
        match self.root.as_deref().filter(|_| own) {
            Some(root) => format!("{root}/{key}"),
            None => key,
        }
    }

    /// `path` whole, for one a command named from the chat's folder.
    fn whole(&self, path: &str) -> SharedString {
        whole_path(path, self.folder.as_deref())
    }
}

/// `path` with slashes and its home folder as `~`: a shell calls so what a CLI names whole. All that a reply
/// names is of one environment, so that there is one home for all of it.
fn at_home(path: &str) -> String {
    let path = memories::watch::from_git_bash(&path.replace('\\', "/"));
    let shells = [
        "$HOME/",
        "${HOME}/",
        "$env:USERPROFILE/",
        "%USERPROFILE%/",
        "/root/",
    ];
    if let Some(rest) = shells.iter().find_map(|home| path.strip_prefix(home)) {
        return format!("~/{rest}");
    }
    let drive = path.get(2..).filter(|_| path.get(1..2) == Some(":"));
    let users = ["/home/", "/Users/", "/users/"];
    let users = users
        .iter()
        .find_map(|users| drive.unwrap_or(&path).strip_prefix(users));
    // The name of whoever it is.
    let rest = users
        .and_then(|rest| rest.split_once('/'))
        .map(|(_, rest)| rest);
    rest.map_or(path.clone(), |rest| format!("~/{rest}"))
}

/// The account whose memories the one that ran a reply has, none where they are the computer's.
fn root_of(message: &Message, cx: &App) -> Option<SharedString> {
    let fleet = &cx.model().workspace.read(cx).settings().fleet;
    let id = message.settings.as_ref()?.connection_id.as_deref()?;
    let own = fleet.connection(id)?;
    let source = fleet.connection(&own.shares()).unwrap_or(own);
    (source.shares() != fleet::COMPUTER).then(|| source.id.clone())
}

/// `path` whole, for one a command named from the chat's folder.
fn whole_path(path: &str, folder: Option<&str>) -> SharedString {
    let slashed = path.replace('\\', "/");
    let whole = slashed.starts_with(['/', '~', '$', '%']) || slashed.get(1..2) == Some(":");
    let folder = folder.filter(|folder| !whole && !folder.is_empty());
    match folder {
        Some(folder) => {
            let own = slashed.strip_prefix("./").unwrap_or(&slashed);
            format!("{}/{own}", folder.trim_end_matches(['/', '\\'])).into()
        }
        None => path.to_owned().into(),
    }
}

/// The parts of a path. The folder of an account's own profile is called by an id, and stands for the one
/// of its CLI.
fn parts_of(path: &str) -> Vec<&str> {
    let parts: Vec<&str> = (path.split(['/', '\\']).filter(|part| !part.is_empty())).collect();
    let profile = parts.windows(3).position(|own| own[0] == "profiles");
    let own = profile.and_then(|at| {
        let own = match parts[at + 1] {
            "claude" => ".claude",
            "codex" => ".codex",
            _ => return None,
        };
        Some(std::iter::once(own).chain(parts[at + 3..].iter().copied()))
    });
    own.map(Iterator::collect).unwrap_or(parts)
}

/// What each of these files is called: its name, with as much of its folders before it as tells it from
/// another of that name.
fn called(paths: &[&str]) -> Vec<String> {
    let parts: Vec<Vec<&str>> = paths.iter().map(|path| parts_of(path)).collect();
    let tail = |at: usize, many: usize| {
        let own = &parts[at];
        own[own.len().saturating_sub(many)..].join("/")
    };
    let mut alike: HashMap<String, Vec<usize>> = HashMap::new();
    for at in 0..paths.len() {
        alike
            .entry(tail(at, 1).to_lowercase())
            .or_default()
            .push(at);
    }
    let own = (0..paths.len()).map(|at| {
        let others = &alike[&tail(at, 1).to_lowercase()];
        let mut many = 1;
        let is_told = |many: usize| {
            let own = tail(at, many);
            let mut others = others.iter().filter(|other| **other != at);
            others.all(|other| !tail(*other, many).eq_ignore_ascii_case(&own))
        };
        while many < parts[at].len() && !is_told(many) {
            many += 1;
        }
        tail(at, many)
    });
    own.collect()
}

/// The same for memories, without the ending they all have.
fn name_all<'a>(memories: impl Iterator<Item = &'a mut Memory>) {
    let mut memories: Vec<&mut Memory> = memories.collect();
    let paths: Vec<SharedString> = memories.iter().map(|own| own.path.clone()).collect();
    let paths: Vec<&str> = paths.iter().map(|path| path.as_ref()).collect();
    for (own, name) in memories.iter_mut().zip(called(&paths)) {
        let plain = is_kept(&own.path) && !memories::is_list(&own.path);
        let length = name.len().saturating_sub(3);
        own.name = match plain && is_text(&name) {
            true => name[..length].to_owned().into(),
            false => name.into(),
        };
    }
}

// ── What a reply's calls and edits tell ─────────────────────────────────

/// Whether a call came to its end. What one that failed had opened before that nobody can tell.
fn is_done(tool: &Tool) -> bool {
    tool.status == ActivityStatus::Complete
}

/// Whether two names are of one skill: a plugin's is called with the plugin's name before it, and read
/// without.
fn is_one_skill(a: &str, b: &str) -> bool {
    let plain = |name: &str| name.rsplit(':').next().unwrap_or(name).to_lowercase();
    match a.contains(':') && b.contains(':') {
        true => a.eq_ignore_ascii_case(b),
        false => plain(a) == plain(b),
    }
}

/// The skills the reply used, each as it was first.
fn skills(message: &Message, place: &Place) -> Vec<Skill> {
    let mut all: Vec<Skill> = Vec::new();
    let mut add = |skill: Skill| {
        let mut known = all.iter_mut();
        match known.find(|own| is_one_skill(&own.name, &skill.name)) {
            Some(known) => {
                known.at = known.at.or(skill.at);
                known.path = known.path.take().or(skill.path);
                if skill.name.contains(':') {
                    known.name = skill.name;
                }
            }
            None => all.push(skill),
        }
    };
    let named = message.memory.iter().flat_map(|own| &own.named);
    named.for_each(|own| {
        add(Skill {
            name: own.name.clone(),
            path: own.path.clone(),
            at: None,
        })
    });
    // A skill's file is called alike in the folder of each.
    let of = |path: &str| {
        let mut parts = path.rsplit(['/', '\\']).filter(|part| !part.is_empty());
        let is_one = parts.next()?.eq_ignore_ascii_case("skill.md");
        // Which ones a wildcard is, or a variable, only the shell knew.
        let is_name = |name: &&str| !name.contains(['*', '?', '$', '{', '[', '<', '%']);
        let name = parts.next().filter(|_| is_one).filter(is_name)?;
        Some(name.to_owned())
    };
    for tool in message.tools().filter(|tool| is_done(tool)) {
        if tool.category == Category::Skill {
            let called = tool.name.strip_prefix("Skill: ").map(str::to_owned);
            let path = tool.path.as_deref();
            if let Some(name) = called.or(path.and_then(of)) {
                add(Skill {
                    name: name.into(),
                    path: path.map(|path| place.whole(path)),
                    at: tool.start_ms,
                });
            }
        }
        // A command may read several, whatever its CLI calls it.
        for path in command_read(tool) {
            if let Some(name) = of(path) {
                add(Skill {
                    name: name.into(),
                    path: Some(place.whole(path)),
                    at: tool.start_ms,
                });
            }
        }
    }
    all
}

/// The files a command read that does nothing else, as it names them.
fn command_read(tool: &Tool) -> impl Iterator<Item = &str> {
    let reads = tool.names_text().then(|| tool.looks()).flatten();
    let looks = reads.into_iter().flat_map(|reads| &reads.looks);
    let looks = looks.filter(|look| look.act == Act::Read);
    looks.filter_map(|look| look.path.as_deref())
}

/// The files a reply opened, as its calls name them, and when.
fn opened(message: &Message) -> impl Iterator<Item = (&str, Option<u64>)> {
    let calls = message.tools().filter(|tool| is_done(tool));
    calls.flat_map(|tool| {
        let command = tool.command.as_deref().is_some_and(|own| !own.is_empty());
        let own = tool.path.as_deref().filter(|_| {
            !command && tool.category != Category::Skill && tool.act() == Some(Act::Read)
        });
        let paths = command_read(tool).chain(own);
        paths.map(move |path| (path, tool.start_ms))
    })
}

/// Whether Claude Code gives a chat in `folder` the instructions at `path` by itself: those of the folder
/// and of all above it, and its user's own.
fn comes_by_itself(path: &str, folder: Option<&str>) -> bool {
    let own = whole_path(path, folder);
    let own = path_key(&own);
    let of = own.rsplit_once('/').map_or("", |(of, _)| of);
    let within = folder.is_some_and(|folder| {
        let folder = path_key(folder);
        let folder = folder.trim_end_matches('/');
        folder == of
            || folder
                .strip_prefix(of)
                .is_some_and(|rest| rest.starts_with('/'))
    });
    let mut parts = of.rsplit('/');
    let users = matches!(
        (parts.next(), parts.next(), parts.next()),
        (Some(".claude"), ..) | (_, Some("claude"), Some("profiles"))
    );
    within || users
}

impl Known {
    /// What the reply `message` knew, whose model had what `given` answers.
    pub fn of(message: &Message, place: &Place, given: impl FnOnce() -> Vec<GivenFile>) -> Self {
        let claude = message
            .settings
            .as_ref()
            .is_none_or(|own| own.provider == Provider::Claude);
        let mut read: Vec<Memory> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for (path, at) in opened(message) {
            if !is_text(path) || !memories::is_memory(path) {
                continue;
            }
            // Claude Code's model has the list of its memories anyway.
            if claude && memories::is_list(path) {
                continue;
            }
            let key = place.key(path);
            if seen.insert(key.clone()) {
                read.push(Memory {
                    key: key.into(),
                    path: place.whole(path),
                    at,
                    ..Memory::default()
                });
            }
        }
        // Instructions its model had already are none it looked up.
        if read.iter().any(|own| !is_kept(&own.path)) {
            let given = given();
            let had: HashSet<String> = given.iter().map(|own| place.key(&own.path)).collect();
            let folder = place.folder.as_deref();
            read.retain(|own| {
                is_kept(&own.path)
                    || match had.is_empty() {
                        true => !claude || !comes_by_itself(&own.path, folder),
                        false => !had.contains(own.key.as_ref()),
                    }
            });
        }
        let (mut wrote, mut lists) = (Vec::new(), Vec::new());
        for (file, at) in written(message) {
            let own = Written {
                memory: Memory {
                    key: place.key(&file.path).into(),
                    path: place.whole(&file.path),
                    at,
                    ..Memory::default()
                },
                file,
            };
            match memories::is_list(&own.file.path) {
                true => lists.push(own),
                false => wrote.push(own),
            }
        }
        // What it wrote is named once, whatever it read of it before.
        read.retain(|own| {
            let mut wrote = wrote.iter().chain(&lists);
            wrote.all(|other: &Written| other.memory.key != own.key)
        });
        let written = wrote.iter_mut().chain(&mut lists);
        name_all(read.iter_mut().chain(written.map(|own| &mut own.memory)));
        Self {
            skills: skills(message, place),
            read,
            wrote,
            lists,
        }
    }
}

/// What became of each memory the reply wrote, in the order it began to, and when that was.
fn written(message: &Message) -> Vec<(Changed, Option<u64>)> {
    let steps = Edits::of_memories(message);
    if steps.is_empty() {
        return Vec::new();
    }
    let mut first: HashMap<String, (usize, Option<u64>)> = HashMap::new();
    for (place, (_, path, at)) in steps.iter().enumerate() {
        let known = first.entry(path_key(path));
        known.or_insert((place, *at));
    }
    let edits: Vec<Edits> = steps.into_iter().map(|(edits, ..)| edits).collect();
    let files = summarized(&edits).files.into_iter();
    let place = |file: &Changed| {
        let was = file.previous.as_ref().unwrap_or(&file.path);
        let known = first
            .get(&path_key(was))
            .or(first.get(&path_key(&file.path)));
        known.copied().unwrap_or((usize::MAX, None))
    };
    let mut files: Vec<_> = files.map(|file| (place(&file), file)).collect();
    files.sort_by_key(|((place, _), _)| *place);
    files
        .into_iter()
        .map(|((_, at), file)| (file, at))
        .collect()
}

// ── What it was given ───────────────────────────────────────────────────

/// When the last compaction of the reply was done, in milliseconds into it as far as its calls tell:
/// later than any where none came after it.
fn compacted(message: &Message) -> Option<u64> {
    let mut done = message.compactions.iter().rev();
    let done = done.find(|own| own.status == "complete")?;
    let after = done.after.filter(|_| !message.compact);
    let blocks = after.and_then(|after| message.blocks.get(after as usize..));
    let mut calls = blocks
        .into_iter()
        .flatten()
        .filter_map(|block| match block {
            crate::model::Block::Activity(own) => own.tool.as_ref()?.start_ms,
            _ => None,
        });
    Some(calls.next().unwrap_or(u64::MAX))
}

/// What the model of the reply at `at` had without its agent asking: what its session began with, and
/// what came by the way since its context was compacted last.
fn given_to(messages: &[Message], at: usize) -> Vec<GivenFile> {
    let (mut began, mut came) = (Vec::new(), Vec::new());
    let mut provider = None;
    let upto = messages.get(..=at).unwrap_or(messages);
    for message in upto.iter().filter(|message| message.is_reply()) {
        let now = message.settings.as_ref().map(|own| own.provider);
        if now != provider {
            // Another agent begins a session of its own.
            (began, came) = (Vec::new(), Vec::new());
            provider = now;
        }
        let since = compacted(message);
        if since.is_some() {
            came.clear();
        }
        let Some(memory) = &message.memory else {
            continue;
        };
        let (own, first): (Vec<&GivenFile>, Vec<&GivenFile>) =
            memory.given.iter().partition(|file| file.by.is_some());
        if !first.is_empty() {
            began = first.into_iter().cloned().collect();
        }
        let own = own.into_iter();
        came.extend(
            own.filter(|file| since.is_none_or(|since| file.at.is_some_and(|at| at >= since)))
                .cloned(),
        );
    }
    let mut seen: HashSet<String> = HashSet::new();
    let all = began.into_iter().chain(came);
    all.filter(|file| seen.insert(path_key(&file.path)))
        .collect()
}

/// What the model of the reply `of` had without its agent asking, each by its name.
pub fn given(of: &Of, cx: &App) -> Vec<Given> {
    let messages = &of.chat.read(cx).messages;
    let at = messages.iter().position(|message| message.id == of.message);
    let files = at.map(|at| given_to(messages, at)).unwrap_or_default();
    let paths: Vec<&str> = files.iter().map(|file| file.path.as_ref()).collect();
    let names = called(&paths);
    let all = files.into_iter().zip(names);
    all.map(|(file, name)| Given {
        name: name.into(),
        file,
    })
    .collect()
}

// ── What is kept of it ──────────────────────────────────────────────────

#[derive(Default)]
struct Kept {
    /// By their replies, with which `Message::changes` it is of.
    replies: HashMap<SharedString, (u64, Rc<Known>)>,
    chats: HashMap<SharedString, Sum>,
    /// The chats whose commands are read now.
    reading: HashSet<SharedString>,
}

/// What the replies of a chat knew together.
struct Sum {
    /// Which `Message::changes` of theirs it is of.
    of: u64,
    /// What each knew, the newest first.
    made_of: Vec<Rc<Known>>,
    whole: Rc<Whole>,
}

#[derive(Clone)]
struct Shared(Entity<Kept>);

impl Global for Shared {}

fn shared(cx: &mut App) -> Entity<Kept> {
    if let Some(Shared(kept)) = cx.try_global::<Shared>() {
        return kept.clone();
    }
    let kept = cx.new(|_| Kept::default());
    cx.set_global(Shared(kept.clone()));
    kept
}

/// Lets go of what the replies of `chat` knew, which shows no longer.
pub fn let_go(chat: &Entity<Chat>, cx: &mut App) {
    let Some(Shared(kept)) = cx.try_global::<Shared>().cloned() else {
        return;
    };
    let chat = chat.read(cx);
    let id = chat.id.clone();
    let replies: Vec<SharedString> = chat.messages.iter().map(|own| own.id.clone()).collect();
    kept.update(cx, |kept, _| {
        kept.chats.remove(&id);
        for reply in &replies {
            kept.replies.remove(reply);
        }
    });
}

/// The folder a chat works in, which its commands' paths begin from.
fn folder_of(chat: &Chat) -> Option<SharedString> {
    let path = chat.location.as_ref().map(|own| own.path.clone());
    path.filter(|path| !path.is_empty())
}

/// What the reply at `at` of `chat` knew. While that stays the same it is the very same one.
fn known_at(kept: &Entity<Kept>, chat: &Entity<Chat>, at: usize, cx: &mut App) -> Rc<Known> {
    let own = chat.read(cx);
    let message = &own.messages[at];
    let (id, now) = (message.id.clone(), message.changes);
    let before = kept.read(cx).replies.get(&id);
    if let Some((_, known)) = before.filter(|(was, _)| *was == now) {
        return known.clone();
    }
    let place = Place::of(own, message, cx);
    let known = Known::of(message, &place, || given_to(&own.messages, at));
    let same = before.filter(|(_, before)| **before == known);
    let known = same.map_or_else(|| Rc::new(known), |(_, before)| before.clone());
    kept.update(cx, |kept, _| {
        kept.replies.insert(id, (now, known.clone()));
    });
    known
}

/// What the reply `of` knew.
pub fn of_reply(of: &Of, cx: &mut App) -> Rc<Known> {
    let kept = shared(cx);
    let mut messages = of.chat.read(cx).messages.iter();
    match messages.position(|own| own.id == of.message) {
        Some(at) => known_at(&kept, &of.chat, at, cx),
        None => Rc::default(),
    }
}

/// What all replies of its chat knew, or what they did as that was last worked out while the commands of
/// many are read. A reply that runs asks for it with each of its calls, most of which change nothing of it.
pub fn of_chat(of: &Of, cx: &mut App) -> Rc<Whole> {
    let kept = shared(cx);
    let messages = &of.chat.read(cx).messages;
    let replies = messages.iter().enumerate();
    let replies = replies.filter(|(_, message)| message.is_reply());
    let (places, changes): (Vec<usize>, Vec<u64>) =
        replies.map(|(at, message)| (at, message.changes)).unzip();
    let last = places.last().map(|at| messages[*at].id.clone());
    let now = made_of((&places, changes, last.as_deref()));
    let sum = kept.read(cx).chats.get(&of.chat_id);
    if let Some(sum) = sum.filter(|sum| sum.of == now) {
        return sum.whole.clone();
    }
    let before = sum.map(|sum| sum.whole.clone()).unwrap_or_default();
    if kept.read(cx).reading.contains(&of.chat_id) {
        return before;
    }
    let calls = messages.iter().flat_map(Message::tools);
    let calls = calls.filter(|tool| tool.names_text());
    let unread: Vec<_> = calls.filter_map(Tool::unlooked).collect();
    if unread.iter().map(|own| own.long()).sum::<usize>() > FEW {
        let id = of.chat_id.clone();
        kept.update(cx, |kept, _| kept.reading.insert(id.clone()));
        let read = cx.background_spawn(async move {
            unread.into_iter().for_each(|own| own.look());
        });
        cx.spawn(async move |cx| {
            read.await;
            kept.update(cx, |kept, cx| {
                kept.reading.remove(&id);
                cx.notify();
            });
        })
        .detach();
        return before;
    }
    let all = places.into_iter().rev();
    let all: Vec<(usize, Rc<Known>)> = all
        .map(|at| (at, known_at(&kept, &of.chat, at, cx)))
        .collect();
    let id = of.chat_id.clone();
    let same = kept.update(cx, |kept, _| {
        let sum = kept.chats.get_mut(&id)?;
        let mut both = sum.made_of.iter().zip(&all);
        let same =
            sum.made_of.len() == all.len() && both.all(|(own, (_, new))| Rc::ptr_eq(own, new));
        same.then(|| {
            sum.of = now;
            sum.whole.clone()
        })
    });
    if let Some(whole) = same {
        return whole;
    }
    let messages = &of.chat.read(cx).messages;
    let whole = all.iter().map(|(at, known)| (&messages[*at], &**known));
    let whole = Rc::new(Whole::of(whole));
    let sum = Sum {
        of: now,
        made_of: all.into_iter().map(|(_, known)| known).collect(),
        whole: whole.clone(),
    };
    kept.update(cx, |kept, _| kept.chats.insert(id, sum));
    whole
}

impl<T: Clone> Used<T> {
    fn by(message: &Message, own: &T) -> Self {
        let settings = message.settings.as_ref();
        Self {
            own: own.clone(),
            reply: message.id.clone(),
            account: settings.and_then(|own| own.connection_id.clone()),
            replies: 0,
        }
    }
}

impl Whole {
    /// What these replies knew, the newest first.
    fn of<'a>(replies: impl Iterator<Item = (&'a Message, &'a Known)>) -> Self {
        // Each with the fullest name any reply calls it by.
        let mut skills: Vec<(Used<Skill>, SharedString)> = Vec::new();
        let mut memories: Vec<(Used<Memory>, bool)> = Vec::new();
        let mut places: HashMap<SharedString, usize> = HashMap::new();
        for (message, known) in replies {
            let mut counted: HashSet<usize> = HashSet::new();
            for skill in &known.skills {
                let same = skills.iter().position(|(_, name)| *name == skill.name);
                let like = |(_, name): &(_, SharedString)| is_one_skill(name, &skill.name);
                let place = same.or_else(|| skills.iter().position(like));
                let place = place.unwrap_or_else(|| {
                    skills.push((Used::by(message, skill), skill.name.clone()));
                    skills.len() - 1
                });
                let (own, name) = &mut skills[place];
                if skill.name.contains(':') {
                    *name = skill.name.clone();
                }
                own.replies += usize::from(counted.insert(place));
            }
            let wrote = known.wrote.iter().filter(|own| !own.file.undone);
            let wrote = wrote.map(|own| (&own.memory, true));
            for (memory, wrote) in wrote.chain(known.read.iter().map(|own| (own, false))) {
                let place = *places.entry(memory.key.clone()).or_insert_with(|| {
                    memories.push((Used::by(message, memory), false));
                    memories.len() - 1
                });
                let (own, is_written) = &mut memories[place];
                *is_written |= wrote;
                own.replies += 1;
            }
        }
        name_all(memories.iter_mut().map(|(used, _)| &mut used.own));
        let (wrote, read): (Vec<_>, Vec<_>) = memories.into_iter().partition(|(_, wrote)| *wrote);
        let plain = |all: Vec<(Used<Memory>, bool)>| all.into_iter().map(|(own, _)| own).collect();
        Self {
            skills: skills.into_iter().map(|(own, _)| own).collect(),
            wrote: plain(wrote),
            read: plain(read),
        }
    }

    /// How many memories they are.
    pub fn memories(&self) -> usize {
        self.wrote.len() + self.read.len()
    }
}
