//! Three-way conversation merge compatible with src/lib/sync.ts. A reply has one writer,
//! but several devices can observe different steps, and settings can change independently.
use crate::{
    history::{combine, copy_field},
    wire::array,
};
use serde_json::{Map, Value};
use std::{
    cmp::Ordering,
    collections::{BTreeSet, HashMap},
    sync::Arc,
};
use uuid::Uuid;

pub(crate) type Chat = Arc<Value>;
pub(crate) const INTERRUPTED: &str = "This response was interrupted when the app closed.";
const COPIED: &str = "This response went on in the original chat.";

#[derive(Default)]
pub(crate) struct Choice {
    pub original: Option<Chat>,
    pub copy: Option<Chat>,
}

fn finish(v: &mut Value, error: &str) {
    v["status"] = "cancelled".into();
    v["error"] = error.into();
    if let Some(obj) = v.as_object_mut() {
        obj.remove("backgroundWait");
        obj.remove("resting");
    }
}
fn messages(v: &Value) -> &[Value] {
    array(&v["messages"])
}
fn followed(v: &Value, index: usize) -> bool {
    let list = messages(v);
    list[index + 1..].iter().any(|other| {
        other["role"] == "assistant"
            && (other["status"] != "running" || other["tookOver"] != list[index]["id"])
    })
}
pub(crate) fn settle(mut chat: Chat) -> Chat {
    for i in 0..messages(&chat).len() {
        if chat["messages"][i]["status"] == "running" && followed(&chat, i) {
            finish(&mut Arc::make_mut(&mut chat)["messages"][i], INTERRUPTED);
        }
    }
    chat
}
fn copy(chat: &Value) -> Chat {
    let mut new = chat.clone();
    new["id"] = Uuid::new_v4().to_string().into();
    new["title"] = format!(
        "{} (conflict copy)",
        chat["title"].as_str().unwrap_or_default()
    )
    .into();
    new["titleStatus"] = "fallback".into();
    for m in new["messages"].as_array_mut().unwrap() {
        m.as_object_mut().unwrap().remove("autoContinue");
        if let Some(usage) = m.get_mut("usage").and_then(Value::as_object_mut) {
            usage.remove("cache");
        }
        if m["status"] == "running" {
            finish(m, COPIED);
        }
    }
    Arc::new(new)
}
fn markdown(m: &Value) -> Option<String> {
    let mut parts = array(&m["blocks"])
        .iter()
        .filter(|b| b["type"] == "markdown")
        .filter_map(|b| b["text"].as_str());
    let mut text = parts.next()?.to_owned();
    for part in parts {
        text.push_str("\n\n");
        text.push_str(part);
    }
    Some(text)
}
fn rank(v: &Value) -> i8 {
    if v["error"] == INTERRUPTED {
        return -1;
    }
    match v["status"].as_str() {
        Some("complete") => 3,
        Some("error") => 2,
        Some("cancelled") => 1,
        _ => 0,
    }
}
fn later_payload(a: &Value, b: &Value) -> bool {
    let score = |v: &Value| (array(&v["blocks"]).len(), v["usage"]["revision"].as_u64());
    match score(a).cmp(&score(b)) {
        Ordering::Greater => true,
        Ordering::Less => false,
        Ordering::Equal => {
            let l = markdown(a);
            let r = markdown(b);
            let emptied = |s: &Option<String>| s.as_deref() == Some("");
            if emptied(&l) != emptied(&r) {
                emptied(&l)
            } else {
                l.as_deref()
                    .unwrap_or_default()
                    .starts_with(r.as_deref().unwrap_or_default())
            }
        }
    }
}
fn later_left(a: &Value, b: &Value) -> bool {
    match rank(a).cmp(&rank(b)) {
        Ordering::Greater => true,
        Ordering::Less => false,
        Ordering::Equal => later_payload(a, b),
    }
}

/// A fork or conflict copy can retain the original run id. A host decision
/// applies only to the exact reply in the exact conversation it recovered.
pub(crate) type Interruptions = BTreeSet<(String, String, String)>;

pub(crate) fn interruption_id(chat: &Value, message: &Value) -> Option<(String, String, String)> {
    Some((
        chat["id"].as_str()?.into(),
        message["id"].as_str()?.into(),
        message["runId"].as_str()?.into(),
    ))
}

fn interrupted(local: &Value, left: &Value, right: &Value, dead: &Interruptions) -> Option<Value> {
    if dead.is_empty()
        || left["error"] != INTERRUPTED
        || left["status"] != "cancelled"
        || right["status"] != "running"
        || !dead.contains(&interruption_id(local, left)?)
    {
        return None;
    }
    // A newer remote stream may carry text or tool results that did not make
    // the last disk checkpoint. Conversely an old observer can wake much later.
    let selected = if later_payload(left, right) {
        left
    } else {
        right
    };
    let mut message = combine(left, right, selected, true);
    finish(&mut message, INTERRUPTED);
    Some(message)
}

fn left_step(a: &Value, b: &Value, i: usize) -> bool {
    let l = &messages(a)[i];
    let r = &messages(b)[i];
    let left = later_left(l, r);
    let (chosen, other) = if left { (l, r) } else { (r, l) };
    if chosen["status"] == "running"
        && other["error"] == INTERRUPTED
        && (followed(a, i) || followed(b, i))
    {
        !left
    } else {
        left
    }
}
fn same_run_id(a: &Value, b: &Value) -> bool {
    a["runId"].is_string() && a["runId"] == b["runId"]
}
fn earlier(a: &Value, b: &Value) -> bool {
    messages(a).len() <= messages(b).len()
        && messages(a)
            .iter()
            .zip(messages(b))
            .enumerate()
            .all(|(i, (l, r))| {
                l == r
                    || (l["id"] == r["id"]
                        && l["role"] == "assistant"
                        && r["role"] == "assistant"
                        && same_run_id(l, r)
                        && l["settings"] == r["settings"]
                        && left_step(b, a, i))
            })
}
fn history(v: &Value) -> u64 {
    v["historyRevision"].as_u64().unwrap_or(0)
}
fn archived(v: &Value) -> bool {
    v["archived"] == true
}

fn title_from(chat: &mut Value, source: &Value) {
    for key in ["title", "titleStatus", "titleSource"] {
        copy_field(chat, source, key);
    }
}

/// Both manual names and model-produced titles use "generated". Only a
/// provider writes titleSource. A known ancestor distinguishes a rename
/// from an unchanged name alongside a reply checkpoint.
fn renamed(chat: &Value, base: &Value) -> bool {
    chat["title"] != base["title"]
        && chat["titleStatus"] == "generated"
        && chat["titleSource"].is_null()
}

fn same_run(
    a: &Value,
    b: &Value,
    base: Option<&Value>,
    dead: &Interruptions,
    received: bool,
) -> Option<Chat> {
    if history(a) != history(b)
        || a["rewind"] != b["rewind"]
        || a["settings"]["provider"] != b["settings"]["provider"]
        || a["location"] != b["location"]
    {
        return None;
    }
    let mut archive = a;
    let mut settings = a;
    let archive_diff = archived(a) != archived(b);
    let settings_diff = a["settings"] != b["settings"];
    let before = base.or_else(|| {
        if !archive_diff && !settings_diff {
            None
        } else if earlier(a, b) {
            Some(a)
        } else if earlier(b, a) {
            Some(b)
        } else {
            None
        }
    });
    if archive_diff {
        if archived(a) == archived(before?) {
            archive = b;
        } else if archived(b) != archived(before?) {
            return None;
        }
    }
    if settings_diff {
        if a["settings"] == before?["settings"] {
            settings = b;
        } else if b["settings"] != before?["settings"] {
            return None;
        }
    }
    let left = messages(a);
    let right = messages(b);
    let mut shared = false;
    for (l, r) in left.iter().zip(right) {
        if l["id"] != r["id"] {
            return None;
        }
        if same_run_id(l, r) {
            shared = true;
        }
        if l != r && (!same_run_id(l, r) || l["settings"] != r["settings"]) {
            return None;
        }
    }
    if !shared {
        return None;
    }
    let mut list = Vec::with_capacity(left.len().max(right.len()));
    for (i, (l, r)) in left.iter().zip(right).enumerate() {
        if l == r {
            list.push(l.clone());
            continue;
        }
        let message = interrupted(a, l, r, dead).unwrap_or_else(|| {
            let selected = if left_step(a, b, i) { l } else { r };
            combine(l, r, selected, true)
        });
        list.push(message);
    }
    let common = left.len().min(right.len());
    list.extend_from_slice(&left[common..]);
    list.extend_from_slice(&right[common..]);
    let source = if received { b } else { a };
    let parts: Map<_, _> = source
        .as_object()?
        .iter()
        .filter(|(k, _)| k.as_str() != "messages")
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let mut chat = Value::Object(parts);
    chat["messages"] = Value::Array(list);
    if !received {
        copy_field(&mut chat, archive, "archived");
        copy_field(&mut chat, settings, "settings");
        if a["titleStatus"] != "generated" && b["titleStatus"] == "generated" {
            title_from(&mut chat, b);
        }
        if b["updatedAt"].as_str() > a["updatedAt"].as_str() {
            copy_field(&mut chat, b, "updatedAt");
        }
    }
    Some(Arc::new(chat))
}

/// A job subscriber can finish the old reply after its replica has already
/// received the host's next turn. Only merge the common run, never replace
/// the successor with a stale prefix. Explicit rewinds change historyRevision.
pub(crate) fn preserve_successors(
    current: &Value,
    edit: &Value,
    dead: &Interruptions,
) -> Option<Chat> {
    let previous = messages(edit);
    let full = messages(current);
    if previous.len() >= full.len() || history(current) != history(edit) {
        return None;
    }
    let last = previous.last()?;
    let shared = &full[previous.len() - 1];
    if last["role"] != "assistant"
        || !same_run_id(last, shared)
        || last["id"] != shared["id"]
        || !full[previous.len()..]
            .iter()
            .any(|item| item["role"] == "assistant")
    {
        return None;
    }
    // The longer copy owns the later turn's settings, updates and archive
    // state. A final event missing from that copy can still finish the old run.
    same_run(current, edit, Some(edit), dead, false).map(settle)
}

fn background(base: &Value, value: &Value, ignore_archive: bool) -> bool {
    let auto_title = base["titleStatus"] == "pending"
        && ((value["titleStatus"] == "generated" && value.get("titleSource").is_some())
            || (value["titleStatus"] == "fallback" && value["title"] == base["title"]));
    let ignored = |k: &str| {
        matches!(k, "messages" | "updatedAt")
            || (ignore_archive && k == "archived")
            || (auto_title && matches!(k, "title" | "titleSource" | "titleStatus"))
    };
    for key in base
        .as_object()
        .unwrap()
        .keys()
        .chain(value.as_object().unwrap().keys())
    {
        if !ignored(key) && base.get(key) != value.get(key) {
            return false;
        }
    }
    messages(base).len() == messages(value).len()
        && messages(base).iter().zip(messages(value)).all(|(l, r)| {
            l == r
                || (l["status"] == "running"
                    && l["id"] == r["id"]
                    && same_run_id(l, r)
                    && l["settings"] == r["settings"])
        })
}

/// A one-sided change can come through a relay that predates questions, compaction records or
/// reasoning. Only restore history for the same account, folder, message, settings and run.
fn retained(mut selected: Chat, other: Option<&Value>, dead: Option<&Interruptions>) -> Chat {
    let Some(other) = other else { return selected };
    if selected["settings"]["provider"] != other["settings"]["provider"]
        || selected["settings"]["connectionId"] != other["settings"]["connectionId"]
        || selected["location"] != other["location"]
    {
        return selected;
    }
    let index: HashMap<_, _> = messages(other)
        .iter()
        .filter_map(|m| m["id"].as_str().map(|id| (id, m)))
        .collect();
    for i in 0..messages(&selected).len() {
        let m = &messages(&selected)[i];
        let Some(other) = m["id"].as_str().and_then(|id| index.get(id)).copied() else {
            continue;
        };
        if m["role"] != "assistant"
            || other["role"] != "assistant"
            || !same_run_id(m, other)
            || m["settings"] != other["settings"]
            || m == other
        {
            continue;
        }
        let merged = dead
            .and_then(|proof| interrupted(&selected, other, m, proof))
            .unwrap_or_else(|| combine(m, other, m, false));
        if &merged != m {
            Arc::make_mut(&mut selected)["messages"][i] = merged;
        }
    }
    selected
}

fn with_settings(chat: &Value) -> impl Iterator<Item = &Value> {
    std::iter::once(chat)
        .chain(messages(chat))
        .chain(array(&chat["rewind"]["removed"]))
}
fn normalize(copies: &mut [Option<Chat>; 3]) {
    let worktree = copies
        .iter()
        .flatten()
        .find_map(|chat| chat.get("worktree"))
        .cloned();
    let mut persistent = HashMap::new();
    for item in copies.iter().flatten().flat_map(|v| with_settings(v)) {
        if let (Some(flag), Some(id)) = (
            item["settings"]["persistent"].as_bool(),
            item["id"].as_str(),
        ) {
            persistent.entry(id.to_owned()).or_insert(flag);
        }
    }
    let missing = |item: &Value| {
        if item["settings"].is_object() && item["settings"].get("persistent").is_none() {
            item["id"]
                .as_str()
                .and_then(|id| persistent.get(id))
                .copied()
        } else {
            None
        }
    };
    let fill = |v: &mut Value| {
        if let Some(flag) = missing(v) {
            v["settings"]["persistent"] = flag.into();
        }
    };
    for chat in copies.iter_mut().flatten() {
        if let Some(tree) = &worktree
            && chat.get("worktree").is_none()
        {
            Arc::make_mut(chat)["worktree"] = tree.clone();
        }
        if !persistent.is_empty() && with_settings(chat).any(|item| missing(item).is_some()) {
            let value = Arc::make_mut(chat);
            fill(value);
            for m in value["messages"].as_array_mut().unwrap() {
                fill(m);
            }
            if let Some(removed) = value
                .get_mut("rewind")
                .and_then(|v| v.get_mut("removed"))
                .and_then(Value::as_array_mut)
            {
                for m in removed {
                    fill(m);
                }
            }
        }
    }
}

pub(crate) fn choose(
    base: Option<Chat>,
    local: Option<Chat>,
    remote: Option<Chat>,
    received: bool,
    dead: &Interruptions,
) -> Choice {
    let one = |original: Option<Chat>| Choice {
        original: original.map(settle),
        copy: None,
    };
    let mut copies = [base, local, remote];
    normalize(&mut copies);
    let [base, local, remote] = copies;
    if local == remote {
        return one(local);
    }
    let before = base.as_deref();
    if received && let Some(left) = local.as_deref() {
        return one(remote.map(|right| {
            same_run(left, &right, Some(left), dead, true)
                .unwrap_or_else(|| retained(right, Some(left), None))
        }));
    }
    if base == remote {
        return one(local.map(|l| retained(l, remote.as_deref(), None)));
    }
    if base == local {
        return one(remote.map(|r| retained(r, local.as_deref(), Some(dead))));
    }
    match (local.as_deref(), remote.as_deref()) {
        (Some(a), Some(b)) if history(a) != history(b) => {
            let (newer, older) = if history(a) > history(b) {
                (a, b)
            } else {
                (b, a)
            };
            let mut main = newer.clone();
            if let Some(base) = before
                && archived(base) != archived(older)
                && archived(newer) == archived(base)
            {
                copy_field(&mut main, older, "archived");
            }
            let copy = before
                .is_none_or(|base| !background(base, older, true))
                .then(|| copy(older));
            return Choice {
                original: Some(settle(Arc::new(main))),
                copy,
            };
        }
        (Some(a), Some(b)) => {
            if let Some(mut shared) = same_run(a, b, before, dead, false) {
                if let Some(base) = before
                    && a["title"] != b["title"]
                    && renamed(b, base)
                {
                    // Keep the original run intact. When both names were
                    // chosen deliberately, retain the local branch as a
                    // non-running copy with the merged history.
                    let other = renamed(a, base).then(|| copy(&shared));
                    title_from(Arc::make_mut(&mut shared), b);
                    return Choice {
                        original: Some(settle(shared)),
                        copy: other,
                    };
                }
                return one(Some(shared));
            }
        }
        (Some(updated), None) | (None, Some(updated)) => {
            if before.is_some_and(|v| background(v, updated, false)) {
                return Choice::default();
            }
        }
        (None, None) => return Choice::default(),
    }
    Choice {
        original: remote.map(settle),
        copy: local.as_deref().map(copy),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn chat(text: &str) -> Chat {
        Arc::new(
            json!({"id":"chat","settings":{"provider":"codex","model":"gpt"},"title":"Chat","messages":[
                {"id":"a","role":"assistant","runId":"r","status":"running","blocks":[{"type":"markdown","text":text}]}
            ]}),
        )
    }
    fn change(mut c: Chat, f: impl FnOnce(&mut Value)) -> Chat {
        f(Arc::make_mut(&mut c));
        c
    }
    fn merge(base: Option<Chat>, a: Option<Chat>, b: Option<Chat>) -> Choice {
        choose(base, a, b, false, &BTreeSet::new())
    }
    #[test]
    fn new_answer_after_call_is_not_a_conflict() {
        let a = change(chat("First answer"), |v| {
            v["settings"]["model"] = "next".into()
        });
        let b = chat("Different answer");
        let result = merge(Some(chat("First")), Some(a), Some(b));
        assert!(result.copy.is_none());
        let v = result.original.unwrap();
        assert_eq!(v["messages"][0]["blocks"][0]["text"], "Different answer");
        assert_eq!(v["settings"]["model"], "next");
    }
    #[test]
    fn model_titles_and_reply_progress_survive_a_single_rename_without_copies() {
        let base = change(chat("First"), |v| v["titleStatus"] = "pending".into());
        let generated = change(base.clone(), |v| {
            v["title"] = "Suggestion".into();
            v["titleStatus"] = "generated".into();
            v["titleSource"] = json!({"provider":"codex","model":"example"});
        });
        for manual in [true, false] {
            let edited = change(base.clone(), |v| {
                if manual {
                    v["title"] = "My name".into();
                    v["titleStatus"] = "generated".into();
                }
                v["messages"][0]["status"] = "complete".into();
                v["messages"][0]["blocks"][0]["text"] = "Final reply".into();
            });
            for (a, b) in [(&edited, &generated), (&generated, &edited)] {
                let merged = merge(Some(base.clone()), Some(a.clone()), Some(b.clone()));
                assert!(merged.copy.is_none());
                let answer = merged.original.unwrap();
                assert_eq!(
                    answer["title"],
                    if manual { "My name" } else { "Suggestion" }
                );
                assert_eq!(answer.get("titleSource").is_none(), manual);
                assert_eq!(answer["messages"][0]["status"], "complete");
                assert_eq!(answer["messages"][0]["blocks"][0]["text"], "Final reply");
            }
        }
    }
    #[test]
    fn deletion_beats_background_only() {
        let a = chat("before");
        let b = chat("after");
        let removed = merge(Some(a.clone()), Some(b.clone()), None);
        assert!(removed.copy.is_none() && removed.original.is_none());
        let b = change(b, |v| {
            v["archived"] = true.into();
            v["messages"][0]["usage"] = json!({"cache":{}});
            v["messages"][0]["autoContinue"] = json!({"held":true});
        });
        let conflict = merge(Some(a), Some(b), None).copy.unwrap();
        assert_eq!(conflict["title"], "Chat (conflict copy)");
        assert_ne!(conflict["id"], "chat");
        let reply = &conflict["messages"][0];
        assert_eq!(reply["status"], "cancelled");
        assert!(reply["autoContinue"].is_null() && reply["usage"]["cache"].is_null());
    }
    #[test]
    fn stale_runs_settle_but_takeovers_stay_running() {
        for (takeover, expected) in [(true, "running"), (false, "cancelled")] {
            let chat = change(chat("one"), |v| {
                let mut next = json!({"id":"b","role":"assistant","status":"running","blocks":[]});
                if takeover {
                    next["tookOver"] = "a".into();
                }
                v["messages"].as_array_mut().unwrap().push(next);
            });
            assert_eq!(settle(chat)["messages"][0]["status"], expected);
        }
    }
    #[test]
    fn only_the_host_can_end_its_own_interrupted_run() {
        let a = change(chat("one"), |v| finish(&mut v["messages"][0], INTERRUPTED));
        let b = chat("one two");
        for (dead, status) in [
            (BTreeSet::new(), "running"),
            (
                BTreeSet::from([("chat".into(), "a".into(), "r".into())]),
                "cancelled",
            ),
        ] {
            let result = choose(None, Some(a.clone()), Some(b.clone()), false, &dead)
                .original
                .unwrap();
            assert_eq!(result["messages"][0]["status"], status);
            assert_eq!(result["messages"][0]["blocks"][0]["text"], "one two");
        }
    }
    #[test]
    fn late_observers_cannot_erase_text_or_revive_an_interrupted_host_reply() {
        let interrupted = change(chat("one two"), |v| {
            finish(&mut v["messages"][0], INTERRUPTED)
        });
        let dead = BTreeSet::from([("chat".into(), "a".into(), "r".into())]);
        for (text, expected) in [("one", "one two"), ("one two three", "one two three")] {
            for base in [None, Some(interrupted.clone()), Some(chat("initial"))] {
                let remote = change(chat(text), |v| {
                    v["messages"][0]["backgroundWait"] = 1.into();
                    v["messages"][0]["resting"] = true.into();
                });
                let row = choose(base, Some(interrupted.clone()), Some(remote), false, &dead)
                    .original
                    .unwrap();
                let m = &row["messages"][0];
                assert_eq!(m["blocks"][0]["text"], expected);
                assert_eq!(m["error"], INTERRUPTED);
                assert_eq!(m["status"], "cancelled");
                assert!(m.get("backgroundWait").is_none() && m.get("resting").is_none());
            }
        }
        let final_reply = change(chat("finished"), |v| {
            v["messages"][0]["status"] = "complete".into()
        });
        let merged = choose(
            Some(interrupted.clone()),
            Some(interrupted),
            Some(final_reply.clone()),
            false,
            &dead,
        );
        assert_eq!(merged.original, Some(final_reply));
    }

    #[test]
    fn a_matching_run_in_another_chat_or_replacement_reply_is_not_an_interruption() {
        let dead = BTreeSet::from([("chat".into(), "a".into(), "r".into())]);
        for change_chat in [true, false] {
            let remote = change(chat("new"), |v| {
                if change_chat {
                    v["id"] = "other".into();
                } else {
                    v["messages"][0]["id"] = "b".into();
                }
            });
            let local = change(remote.clone(), |v| {
                finish(&mut v["messages"][0], INTERRUPTED)
            });
            let row = choose(None, Some(local), Some(remote), false, &dead)
                .original
                .unwrap();
            assert_eq!(row["messages"][0]["status"], "running");
        }
    }
    #[test]
    fn rewind_beats_checkpoint_and_keeps_one_sided_archive() {
        let a = change(chat("rewind"), |v| v["historyRevision"] = 2.into());
        let b = change(chat("other"), |v| v["archived"] = true.into());
        let result = merge(Some(chat("old")), Some(a), Some(b));
        assert!(result.copy.is_none());
        let chat = result.original.unwrap();
        assert_eq!(chat["historyRevision"], 2);
        assert_eq!(chat["archived"], true);
    }
}
