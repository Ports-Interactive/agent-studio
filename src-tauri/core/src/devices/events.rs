//! The events a relay request carries of the reply that answers it, for the device that asked to
//! follow: each thing the reply reported where it first came, at its latest report, by the rules
//! the window keeps them by (`retainRunEvent` in src/lib/activity.ts), which a window still follows
//! with an app that does not answer other devices itself. Change both together:
//! `differential_tests.rs` compares them.
//!
//! An update sends every event the request keeps, so it keeps a window of the newest of those that
//! grow with a reply (calls, progress, notes, reasoning and visuals). Every event still reaches the
//! other devices with the chat, which the app records and syncs, and nothing a reply records is
//! limited by this window.
use crate::relay_sync::{
    json::{get, get_in, list, number, number_or, text, truthy},
    reply, schema,
};
use crate::reply_record::{apply::asks_the_user, refinements};
use serde_json::{json, Map, Value};

/// Besides reasoning and what is always kept, how many events a request keeps.
const EVENTS: usize = 336;
/// Of those, how many calls, progress comments and notes.
const CALLS: usize = 160;
const PROGRESS: usize = 64;
const NOTES: usize = 30;
const REASONING: usize = 64;
/// Visuals can be large.
const VISUALS: usize = 12;
/// How many finished calls make way at once for a new one, so that the device following applies its
/// shifted events again only now and then.
const ROOM: usize = 64;

fn kind(event: &Value) -> &str {
    text(event, "kind").unwrap_or("")
}

fn count(events: &[Value], of: &str) -> usize {
    events.iter().filter(|event| kind(event) == of).count()
}

/// `value?.revision ?? fallback`.
fn revision(value: Option<&Value>, fallback: f64) -> f64 {
    number_or(value, "revision", fallback)
}

/// The part of an event the window keeps in the message's field `field`, as its schemas parse it.
fn field(event: &Value, key: &str, field: &str) -> Option<Value> {
    get(event, key)
        .and_then(|part| schema::message_field(field, part))
        .filter(|part| refinements::kept(field, part))
}

/// The same for an item of the message's list `list`.
fn item(event: &Value, key: &str, list: &str) -> Option<Value> {
    get(event, key)
        .and_then(|part| schema::message_item(list, part))
        .filter(|part| refinements::kept(list, part))
}

/// An event holding `part` alone.
fn holding(kind: &str, key: &str, part: Value) -> Value {
    let mut event = Map::new();
    event.insert("kind".into(), kind.into());
    event.insert(key.into(), part);
    Value::Object(event)
}

fn first(events: &[Value], of: &str) -> Option<usize> {
    events.iter().position(|event| kind(event) == of)
}

/// Where the event that holds the thing `part` names is.
fn place(events: &[Value], of: &str, key: &str, part: &Value) -> Option<usize> {
    let named = get(part, "id");
    events
        .iter()
        .position(|event| kind(event) == of && get_in(get(event, key), "id") == named)
}

/// Whether the reader is waited for, so the device that asked hears of the event at once.
pub fn awaits_answer(event: &Value) -> bool {
    match kind(event) {
        "question" | "elicitation" => true,
        "tool" => get(event, "tool").is_some_and(|tool| {
            !truthy(tool.get("parentId")) && asks_the_user(text(tool, "name").unwrap_or(""))
        }),
        _ => false,
    }
}

/// Takes an event of the reply among those the request carries.
pub fn retain(events: &mut Vec<Value>, event: &Value) {
    // Each of these is kept at its latest report, the first one wherever it came.
    let latest = |events: &mut Vec<Value>, of: &str, key: &str, list: &str, most: usize| {
        let Some(part) = item(event, key, list) else {
            return;
        };
        match place(events, of, key, &part) {
            Some(index) => {
                if revision(Some(&part), f64::NAN) > revision(get(&events[index], key), -1.0) {
                    events[index] = event.clone();
                }
            }
            None if count(events, of) < most => events.push(event.clone()),
            None => {}
        }
    };
    match kind(event) {
        "questiondraft" => retain_draft(events, event),
        "proposedplan" => {
            let Some(plan) = item(event, "proposedPlan", "proposedPlans") else {
                return;
            };
            match place(events, "proposedplan", "proposedPlan", &plan) {
                Some(index) => {
                    let held = &events[index]["proposedPlan"];
                    if !truthy(held.get("complete"))
                        && revision(Some(&plan), f64::NAN) > revision(Some(held), f64::NAN)
                    {
                        events[index] = holding("proposedplan", "proposedPlan", plan);
                    }
                }
                None => events.push(holding("proposedplan", "proposedPlan", plan)),
            }
        }
        // A signal of its moment, which the device acts on each time its number moves.
        "skillschanged" => {
            let held = first(events, "skillschanged");
            let next = held.map_or(1, |index| {
                events[index]
                    .get("revision")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                    + 1
            });
            let signal = json!({"kind": "skillschanged", "revision": next});
            match held {
                Some(index) => events[index] = signal,
                None => events.push(signal),
            }
        }
        "elicitation" => {
            let Some(form) = item(event, "elicitation", "elicitations") else {
                return;
            };
            match place(events, "elicitation", "elicitation", &form) {
                Some(index) => {
                    let held = &events[index]["elicitation"];
                    if text(held, "status") == Some("pending")
                        && revision(Some(held), 0.0) < revision(Some(&form), f64::NAN)
                    {
                        events[index] = holding("elicitation", "elicitation", form);
                    }
                }
                None => events.push(holding("elicitation", "elicitation", form)),
            }
        }
        "compaction" => {
            let Some(compaction) = item(event, "compaction", "compactions") else {
                return;
            };
            match place(events, "compaction", "compaction", &compaction) {
                Some(index) => {
                    let held = get(&events[index], "compaction");
                    if revision(Some(&compaction), f64::NAN) > revision(held, -1.0) {
                        events[index] = holding("compaction", "compaction", compaction);
                    }
                }
                None => events.push(holding("compaction", "compaction", compaction)),
            }
        }
        "steering" => {
            let Some(steer) = item(event, "steering", "steering") else {
                return;
            };
            if place(events, "steering", "steering", &steer).is_some() {
                return;
            }
            let mut kept = holding("steering", "steering", steer);
            if let Some(at) = text(event, "at").filter(|at| !at.is_empty()) {
                kept["at"] = at.into();
            }
            if !list(event, "images").is_empty() {
                kept["images"] = event["images"].clone();
            }
            if truthy(event.get("about")) {
                kept["about"] = event["about"].clone();
            }
            events.push(kept);
        }
        "reasoning" => {
            let mut block = event.as_object().cloned().unwrap_or_default();
            block.insert("type".into(), "reasoning".into());
            let Some(Value::Object(mut block)) =
                schema::message_item("blocks", &Value::Object(block))
                    .filter(|block| refinements::kept("blocks", block))
            else {
                return;
            };
            block.remove("type");
            block.insert("kind".into(), "reasoning".into());
            let next = Value::Object(block);
            let held = events
                .iter()
                .position(|held| kind(held) == "reasoning" && held.get("id") == next.get("id"));
            match held {
                Some(index) => {
                    if revision(Some(&next), f64::NAN) > revision(events.get(index), -1.0) {
                        events[index] = next;
                    }
                }
                None if count(events, "reasoning") < REASONING => events.push(next),
                None => {}
            }
        }
        "timespent" | "memory" | "accountusage" => {
            let (key, later): (_, fn(_, _) -> _) = match kind(event) {
                "timespent" => ("timeSpent", reply::later_record),
                "memory" => ("memory", reply::later_record),
                _ => ("accountUsage", reply::account_usage),
            };
            let Some(record) = field(event, key, key) else {
                return;
            };
            match first(events, kind(event)) {
                Some(index) => {
                    let kept: Option<&Value> = later(get(&events[index], key), Some(&record));
                    let kept = kept.cloned().unwrap_or(Value::Null);
                    events[index] = holding(kind(event), key, kept);
                }
                None => events.push(holding(kind(event), key, record)),
            }
        }
        "filechanges" => {
            let Some(changes) = field(event, "fileChanges", "fileChanges") else {
                return;
            };
            match first(events, "filechanges") {
                Some(index) => {
                    let held = get(&events[index], "fileChanges");
                    if revision(Some(&changes), f64::NAN) > revision(held, -1.0) {
                        events[index] = holding("filechanges", "fileChanges", changes);
                    }
                }
                None => events.push(holding("filechanges", "fileChanges", changes)),
            }
        }
        "question" => {
            if item(event, "question", "questions").is_none() {
                return;
            }
            if text(event, "draft").is_some_and(|draft| !draft.is_empty()) {
                retain_draft(events, event);
            }
            latest(events, "question", "question", "questions", usize::MAX);
        }
        "visualization" => latest(
            events,
            "visualization",
            "visualization",
            "visualizations",
            VISUALS,
        ),
        "artifact" => latest(events, "artifact", "artifact", "artifacts", usize::MAX),
        "screen" => latest(events, "screen", "screen", "screens", usize::MAX),
        "publishedartifact" => latest(
            events,
            "publishedartifact",
            "publishedArtifact",
            "publishedArtifacts",
            usize::MAX,
        ),
        "sentfiles" => latest(
            events,
            "sentfiles",
            "sentFiles",
            "laterSentFiles",
            usize::MAX,
        ),
        _ => retain_other(events, event),
    }
}

/// The rest: calls and progress by their id, notes by their text, and one of any other kind.
fn retain_other(events: &mut Vec<Value>, event: &Value) {
    let of = kind(event);
    if of == "usage" {
        let held = first(events, "usage").and_then(|index| number(get(&events[index], "revision")));
        if held.is_some_and(|held| revision(Some(event), -1.0) <= held) {
            return;
        }
    }
    let index = match of {
        "tool" => {
            let named = get_in(get(event, "tool"), "id");
            events
                .iter()
                .position(|held| kind(held) == "tool" && get_in(get(held, "tool"), "id") == named)
        }
        "progress" => events
            .iter()
            .position(|held| kind(held) == "progress" && held.get("id") == event.get("id")),
        "activity" => events
            .iter()
            .position(|held| kind(held) == "activity" && held.get("text") == event.get("text")),
        _ => first(events, of),
    };
    if let Some(index) = index {
        let held = &events[index];
        let newer = |key: &str| revision(get(event, key), -1.0) > revision(get(held, key), -1.0);
        let takes = match of {
            "nativeworkflow" => newer("nativeWorkflows"),
            "awaits" => newer("awaits"),
            "plan" => newer("plan"),
            "workflow" => newer("workflow"),
            "progress" => revision(Some(event), -1.0) > revision(Some(held), -1.0),
            "tool" => newer("tool"),
            _ => true,
        };
        if takes {
            events[index] = event.clone();
        }
        return;
    }
    if of == "tool" {
        make_room(events);
    }
    // What the agent sent the user: a request keeps every such message, as it keeps every question.
    if of == "progress" && truthy(event.get("interim")) {
        events.push(event.clone());
        return;
    }
    let others = events
        .iter()
        .filter(|held| kind(held) != "reasoning")
        .count();
    let fits = match of {
        "tool" => count(events, "tool") < CALLS,
        "progress" => count(events, "progress") < PROGRESS,
        "activity" => count(events, "activity") < NOTES,
        _ => true,
    };
    if others < EVENTS && fits {
        events.push(event.clone());
    }
}

/// A reply records every call, but a request keeps the newest alone. Once it holds as many as that,
/// a new call moves out the oldest finished ones (`makeRoomForCall`).
fn make_room(events: &mut Vec<Value>) {
    let others = events
        .iter()
        .filter(|held| kind(held) != "reasoning")
        .count();
    if count(events, "tool") < CALLS && others < EVENTS {
        return;
    }
    let mut room = ROOM;
    events.retain(|held| {
        let finished = kind(held) == "tool"
            && get(held, "tool").and_then(|tool| text(tool, "status")) != Some("running");
        if room > 0 && finished {
            room -= 1;
            return false;
        }
        true
    });
}

/// A question being written, as `questionDraftSchema` in src/lib/question-drafts.ts parses it: no
/// message holds one.
fn draft(value: &Value) -> Option<Value> {
    let filled = |value: &Value, key: &str| {
        text(value, key)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let said = |value: &Value, key: &str| text(value, key).map(str::to_owned);
    let question = |question: &Value| {
        let options = question
            .get("options")?
            .as_array()?
            .iter()
            .map(|option| {
                Some(json!({
                    "label": filled(option, "label")?,
                    "description": said(option, "description")?,
                }))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(json!({
            "header": said(question, "header")?,
            "question": said(question, "question")?,
            "multiSelect": question.get("multiSelect")?.as_bool()?,
            "options": options,
        }))
    };
    let questions = value
        .get("questions")?
        .as_array()?
        .iter()
        .map(question)
        .collect::<Option<Vec<_>>>()?;
    let mut draft = json!({
        "id": filled(value, "id")?,
        "revision": value.get("revision")?.as_u64().filter(|revision| *revision > 0)?,
        "questions": questions,
    });
    if let Some(closed) = value.get("closed") {
        draft["closed"] = closed.as_bool()?.into();
    }
    Some(draft)
}

/// A question Claude is still writing, until the one recorded replaces it (`retainQuestionDraft`
/// and `applyQuestionDraft`). Drafts reach other devices only through the request, so it keeps them
/// all.
fn retain_draft(events: &mut Vec<Value>, event: &Value) {
    let drafts = |id: &str| {
        events.iter().position(|held| {
            kind(held) == "questiondraft"
                && get(held, "questionDraft").and_then(|draft| text(draft, "id")) == Some(id)
        })
    };
    let next = if kind(event) == "question" {
        let Some(id) = text(event, "draft") else {
            return;
        };
        let held = drafts(id).map_or(0, |index| {
            events[index]["questionDraft"]["revision"]
                .as_u64()
                .unwrap_or(0)
        });
        json!({"id": id, "revision": held + 1, "questions": [], "closed": true})
    } else {
        match get(event, "questionDraft").and_then(draft) {
            Some(draft) => draft,
            None => return,
        }
    };
    let held = drafts(text(&next, "id").unwrap_or(""));
    let closed = truthy(next.get("closed"));
    if let Some(index) = held {
        let held = &events[index]["questionDraft"];
        if !truthy(held.get("closed")) && revision(Some(held), 0.0) < revision(Some(&next), 0.0) {
            events[index] = holding("questiondraft", "questionDraft", next);
        }
    } else if !closed {
        events.push(holding("questiondraft", "questionDraft", next));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(id: usize, revision: u64, status: &str) -> Value {
        json!({"kind": "tool", "tool": {
            "id": format!("claude:{id}"), "name": "Bash", "status": status, "revision": revision,
        }})
    }

    #[test]
    fn each_thing_stays_where_it_first_came_at_its_latest_report() {
        let mut events = Vec::new();
        for event in [
            json!({"kind": "text", "text": "He"}),
            json!({"kind": "progress", "id": "p1", "revision": 1, "text": "Reading"}),
            call(1, 1, "running"),
            json!({"kind": "text", "text": "Hello"}),
            json!({"kind": "progress", "id": "p1", "revision": 0, "text": "Late"}),
            call(1, 2, "complete"),
            call(1, 1, "running"),
            json!({"kind": "activity", "text": "Starting"}),
            json!({"kind": "activity", "text": "Starting"}),
            json!({"kind": "backgroundwait", "wait": 1}),
            json!({"kind": "backgroundwait", "wait": null}),
            json!({"kind": "skillschanged"}),
            json!({"kind": "skillschanged"}),
        ] {
            retain(&mut events, &event);
        }
        assert_eq!(
            events,
            [
                json!({"kind": "text", "text": "Hello"}),
                json!({"kind": "progress", "id": "p1", "revision": 1, "text": "Reading"}),
                call(1, 2, "complete"),
                json!({"kind": "activity", "text": "Starting"}),
                json!({"kind": "backgroundwait", "wait": null}),
                json!({"kind": "skillschanged", "revision": 2}),
            ]
        );
    }

    #[test]
    fn a_steer_keeps_what_it_carried_and_whom_it_is_about() {
        let steer = json!({"kind": "steering", "at": "2026-12-28T10:00:00.000Z",
            "steering": {"id": "d0000000-0000-4000-8000-000000000001", "text": "Look at the ebb",
                "runId": "a0000000-0000-4000-8000-000000000001", "sequence": 1},
            "images": [{"id": "b0000000-0000-4000-8000-000000000001", "name": "ebb.png"}],
            "about": {"id": "claude:launch", "name": "Read the tides", "agentId": "a1"}});
        let mut events = Vec::new();
        retain(&mut events, &steer);
        retain(&mut events, &steer);
        assert_eq!(events, [steer]);
    }

    #[test]
    fn a_long_reply_s_request_keeps_its_newest_calls_and_every_running_one() {
        let mut events = Vec::new();
        retain(&mut events, &call(0, 1, "running"));
        for id in 1..1_000 {
            retain(&mut events, &call(id, 1, "complete"));
            assert!(count(&events, "tool") <= CALLS);
        }
        assert_eq!(events[0], call(0, 1, "running"));
        assert_eq!(events.last(), Some(&call(999, 1, "complete")));
        // Every message the agent sent the user stays, however many.
        for id in 0..200 {
            let sent = json!({"kind": "progress", "id": format!("m{id}"), "revision": 1, "text": "Found it", "interim": "2026-12-20T14:00:00.000Z"});
            retain(&mut events, &sent);
            let comment = json!({"kind": "progress", "id": format!("c{id}"), "revision": 1, "text": "Looking"});
            retain(&mut events, &comment);
        }
        let interim = events.iter().filter(|e| e.get("interim").is_some()).count();
        assert_eq!(interim, 200);
        assert!(count(&events, "progress") < 200 + PROGRESS);
    }

    #[test]
    fn a_question_being_written_gives_way_to_the_one_recorded() {
        let written = |revision: u64, text: &str| {
            json!({"kind": "questiondraft", "questionDraft": {
                "id": "toolu_1", "revision": revision,
                "questions": [{"header": "Scope", "question": text, "multiSelect": false, "options": []}],
            }})
        };
        let mut events = Vec::new();
        retain(&mut events, &written(1, "Which"));
        retain(&mut events, &written(3, "Which folder?"));
        retain(&mut events, &written(2, "Which fold"));
        assert_eq!(events, [written(3, "Which folder?")]);
        let question = json!({"kind": "question", "draft": "toolu_1", "question": {
            "id": "b0000000-0000-4000-8000-000000000001", "revision": 1, "status": "pending",
            "questions": [{"id": "scope", "header": "Scope", "question": "Which folder?",
                "options": [{"label": "src", "description": ""}], "multiSelect": false}],
        }});
        assert!(awaits_answer(&question));
        retain(&mut events, &question);
        assert_eq!(events[0]["questionDraft"]["closed"], true);
        assert_eq!(events[1], question);
        // Nothing of the draft comes after it.
        retain(&mut events, &written(9, "Which folder?"));
        assert_eq!(events.len(), 2);
        assert!(!awaits_answer(&written(1, "Which")));
        let asks = |tool: Value| awaits_answer(&json!({"kind": "tool", "tool": tool}));
        assert!(asks(json!({"name": "AskUserQuestion"})));
        assert!(!asks(
            json!({"name": "AskUserQuestion", "parentId": "toolu_0"})
        ));
        assert!(!asks(json!({"name": "Bash"})));
    }
}
