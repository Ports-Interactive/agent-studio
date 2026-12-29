//! What a thread of Codex held, by the record it keeps of it (`sessions/…/rollout-<when>-<id>.jsonl`): what
//! went to its model as it did, and beside it what each script ran and what each request took. That it says
//! once the answer to the request is there, whose own calls and words were in none yet.
use super::{
    claude::ABSURD,
    held::{Asked, Begins, Kind, Size, Told},
    id_of,
    names::{self, Named},
};
use crate::{
    context_files::{kinds::Agent, tokens::tokens},
    workflows::js::parse_date,
};
use serde::Deserialize;
use serde_json::{value::RawValue, Value};
use std::{borrow::Cow, collections::HashMap};

/// What a letter takes, by which Codex's models have 3.5 of them to a token.
const LETTER: f64 = 0.288;
/// What a picture takes.
const PICTURE: f64 = 1_600.;
/// How far apart the times of a copied thread's items are from those of their copies at least.
const COPIED: i64 = 5_000;

#[derive(Default)]
pub struct Thread {
    calls: HashMap<Box<str>, Call>,
    /// The call that runs, whose commands are told of before its result comes. They name it only where it is
    /// one of the agent's own tools, and not a script.
    runs: Option<Box<str>>,
    /// The agent's own prompt as its beginning names it, which goes with every request, whether its context has yet to be
    /// told of it, and the piece that tells of the last one there was, with what that takes.
    prompt: Option<f64>,
    untold: bool,
    prompted: Option<(usize, f64)>,
    /// What there was as its model was asked, from its first word or call on until the request is counted, and
    /// what it said and called since, each with what its letters take.
    asked: Option<Asked>,
    wrote: Vec<(usize, f64)>,
    /// The tokens of the whole thread by the last count, which comes more than once.
    counted: u64,
    /// A summary nobody can read, until a request says what it takes.
    summary: Option<usize>,
    /// When the last item of a copied thread really was, and when its copy was written: all of them are at once, and not
    /// each says when it was.
    copied: Option<(i64, i64)>,
}

/// The pieces a call became, one for each file of what an agent is told that it read, and what it ran.
#[derive(Default)]
struct Call {
    pieces: Vec<usize>,
    ran: Vec<Named>,
}

type Text<'a> = Option<Cow<'a, str>>;

#[derive(Deserialize)]
struct Line<'a> {
    #[serde(rename = "type", borrow, default)]
    kind: Text<'a>,
    #[serde(borrow, default)]
    timestamp: Text<'a>,
    #[serde(borrow, default)]
    payload: Option<&'a RawValue>,
}

/// Something of what goes to the model.
#[derive(Deserialize)]
struct Item<'a> {
    #[serde(rename = "type", borrow, default)]
    kind: Text<'a>,
    #[serde(borrow, default)]
    role: Text<'a>,
    #[serde(borrow, default)]
    name: Text<'a>,
    #[serde(borrow, default)]
    call_id: Text<'a>,
    #[serde(borrow, default)]
    content: Option<&'a RawValue>,
    #[serde(borrow, default)]
    input: Option<&'a RawValue>,
    #[serde(borrow, default)]
    arguments: Option<&'a RawValue>,
    #[serde(borrow, default)]
    output: Option<&'a RawValue>,
    #[serde(borrow, default)]
    tools: Option<&'a RawValue>,
    #[serde(rename = "internal_chat_message_metadata_passthrough", default)]
    about: Option<About>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct About {
    /// What each part of a message is, and when the item came first: a copied thread has its own times
    /// beside it.
    content_item_kinds: Option<Vec<String>>,
    create_time: Option<f64>,
}

#[derive(Deserialize)]
struct Part<'a> {
    #[serde(rename = "type", borrow, default)]
    kind: Text<'a>,
    #[serde(borrow, default)]
    text: Text<'a>,
}

#[derive(Deserialize)]
struct Counts {
    info: Option<Info>,
}

#[derive(Deserialize)]
struct Info {
    total_token_usage: Usage,
    last_token_usage: Usage,
    #[serde(default)]
    model_context_window: Option<u64>,
}

#[derive(Deserialize)]
struct Usage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    reasoning_output_tokens: u64,
    #[serde(default)]
    total_tokens: u64,
}

fn guess(count: usize) -> f64 {
    count as f64 * LETTER
}

fn raw(own: Option<&RawValue>) -> usize {
    own.map_or(0, |own| own.get().len())
}

/// What a part of a result or of a message takes: its text, or its picture.
fn size(part: &Part) -> f64 {
    match part.kind.as_deref() {
        Some("input_image" | "image") => PICTURE,
        _ => guess(part.text.as_ref().map_or(0, |text| text.chars().count())),
    }
}

/// What a result takes: its text, or its parts.
fn result(own: &RawValue) -> f64 {
    let text = own.get();
    if !text.starts_with('[') {
        return guess(text.len());
    }
    let parts: Vec<Part> = serde_json::from_str(text).unwrap_or_default();
    parts.iter().map(size).sum()
}

/// What a part of a message is, by what Codex says of it, or by how it begins where a record of before
/// says nothing.
fn told_as(role: &str, says: Option<&str>, text: &str) -> (Kind, &'static str) {
    let begins = text.trim_start();
    // Whoever says what it is means it: a message may begin as any of these.
    let is = |names: &[&str]| says.is_none() && names.iter().any(|name| begins.starts_with(name));
    let has = |word: &str| says.is_some_and(|says| says.contains(word));
    if has("agents_md")
        || is(&[
            "# AGENTS.md",
            "<user_instructions>",
            "Automatically loaded project instructions",
        ])
    {
        return (Kind::Instructions, "AGENTS.md");
    }
    if has("skills.") || is(&["<skills_instructions>", "## Skills"]) {
        return (Kind::Skills, "The list of skills");
    }
    if has("memories.") || is(&["## Memory"]) {
        return (Kind::Memory, "The list of memories");
    }
    if has("base_instructions") {
        return (Kind::Agent, "System prompt");
    }
    if has("hooks.") {
        return (Kind::Agent, "Hooks");
    }
    match role {
        "user" if !has("environment") && !is(&["<environment_context>"]) => (Kind::Talk, "You"),
        "assistant" => (Kind::Talk, "Answers"),
        _ => (Kind::Agent, "Reminders"),
    }
}

impl Thread {
    /// Takes in a line of the record.
    pub fn line(&mut self, line: &[u8], told: &mut Told) {
        let Ok(line) = serde_json::from_slice::<Line>(line) else {
            return;
        };
        let time = line.timestamp.as_deref().and_then(parse_date);
        let (Some(time), Some(own)) = (time, line.payload) else {
            return;
        };
        match line.kind.as_deref() {
            Some("session_meta") => {
                let own: Value = serde_json::from_str(own.get()).unwrap_or_default();
                let prompt = own["base_instructions"]["text"].as_str();
                let prompt = prompt.map(|text| tokens(text, Agent::Codex) as f64);
                // A thread that goes on from another's has the same, which was told by now.
                if self.prompt != prompt {
                    self.untold = prompt.is_some();
                    self.prompt = prompt;
                }
            }
            Some("response_item") => self.item(own, time, true, told),
            Some("compacted") => self.compacted(own, time, told),
            Some("event_msg") => self.event(own, time, told),
            _ => {}
        }
    }

    /// Its model was asked, with all there is by now: what it says comes after that.
    fn asks(&mut self, time: i64, told: &mut Told) {
        if self.asked.is_some() {
            return;
        }
        if let Some(prompt) = self.prompt.filter(|_| std::mem::take(&mut self.untold)) {
            // It takes the place of the one there was.
            if let Some((piece, size)) = self.prompted {
                told.grows(piece, Size::Counted(-size));
            }
            let size = Size::Counted(prompt);
            let piece = told.piece(time, Kind::Agent, "System prompt", size);
            self.prompted = Some((piece, prompt));
        }
        self.asked = Some(told.asks());
    }

    /// When something of a copied thread was that is written at `time` and does not say it, by what was copied before it.
    fn within_copy(&self, time: i64) -> Option<i64> {
        let (came, written) = self.copied?;
        (time.saturating_sub(written) < COPIED).then_some(came)
    }

    /// Takes in what goes to the model, or, where it is not `new`, lies there since a compaction.
    fn item(&mut self, own: &RawValue, time: i64, new: bool, told: &mut Told) {
        let Ok(item) = serde_json::from_str::<Item>(own.get()) else {
            return;
        };
        let about = item.about.as_ref();
        let came = about.and_then(|own| own.create_time);
        let came = came.map(|seconds| (seconds * 1000.) as i64);
        let came = came.filter(|came| (0..=time).contains(came));
        if new {
            self.copied = match came {
                Some(came) if time - came > COPIED => Some((came, time)),
                Some(_) => None,
                None => self.within_copy(time).map(|came| (came, time)),
            };
        }
        let time = came.or(self.within_copy(time)).unwrap_or(time);
        let kind = item.kind.as_deref().unwrap_or_default();
        let is_said = kind == "message" && item.role.as_deref() == Some("assistant");
        if new && (is_said || kind == "reasoning" || kind.ends_with("_call")) {
            self.asks(time, told);
        }
        match item.kind.as_deref() {
            Some("additional_tools") => {
                let size = Size::Guessed(raw(item.tools) as f64 / 4.);
                told.piece(time, Kind::Agent, "Tools", size);
            }
            Some("message") => {
                let role = item.role.as_deref().unwrap_or_default();
                let parts = item.content.map(RawValue::get);
                let parts = parts.and_then(|own| serde_json::from_str::<Vec<Part>>(own).ok());
                let kinds = item
                    .about
                    .as_ref()
                    .and_then(|own| own.content_item_kinds.as_ref());
                for (at, part) in parts.unwrap_or_default().iter().enumerate() {
                    let text = part.text.as_deref().unwrap_or_default();
                    let says = kinds.and_then(|kinds| kinds.get(at)).map(String::as_str);
                    let (kind, name) = told_as(role, says, text);
                    // This tells of it.
                    self.untold &= name != "System prompt";
                    let by_letters = self::size(part);
                    let size = match kind {
                        Kind::Talk => Size::Guessed(by_letters),
                        _ => Size::Counted(tokens(text, Agent::Codex) as f64),
                    };
                    let path = (kind == Kind::Instructions).then_some(name);
                    let piece = told.file(time, kind, name, path, size);
                    if let (Size::Counted(size), "System prompt") = (size, name) {
                        self.prompted = Some((piece, size));
                    }
                    if new && is_said {
                        self.wrote.push((piece, by_letters));
                    }
                    if kind == Kind::Talk && role == "user" {
                        told.is_said(piece);
                    }
                }
            }
            Some(
                "function_call" | "custom_tool_call" | "local_shell_call" | "tool_search_call",
            ) => {
                let given = raw(item.input) + raw(item.arguments);
                let name = item.name.as_deref().unwrap_or("Command").replace('_', " ");
                let given = guess(given);
                let piece = told.piece(time, Kind::Commands, &name, Size::Guessed(given));
                // One that lay there since a compaction was written long ago.
                if new {
                    self.wrote.push((piece, given));
                }
                let id: Box<str> = item.call_id.as_deref().unwrap_or_default().into();
                let call = Call {
                    pieces: vec![piece],
                    ran: Vec::new(),
                };
                self.runs = Some(id.clone());
                self.calls.insert(id, call);
            }
            Some(kind) if kind.ends_with("_output") => {
                let id = item.call_id.as_deref().unwrap_or_default();
                if let (Some(call), Some(output)) = (self.calls.get(id), item.output) {
                    let each = result(output) / call.pieces.len() as f64;
                    for piece in &call.pieces {
                        told.grows(*piece, Size::Guessed(each));
                    }
                }
                self.runs = self.runs.take().filter(|runs| **runs != *id);
            }
            Some("compaction" | "compaction_summary" | "context_compaction") => {
                let piece = told.piece(time, Kind::Talk, "Summary", Size::Counted(0.));
                self.summary = Some(piece);
            }
            _ => {}
        }
    }

    /// Takes in a compaction: what is there from here on stands in its line.
    fn compacted(&mut self, own: &RawValue, time: i64, told: &mut Told) {
        #[derive(Deserialize)]
        struct Compacted<'a> {
            #[serde(borrow, default)]
            message: Text<'a>,
            #[serde(borrow, default)]
            replacement_history: Option<Vec<&'a RawValue>>,
            /// What the request took that made the summary.
            #[serde(default)]
            latest_token_usage_record: Option<Last>,
        }
        #[derive(Deserialize)]
        struct Last {
            usage: Usage,
        }
        let own = serde_json::from_str::<Compacted>(own.get()).ok();
        let last = own
            .as_ref()
            .and_then(|own| own.latest_token_usage_record.as_ref());
        let from = last.map(|own| own.usage.input_tokens);
        let from = from.filter(|own| (1..ABSURD).contains(own));
        told.cut(time, from.map(|own| own as f64), &[]);
        // The agent's prompt goes with every request, whatever was compacted.
        self.untold = self.prompt.is_some();
        (self.runs, self.asked, self.summary) = (None, None, None);
        self.wrote.clear();
        let Some(own) = own else {
            return;
        };
        for item in own.replacement_history.into_iter().flatten() {
            let from = told.pieces.len();
            self.item(item, time, false, told);
            // What its user said before is there from the beginning.
            for piece in &mut told.pieces[from..] {
                (piece.said, piece.time) = (false, time);
            }
        }
        if let Some(text) = own.message.filter(|text| !text.is_empty()) {
            let size = Size::Guessed(guess(text.chars().count()));
            told.piece(time, Kind::Talk, "Summary", size);
        }
    }

    fn event(&mut self, own: &RawValue, time: i64, told: &mut Told) {
        #[derive(Deserialize)]
        struct Event<'a> {
            #[serde(rename = "type", borrow, default)]
            kind: Text<'a>,
            #[serde(borrow, default)]
            item: Option<&'a RawValue>,
        }
        let Ok(event) = serde_json::from_str::<Event>(own.get()) else {
            return;
        };
        match event.kind.as_deref() {
            Some("task_started") => {
                #[derive(Default, Deserialize)]
                #[serde(default)]
                struct Started {
                    turn_id: Option<String>,
                    /// In seconds since 1970, also where the turn was copied since.
                    started_at: Option<f64>,
                }
                let own: Started = serde_json::from_str(own.get()).unwrap_or_default();
                if let Some(began) = own.started_at.map(|seconds| (seconds * 1000.) as i64) {
                    let is_copy = began >= 0 && time.saturating_sub(began) > COPIED;
                    self.copied = is_copy.then_some((began, time));
                }
                // What it asked before that nobody counted, as where its user stopped it.
                self.asked = None;
                self.wrote.clear();
                // Of a copy only the second is known, of which it was some time.
                let time = self.within_copy(time).map_or(time, |began| began + 999);
                let name = own.turn_id.as_deref().and_then(id_of);
                told.turn(time, name, Begins::Turn);
            }
            Some("token_count") => {
                let counts = serde_json::from_str::<Counts>(own.get());
                let Some(info) = counts.ok().and_then(|own| own.info) else {
                    return;
                };
                told.window = info.model_context_window.or(told.window);
                let (last, all) = (info.last_token_usage, info.total_token_usage.total_tokens);
                if all == self.counted || !(1..ABSURD).contains(&last.input_tokens) {
                    return;
                }
                self.counted = all;
                let time = self.within_copy(time).unwrap_or(time);
                self.asks(time, told);
                let Some(mut asked) = self.asked.take() else {
                    return;
                };
                if let Some(summary) = self.summary.take() {
                    let size = told.beside(&asked, last.input_tokens).unwrap_or(0.);
                    told.sizes(summary, size, &mut asked);
                }
                told.request(asked, time, last.input_tokens);
                // What it said and called is as large as was counted, each as large a part of that as its letters say.
                let thought = last.reasoning_output_tokens.min(ABSURD) as f64;
                let said = (last.output_tokens.min(ABSURD) as f64 - thought).max(0.);
                let wrote = std::mem::take(&mut self.wrote);
                let all: f64 = wrote.iter().map(|(_, size)| size).sum();
                for (piece, size) in wrote.into_iter().filter(|_| said > 0. && all > 0.) {
                    told.was(piece, said * size / all);
                }
                told.piece(time, Kind::Talk, "Thinking", Size::Counted(thought));
            }
            Some("item_completed") => {
                let item = event.item.map(RawValue::get);
                let item = item.and_then(|own| serde_json::from_str::<Value>(own).ok());
                let Some(item) = item else { return };
                // One of the agent's tools goes by its call, and what a script runs by none.
                let own = item["id"].as_str().and_then(|id| self.calls.get_mut(id));
                let call = match (own, &self.runs) {
                    (Some(own), _) => Some(own),
                    (None, Some(runs)) => self.calls.get_mut(runs),
                    (None, None) => None,
                };
                if let Some(call) = call {
                    call.runs(ran_by(&item), told);
                }
            }
            _ => {}
        }
    }
}

impl Call {
    /// Has it go by all it ran: each file of what an agent is told by itself where it did nothing else, and by the
    /// first of them otherwise, as a command once any was one.
    fn runs(&mut self, more: Vec<Named>, told: &mut Told) {
        for own in more {
            if !self.ran.contains(&own) {
                self.ran.push(own);
            }
        }
        let Some(first) = self.ran.first() else {
            return;
        };
        let is = |kind: Kind| self.ran.iter().any(|own| own.kind == kind);
        let plain = [Kind::Commands, Kind::Files]
            .into_iter()
            .find(|kind| is(*kind));
        if let Some(kind) = plain {
            self.pieces.truncate(1);
            let path = first.path.as_deref().filter(|_| kind == first.kind);
            told.becomes(self.pieces[0], kind, &first.name, path);
            return;
        }
        for (at, own) in self.ran.iter().enumerate() {
            let path = own.path.as_deref();
            match self.pieces.get(at) {
                Some(piece) => told.becomes(*piece, own.kind, &own.name, path),
                None => {
                    let time = told.pieces[self.pieces[0]].time;
                    let piece = told.file(time, own.kind, &own.name, path, Size::Guessed(0.));
                    self.pieces.push(piece);
                }
            }
        }
    }
}

/// What a completed item of a turn did, by what it opened or ran.
fn ran_by(item: &Value) -> Vec<Named> {
    match item["type"].as_str() {
        Some("CommandExecution") => {
            let command = &item["command"];
            let last = command.as_array().and_then(|own| own.last());
            let text = last.unwrap_or(command).as_str().unwrap_or_default();
            let first = command[0].as_str().unwrap_or_default().to_lowercase();
            let shell = first.contains("powershell").then_some("powershell");
            names::command(text, shell, "")
        }
        Some("FileChange") => {
            let files = item["changes"].as_object().into_iter().flatten();
            files.map(|(path, _)| names::file(path)).collect()
        }
        Some("McpToolCall" | "DynamicToolCall") => {
            let name = item["tool"].as_str().unwrap_or("Tool").replace('_', " ");
            vec![Named::new(Kind::Commands, name)]
        }
        _ => Vec::new(),
    }
}
