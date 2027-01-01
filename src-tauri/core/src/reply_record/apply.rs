//! A reply's events applied to its message as the window applies them (`applyRunEvent` in
//! src/lib/activity.ts), rule by rule, on the events' JSON as the window receives them. Each part of
//! an event is taken as the window's schemas parse it, and one they refuse is left out, as
//! `safeParse` leaves it out there, so the message stays one the window reads
//! (`schema::message_item`). What each event did tells when the change is saved, as the window
//! saved it (`savesAtOnce`, `streamSaveDue` and `marks.quiet` there).
use super::refinements;
use crate::relay_sync::{
    json::{get, get_in, id, list_of, number, number_or, same, text, truthy},
    reply, schema,
};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// What an event did to its reply's message, which tells when the change is saved. Later kinds
/// ask more of a save, so two changes ask what the larger asks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Applied {
    /// Nothing changed.
    #[default]
    Nothing,
    /// Only how long a running call has run, or where the reply's time went so far, moved on,
    /// which nobody waits for: saved without hurry.
    Clock,
    /// What the reply streams: saved at the pace of streamed changes.
    Streamed,
    /// What a reader must not lose or must see without waiting: plans, file changes, visuals and
    /// the like, saved at once.
    AtOnce,
    /// A question for the reader, or a message the agent sent them while its reply goes on: saved
    /// at once and sent to other devices at once.
    Told,
}

/// The largest whole number JavaScript holds exactly.
const MAX_SAFE: u64 = 9_007_199_254_740_991;

/// The key of a message's answer among its blocks' keys, which name no answer.
const ANSWER: &str = "answer";

/// The block an incoming one updates (`blockKey` and `placeOf`): reasoning, a call or a progress
/// message by its id, a note by its text, and the answer for a Markdown block.
fn place_key(block: &Value) -> Option<String> {
    let name = |value: Option<&Value>| match value {
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
        None => "undefined".into(),
    };
    match text(block, "type") {
        Some("markdown") => Some(ANSWER.into()),
        Some("reasoning") => Some(format!("reasoning\n{}", name(block.get("id")))),
        Some("activity") => Some(if let Some(tool) = get(block, "tool") {
            format!("tool\n{}", name(tool.get("id")))
        } else if let Some(progress) = get(block, "progress") {
            format!("progress\n{}", name(progress.get("id")))
        } else {
            format!("note\n{}", name(block.get("text")))
        }),
        _ => None,
    }
}

/// Where each block of a message sits by its key, so that an event of a reply with thousands of
/// calls finds its block at once (`placeOf`). Blocks are only added at the end or changed in their
/// place; a message given other blocks is indexed again (`reset`).
#[derive(Default)]
pub struct Places {
    keys: HashMap<String, usize>,
    indexed: usize,
}

impl Places {
    /// Forgets where blocks were, for a message whose blocks were replaced.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Where the first block with `key` sits.
    fn find(&mut self, blocks: &[Value], key: &str) -> Option<usize> {
        if self.indexed > blocks.len() {
            self.reset();
        }
        for (index, block) in blocks.iter().enumerate().skip(self.indexed) {
            if let Some(found) = place_key(block) {
                self.keys.entry(found).or_insert(index);
            }
        }
        self.indexed = blocks.len();
        let index = *self.keys.get(key)?;
        if place_key(&blocks[index]).as_deref() == Some(key) {
            return Some(index);
        }
        // A block became another in its place, which nothing here does: index them all again.
        self.reset();
        self.find(blocks, key)
    }
}

/// The message's blocks, made a list when they are none.
fn blocks_of(message: &mut Map<String, Value>) -> &mut Vec<Value> {
    let blocks = message.entry("blocks").or_insert(Value::Null);
    if !blocks.is_array() {
        *blocks = Value::Array(Vec::new());
    }
    match blocks {
        Value::Array(list) => list,
        _ => unreachable!("blocks were made a list"),
    }
}

/// How many calls, comments, notes and reasoning blocks a reply holds: all but its answer
/// (`recordedWork`).
fn recorded_work(message: &Map<String, Value>) -> usize {
    list_of(message.get("blocks"))
        .iter()
        .filter(|block| text(block, "type") != Some("markdown"))
        .count()
}

fn revision(value: &Value) -> f64 {
    number_or(Some(value), "revision", f64::NAN)
}

/// A list holding one item, as the window's merges take what an event brings.
fn one(item: &Value) -> Value {
    Value::Array(vec![item.clone()])
}

/// Whether a tool of this name asks the user something, under any provider prefix (`asksTheUser`
/// in src/lib/notifications.ts).
pub fn asks_the_user(tool: &str) -> bool {
    let name = tool.rsplit(['.', ':', '/']).next().unwrap_or("");
    let name = name.to_lowercase();
    matches!(
        name.as_str(),
        "askuserquestion" | "request_user_input" | "request_user_input_async"
    )
}

/// Whether a reply waits for its reader (`requestsAttention` in src/lib/notifications.ts).
fn requests_attention(message: &Map<String, Value>) -> bool {
    if list_of(message.get("elicitations"))
        .iter()
        .any(|form| text(form, "status") == Some("pending"))
    {
        return true;
    }
    let questions = list_of(message.get("questions"));
    if !questions.is_empty() {
        return questions
            .iter()
            .any(|question| text(question, "status") == Some("pending"));
    }
    list_of(message.get("blocks")).iter().any(|block| {
        text(block, "type") == Some("activity")
            && get(block, "tool").is_some_and(|tool| {
                !truthy(tool.get("parentId")) && asks_the_user(text(tool, "name").unwrap_or(""))
            })
    })
}

/// What a call says of the rests of the reply's own agent: one that began, or that ended
/// (`restOf` in src/lib/persistent-mode.ts).
fn rest_of(tool: &Value) -> Option<Value> {
    if text(tool, "operation") != Some("rest") || truthy(tool.get("parentId")) {
        return None;
    }
    // Rests follow each other, so when each began in its reply orders their beginnings and ends.
    let revision = 2 * number(get(tool, "startMs")).unwrap_or(0.0) as u64;
    let mut rest = Map::new();
    match get(tool, "until") {
        Some(until) if text(tool, "status") == Some("running") => {
            rest.insert("revision".into(), revision.into());
            rest.insert("until".into(), until.clone());
            if truthy(tool.get("detail")) {
                rest.insert("upNext".into(), tool["detail"].clone());
            }
        }
        _ => {
            rest.insert("revision".into(), (revision + 1).into());
        }
    }
    Some(Value::Object(rest))
}

/// What the chat's user wrote to the sub-agents of `tool`, and what of it was read. The box let go of it, so
/// whatever becomes of it is saved at once.
fn told_of(tool: Option<&Value>) -> Vec<(Option<&str>, bool)> {
    let agents = tool.and_then(|tool| tool.get("agents"));
    let told = list_of(agents)
        .iter()
        .flat_map(|agent| list_of(agent.get("told")));
    told.map(|own| (text(own, "id"), own.get("after").is_some()))
        .collect()
}

/// The images that what the chat's user wrote to the sub-agents of `tool` carried.
fn told_images(tool: &Value) -> Vec<Value> {
    let agents = list_of(tool.get("agents")).iter();
    let told = agents.flat_map(|agent| list_of(agent.get("told")));
    told.flat_map(|told| list_of(told.get("images")))
        .cloned()
        .collect()
}

/// Whether two records of a running call differ only in how long it has run (`sameButClock`).
fn same_but_clock(before: &Value, after: &Value) -> bool {
    if text(before, "status") != Some("running") || text(after, "status") != Some("running") {
        return false;
    }
    // Sub-agent groups and hooks are not timed, and a group's record can be large.
    if matches!(text(after, "category"), Some("agent" | "hook")) {
        return false;
    }
    let still = |tool: &Value| {
        let mut tool = tool.as_object().cloned().unwrap_or_default();
        tool.insert("revision".into(), 0.into());
        tool.insert("elapsedMs".into(), 0.into());
        if let Some(Value::Object(progress)) = tool.get_mut("progress") {
            progress.insert("atElapsedMs".into(), 0.into());
        }
        Value::Object(tool)
    };
    same(&still(before), &still(after))
}

/// What an event asks of a save before the chat holds its reply's message: what the window asked
/// of one for its kind (`savesAtOnce`).
pub fn asked(event: &Value) -> Applied {
    match text(event, "kind").unwrap_or("") {
        "takeover" | "questiondraft" | "skillschanged" => Applied::Nothing,
        "question" | "elicitation" => Applied::Told,
        "progress"
            if event
                .get("interim")
                .and_then(Value::as_str)
                .is_some_and(|at| !at.is_empty()) =>
        {
            Applied::Told
        }
        "timespent" => Applied::Clock,
        "nativeworkflow" | "plan" | "proposedplan" | "visualization" | "artifact"
        | "publishedartifact" | "sentfiles" | "screen" | "filechanges" | "steering"
        | "compaction" | "usagelimit" | "goal" | "awaits" => Applied::AtOnce,
        _ => Applied::Streamed,
    }
}

/// Applies an event of a reply to its message, as the window applies it.
pub fn apply(message: &mut Map<String, Value>, places: &mut Places, event: &Value) -> Applied {
    use Applied::*;
    let assistant = text_of(message, "role") == Some("assistant");
    let run = text_of(message, "runId").map(str::to_owned);
    // What a reply recorded belongs to its own run.
    let own = |part: &Value| run.is_some() && text(part, "runId") == run.as_deref();
    // Each part of an event as the window's schemas parse it, or none where they refuse it.
    let item = |field: &str, key: &str| {
        get(event, key)
            .and_then(|part| schema::message_item(field, part))
            .filter(|part| refinements::kept(field, part))
    };
    let field = |name: &str, key: &str| {
        get(event, key)
            .and_then(|part| schema::message_field(name, part))
            .filter(|part| refinements::kept(name, part))
    };
    match text(event, "kind").unwrap_or("") {
        "backgroundwait" => {
            if !assistant {
                return Nothing;
            }
            match event
                .get("wait")
                .and_then(Value::as_u64)
                .filter(|wait| *wait > 0 && *wait <= MAX_SAFE)
            {
                Some(wait) => changed(message.insert("backgroundWait".into(), wait.into()), wait),
                None => {
                    if message.remove("backgroundWait").is_some() {
                        Streamed
                    } else {
                        Nothing
                    }
                }
            }
        }
        "awaits" => {
            let awaits = field("awaits", "awaits").filter(|_| assistant);
            later(message, awaits.as_ref(), "awaits", AtOnce)
        }
        // The reply that sent it takes its place in the conversation when it arrives, and the
        // others are what a window shows of its own.
        "takeover" | "questiondraft" | "skillschanged" => Nothing,
        "proposedplan" => {
            let Some(plan) = item("proposedPlans", "proposedPlan").filter(|_| assistant) else {
                return Nothing;
            };
            let plan = &plan;
            let merged = reply::proposed_plans(message.get("proposedPlans"), Some(&one(plan)));
            message.insert("proposedPlans".into(), merged);
            AtOnce
        }
        "elicitation" => {
            let Some(form) = item("elicitations", "elicitation").filter(|f| assistant && own(f))
            else {
                return Nothing;
            };
            let form = &form;
            let merged = reply::elicitations(message.get("elicitations"), Some(&one(form)));
            message.insert("elicitations".into(), merged);
            Told
        }
        "compaction" => {
            let Some(compaction) = item("compactions", "compaction").filter(|_| assistant) else {
                return Nothing;
            };
            let compaction = &compaction;
            let previous = list_of(message.get("compactions"))
                .iter()
                .find(|held| id(held) == id(compaction))
                .cloned();
            // A marker joins the reply's work where it began: its first arrival records how much
            // the reply held until then, unless its place came with it.
            let marker = if previous.is_some() || get(compaction, "after").is_some() {
                compaction.clone()
            } else {
                let mut marker = compaction.as_object().cloned().unwrap_or_default();
                marker.insert("after".into(), recorded_work(message).into());
                Value::Object(marker)
            };
            let merged = reply::compactions(message.get("compactions"), Some(&one(&marker)));
            message.insert("compactions".into(), merged);
            // The context a compaction emptied is unknown until the next reading of it.
            let usage = message.get("usage");
            let emptied = text(compaction, "status") == Some("complete")
                && revision(compaction) > number_or(previous.as_ref(), "revision", -1.0)
                && truthy(usage)
                && number_or(usage, "revision", 0.0)
                    <= number_or(Some(compaction), "usageRevision", 0.0);
            if emptied {
                if let Some(Value::Object(usage)) = message.get_mut("usage") {
                    usage.insert("contextInput".into(), Value::Null);
                }
            }
            AtOnce
        }
        "steering" => {
            let Some(steer) = item("steering", "steering").filter(|s| assistant && own(s)) else {
                return Nothing;
            };
            let steer = &steer;
            let held = list_of(message.get("steering")).len();
            let merged = reply::steering(message.get("steering"), Some(&one(steer)));
            let grew = list_of(Some(&merged)).len() > held;
            message.insert("steering".into(), merged);
            // Every image as the window's schema parses it, or none where it refuses one.
            let images: Vec<Value> = match event.get("images") {
                Some(Value::Array(images)) => images
                    .iter()
                    .map(|image| {
                        schema::message_item("images", image)
                            .filter(|image| refinements::kept("images", image))
                    })
                    .collect::<Option<_>>()
                    .unwrap_or_default(),
                _ => Vec::new(),
            };
            // A steer divides the reply's work where it arrived: its first arrival records how
            // much the reply held until then. One already held gets no place from what came since.
            if grew {
                let mut place = Map::new();
                place.insert("id".into(), steer.get("id").cloned().unwrap_or(Value::Null));
                place.insert("after".into(), recorded_work(message).into());
                if let Some(at) = event
                    .get("at")
                    .and_then(Value::as_str)
                    .filter(|at| !at.is_empty())
                {
                    place.insert("at".into(), at.into());
                }
                if !images.is_empty() {
                    let ids = images
                        .iter()
                        .map(|image| image.get("id").cloned().unwrap_or(Value::Null))
                        .collect();
                    place.insert("images".into(), Value::Array(ids));
                }
                // As the page parses it, or none where that refuses one.
                let about = event.get("about").filter(|about| !about.is_null());
                if let Some(about) = about.and_then(|about| schema::message_field("about", about)) {
                    place.insert("about".into(), about);
                }
                let places = reply::steering_places(
                    message.get("steeringPlaces"),
                    Some(&one(&Value::Object(place))),
                );
                message.insert("steeringPlaces".into(), places);
                if !images.is_empty() {
                    let merged = reply::images(message.get("images"), Some(&Value::Array(images)));
                    message.insert("images".into(), merged);
                }
            }
            AtOnce
        }
        "usagelimit" => latest(
            message,
            assistant,
            field("usageLimit", "usageLimit").as_ref(),
            "usageLimit",
        ),
        "goal" => latest(message, assistant, field("goal", "goal").as_ref(), "goal"),
        "rerouted" => {
            let Some(rerouted) = field("rerouted", "rerouted").filter(|_| assistant) else {
                return Nothing;
            };
            let rerouted = &rerouted;
            message.insert("rerouted".into(), rerouted.clone());
            Streamed
        }
        "timespent" => {
            let Some(spent) = field("timeSpent", "timeSpent").filter(|t| assistant && own(t))
            else {
                return Nothing;
            };
            let spent = &spent;
            let kept = reply::later_record(message.get("timeSpent"), Some(spent)).cloned();
            crate::relay_sync::json::put(message, "timeSpent", kept);
            // A running reply's reading, which nobody waits for; its last arrives with its end.
            Clock
        }
        "memory" => {
            let Some(memory) = field("memory", "memory").filter(|m| assistant && own(m)) else {
                return Nothing;
            };
            let kept = reply::later_record(message.get("memory"), Some(&memory)).cloned();
            crate::relay_sync::json::put(message, "memory", kept);
            Streamed
        }
        "reasoning" => {
            if !assistant {
                return Nothing;
            }
            let mut block = Map::new();
            block.insert("type".into(), "reasoning".into());
            for key in ["id", "revision", "text", "truncated"] {
                if let Some(value) = event.get(key) {
                    block.insert(key.into(), value.clone());
                }
            }
            let Some(block) = schema::message_item("blocks", &Value::Object(block))
                .filter(|block| refinements::kept("blocks", block))
            else {
                return Nothing;
            };
            let key = place_key(&block).unwrap_or_default();
            let blocks = blocks_of(message);
            match places.find(blocks, &key) {
                None => {
                    blocks.push(block);
                    Streamed
                }
                Some(index) => {
                    let held = &blocks[index];
                    if text(held, "type") == Some("reasoning") && revision(&block) > revision(held)
                    {
                        blocks[index] = block;
                        Streamed
                    } else {
                        Nothing
                    }
                }
            }
        }
        "accountusage" => {
            let Some(usage) = field("accountUsage", "accountUsage").filter(|u| assistant && own(u))
            else {
                return Nothing;
            };
            let usage = &usage;
            let kept = reply::account_usage(message.get("accountUsage"), Some(usage)).cloned();
            crate::relay_sync::json::put(message, "accountUsage", kept);
            Streamed
        }
        "filechanges" => {
            let Some(changes) = field("fileChanges", "fileChanges").filter(|_| assistant) else {
                return Nothing;
            };
            let changes = &changes;
            let kept = reply::at_least(message.get("fileChanges"), Some(changes)).cloned();
            crate::relay_sync::json::put(message, "fileChanges", kept);
            AtOnce
        }
        "question" => {
            let Some(question) = item("questions", "question").filter(|_| assistant) else {
                return Nothing;
            };
            let question = &question;
            let merged = reply::questions(message.get("questions"), Some(&one(question)));
            message.insert("questions".into(), merged);
            Told
        }
        "visualization" => {
            let Some(visual) = item("visualizations", "visualization").filter(|_| assistant) else {
                return Nothing;
            };
            let visual = &visual;
            let merged = reply::visualizations(message.get("visualizations"), Some(&one(visual)));
            message.insert("visualizations".into(), merged);
            AtOnce
        }
        "artifact" => {
            let Some(artifact) = item("artifacts", "artifact").filter(|_| assistant) else {
                return Nothing;
            };
            let artifact = &artifact;
            let merged = reply::artifact_records(message.get("artifacts"), Some(&one(artifact)));
            message.insert("artifacts".into(), merged);
            AtOnce
        }
        "publishedartifact" => {
            let Some(page) = item("publishedArtifacts", "publishedArtifact").filter(|_| assistant)
            else {
                return Nothing;
            };
            let page = &page;
            let merged =
                reply::published_artifacts(message.get("publishedArtifacts"), Some(&one(page)));
            message.insert("publishedArtifacts".into(), merged);
            AtOnce
        }
        "sentfiles" => {
            // Files belong to the reply's own run on the computer that kept them.
            let Some(group) = item("laterSentFiles", "sentFiles").filter(|g| assistant && own(g))
            else {
                return Nothing;
            };
            let group = &group;
            reply::place_sent_files(message, group);
            AtOnce
        }
        "screen" => {
            let Some(card) = item("screens", "screen").filter(|_| assistant) else {
                return Nothing;
            };
            let card = &card;
            let merged = reply::screen_cards(message.get("screens"), Some(&one(card)));
            message.insert("screens".into(), merged);
            AtOnce
        }
        "nativeworkflow" => later(
            message,
            field("nativeWorkflows", "nativeWorkflows").as_ref(),
            "nativeWorkflows",
            AtOnce,
        ),
        "plan" => later(message, field("plan", "plan").as_ref(), "plan", AtOnce),
        "workflow" => later(
            message,
            field("workflow", "workflow").as_ref(),
            "workflow",
            Streamed,
        ),
        "tool" => {
            let Some(raw) = get(event, "tool") else {
                return Nothing;
            };
            let mut block = Map::new();
            block.insert("type".into(), "activity".into());
            block.insert(
                "text".into(),
                raw.get("name").cloned().unwrap_or(Value::Null),
            );
            block.insert("tool".into(), raw.clone());
            block.insert("order".into(), 0.into());
            // The call as the window's schema parses it, in the block it makes.
            let Some(Value::Object(mut block)) =
                schema::message_item("blocks", &Value::Object(block))
            else {
                return Nothing;
            };
            let Some(tool) = block.get("tool").cloned() else {
                return Nothing;
            };
            let tool = &tool;
            let name = tool.get("name").cloned().unwrap_or(Value::Null);
            // Only a question tool can start asking, so other calls skip reading every block of a
            // reply that may hold thousands.
            let question_tool =
                !truthy(tool.get("parentId")) && asks_the_user(text(tool, "name").unwrap_or(""));
            let had_question = question_tool && requests_attention(message);
            let rest = (assistant && text_of(message, "status") == Some("running"))
                .then(|| rest_of(tool))
                .flatten();
            if let Some(rest) = rest {
                let kept = reply::at_least(Some(&rest), message.get("resting")).cloned();
                crate::relay_sync::json::put(message, "resting", kept);
            }
            // The images its user showed a sub-agent are the reply's, as those of a steer are: whatever
            // keeps, sends on or exports a chat's images looks there.
            let shown = told_images(tool);
            if !shown.is_empty() {
                let held = message.get("images");
                let merged = reply::images(held, Some(&Value::Array(shown)));
                if list_of(Some(&merged)).len() > list_of(held).len() {
                    message.insert("images".into(), merged);
                }
            }
            let key = format!("tool\n{}", text(tool, "id").unwrap_or("undefined"));
            let blocks = blocks_of(message);
            let applied = match places.find(blocks, &key) {
                Some(index) => {
                    let held = &mut blocks[index];
                    if revision(tool) > number_or(get(held, "tool"), "revision", -1.0) {
                        let clock =
                            get(held, "tool").is_some_and(|before| same_but_clock(before, tool));
                        let told = told_of(get(held, "tool")) != told_of(Some(tool));
                        if let Value::Object(held) = held {
                            held.insert("tool".into(), tool.clone());
                            held.insert("text".into(), name);
                        }
                        match (told, clock) {
                            (true, _) => AtOnce,
                            (false, true) => Clock,
                            (false, false) => Streamed,
                        }
                    } else {
                        Nothing
                    }
                }
                None => {
                    block.insert("order".into(), blocks.len().into());
                    blocks.push(Value::Object(block));
                    Streamed
                }
            };
            if question_tool && !had_question && requests_attention(message) {
                Told
            } else {
                applied
            }
        }
        "progress" => {
            let (Some(id), Some(revision), Some(said)) = (
                event.get("id").and_then(Value::as_str),
                event.get("revision").and_then(Value::as_u64),
                event.get("text").and_then(Value::as_str),
            ) else {
                return Nothing;
            };
            let interim = event.get("interim").and_then(Value::as_str);
            if let (true, Some(at)) = (assistant, interim) {
                let mut sent = Map::new();
                sent.insert("id".into(), id.into());
                if !at.is_empty() {
                    sent.insert("at".into(), at.into());
                }
                let merged =
                    reply::interim(message.get("interim"), Some(&one(&Value::Object(sent))));
                message.insert("interim".into(), merged);
            }
            let mut progress = Map::new();
            progress.insert("id".into(), id.into());
            progress.insert("revision".into(), revision.into());
            let key = format!("progress\n{id}");
            let blocks = blocks_of(message);
            let applied = match places.find(blocks, &key) {
                Some(index) => {
                    let held = &mut blocks[index];
                    if revision as f64 > number_or(get(held, "progress"), "revision", -1.0) {
                        if let Value::Object(held) = held {
                            held.insert("text".into(), said.into());
                            held.insert("progress".into(), Value::Object(progress));
                        }
                        Streamed
                    } else {
                        Nothing
                    }
                }
                None => {
                    let mut block = Map::new();
                    block.insert("type".into(), "activity".into());
                    block.insert("text".into(), said.into());
                    block.insert("progress".into(), Value::Object(progress));
                    block.insert("order".into(), blocks.len().into());
                    blocks.push(Value::Object(block));
                    Streamed
                }
            };
            // A message the agent sent the user while its reply goes on.
            if interim.is_some_and(|at| !at.is_empty()) {
                Told
            } else {
                applied
            }
        }
        "text" => {
            // The reply's answer, which each event replaces. An empty one starts it again: the
            // reply went on in another turn, so the text the turn before ended with shows as the
            // comment the reply's work holds it as.
            let said = event.get("text").and_then(Value::as_str).unwrap_or("");
            let blocks = blocks_of(message);
            match places.find(blocks, ANSWER) {
                Some(index) => {
                    if blocks[index].get("text").and_then(Value::as_str) == Some(said) {
                        Nothing
                    } else {
                        if let Value::Object(block) = &mut blocks[index] {
                            block.insert("text".into(), said.into());
                        }
                        Streamed
                    }
                }
                None if said.is_empty() => Nothing,
                None => {
                    let mut block = Map::new();
                    block.insert("type".into(), "markdown".into());
                    block.insert("text".into(), said.into());
                    blocks.push(Value::Object(block));
                    Streamed
                }
            }
        }
        "activity" => {
            let said = event.get("text").and_then(Value::as_str).unwrap_or("");
            let blocks = blocks_of(message);
            if places.find(blocks, &format!("note\n{said}")).is_some() {
                return Nothing;
            }
            let mut block = Map::new();
            block.insert("type".into(), "activity".into());
            block.insert("text".into(), said.into());
            block.insert("order".into(), blocks.len().into());
            blocks.push(Value::Object(block));
            Streamed
        }
        "usage" => {
            if let Some(held) = number(get_in(message.get("usage"), "revision")) {
                if number_or(Some(event), "revision", -1.0) <= held {
                    return Nothing;
                }
            }
            let mut usage = event.as_object().cloned().unwrap_or_default();
            for key in ["kind", "text", "tool", "id", "revision"] {
                usage.remove(key);
            }
            if let Some(revision) = get(event, "revision") {
                usage.insert("revision".into(), revision.clone());
            }
            let usage = Value::Object(usage);
            if schema::message_field_problem("usage", &usage).is_some() {
                return Nothing;
            }
            message.insert("usage".into(), usage);
            Streamed
        }
        "error" => match event.get("text") {
            Some(error) => {
                message.insert("error".into(), error.clone());
                Streamed
            }
            None => changed(message.remove("error"), Value::Null),
        },
        _ => Nothing,
    }
}

fn text_of<'a>(message: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    message.get(key).and_then(Value::as_str)
}

/// Whether setting a field changed it: the value it held before, and the one it holds now.
fn changed(before: Option<Value>, now: impl Into<Value>) -> Applied {
    if before.is_some_and(|before| same(&before, &now.into())) {
        Applied::Nothing
    } else {
        Applied::Streamed
    }
}

/// A record kept at its later revision, either copy when both hold one (`latestUsageLimit` and
/// `latestGoal`), saved at once.
fn latest(
    message: &mut Map<String, Value>,
    assistant: bool,
    incoming: Option<&Value>,
    key: &str,
) -> Applied {
    let Some(incoming) = incoming.filter(|_| assistant) else {
        return Applied::Nothing;
    };
    let kept = reply::later_record(message.get(key), Some(incoming)).cloned();
    crate::relay_sync::json::put(message, key, kept);
    Applied::AtOnce
}

/// A record replaced only by a later revision of it, as a reply's plan and workflows are.
fn later(
    message: &mut Map<String, Value>,
    incoming: Option<&Value>,
    key: &str,
    applied: Applied,
) -> Applied {
    let Some(incoming) = incoming else {
        return Applied::Nothing;
    };
    if revision(incoming) > number_or(message.get(key), "revision", -1.0) {
        message.insert(key.into(), incoming.clone());
        applied
    } else {
        Applied::Nothing
    }
}

/// The reply's end recorded in its message, as the window recorded it when its reply answered: its
/// status, the error it failed with, how long it ran, which its account's reading tells where it
/// took one, and nothing left of what it waited for or of a rest.
pub fn end(message: &mut Map<String, Value>, end: &Result<String, String>, elapsed_ms: u64) {
    match end {
        Ok(status) => {
            message.insert("status".into(), status.as_str().into());
        }
        Err(error) => {
            message.insert("status".into(), "error".into());
            message.insert("error".into(), error.as_str().into());
        }
    }
    let duration = get_in(message.get("accountUsage"), "runDurationMs")
        .cloned()
        .unwrap_or_else(|| elapsed_ms.min(MAX_SAFE).into());
    message.insert("durationMs".into(), duration);
    message.remove("backgroundWait");
    message.remove("awaits");
    message.remove("resting");
}
