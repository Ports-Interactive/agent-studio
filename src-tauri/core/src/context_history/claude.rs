//! What a session of Claude Code held, by the record it keeps of it (`projects/<folder>/<id>.jsonl`): a line
//! for each message, each part of an answer, each thing the CLI added by itself and each compaction.
//!
//! Each line names the one it goes on from. Whoever goes back to an earlier message has the chat go on from
//! there in the same record, whose lines between are of another way it went.
use super::{
    held::{Begins, Kind, Name, Size, Stretch, Told},
    id_of,
    names::{self, Named},
};
use crate::{
    context_files::{kinds::Agent, tokens::tokens},
    workflows::js::parse_date,
};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::{borrow::Cow, collections::HashMap};

/// What a letter of a result or of its user's takes, by which the models of 2026 have 2.4 of them to a token,
/// and one of a list of tasks, little of which its agent is told.
const LETTER: f64 = 0.415;
const LISTED: f64 = 0.1;
/// What a picture and a document take, whose bytes say nothing of it, and a tool that was looked up, whose
/// whole description comes along.
const PICTURE: f64 = 2_100.;
const DOCUMENT: f64 = 3_000.;
const TOOL: f64 = 720.;
/// More tokens than any model is asked with: a count beyond that is none.
pub const ABSURD: u64 = 100_000_000;

#[derive(Default)]
pub struct Session {
    /// The pieces each call of the session became, by its id: several where it read several memories.
    calls: HashMap<Box<str>, Vec<usize>>,
    answer: Option<Answer>,
    /// The lines of the way the chat went, each with its number and what it told.
    lines: HashMap<Name, (u32, Stretch)>,
    count: u32,
    last: Option<Name>,
    /// Which of them are words of its user.
    asks: Vec<u32>,
}

/// The answer that is being told, part by part.
struct Answer {
    id: Box<str>,
    /// Its thinking, whose text no record has: what it wrote beside its words and calls.
    thought: usize,
    wrote: f64,
    said: f64,
}

type Text<'a> = Option<Cow<'a, str>>;

#[derive(Deserialize)]
struct Line<'a> {
    #[serde(rename = "type", borrow, default)]
    kind: Text<'a>,
    #[serde(borrow, default)]
    subtype: Text<'a>,
    #[serde(rename = "isSidechain", default)]
    aside: Option<bool>,
    #[serde(rename = "isMeta", default)]
    meta: Option<bool>,
    #[serde(rename = "isCompactSummary", default)]
    summary: Option<bool>,
    /// Where words come from that its CLI was not given by its user, as a report.
    #[serde(borrow, default)]
    origin: Option<&'a RawValue>,
    #[serde(borrow, default)]
    uuid: Text<'a>,
    #[serde(rename = "parentUuid", borrow, default)]
    parent: Text<'a>,
    #[serde(rename = "compactMetadata", borrow, default)]
    compacted: Option<&'a RawValue>,
    #[serde(borrow, default)]
    timestamp: Text<'a>,
    #[serde(borrow, default)]
    message: Option<&'a RawValue>,
    #[serde(borrow, default)]
    attachment: Option<&'a RawValue>,
}

/// What a compaction says of itself.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Compacted {
    trigger: Option<String>,
    pre_tokens: Option<u64>,
    preserved_messages: Option<Preserved>,
}

/// The lines it left as they were.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Preserved {
    uuids: Vec<String>,
}

#[derive(Deserialize)]
struct Message<'a> {
    #[serde(borrow, default)]
    id: Text<'a>,
    #[serde(borrow, default)]
    model: Text<'a>,
    #[serde(borrow, default)]
    content: Option<&'a RawValue>,
    #[serde(default)]
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Usage {
    #[serde(default)]
    input_tokens: Option<u64>,
    #[serde(default)]
    cache_creation_input_tokens: Option<u64>,
    #[serde(default)]
    cache_read_input_tokens: Option<u64>,
    #[serde(default)]
    output_tokens: Option<u64>,
}

#[derive(Deserialize)]
struct Part<'a> {
    #[serde(rename = "type", borrow, default)]
    kind: Text<'a>,
    #[serde(borrow, default)]
    text: Text<'a>,
    #[serde(borrow, default)]
    id: Text<'a>,
    #[serde(borrow, default)]
    name: Text<'a>,
    #[serde(borrow, default)]
    tool_use_id: Text<'a>,
    #[serde(borrow, default)]
    input: Option<&'a RawValue>,
    #[serde(borrow, default)]
    content: Option<&'a RawValue>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Input {
    file_path: Option<String>,
    path: Option<String>,
    notebook_path: Option<String>,
    command: Option<String>,
    description: Option<String>,
    skill: Option<String>,
    pattern: Option<String>,
    query: Option<String>,
    url: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Attachment<'a> {
    #[serde(rename = "type", borrow)]
    kind: Text<'a>,
    #[serde(borrow)]
    path: Text<'a>,
    #[serde(borrow)]
    filename: Text<'a>,
    #[serde(borrow)]
    files: Option<Vec<File<'a>>>,
    #[serde(borrow)]
    content: Option<&'a RawValue>,
    #[serde(borrow)]
    snippet: Text<'a>,
    #[serde(borrow)]
    text: Text<'a>,
    #[serde(borrow)]
    prompt: Option<&'a RawValue>,
    #[serde(rename = "addedLines", borrow)]
    lines: Option<&'a RawValue>,
    #[serde(rename = "addedBlocks", borrow)]
    blocks: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct File<'a> {
    #[serde(borrow, default)]
    path: Text<'a>,
    #[serde(borrow, default)]
    content: Text<'a>,
}

/// A text, or the parts of one.
fn parts(content: &RawValue) -> Vec<Part<'_>> {
    let content = content.get();
    if content.starts_with('[') {
        return serde_json::from_str(content).unwrap_or_default();
    }
    let text = serde_json::from_str::<Cow<str>>(content).ok();
    let part = |text| Part {
        kind: Some("text".into()),
        text: Some(text),
        id: None,
        name: None,
        tool_use_id: None,
        input: None,
        content: None,
    };
    text.map(part).into_iter().collect()
}

fn letters_of(text: &Text) -> usize {
    text.as_ref().map_or(0, |text| text.chars().count())
}

fn guess(count: usize) -> f64 {
    count as f64 * LETTER
}

/// A tool that was found is among the tools from there on.
fn is_tool(part: &Part) -> bool {
    part.kind.as_deref() == Some("tool_reference")
}

/// What a part takes.
fn size(part: &Part) -> f64 {
    match part.kind.as_deref() {
        Some("text") => guess(letters_of(&part.text)),
        Some("image") => PICTURE,
        Some("document") => DOCUMENT,
        _ if is_tool(part) => 0.,
        _ => guess(part.content.map_or(0, |own| own.get().len()) + letters_of(&part.text)),
    }
}

/// What a call brings and how it is called, by the tool and what it was given.
fn named(tool: &str, input: &Input) -> Vec<Named> {
    let path = input.file_path.as_ref().or(input.path.as_ref());
    let path = path.or(input.notebook_path.as_ref());
    let one = |kind, name: &str| vec![Named::new(kind, name)];
    match tool {
        "Skill" => one(Kind::Skills, input.skill.as_deref().unwrap_or("Skill")),
        "Read" | "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => match path {
            Some(path) => vec![names::file(path)],
            None => one(Kind::Files, tool),
        },
        "Grep" | "Glob" | "LSP" => one(Kind::Files, input.pattern.as_deref().unwrap_or(tool)),
        "Bash" | "PowerShell" => {
            let shell = if tool == "Bash" { "bash" } else { "powershell" };
            let title = input.description.as_deref().unwrap_or_default();
            let command = input.command.as_deref().unwrap_or_default();
            names::command(command, Some(shell), title)
        }
        _ => {
            let title = input.description.as_ref().or(input.query.as_ref());
            // The tools of a server are called with its name before theirs.
            let own = tool
                .strip_prefix("mcp__")
                .and_then(|own| own.rsplit("__").next());
            let own = own.unwrap_or(tool).replace('_', " ");
            let page = input.url.as_deref().map(page_of);
            let name = title.map(|own| own.as_ref()).or(page.as_deref());
            one(Kind::Commands, name.unwrap_or(&own))
        }
    }
}

/// Which page an address leads to, without who asks for it and what of it: there may be a key in that.
fn page_of(url: &str) -> String {
    let own = url.split_once("://").map_or(url, |(_, own)| own);
    let own = own.split(['?', '#']).next().unwrap_or(own);
    let (host, path) = own.split_once('/').unwrap_or((own, ""));
    let host = host.rsplit('@').next().unwrap_or(host);
    format!("{host}/{path}").trim_end_matches('/').to_owned()
}

/// The id of a line of a session's own messages, and when it was: what the CLI notes for itself has none, nor has one
/// that is still being written.
pub fn begins(line: &[u8]) -> Option<(Name, i64)> {
    let line: Line = serde_json::from_slice(line.strip_suffix(b"\n")?).ok()?;
    let is_own = matches!(
        line.kind.as_deref(),
        Some("user" | "assistant" | "system" | "attachment")
    );
    let id = line.uuid.as_deref().and_then(id_of);
    let id = id.filter(|_| is_own && line.aside != Some(true))?;
    Some((id, parse_date(&line.timestamp?)?))
}

/// What words begin that came from there. A command somebody gives has no origin in the record.
fn begun_by(origin: Option<&RawValue>, text: Option<&str>) -> Begins {
    #[derive(Deserialize)]
    struct Origin<'a> {
        #[serde(borrow, default)]
        kind: Text<'a>,
    }
    let origin = origin.and_then(|own| serde_json::from_str::<Origin>(own.get()).ok());
    match origin.and_then(|own| own.kind).as_deref() {
        Some("human") => Begins::Words,
        Some("peer") => Begins::Peer,
        None if text.is_some_and(|text| text.starts_with("<command-")) => Begins::Words,
        _ => Begins::Report,
    }
}

/// The folder a skill's text says at its head that it lies in.
fn skill_folder(text: &str) -> Option<&str> {
    let line = text.trim_start().lines().next()?;
    Some(line.strip_prefix("Base directory for this skill:")?.trim())
}

impl Session {
    /// Takes in a line of the record.
    pub fn line(&mut self, line: &[u8], told: &mut Told) {
        let Ok(line) = serde_json::from_slice::<Line>(line) else {
            return;
        };
        if line.aside == Some(true) {
            return;
        }
        let time = line.timestamp.as_deref().and_then(parse_date);
        let Some(time) = time else {
            return;
        };
        let message = line.message.map(RawValue::get);
        let message = message.and_then(|own| serde_json::from_str::<Message>(own).ok());
        let content = message.as_ref().and_then(|own| own.content);
        let (is_user, is_boundary) = match (line.kind.as_deref(), line.subtype.as_deref()) {
            (Some("user"), _) => (true, false),
            (Some("system"), subtype) => (false, subtype == Some("compact_boundary")),
            (Some("assistant" | "attachment"), _) => (false, false),
            _ => return,
        };
        let said = content.filter(|_| is_user).map(parts).unwrap_or_default();
        let is_result = said.iter().any(|part| part.tool_use_id.is_some());
        let asks = is_user && !is_result && line.meta != Some(true) && line.summary != Some(true);
        let id = line.uuid.as_deref().and_then(id_of);
        // The answers and the results of several calls at once hang on one another's lines.
        if id.is_some() && !is_boundary && !is_result && line.kind.as_deref() != Some("assistant") {
            self.goes_back(line.parent.as_deref(), asks, told);
        }
        let from = told.place();
        self.count += 1;
        match line.kind.as_deref() {
            Some("system") if is_boundary => self.compacted(&line, time, told),
            Some("attachment") => {
                if let Some(own) = line.attachment {
                    attached(own, time, told);
                }
            }
            Some("user") => self.user((&line, id), said, time, told),
            _ => {
                if let Some(message) = message {
                    self.assistant((message, id), time, told);
                }
            }
        }
        if asks {
            self.asks.push(self.count);
        }
        if let Some(id) = id {
            self.lines.insert(id, (self.count, (from, told.place())));
            self.last = Some(id);
        }
    }

    /// Where a line goes on from another than the last, and its user said something in between, the chat went back
    /// to there. One of its user's that goes on from none begins it anew.
    fn goes_back(&mut self, parent: Option<&str>, asks: bool, told: &mut Told) {
        let (line, place) = match parent {
            Some(parent) => {
                let parent = id_of(parent).filter(|own| Some(*own) != self.last);
                let Some((line, (_, place))) = parent.and_then(|own| self.lines.get(&own)) else {
                    return;
                };
                (*line, *place)
            }
            None if asks => (0, 0),
            None => return,
        };
        if self.asks.last().is_none_or(|last| *last <= line) {
            return;
        }
        told.goes_back(place);
        let there = told.pieces.len();
        self.calls
            .retain(|_, pieces| pieces.iter().all(|at| *at < there));
        self.lines.retain(|_, (own, _)| *own <= line);
        self.asks.retain(|own| *own <= line);
        self.answer = None;
    }

    fn compacted(&mut self, line: &Line, time: i64, told: &mut Told) {
        let own = line.compacted.map(RawValue::get);
        let own = own.and_then(|own| serde_json::from_str::<Compacted>(own).ok());
        let own = own.unwrap_or_default();
        let kept = own.preserved_messages.unwrap_or_default().uuids;
        let kept = kept.iter().filter_map(|id| id_of(id));
        let kept: Vec<Name> = kept.filter(|id| self.lines.contains_key(id)).collect();
        let stretches: Vec<Stretch> = kept.iter().map(|id| self.lines[id].1).collect();
        if own.trigger.as_deref() == Some("manual") {
            // What asked for it stands after it.
            told.turn(time, None, Begins::Compaction);
        }
        let from = own.pre_tokens.filter(|own| *own < ABSURD);
        let now = told.cut(time, from.map(|own| own as f64), &stretches);
        // The next compaction may keep them once more.
        for (id, now) in kept.iter().zip(now) {
            if let Some((_, own)) = self.lines.get_mut(id) {
                *own = now;
            }
        }
        self.answer = None;
    }

    fn user(
        &mut self,
        (line, id): (&Line, Option<Name>),
        parts: Vec<Part>,
        time: i64,
        told: &mut Told,
    ) {
        if line.summary == Some(true) {
            let size = parts.iter().map(size).sum();
            told.piece(time, Kind::Talk, "Summary", Size::Guessed(size));
            return;
        }
        let mut words = 0.;
        for part in &parts {
            let call = part.tool_use_id.as_deref();
            let Some(call) = call.and_then(|id| self.calls.get(id)) else {
                words += if call.is_none() { size(part) } else { 0. };
                continue;
            };
            let result = part.content.map(self::parts).unwrap_or_default();
            let size: f64 = result.iter().map(self::size).sum();
            for piece in call {
                told.grows(*piece, Size::Guessed(size / call.len() as f64));
            }
            let tools = result.iter().filter(|part| is_tool(part)).count();
            if tools > 0 {
                let size = Size::Guessed(tools as f64 * TOOL);
                told.piece(time, Kind::Agent, "Tools", size);
            }
        }
        if words == 0. {
            return;
        }
        let text = parts.iter().find_map(|part| part.text.as_deref());
        let meta = line.meta == Some(true);
        if let Some(folder) = text.filter(|_| meta).and_then(skill_folder) {
            let own = names::file(&format!("{folder}/SKILL.md"));
            let name = folder.rsplit(['/', '\\']).next().unwrap_or(folder);
            let path = own.path.as_deref();
            told.file(time, Kind::Skills, name, path, Size::Guessed(words));
            return;
        }
        if !meta || line.origin.is_some() {
            told.turn(time, id, begun_by(line.origin, text));
        }
        let name = if meta { "Notices" } else { "You" };
        let piece = told.piece(time, Kind::Talk, name, Size::Guessed(words));
        told.is_said(piece);
    }

    fn assistant(&mut self, (message, line): (Message, Option<Name>), time: i64, told: &mut Told) {
        // What the CLI answers by itself was asked of no model.
        if message.model.as_deref() == Some("<synthetic>") {
            return;
        }
        let id = message.id.as_deref().unwrap_or_default();
        let known = self.answer.as_ref().is_some_and(|own| *own.id == *id);
        if let Some(usage) = message.usage.as_ref().filter(|_| !known) {
            let parts = [
                usage.input_tokens,
                usage.cache_creation_input_tokens,
                usage.cache_read_input_tokens,
            ];
            let parts = parts.into_iter().flatten();
            let size = parts.fold(0, u64::saturating_add);
            if (1..ABSURD).contains(&size) {
                told.answers(line);
                let asked = told.asks();
                told.request(asked, time, size);
            }
            let thought = told.piece(time, Kind::Talk, "Thinking", Size::Counted(0.));
            self.answer = Some(Answer {
                id: id.into(),
                thought,
                wrote: 0.,
                said: 0.,
            });
        }
        let wrote = message.usage.as_ref().and_then(|own| own.output_tokens);
        let wrote = wrote.filter(|own| *own < ABSURD).unwrap_or(0) as f64;
        // Its answer is as large as was counted, whatever its letters say. All of that is one to its provider,
        // each part of which has a line of its own.
        let before = self
            .answer
            .as_ref()
            .map_or((0., 0.), |own| (own.wrote, own.said));
        let all = before.0.max(wrote);
        let mut said = before.1;
        let mut takes = |letters: usize| {
            let size = guess(letters);
            let size = if all > 0. {
                size.min((all - said).max(0.))
            } else {
                size
            };
            said += size;
            size
        };
        for part in message.content.map(parts).unwrap_or_default() {
            match part.kind.as_deref() {
                Some("tool_use") => {
                    let given = part.input.map_or("{}", RawValue::get);
                    let input: Input = serde_json::from_str(given).unwrap_or_default();
                    let own = named(part.name.as_deref().unwrap_or("Tool"), &input);
                    let each = Size::Counted(takes(given.len()) / own.len() as f64);
                    let pieces = own
                        .iter()
                        .map(|own| told.file(time, own.kind, &own.name, own.path.as_deref(), each));
                    let pieces = pieces.collect();
                    let call = part.id.as_deref().unwrap_or_default();
                    self.calls.insert(call.into(), pieces);
                }
                Some("text") => {
                    let size = Size::Counted(takes(letters_of(&part.text)));
                    told.piece(time, Kind::Talk, "Answers", size);
                }
                _ => {}
            }
        }
        if let Some(own) = &mut self.answer {
            let rest = |(wrote, said): (f64, f64)| (wrote - said).max(0.);
            (own.wrote, own.said) = (all, said);
            let thought = rest((all, said)) - rest(before);
            told.grows(own.thought, Size::Counted(thought));
        }
    }
}

/// What Claude Code added by itself.
fn attached(own: &RawValue, time: i64, told: &mut Told) {
    let Ok(own) = serde_json::from_str::<Attachment>(own.get()) else {
        return;
    };
    let counted = |text: &str| Size::Counted(tokens(text, Agent::Claude) as f64);
    let raw = |own: Option<&RawValue>| Size::Guessed(guess(own.map_or(0, |own| own.get().len())));
    let instructs = |path: &Text, text: &str, told: &mut Told| {
        let named = names::file(path.as_deref().unwrap_or("CLAUDE.md"));
        // One of a name nobody knows is still what the agent was told.
        let kind = match named.kind {
            Kind::Files => Kind::Instructions,
            kind => kind,
        };
        told.file(time, kind, &named.name, path.as_deref(), counted(text));
    };
    let content = |own: &Attachment| match own.content.map(RawValue::get) {
        Some(text) if text.starts_with('"') => serde_json::from_str(text).unwrap_or_default(),
        Some(text) if text.starts_with('{') => {
            let file: Option<File> = serde_json::from_str(text).ok();
            let text = file.and_then(|file| file.content);
            text.map(Cow::into_owned).unwrap_or_default()
        }
        _ => String::new(),
    };
    match own.kind.as_deref() {
        Some("instructions") => {
            for file in own.files.iter().flatten() {
                instructs(
                    &file.path,
                    file.content.as_deref().unwrap_or_default(),
                    told,
                );
            }
        }
        // A rule or a CLAUDE.md that came with a file it is for.
        Some("nested_memory") => instructs(&own.path, &content(&own), told),
        Some("skill_listing") => {
            told.piece(
                time,
                Kind::Skills,
                "The list of skills",
                counted(&content(&own)),
            );
        }
        Some("queued_command") => {
            let piece = told.piece(time, Kind::Talk, "Notices", raw(own.prompt));
            told.is_said(piece);
        }
        Some("edited_text_file") => {
            let name = names::file(own.filename.as_deref().unwrap_or_default());
            let size = Size::Guessed(guess(letters_of(&own.snippet)));
            told.file(time, name.kind, &name.name, name.path.as_deref(), size);
        }
        Some("deferred_tools_delta") => {
            told.piece(time, Kind::Agent, "Tools", raw(own.lines));
        }
        Some("mcp_instructions_delta") => {
            told.piece(time, Kind::Agent, "Servers", raw(own.blocks));
        }
        Some("agent_listing_delta") => {
            told.piece(time, Kind::Agent, "Sub-agents", raw(own.lines));
        }
        Some("hook_additional_context") => {
            told.piece(time, Kind::Agent, "Hooks", raw(own.content));
        }
        Some("task_reminder" | "todo_reminder") => {
            let list = own.content.map_or(0, |own| own.get().len());
            let size = Size::Guessed(list as f64 * LISTED);
            told.piece(time, Kind::Agent, "Reminders", size);
        }
        Some("plan_mode" | "critical_system_reminder") => {
            told.piece(time, Kind::Agent, "Reminders", raw(own.content));
        }
        Some("silent_turn_reminder") => {
            told.piece(
                time,
                Kind::Agent,
                "Reminders",
                Size::Guessed(guess(letters_of(&own.text))),
            );
        }
        // All else is what the CLI keeps for itself.
        _ => {}
    }
}
