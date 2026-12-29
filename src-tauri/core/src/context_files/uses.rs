//! What the replies of a saved chat read, wrote and used of the files that tell agents something.
//!
//! The windows tell it of a reply they show (`native/src/work/known.rs`); here it is told of every
//! chat there is, from its text and without its results, for how often each file is used and who
//! wrote it. Both go by the same calls: a file its tool opened, one a command that only looks read,
//! a skill that was called or whose text was read, and an edit. What a reply records of its memories
//! itself (`crate::memories`) counts as well, and names the rules that came by the way. Older ones
//! name none: which came follows from the files Claude's own tools opened, by which Claude Code
//! loads a rule.
use super::kinds::{kind_of, slashed, Agent, Kind};
use crate::{
    command_reads::{self, Act},
    memories::watch::from_git_bash,
    workflows::js::parse_date,
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::{borrow::Cow, collections::HashMap};

/// Bytes of what was asked that are kept beside what was written for it, whose chat has the rest.
const ASKED: usize = 600;

/// A file as a reply wrote it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wrote {
    pub path: u32,
    pub at: i64,
    pub added: u32,
    pub removed: u32,
    /// There was none before.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fresh: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
    /// Which of `Part::asked` it was for, and in which message it was done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked: Option<u32>,
    pub reply: u32,
}

/// What the replies of a chat did that ran in one environment with one agent. Times are seconds since
/// 1970, and files are named by their place in `paths`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Part {
    pub environment: String,
    pub claude: bool,
    /// When each of its replies began, and what tells their runs apart: a chat made of another has its
    /// replies too, and two chats may reply in the same second.
    pub replies: Vec<i64>,
    pub runs: Vec<u32>,
    /// The messages that wrote something, by their ids.
    pub ids: Vec<String>,
    /// As a reply names them, whole where it begins from the chat's folder.
    pub paths: Vec<String>,
    /// Each once for a reply that opened it.
    pub reads: Vec<(u32, i64)>,
    pub wrote: Vec<Wrote>,
    pub asked: Vec<String>,
    /// The skills by the names they were called by, and their files where only those tell.
    pub skills: Vec<(String, i64)>,
    /// The rules and instructions that came by the way.
    pub came: Vec<(u32, i64)>,
    /// The files that may have had one come, in replies that do not say it: within the chat's folder,
    /// and when each was opened last.
    pub touched: Vec<(String, i64)>,
}

impl Part {
    /// The run of each reply, by when that began: of two in one second the first, which every fork of the chat
    /// has that has either.
    pub fn runs_at(&self) -> HashMap<i64, u32> {
        let own = self.replies.iter().copied();
        let mut runs = HashMap::new();
        for (at, run) in own.zip(self.runs.iter().copied()) {
            runs.entry(at).or_insert(run);
        }
        runs
    }
}

/// All of a chat's, with what it is called and where it works.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chat {
    pub title: String,
    /// When it was made, in seconds since 1970.
    pub at: i64,
    pub folder: String,
    /// The folder its worktree was made from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    pub parts: Vec<Part>,
}

// ---- A saved chat, as far as this needs it ----------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Saved<'a> {
    title: Cow<'a, str>,
    created_at: Cow<'a, str>,
    #[serde(borrow)]
    location: Option<Place<'a>>,
    #[serde(borrow)]
    worktree: Option<Tree<'a>>,
    #[serde(borrow)]
    settings: Option<Settings<'a>>,
    #[serde(borrow)]
    messages: Vec<&'a RawValue>,
}

impl Default for Saved<'_> {
    fn default() -> Self {
        Self {
            title: Cow::Borrowed(""),
            created_at: Cow::Borrowed(""),
            location: None,
            worktree: None,
            settings: None,
            messages: vec![],
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Place<'a> {
    environment_id: Cow<'a, str>,
    execution_environment_id: Option<Cow<'a, str>>,
    path: Cow<'a, str>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Tree<'a> {
    folder: Option<Cow<'a, str>>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Settings<'a> {
    provider: Option<Cow<'a, str>>,
    connection_id: Option<Cow<'a, str>>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Message<'a> {
    id: Cow<'a, str>,
    run_id: Option<Cow<'a, str>>,
    role: Cow<'a, str>,
    created_at: Cow<'a, str>,
    #[serde(borrow)]
    settings: Option<Settings<'a>>,
    #[serde(borrow)]
    blocks: Vec<Block<'a>>,
    #[serde(borrow)]
    file_changes: Option<Changes<'a>>,
    #[serde(borrow)]
    memory: Option<Memory<'a>>,
    /// Another chat's agent or the app wrote it.
    #[serde(borrow)]
    senders: Option<&'a RawValue>,
    sent_by: Option<Cow<'a, str>>,
    #[serde(borrow)]
    after_stop: Option<&'a RawValue>,
    idle_compact: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Block<'a> {
    #[serde(borrow)]
    text: Option<&'a RawValue>,
    #[serde(borrow)]
    tool: Option<Call<'a>>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Call<'a> {
    category: Cow<'a, str>,
    name: Cow<'a, str>,
    status: Cow<'a, str>,
    operation: Option<Cow<'a, str>>,
    path: Option<Cow<'a, str>>,
    command: Option<Cow<'a, str>>,
    shell: Option<Cow<'a, str>>,
    parent_id: Option<Cow<'a, str>>,
    background: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Changes<'a> {
    #[serde(borrow)]
    edits: Vec<Edit<'a>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Edit<'a> {
    #[serde(borrow)]
    files: Vec<Patch<'a>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Patch<'a> {
    path: Cow<'a, str>,
    kind: Cow<'a, str>,
    #[serde(borrow)]
    hunks: Option<&'a RawValue>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Memory<'a> {
    #[serde(borrow)]
    given: Vec<Given<'a>>,
    #[serde(borrow)]
    wrote: Vec<Written<'a>>,
    #[serde(borrow)]
    named: Vec<Named<'a>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Given<'a> {
    path: Cow<'a, str>,
    by: Option<Cow<'a, str>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Written<'a> {
    #[serde(borrow)]
    file: Patch<'a>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Named<'a> {
    name: Cow<'a, str>,
}

/// How many lines a change added and removed.
fn lines(hunks: Option<&RawValue>) -> (u32, u32) {
    #[derive(Deserialize)]
    struct Hunk<'a> {
        #[serde(borrow, default)]
        lines: Vec<Cow<'a, str>>,
    }
    let hunks = hunks.and_then(|own| serde_json::from_str::<Vec<Hunk>>(own.get()).ok());
    let hunks = hunks.unwrap_or_default();
    let count = |sign: char| {
        let all = hunks.iter().flat_map(|hunk| &hunk.lines);
        all.filter(|line| line.starts_with(sign)).count() as u32
    };
    (count('+'), count('-'))
}

/// Whether a path names one file and nothing a shell has yet to work out.
fn is_one(path: &str) -> bool {
    !path.contains(['*', '?', '$', '{', '[', '<', '%']) || path.starts_with(['$', '%'])
}

/// The name of the skill whose text a path is, one of a plugin with that one's.
fn skill_at(path: &str) -> Option<String> {
    let mut parts = path.rsplit('/').filter(|part| !part.is_empty());
    let own = parts.next()?.eq_ignore_ascii_case("skill.md");
    let name = parts.next().filter(|name| own && is_one(name))?;
    // `plugins/cache/<where from>/<plugin>/<version>/skills/<name>/SKILL.md`
    let plugin = path
        .split_once("/plugins/cache/")
        .and_then(|own| own.1.split('/').nth(1));
    Some(match plugin {
        Some(plugin) => format!("{plugin}:{name}"),
        None => name.to_owned(),
    })
}

/// What tells a run from others: the beginning of its id, or for any other name all of it.
fn run(id: &str) -> u32 {
    let own = id
        .get(..8)
        .and_then(|own| u32::from_str_radix(own, 16).ok());
    let mix = |own: u32, byte: u8| (own ^ u32::from(byte)).wrapping_mul(0x0100_0193);
    own.unwrap_or_else(|| id.bytes().fold(0x811c_9dc5, mix))
}

/// The words a user wrote, none where a chat's agent or the app wrote the message.
fn words(message: &Message) -> Option<String> {
    let own = message.senders.is_some() || message.sent_by.is_some();
    if own || message.after_stop.is_some() || message.idle_compact == Some(true) {
        return None;
    }
    let texts = message.blocks.iter().filter_map(|block| {
        let text: String = serde_json::from_str(block.text?.get()).ok()?;
        Some(text)
    });
    let text = texts.collect::<Vec<_>>().join("\n");
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mut end = text.len().min(ASKED);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    Some(match end < text.len() {
        // Up to the last whole word.
        true => {
            let kept = &text[..end];
            let whole = kept
                .rfind(char::is_whitespace)
                .map_or(kept, |at| &kept[..at]);
            format!("{}\u{2026}", whole.trim_end())
        }
        false => text.to_owned(),
    })
}

/// What a part is made of as its replies are gone through.
#[derive(Default)]
struct Making {
    part: Part,
    known: HashMap<String, u32>,
    touched: HashMap<String, i64>,
}

impl Making {
    fn path(&mut self, path: &str) -> u32 {
        if let Some(known) = self.known.get(path) {
            return *known;
        }
        let at = self.part.paths.len() as u32;
        self.part.paths.push(path.to_owned());
        self.known.insert(path.to_owned(), at);
        at
    }
}

/// A path a reply names, whole where it begins from the chat's folder.
fn whole(path: &str, folder: &str) -> String {
    let path = slashed(&from_git_bash(path));
    let begins = path.starts_with(['/', '~', '$', '%']) || path.get(1..2) == Some(":");
    if begins || folder.is_empty() {
        return path;
    }
    let mut own = path.as_str();
    while let Some(rest) = own.strip_prefix("./") {
        own = rest;
    }
    format!("{}/{own}", folder.trim_end_matches('/'))
}

/// `path` within `folder`, as a rule names the files it is for.
pub fn within<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    let folder = folder.trim_end_matches('/');
    let head = path.get(..folder.len())?;
    let windows = folder.get(1..2) == Some(":") || folder.starts_with("//");
    let same = match windows {
        true => head.eq_ignore_ascii_case(folder),
        false => head == folder,
    };
    let rest = path[folder.len()..].strip_prefix('/');
    rest.filter(|rest| same && !folder.is_empty() && !rest.is_empty())
}

/// Files whose kind no rule is about: pictures, by the hundred in some chats.
fn is_picture(path: &str) -> bool {
    let ends = path
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        ends.as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "ico" | "bmp"
    )
}

/// What the replies of the chat saved as `text` did. `environment_of` tells where an account runs.
pub fn read(text: &str, environment_of: &dyn Fn(&str) -> Option<String>) -> Option<Chat> {
    let saved: Saved = serde_json::from_str(text).ok()?;
    let place = saved.location.unwrap_or_default();
    let folder = slashed(&place.path);
    let runs = place.execution_environment_id.as_ref();
    let here = runs.unwrap_or(&place.environment_id).to_string();
    let provider = saved.settings.and_then(|own| own.provider);
    let mut parts: Vec<Making> = Vec::new();
    // What its user asked last, and where each part has that.
    let mut asked: Option<String> = None;
    let mut told: HashMap<usize, u32> = HashMap::new();
    for message in &saved.messages {
        let Ok(message) = serde_json::from_str::<Message>(message.get()) else {
            continue;
        };
        if message.role == "user" {
            if let Some(words) = words(&message) {
                asked = Some(words);
                told.clear();
            }
            continue;
        }
        if message.role != "assistant" {
            continue;
        }
        let settings = message.settings.as_ref();
        let provider = settings
            .and_then(|own| own.provider.as_ref())
            .or(provider.as_ref());
        let Some(agent) = provider.and_then(|name| Agent::named(name)) else {
            continue;
        };
        let connection = settings.and_then(|own| own.connection_id.as_deref());
        let environment = connection
            .and_then(environment_of)
            .unwrap_or_else(|| here.clone());
        let claude = agent == Agent::Claude;
        let at = parse_date(&message.created_at).unwrap_or(0) / 1000;
        let same = |own: &Making| own.part.environment == environment && own.part.claude == claude;
        let own = parts.iter().position(same).unwrap_or_else(|| {
            let part = Part {
                environment: environment.clone(),
                claude,
                ..Part::default()
            };
            parts.push(Making {
                part,
                ..Making::default()
            });
            parts.len() - 1
        });
        let part = &mut parts[own];
        part.part.replies.push(at);
        // One of another app's chat has no run: it is told by the reply.
        let named = message.run_id.as_deref().unwrap_or(&message.id);
        part.part.runs.push(run(named));
        reads(part, &message, &folder, at);
        let wrote = wrote(part, &message, &folder, at);
        if wrote.is_empty() {
            continue;
        }
        let asked = asked.as_ref().map(|words| {
            *told.entry(own).or_insert_with(|| {
                part.part.asked.push(words.clone());
                part.part.asked.len() as u32 - 1
            })
        });
        part.part.ids.push(message.id.to_string());
        let reply = part.part.ids.len() as u32 - 1;
        let wrote = wrote.into_iter().map(|own| Wrote {
            asked,
            reply,
            ..own
        });
        part.part.wrote.extend(wrote);
    }
    let parts = parts.into_iter().map(|own| {
        let mut part = own.part;
        part.touched = own.touched.into_iter().collect();
        part.touched.sort();
        part
    });
    Some(Chat {
        at: parse_date(&saved.created_at).unwrap_or(0) / 1000,
        title: saved.title.into_owned(),
        folder,
        from: saved
            .worktree
            .and_then(|own| own.folder)
            .map(|own| slashed(&own)),
        parts: parts.collect(),
    })
}

/// Notes what a reply opened and used.
fn reads(part: &mut Making, message: &Message, folder: &str, at: i64) {
    let mut opened: Vec<u32> = Vec::new();
    let mut skills: Vec<String> = Vec::new();
    let mut uses = |name: &str| {
        let name = name.to_owned();
        if !name.is_empty() && !skills.contains(&name) {
            skills.push(name);
        }
    };
    let says = message.memory.is_some();
    for call in message
        .blocks
        .iter()
        .filter_map(|block| block.tool.as_ref())
    {
        if call.status != "complete" {
            continue;
        }
        let command = call.command.as_deref().filter(|own| !own.is_empty());
        if call.category == "skill" {
            match (call.name.strip_prefix("Skill: "), call.path.as_deref()) {
                (Some(name), _) => uses(name),
                (None, Some(path)) => uses(&skill_at(&slashed(path)).unwrap_or_default()),
                _ => {}
            }
        }
        let operation = call.operation.as_deref();
        let mut paths: Vec<String> = Vec::new();
        match command {
            // Most commands name no such file, and need no reading for these.
            Some(command) if command.contains(".md") || command.contains(".MD") => {
                let waits = call.background == Some(true) || operation == Some("monitor");
                let looks = (!waits).then(|| command_reads::reads(command, call.shell.as_deref()));
                let looks = looks.flatten().map(|own| own.looks).unwrap_or_default();
                let looks = looks.into_iter().filter(|look| look.act == Act::Read);
                paths.extend(looks.filter_map(|look| look.path));
            }
            Some(_) => {}
            None if operation == Some("read") => {
                paths.extend(call.path.as_deref().map(str::to_owned))
            }
            None => {}
        }
        // What has a rule come: Claude's own tools that open a file or write one.
        let tool = matches!(operation, Some("read" | "edit"));
        if part.part.claude && !says && command.is_none() && tool && call.parent_id.is_none() {
            let path = call.path.as_deref().map(|path| whole(path, folder));
            let own = path.as_deref().and_then(|path| within(path, folder));
            if let Some(own) = own.filter(|own| !is_picture(own)) {
                let last = part.touched.entry(own.to_owned()).or_default();
                *last = at.max(*last);
            }
        }
        for path in paths {
            let path = whole(&path, folder);
            match kind_of(&path).filter(|_| is_one(&path)) {
                Some(Kind::Skill) => uses(&skill_at(&path).unwrap_or_default()),
                Some(_) => {
                    let own = part.path(&path);
                    if !opened.contains(&own) {
                        opened.push(own);
                    }
                }
                None => {}
            }
        }
    }
    let named = message.memory.iter().flat_map(|own| &own.named);
    named.for_each(|own| uses(&own.name));
    part.part
        .reads
        .extend(opened.into_iter().map(|own| (own, at)));
    part.part
        .skills
        .extend(skills.into_iter().map(|own| (own, at)));
    let came = message.memory.iter().flat_map(|own| &own.given);
    for own in came.filter(|own| own.by.is_some()) {
        let path = part.path(&whole(&own.path, folder));
        part.part.came.push((path, at));
    }
}

/// What a reply wrote, each file once with all lines its edits and commands added and removed.
fn wrote(part: &mut Making, message: &Message, folder: &str, at: i64) -> Vec<Wrote> {
    let edits = message.file_changes.iter().flat_map(|own| &own.edits);
    let edits = edits.flat_map(|own| &own.files);
    let commands = message.memory.iter().flat_map(|own| &own.wrote);
    let mut wrote: Vec<Wrote> = Vec::new();
    for file in edits.chain(commands.map(|own| &own.file)) {
        let path = whole(&file.path, folder);
        if kind_of(&path).is_none() {
            continue;
        }
        let path = part.path(&path);
        let (added, removed) = lines(file.hunks);
        let (fresh, deleted) = (file.kind == "added", file.kind == "deleted");
        match wrote.iter_mut().find(|own| own.path == path) {
            Some(own) => {
                own.added += added;
                own.removed += removed;
                own.deleted = deleted;
            }
            None => wrote.push(Wrote {
                path,
                at,
                added,
                removed,
                fresh,
                deleted,
                asked: None,
                reply: 0,
            }),
        }
    }
    wrote
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn call(name: &str, more: serde_json::Value) -> serde_json::Value {
        let mut call = json!({"id": name, "revision": 1, "category": "tool", "name": name, "status": "complete"});
        call.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        json!({"type": "activity", "text": "", "tool": call})
    }

    fn chat(messages: serde_json::Value) -> Chat {
        let text = json!({
            "id": "c", "title": "A chat",
            "location": {"computerId": "pc", "environmentId": "win", "path": "E:\\trees\\app\\one"},
            "worktree": {"id": "t", "folder": "C:\\work\\app", "branch": "b"},
            "settings": {"provider": "claude", "connectionId": "a"},
            "messages": messages,
        });
        let environment = |id: &str| (id == "b").then(|| "linux".to_owned());
        read(&text.to_string(), &environment).unwrap()
    }

    #[test]
    fn a_chat_tells_what_its_replies_read_wrote_and_used() {
        let memory = "C:\\Users\\me\\.claude\\projects\\C--work-app\\memory";
        let own = chat(json!([
            {"id": "u1", "role": "user", "createdAt": "2026-12-01T10:00:00.000Z", "blocks": [{"type": "markdown", "text": "Remember this"}]},
            {"id": "r1", "role": "assistant", "createdAt": "2026-12-01T10:00:01.000Z", "blocks": [
                call("Read", json!({"operation": "read", "path": format!("{memory}\\a.md")})),
                call("Read again", json!({"operation": "read", "path": format!("{memory}\\a.md")})),
                call("Bash", json!({"command": "cat ~/.claude/projects/C--work-app/memory/b.md .claude/rules/web.md", "shell": "bash"})),
                call("Failed", json!({"operation": "read", "path": format!("{memory}\\c.md"), "status": "error"})),
                call("Skill: draw", json!({"category": "skill"})),
                call("Bash 2", json!({"command": "cat .claude/skills/draw/SKILL.md"})),
                call("Edit", json!({"operation": "edit", "path": "E:\\trees\\app\\one\\src\\main.rs"})),
                call("Picture", json!({"operation": "read", "path": "E:\\trees\\app\\one\\a.PNG"})),
                call("Theirs", json!({"operation": "read", "path": "E:\\trees\\app\\one\\src\\other.rs", "parentId": "x"})),
            ], "fileChanges": {"revision": 1, "edits": [
                {"id": "e1", "files": [{"path": format!("{memory}\\a.md"), "kind": "updated", "hunks": [{"oldStart": 1, "oldLines": 1, "newStart": 1, "newLines": 2, "lines": ["-x", "+y", "+z"]}]}]},
                {"id": "e2", "files": [{"path": format!("{memory}\\a.md"), "kind": "updated", "hunks": [{"oldStart": 1, "oldLines": 0, "newStart": 1, "newLines": 1, "lines": ["+w"]}]}, {"path": "src/main.rs", "kind": "updated"}]},
            ]}},
        ]));
        assert_eq!(
            (own.title.as_str(), own.folder.as_str()),
            ("A chat", "E:/trees/app/one")
        );
        assert_eq!(own.from.as_deref(), Some("C:/work/app"));
        let [part] = &own.parts[..] else { panic!() };
        assert_eq!((part.environment.as_str(), part.claude), ("win", true));
        let paths = [
            "C:/Users/me/.claude/projects/C--work-app/memory/a.md",
            "~/.claude/projects/C--work-app/memory/b.md",
            "E:/trees/app/one/.claude/rules/web.md",
        ];
        assert_eq!(part.paths, paths);
        let at = 1_796_119_201;
        assert_eq!(part.replies, [at]);
        assert_eq!(part.reads, [(0, at), (1, at), (2, at)]);
        assert_eq!(part.skills, [("draw".to_owned(), at)]);
        let wrote = Wrote {
            path: 0,
            at,
            added: 3,
            removed: 1,
            fresh: false,
            deleted: false,
            asked: Some(0),
            reply: 0,
        };
        assert_eq!(part.wrote, [wrote]);
        assert_eq!(
            (part.asked.as_slice(), part.ids.as_slice()),
            (&["Remember this".to_owned()][..], &["r1".to_owned()][..])
        );
        assert_eq!(part.touched, [("src/main.rs".to_owned(), at)]);
    }

    #[test]
    fn a_reply_that_says_what_came_is_taken_at_its_word() {
        let own = chat(json!([
            {"id": "u1", "role": "user", "createdAt": "2026-12-01T10:00:00.000Z", "senders": [{"chatId": "x"}], "blocks": [{"type": "markdown", "text": "From another"}]},
            {"id": "r1", "role": "assistant", "createdAt": "2026-12-01T10:00:01.000Z", "settings": {"provider": "claude", "connectionId": "b"}, "blocks": [
                call("Edit", json!({"operation": "edit", "path": "E:\\trees\\app\\one\\src\\main.rs"})),
            ], "memory": {"version": 1, "revision": 1, "runId": "r", "given": [
                {"path": "E:\\trees\\app\\one\\CLAUDE.md", "kind": "Project", "tokens": 10},
                {"path": "E:\\trees\\app\\one\\.claude\\rules\\web.md", "by": "E:\\trees\\app\\one\\src\\main.rs", "at": 5},
            ], "wrote": [{"id": "c", "file": {"path": "/home/me/.claude/projects/-home-me-app/memory/n.md", "kind": "added", "hunks": [{"oldStart": 0, "oldLines": 0, "newStart": 1, "newLines": 1, "lines": ["+w"]}]}}],
            "named": [{"name": "review"}]}},
            {"id": "r2", "role": "assistant", "createdAt": "2026-12-01T11:00:01.000Z", "settings": {"provider": "codex", "connectionId": "a"}, "blocks": []},
            {"id": "r3", "role": "assistant", "createdAt": "2026-12-01T12:00:01.000Z", "settings": {"provider": "gemini"}, "blocks": []},
        ]));
        let [linux, codex] = &own.parts[..] else {
            panic!()
        };
        assert_eq!(
            (
                linux.environment.as_str(),
                codex.environment.as_str(),
                codex.claude
            ),
            ("linux", "win", false)
        );
        assert_eq!(linux.came.len(), 1);
        assert_eq!(
            linux.paths[linux.came[0].0 as usize],
            "E:/trees/app/one/.claude/rules/web.md"
        );
        assert!(linux.touched.is_empty() && linux.reads.is_empty());
        assert_eq!(linux.skills[0].0, "review");
        // An agent asked for it, whose words are none of the user's.
        assert_eq!(
            (
                linux.wrote[0].asked,
                linux.wrote[0].fresh,
                linux.wrote[0].added
            ),
            (None, true, 1)
        );
        assert!(linux.asked.is_empty());
    }

    #[test]
    fn long_words_are_kept_up_to_a_whole_one() {
        let long = "word ".repeat(400);
        let message =
            json!({"id": "u", "role": "user", "blocks": [{"type": "markdown", "text": long}]})
                .to_string();
        let kept = words(&serde_json::from_str(&message).unwrap()).unwrap();
        assert!(kept.ends_with("word\u{2026}") && kept.len() < 610, "{kept}");
    }

    #[test]
    fn a_path_lies_within_its_folder_alone() {
        assert_eq!(
            within("C:/Work/App/src/a.rs", "c:/work/app/"),
            Some("src/a.rs")
        );
        assert_eq!(within("C:/work/apple/a.rs", "C:/work/app"), None);
        assert_eq!(within("/home/Me/a", "/home/me"), None);
        assert_eq!(within("/home/me/a", ""), None);
        assert_eq!(within("C:/work/app", "C:/work/app"), None);
    }
}
