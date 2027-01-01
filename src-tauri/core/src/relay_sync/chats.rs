//! How this computer's copy of a chat, the relay's and the copy both last agreed on merge
//! (`mergeShared` in src/lib/sync.ts, whose rules these follow one by one). Two copies of one reply
//! never make a conflict copy: the later is kept, with what either recorded. Changes on both sides
//! of anything else keep the relay's copy and this computer's beside it as a conflict copy, and a
//! chat deleted on one side goes unless the other side changed more than a reply moving on.
use super::json::{
    get, get_in, id, list, message_text, messages, number_or, object, precedes, put, same,
    same_opt, text, truthy,
};
use super::{reply, undone};
use crate::{
    cut_off,
    sends::queue::{choice, choice_time},
    started_chats::{ANSWER_TO, ASKED_FOR, ASKED_THROUGH, GOES_ON_WITH, NEEDED_FOR},
};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::HashMap;

/// A restarted app interrupts the replies it ran (src/lib/domain.ts).
pub const INTERRUPTED: &str = "This response was interrupted when the app closed.";
/// A conflict copy's reply, whose run went on in the chat it was copied from.
pub const COPIED: &str = "This response went on in the original chat.";

/// What a merge asks of the computer it runs on.
#[derive(Default)]
pub struct Options<'a> {
    /// Whether this computer runs `message`'s reply and no longer runs it: only then may a
    /// restart's interruption recorded here outrank a running copy from the relay.
    pub dead_run: Option<DeadRun<'a>>,
    /// Whether this computer's copy of a chat holds only what it received, as only the Viewer
    /// knows: the relay's copy then stands.
    pub received: Option<Received<'a>>,
    /// Whether this app records the reply of a run in a chat, or did since it started: what this copy says
    /// of how that goes, or how it ended, then stands. The page has no such question, since it runs none.
    pub own_run: Option<OwnRun<'a>>,
    /// Whether the other side is what a sync merged, over what changed here since (`merge_since`).
    pub newer_here: bool,
}
/// Whether this computer no longer runs a reply it runs (`Options::dead_run`).
pub type DeadRun<'a> = &'a (dyn Fn(&Value, &Value) -> bool + Sync);
/// Whether this device holds a chat only as it received it (`Options::received`).
pub type Received<'a> = &'a (dyn Fn(&str) -> bool + Sync);
/// Whether this app records, in this chat, the reply of this run (`Options::own_run`).
pub type OwnRun<'a> = &'a (dyn Fn(&str, &str) -> bool + Sync);

type Copy<'a> = Option<Cow<'a, Value>>;

fn interrupted(message: &Value) -> bool {
    text(message, "error") == Some(INTERRUPTED)
}
/// `cutOffThere`: whether this copy is what the computer that ran the reply says of a stop that cut it
/// off, or for which its agent saved where it stood (cut_off.rs). Nothing goes on with that run, so no
/// other copy knows more but one that saw it complete.
fn cut_off_there(message: &Value) -> bool {
    get(message, cut_off::MARK).is_some()
        && (interrupted(message) || status(message) == Some("complete"))
}
fn status(message: &Value) -> Option<&str> {
    text(message, "status")
}
fn role(message: &Value) -> Option<&str> {
    text(message, "role")
}
fn run_id(message: &Value) -> Option<&str> {
    text(message, "runId").filter(|run| !run.is_empty())
}
/// How far a reply got: interrupted, running, stopped, failed, cut off by a stop of its computer, done.
fn score(message: &Value) -> f64 {
    if interrupted(message) {
        return match get(message, cut_off::MARK) {
            Some(_) => 2.5,
            None => -1.0,
        };
    }
    match status(message) {
        Some("running") => 0.0,
        Some("cancelled") => 1.0,
        Some("error") => 2.0,
        Some("complete") => 3.0,
        _ => f64::NAN,
    }
}

/// `followedPast` in src/lib/domain.ts: whether a later reply follows the reply at `index` that
/// could not have started while it ran.
pub fn followed_past(messages: &[Value], index: usize) -> bool {
    let reply = id(&messages[index]);
    messages[index + 1..].iter().any(|later| {
        role(later) == Some("assistant")
            && (status(later) != Some("running") || text(later, "tookOver") != reply)
    })
}

/// `recordedMore`: whether `own` recorded more of a reply than `other`, as what came after that.
fn recorded_more(own: &Value, other: &Value) -> bool {
    let blocks = |m: &Value| list(m, "blocks").len() as f64;
    let usage = |m: &Value| number_or(get(m, "usage"), "revision", -1.0);
    let more = [blocks(own) - blocks(other), usage(own) - usage(other)];
    if let Some(more) = more.into_iter().find(|more| *more != 0.0) {
        return more > 0.0;
    }
    let (text, before) = (message_text(own), message_text(other));
    text != before && text.starts_with(&before)
}

/// `withItsEnd`: a reply as the later of its copies `own` and `cut` has it, of which the computer that ran
/// it made `cut`: ended by that stop unless it completed, with what `own` recorded beyond it.
fn with_its_end<'a>(own: &'a Value, cut: &'a Value) -> Cow<'a, Value> {
    if score(own) > score(cut) {
        return Cow::Borrowed(own);
    }
    if score(own) == score(cut) {
        // Both say so, and one of them has more of what came before it.
        if status(cut) == Some("complete") || !recorded_more(cut, own) {
            return Cow::Borrowed(own);
        }
        let mut longer = object(own);
        let blocks = reply::activity_blocks(list(cut, "blocks"), list(own, "blocks"));
        put(&mut longer, "blocks", Some(Value::Array(blocks)));
        return Cow::Owned(Value::Object(longer));
    }
    if status(cut) == Some("complete") || !recorded_more(own, cut) {
        return Cow::Borrowed(cut);
    }
    let mut ended = object(own);
    ended.remove("backgroundWait");
    ended.remove("awaits");
    ended.remove("resting");
    put(&mut ended, "status", cut.get("status").cloned());
    put(&mut ended, "error", cut.get("error").cloned());
    put(&mut ended, cut_off::MARK, get(cut, cut_off::MARK).cloned());
    Cow::Owned(Value::Object(ended))
}

/// `laterReply`: whether `left`, this computer's copy of a reply, is the later of the two.
fn later_reply(left: &Value, right: &Value) -> bool {
    let blocks = |m: &Value| list(m, "blocks").len() as f64;
    for difference in [
        score(left) - score(right),
        blocks(left) - blocks(right),
        number_or(get(left, "usage"), "revision", -1.0)
            - number_or(get(right, "usage"), "revision", -1.0),
    ] {
        if difference != 0.0 && !difference.is_nan() {
            return difference > 0.0;
        }
    }
    let emptied = |m: &Value| {
        message_text(m).is_empty()
            && list(m, "blocks")
                .iter()
                .any(|b| text(b, "type") == Some("markdown"))
    };
    if emptied(left) != emptied(right) {
        return emptied(left);
    }
    message_text(left).starts_with(&message_text(right))
}

/// `laterStep`: whether the later copy of the reply at `index` is `left`'s, unless that copy is
/// still running while the other is interrupted and either chat went on past it.
fn later_step(left: &Value, right: &Value, index: usize) -> bool {
    let (a, b) = (&messages(left)[index], &messages(right)[index]);
    let left_later = later_reply(a, b);
    let (chosen, other) = if left_later { (a, b) } else { (b, a) };
    if status(chosen) == Some("running")
        && interrupted(other)
        && (followed_past(messages(left), index) || followed_past(messages(right), index))
    {
        !left_later
    } else {
        left_later
    }
}

/// `settledReplies`: a chat whose replies a later reply followed while they read as running, each
/// ended as interrupted, since no run would end it.
fn settled(conversation: Value) -> Value {
    let list = messages(&conversation);
    let stale: Vec<usize> = (0..list.len())
        .filter(|&index| status(&list[index]) == Some("running") && followed_past(list, index))
        .collect();
    if stale.is_empty() {
        return conversation;
    }
    let mut conversation = conversation;
    if let Some(Value::Array(items)) = conversation.get_mut("messages") {
        for index in stale {
            if let Value::Object(message) = &mut items[index] {
                message.remove("backgroundWait");
                message.remove("awaits");
                message.remove("resting");
                message.insert("status".into(), "cancelled".into());
                message.insert("error".into(), INTERRUPTED.into());
            }
        }
    }
    conversation
}

/// `earlierCopy`: whether `copy` holds nothing `other` lacks, its messages beginning `other`'s,
/// each the same or an earlier step of the same reply.
fn earlier_copy(copy: &Value, other: &Value) -> bool {
    let (mine, theirs) = (messages(copy), messages(other));
    mine.len() <= theirs.len()
        && mine.iter().enumerate().all(|(index, message)| {
            let later = &theirs[index];
            if id(message) != id(later) {
                return false;
            }
            same(message, later)
                || (role(message) == Some("assistant")
                    && role(later) == Some("assistant")
                    && run_id(message).is_some()
                    && run_id(message) == text(later, "runId")
                    && same_opt(message.get("settings"), later.get("settings"))
                    // laterStep(other, copy, index) === later
                    && later_step(other, copy, index))
        })
}

/// The merged record of two copies of one reply step, `a` this computer's and `b` the relay's,
/// built on the later of them (`sameRun`'s message).
fn merged_step(a: &Value, b: &Value, left_later: bool, selected: Value) -> Value {
    let other = if left_later { b } else { a };
    let mut merged = object(&selected);
    let pick = |key: &str| reply::either(a, b, key).cloned();
    if reply::holds(a, b, "tookOver") {
        put(&mut merged, "tookOver", pick("tookOver"));
    }
    undone::merge(a, b, &mut merged);
    if reply::holds(a, b, "proposedPlans") {
        merged.insert(
            "proposedPlans".into(),
            reply::proposed_plans(get(a, "proposedPlans"), get(b, "proposedPlans")),
        );
    }
    if reply::holds(a, b, "compactions") {
        merged.insert(
            "compactions".into(),
            reply::compactions(get(a, "compactions"), get(b, "compactions")),
        );
    }
    if reply::holds(a, b, "usage") {
        put(
            &mut merged,
            "usage",
            reply::token_usage(get(&selected, "usage"), get(other, "usage")).cloned(),
        );
    }
    if reply::holds(a, b, "accountUsage") {
        put(
            &mut merged,
            "accountUsage",
            reply::account_usage(get(a, "accountUsage"), get(b, "accountUsage")).cloned(),
        );
    }
    merged.insert(
        "blocks".into(),
        Value::Array(reply::activity_blocks(
            list(&selected, "blocks"),
            list(other, "blocks"),
        )),
    );
    if reply::holds(a, b, "fileChanges") {
        put(
            &mut merged,
            "fileChanges",
            reply::at_least(get(a, "fileChanges"), get(b, "fileChanges")).cloned(),
        );
    }
    if reply::holds(a, b, "usageLimit") {
        put(
            &mut merged,
            "usageLimit",
            reply::later_record(get(a, "usageLimit"), get(b, "usageLimit")).cloned(),
        );
    }
    if reply::holds(&selected, other, "rerouted") {
        put(
            &mut merged,
            "rerouted",
            reply::either(&selected, other, "rerouted").cloned(),
        );
    }
    if reply::holds(a, b, "goal") {
        put(
            &mut merged,
            "goal",
            reply::later_record(get(a, "goal"), get(b, "goal")).cloned(),
        );
    }
    if reply::holds(a, b, "timeSpent") {
        put(
            &mut merged,
            "timeSpent",
            reply::later_record(get(a, "timeSpent"), get(b, "timeSpent")).cloned(),
        );
    }
    if reply::holds(a, b, "memory") {
        put(
            &mut merged,
            "memory",
            reply::later_record(get(a, "memory"), get(b, "memory")).cloned(),
        );
    }
    if reply::holds(a, b, "autoContinue") {
        put(
            &mut merged,
            "autoContinue",
            reply::auto_continue(get(a, "autoContinue"), get(b, "autoContinue")),
        );
    }
    if reply::holds(a, b, cut_off::MARK) {
        let mark = reply::cut_off(status(&selected), a, b);
        put(&mut merged, cut_off::MARK, mark.cloned());
    }
    if reply::holds(a, b, "questions") {
        merged.insert(
            "questions".into(),
            reply::questions(get(a, "questions"), get(b, "questions")),
        );
    }
    if reply::holds(a, b, "elicitations") {
        merged.insert(
            "elicitations".into(),
            reply::elicitations(get(a, "elicitations"), get(b, "elicitations")),
        );
    }
    if reply::holds(a, b, "steering") {
        merged.insert(
            "steering".into(),
            reply::steering(get(a, "steering"), get(b, "steering")),
        );
    }
    if reply::holds(a, b, "steeringPlaces") {
        merged.insert(
            "steeringPlaces".into(),
            reply::steering_places(get(a, "steeringPlaces"), get(b, "steeringPlaces")),
        );
    }
    if reply::holds(a, b, "images") {
        merged.insert(
            "images".into(),
            reply::images(get(a, "images"), get(b, "images")),
        );
    }
    if reply::holds(a, b, "interim") {
        merged.insert(
            "interim".into(),
            reply::interim(get(a, "interim"), get(b, "interim")),
        );
    }
    for key in ["resting", "awaits"] {
        if status(&selected) == Some("running") && reply::holds(a, b, key) {
            let later = reply::at_least(get(a, key), get(b, key)).cloned();
            put(&mut merged, key, later);
        }
    }
    put(
        &mut merged,
        "plan",
        reply::at_least(get(a, "plan"), get(b, "plan")).cloned(),
    );
    if reply::holds(a, b, "visualizations") {
        merged.insert(
            "visualizations".into(),
            reply::visualizations(get(a, "visualizations"), get(b, "visualizations")),
        );
    }
    if reply::holds(a, b, "artifacts") {
        merged.insert(
            "artifacts".into(),
            reply::artifact_records(get(a, "artifacts"), get(b, "artifacts")),
        );
    }
    if reply::holds_files(a) || reply::holds_files(b) {
        for (field, groups) in reply::message_file_fields(a, b) {
            merged.insert(field.into(), groups);
        }
    }
    if reply::holds(a, b, "screens") {
        merged.insert(
            "screens".into(),
            reply::screen_cards(get(a, "screens"), get(b, "screens")),
        );
    }
    put(
        &mut merged,
        "workflow",
        reply::at_least(get(a, "workflow"), get(b, "workflow")).cloned(),
    );
    put(
        &mut merged,
        "nativeWorkflows",
        reply::at_least(get(a, "nativeWorkflows"), get(b, "nativeWorkflows")).cloned(),
    );
    if get(a, "durationMs").is_some() || get(b, "durationMs").is_some() {
        let zero = Value::from(0);
        merged.insert(
            "durationMs".into(),
            super::json::larger(
                get(a, "durationMs").unwrap_or(&zero),
                get(b, "durationMs").unwrap_or(&zero),
            ),
        );
    }
    Value::Object(merged)
}

/// Two copies of one reply merged as `sameRun` merges them, `a` this computer's: built on the later
/// of them, with what either recorded. A window's copy of a reply this app recorded is merged so
/// with what the app saved (reply_record.rs), since both come from the same events.
pub fn merge_reply(a: &Value, b: &Value) -> Value {
    let left_later = later_reply(a, b);
    let selected = if left_later { a } else { b }.clone();
    merged_step(a, b, left_later, selected)
}

/// `sameRun`: two copies of a chat that differ only in how far their replies got, merged, with a
/// one-sided change of its archive or settings that `base` (or an earlier copy) tells. `None` when
/// they differ otherwise.
fn same_run(left: &Value, right: &Value, base: Option<&Value>, options: &Options) -> Option<Value> {
    fn settings_of(c: &Value) -> Option<&Value> {
        c.get("settings")
    }
    let provider = |c: &Value| get_in(settings_of(c), "provider").cloned();
    if number_or(Some(left), "historyRevision", 0.0)
        != number_or(Some(right), "historyRevision", 0.0)
        || !same_opt(get(left, "rewind"), get(right, "rewind"))
        || provider(left) != provider(right)
        || !same_opt(get(left, "location"), get(right, "location"))
    {
        return None;
    }
    let archived_of = |c: &Value| truthy(c.get("archived"));
    let archive_differs = archived_of(left) != archived_of(right);
    let settings_differ = !same_opt(settings_of(left), settings_of(right));
    let before = match base {
        Some(base) => Some(base),
        None if !archive_differs && !settings_differ => None,
        None if earlier_copy(left, right) => Some(left),
        None if earlier_copy(right, left) => Some(right),
        None => None,
    };
    let mut archived = left.get("archived").cloned();
    let mut settings = left.get("settings").cloned();
    let mut chosen_at = left.get("chosenAt").cloned();
    if archive_differs {
        // Opening an app session can archive a chat while its owning host publishes a reply:
        // the one-sided archive or restore goes with that reply's checkpoint.
        match before {
            Some(before) if archived_of(left) == archived_of(before) => {
                archived = right.get("archived").cloned();
            }
            Some(before) if archived_of(right) == archived_of(before) => {}
            _ => return None,
        }
    }
    if settings_differ {
        // A reply's checkpoint and a one-sided edit for the next request, such as the account
        // switched to after a usage limit, are independent; edits on both sides are a conflict.
        match before {
            Some(before) if same_opt(settings_of(left), settings_of(before)) => {
                settings = right.get("settings").cloned();
                chosen_at = right.get("chosenAt").cloned();
            }
            Some(before) if same_opt(settings_of(right), settings_of(before)) => {}
            _ => return None,
        }
    }
    let (ours, theirs) = (messages(left), messages(right));
    let mut merged = Vec::with_capacity(ours.len().max(theirs.len()));
    let mut shared_run = false;
    for index in 0..ours.len().max(theirs.len()) {
        let (a, b) = match (ours.get(index), theirs.get(index)) {
            (Some(a), Some(b)) => (a, b),
            (a, b) => {
                merged.push(a.or(b).unwrap().clone());
                continue;
            }
        };
        if id(a) != id(b) {
            return None;
        }
        if run_id(a).is_some() && run_id(a) == text(b, "runId") {
            shared_run = true;
        }
        if same(a, b) {
            merged.push(a.clone());
            continue;
        }
        if run_id(a).is_none() || run_id(a) != text(b, "runId") {
            return None;
        }
        if !same_opt(a.get("settings"), b.get("settings")) {
            return None;
        }
        let left_later = later_step(left, right, index);
        let (chosen, other) = if left_later { (a, b) } else { (b, a) };
        // Unless the execution host itself restarted without this run: keep the newest checkpoint
        // content, but nothing will finish it, so its interruption outranks the stale running copy.
        let selected = if status(chosen) == Some("running")
            && interrupted(a)
            && options.dead_run.is_some_and(|dead| dead(left, a))
        {
            let mut ended = object(chosen);
            ended.insert("status".into(), "cancelled".into());
            ended.insert("error".into(), INTERRUPTED.into());
            Value::Object(ended)
        } else if cut_off_there(chosen) && score(other) < score(chosen) {
            with_its_end(other, chosen).into_owned()
        } else {
            chosen.clone()
        };
        merged.push(merged_step(a, b, left_later, selected));
    }
    if !shared_run {
        return None;
    }
    let generated = |c: &Value| text(c, "titleStatus") == Some("generated");
    let titled = if generated(left) {
        left
    } else if generated(right) {
        right
    } else {
        left
    };
    let mut chat = object(left);
    put(&mut chat, "archived", archived);
    put(&mut chat, "settings", settings);
    put(&mut chat, "chosenAt", chosen_at);
    put(&mut chat, "title", titled.get("title").cloned());
    put(&mut chat, "titleStatus", titled.get("titleStatus").cloned());
    put(&mut chat, "titleSource", titled.get("titleSource").cloned());
    let updated = |c: &Value| text(c, "updatedAt").unwrap_or("").to_owned();
    let later = if precedes(&updated(right), &updated(left)) {
        left
    } else {
        right
    };
    put(&mut chat, "updatedAt", later.get("updatedAt").cloned());
    chat.insert("messages".into(), Value::Array(merged));
    Some(Value::Object(chat))
}

/// `retainQuestions`: the copy a merge keeps, with what the other copy of each of its replies
/// recorded that this one lacks, as older relays and apps leave records out of what they send.
fn retain(selected: Cow<'_, Value>, other: Option<&Value>) -> Value {
    let Some(other) = other else {
        return selected.into_owned();
    };
    let mut others: HashMap<&str, &Value> = HashMap::new();
    for message in messages(other) {
        if let Some(key) = id(message) {
            others.entry(key).or_insert(message);
        }
    }
    // A device that knows less of a reply's end never undoes what its computer said of it, whatever was
    // chosen there for the chat since.
    fn ended<'a>(own: &'a Value, previous: &'a Value) -> Option<Cow<'a, Value>> {
        let knows = run_id(own).is_some() && run_id(own) == text(previous, "runId");
        (knows && cut_off_there(previous)).then(|| with_its_end(own, previous))
    }
    let mut changed: Vec<(usize, Value)> = Vec::new();
    let provider = |c: &Value| get_in(c.get("settings"), "provider").cloned();
    let connection = |c: &Value| get_in(c.get("settings"), "connectionId").cloned();
    if provider(&selected) != provider(other)
        || connection(&selected) != connection(other)
        || !same_opt(get(&selected, "location"), get(other, "location"))
    {
        for (index, own) in messages(&selected).iter().enumerate() {
            let previous = id(own).and_then(|key| others.get(key).copied());
            let ended = previous.and_then(|previous| ended(own, previous));
            if let Some(ended) = ended.filter(|ended| !same(ended, own)) {
                changed.push((index, ended.into_owned()));
            }
        }
        return with_messages(selected, changed);
    }
    for (index, message) in messages(&selected).iter().enumerate() {
        let Some(previous) = id(message).and_then(|key| others.get(key).copied()) else {
            continue;
        };
        if same(message, previous) {
            continue;
        }
        let own = message;
        let ended = ended(own, previous);
        let message = ended.as_deref().unwrap_or(own);
        let keeps = |key: &str| truthy(previous.get(key));
        if role(message) != Some("assistant")
            || role(previous) != Some("assistant")
            || run_id(message).is_none()
            || run_id(message) != text(previous, "runId")
            || !same_opt(message.get("settings"), previous.get("settings"))
            || (!list(previous, "blocks")
                .iter()
                .any(|b| text(b, "type") == Some("reasoning"))
                && list(previous, "questions").is_empty()
                && list(previous, "elicitations").is_empty()
                && list(previous, "steering").is_empty()
                && list(previous, "compactions").is_empty()
                && list(previous, "proposedPlans").is_empty()
                && !keeps("fileChanges")
                && !keeps("filesUndone")
                && !keeps("undoneEdits")
                && !keeps("accountUsage")
                && !keeps("usageLimit")
                && !keeps("rerouted")
                && !keeps("goal")
                && !keeps("timeSpent")
                && !keeps("memory")
                && !keeps("autoContinue")
                && !keeps(cut_off::MARK)
                && !keeps("tookOver")
                && list(previous, "interim").is_empty()
                && !keeps("resting")
                && !keeps("awaits")
                && get_in(get(previous, "usage"), "revision").is_none())
        {
            continue;
        }
        let merged = retained(message, previous);
        if !same(&merged, own) {
            changed.push((index, merged));
        }
    }
    with_messages(selected, changed)
}

/// A chat with each reply this app records as its own copy `left` has it: a device that lost touch with
/// the relay may have taken it for ended while it runs on (devices/routed.rs), and that copy won, since an
/// error counts for more than a reply that runs.
fn with_own_replies(
    chat: Value,
    left: Option<&Value>,
    right: Option<&Value>,
    options: &Options,
) -> Value {
    let (Some(own), Some(left), Some(right)) = (options.own_run, left, right) else {
        return chat;
    };
    let key = id(&chat).unwrap_or_default();
    let mut changed = Vec::new();
    for (index, merged) in messages(&chat).iter().enumerate() {
        let Some(run) = run_id(merged).filter(|run| own(key, run)) else {
            continue;
        };
        let copy = |chat: &'_ Value| -> Option<Value> {
            let mut replies = messages(chat).iter();
            replies.find(|reply| run_id(reply) == Some(run)).cloned()
        };
        let (Some(a), Some(b)) = (copy(left), copy(right)) else {
            continue;
        };
        if status(merged) != status(&a) || text(merged, "error") != text(&a, "error") {
            changed.push((index, merged_step(&a, &b, true, a.clone())));
        }
    }
    with_messages(Cow::Owned(chat), changed)
}

/// A chat with these messages in place of those it has there.
fn with_messages(chat: Cow<'_, Value>, changed: Vec<(usize, Value)>) -> Value {
    if changed.is_empty() {
        return chat.into_owned();
    }
    let mut chat = chat.into_owned();
    if let Some(Value::Array(items)) = chat.get_mut("messages") {
        for (index, message) in changed {
            items[index] = message;
        }
    }
    chat
}

/// One reply of `retain` with what its other copy recorded.
fn retained(message: &Value, previous: &Value) -> Value {
    let (a, b) = (message, previous);
    let mut merged = object(message);
    if reply::holds(a, b, "tookOver") {
        put(
            &mut merged,
            "tookOver",
            reply::either(a, b, "tookOver").cloned(),
        );
    }
    if reply::holds(a, b, "proposedPlans") {
        merged.insert(
            "proposedPlans".into(),
            reply::proposed_plans(get(a, "proposedPlans"), get(b, "proposedPlans")),
        );
    }
    if reply::holds(a, b, "compactions") {
        merged.insert(
            "compactions".into(),
            reply::compactions(get(a, "compactions"), get(b, "compactions")),
        );
    }
    undone::merge(a, b, &mut merged);
    let reasoning: Vec<Value> = list(b, "blocks")
        .iter()
        .filter(|block| text(block, "type") == Some("reasoning"))
        .cloned()
        .collect();
    merged.insert(
        "blocks".into(),
        Value::Array(reply::activity_blocks(list(a, "blocks"), &reasoning)),
    );
    if reply::holds(a, b, "usage") {
        put(
            &mut merged,
            "usage",
            reply::token_usage(get(a, "usage"), get(b, "usage")).cloned(),
        );
    }
    if reply::holds(a, b, "accountUsage") {
        put(
            &mut merged,
            "accountUsage",
            reply::account_usage(get(a, "accountUsage"), get(b, "accountUsage")).cloned(),
        );
    }
    if reply::holds(a, b, "questions") {
        merged.insert(
            "questions".into(),
            reply::questions(get(a, "questions"), get(b, "questions")),
        );
    }
    if reply::holds(a, b, "elicitations") {
        merged.insert(
            "elicitations".into(),
            reply::elicitations(get(a, "elicitations"), get(b, "elicitations")),
        );
    }
    if reply::holds(a, b, "steering") {
        merged.insert(
            "steering".into(),
            reply::steering(get(a, "steering"), get(b, "steering")),
        );
    }
    if reply::holds(a, b, "steeringPlaces") {
        merged.insert(
            "steeringPlaces".into(),
            reply::steering_places(get(a, "steeringPlaces"), get(b, "steeringPlaces")),
        );
    }
    if !list(b, "images").is_empty() {
        merged.insert(
            "images".into(),
            reply::images(get(a, "images"), get(b, "images")),
        );
    }
    if reply::holds(a, b, "fileChanges") {
        put(
            &mut merged,
            "fileChanges",
            reply::at_least(get(a, "fileChanges"), get(b, "fileChanges")).cloned(),
        );
    }
    if reply::holds(a, b, "usageLimit") {
        put(
            &mut merged,
            "usageLimit",
            reply::later_record(get(a, "usageLimit"), get(b, "usageLimit")).cloned(),
        );
    }
    if reply::holds(a, b, "rerouted") {
        put(
            &mut merged,
            "rerouted",
            reply::either(a, b, "rerouted").cloned(),
        );
    }
    if reply::holds(a, b, "goal") {
        put(
            &mut merged,
            "goal",
            reply::later_record(get(a, "goal"), get(b, "goal")).cloned(),
        );
    }
    if reply::holds(a, b, "timeSpent") {
        put(
            &mut merged,
            "timeSpent",
            reply::later_record(get(a, "timeSpent"), get(b, "timeSpent")).cloned(),
        );
    }
    if reply::holds(a, b, "memory") {
        put(
            &mut merged,
            "memory",
            reply::later_record(get(a, "memory"), get(b, "memory")).cloned(),
        );
    }
    if reply::holds(a, b, "autoContinue") {
        put(
            &mut merged,
            "autoContinue",
            reply::auto_continue(get(a, "autoContinue"), get(b, "autoContinue")),
        );
    }
    if reply::holds(a, b, cut_off::MARK) {
        let mark = reply::cut_off(status(a), a, b);
        put(&mut merged, cut_off::MARK, mark.cloned());
    }
    if reply::holds(a, b, "interim") {
        merged.insert(
            "interim".into(),
            reply::interim(get(a, "interim"), get(b, "interim")),
        );
    }
    for key in ["resting", "awaits"] {
        if status(a) == Some("running") && truthy(b.get(key)) {
            let later = reply::at_least(get(a, key), get(b, key)).cloned();
            put(&mut merged, key, later);
        }
    }
    Value::Object(merged)
}

/// `receivedChat`: the relay's copy of a chat this device only received, with the later step of
/// any reply this device's copy holds.
fn received(local: &Value, relay: &Value, options: &Options) -> Value {
    match same_run(local, relay, Some(local), options) {
        Some(merged) => {
            let mut chat = object(relay);
            chat.insert(
                "messages".into(),
                merged.get("messages").cloned().unwrap_or_default(),
            );
            Value::Object(chat)
        }
        None => retain(Cow::Borrowed(relay), Some(local)),
    }
}

/// `conflictCopy`: a chat kept beside its original under an id of its own. A reply it holds as
/// running goes on in the original, so the copy's ends here, and so do what goes on by itself and
/// what waits for its user to go on from a stop.
pub fn conflict_copy(conversation: &Value) -> Value {
    let mut copy = object(conversation);
    copy.insert("id".into(), uuid::Uuid::new_v4().to_string().into());
    let title = text(conversation, "title").unwrap_or("");
    copy.insert("title".into(), format!("{title} (conflict copy)").into());
    copy.insert("titleStatus".into(), "fallback".into());
    let list = messages(conversation)
        .iter()
        .map(|message| {
            let cached = get_in(get(message, "usage"), "cache").is_some();
            let goes_on = |key: &str| truthy(message.get(key));
            if status(message) != Some("running")
                && !goes_on("autoContinue")
                && !goes_on(cut_off::MARK)
                && !cached
            {
                return message.clone();
            }
            let mut item = object(message);
            item.remove("autoContinue");
            item.remove(cut_off::MARK);
            if cached {
                if let Some(Value::Object(usage)) = item.get_mut("usage") {
                    usage.remove("cache");
                }
            }
            if status(message) == Some("running") {
                item.insert("status".into(), "cancelled".into());
                item.insert("error".into(), COPIED.into());
                item.remove("backgroundWait");
                item.remove("awaits");
                item.remove("resting");
            }
            Value::Object(item)
        })
        .collect();
    copy.insert("messages".into(), Value::Array(list));
    Value::Object(copy)
}

/// `sameOrigin`: copies of one chat, each with what any of them names that never changes of where
/// it came from: the worktree it works in and the chat that started it.
fn same_origin<'a>(copies: [Copy<'a>; 3]) -> [Copy<'a>; 3] {
    ["worktree", "startedBy"]
        .into_iter()
        .fold(copies, |copies, field| {
            let Some(known) = copies
                .iter()
                .flatten()
                .find_map(|copy| get(copy, field).filter(|v| truthy(Some(v))).cloned())
            else {
                return copies;
            };
            copies.map(|copy| match copy {
                Some(copy) if !truthy(copy.get(field)) => {
                    let mut filled = object(&copy);
                    filled.insert(field.into(), known.clone());
                    Some(Cow::Owned(Value::Object(filled)))
                }
                other => other,
            })
        })
}

/// `sameChoice`: copies of one chat, each with when the settings it has were chosen: the latest time
/// any of them names for the same ones, so that a copy does not count as edited for that alone. Where
/// the others came from the first (`from_first`), settings that differ from its and come with no later
/// time went through an app or a relay that does not know of it, and were chosen after all that is
/// known.
fn same_choice<'a>(copies: [Copy<'a>; 3], from_first: bool) -> [Copy<'a>; 3] {
    let alike = |one: &Value, other: &Value| same_opt(one.get("settings"), other.get("settings"));
    let at = |own: &Value| {
        let same = copies.iter().flatten().filter(|other| alike(own, other));
        let latest = same.map(|copy| choice(copy)).max().unwrap_or("");
        match &copies[0] {
            Some(first) if from_first && !alike(own, first) && latest <= choice(first) => {
                choice_time(copies.iter().flatten().map(|copy| choice(copy)), 1)
            }
            _ => latest.to_owned(),
        }
    };
    let times = [0, 1, 2].map(|n| copies[n].as_deref().map(at));
    let mut times = times.into_iter().flatten();
    copies.map(|copy| {
        copy.map(|copy| {
            let at = times.next().unwrap_or_default();
            if choice(&copy) == at {
                return copy;
            }
            let mut chosen = object(&copy);
            chosen.insert("chosenAt".into(), at.into());
            Cow::Owned(Value::Object(chosen))
        })
    })
}

/// Whether two copies of a chat are the same but for when their settings were chosen.
pub fn same_but_when_chosen(a: &Value, b: &Value) -> bool {
    let (Some(a), Some(b)) = (a.as_object(), b.as_object()) else {
        return false;
    };
    let counts = |name: &&String| *name != "chosenAt";
    a.keys()
        .filter(counts)
        .all(|name| same_opt(a.get(name), b.get(name)))
        && b.keys().filter(counts).all(|name| a.contains_key(name))
}

/// `samePersistence` in src/lib/persistent-mode.ts: copies of one chat, each with the Persistent
/// mode any of them names for its next reply and for each of its replies.
fn same_persistence<'a>(copies: [Copy<'a>; 3]) -> [Copy<'a>; 3] {
    let mut known: HashMap<String, Value> = HashMap::new();
    let mut named = |key: Option<&str>, settings: Option<&Value>| {
        if let (Some(key), Some(persistent)) = (key, settings.and_then(|s| s.get("persistent"))) {
            known
                .entry(key.to_owned())
                .or_insert_with(|| persistent.clone());
        }
    };
    for copy in copies.iter().flatten() {
        named(id(copy), copy.get("settings"));
        for message in messages(copy) {
            named(id(message), message.get("settings"));
        }
        for message in list_in(copy.get("rewind"), "removed") {
            named(id(message), message.get("settings"));
        }
    }
    if known.is_empty() {
        return copies;
    }
    let lacks = |item: &Value| {
        item.get("settings")
            .and_then(Value::as_object)
            .is_some_and(|s| !s.contains_key("persistent"))
            && id(item).is_some_and(|key| known.contains_key(key))
    };
    let fill = |item: &mut Value| {
        let key = id(item).map(str::to_owned);
        if let (Some(key), Some(Value::Object(settings))) = (key, item.get_mut("settings")) {
            if !settings.contains_key("persistent") {
                if let Some(persistent) = known.get(&key) {
                    settings.insert("persistent".into(), persistent.clone());
                }
            }
        }
    };
    copies.map(|copy| {
        let copy = copy?;
        let needs = lacks(&copy)
            || messages(&copy).iter().any(&lacks)
            || list_in(copy.get("rewind"), "removed").iter().any(&lacks);
        if !needs {
            return Some(copy);
        }
        let mut filled = copy.into_owned();
        fill(&mut filled);
        if let Some(Value::Array(items)) = filled.get_mut("messages") {
            items.iter_mut().for_each(&fill);
        }
        if let Some(Value::Array(items)) = filled
            .get_mut("rewind")
            .and_then(|rewind| rewind.get_mut("removed"))
        {
            items.iter_mut().for_each(&fill);
        }
        Some(Cow::Owned(filled))
    })
}

/// What a message says of itself that never changes, and that a version which knows nothing of it leaves
/// out of what it saves (`marks` in src/lib/cut-off.ts): the stop it goes on after, the chat whose
/// agent needs its answer and for which message of its own, which message it goes on with, that its own
/// agent had asked for it, or through whose agents it came.
const MARKS: [&str; 6] = [
    cut_off::MESSAGE,
    ANSWER_TO,
    ASKED_FOR,
    NEEDED_FOR,
    GOES_ON_WITH,
    ASKED_THROUGH,
];

/// `sameMarks` in src/lib/cut-off.ts: copies of one chat, each with those marks of its messages that any
/// of them has.
fn same_marks<'a>(copies: [Copy<'a>; 3]) -> [Copy<'a>; 3] {
    let marks = |message: &Value| -> Vec<(&str, Value)> {
        let marks = MARKS.into_iter();
        marks
            .filter_map(|name| Some((name, get(message, name)?.clone())))
            .collect()
    };
    // Of each message the copy that says most of it.
    let mut known: HashMap<String, Vec<(&str, Value)>> = HashMap::new();
    for copy in copies.iter().flatten() {
        let removed = list_in(copy.get("rewind"), "removed");
        for message in messages(copy).iter().chain(removed) {
            let marks = marks(message);
            let Some(key) = id(message).filter(|_| !marks.is_empty()) else {
                continue;
            };
            let most = known.entry(key.to_owned()).or_default();
            if marks.len() > most.len() {
                *most = marks;
            }
        }
    }
    if known.is_empty() {
        return copies;
    }
    let lacked = |message: &Value| -> Vec<(&str, Value)> {
        let told = id(message).and_then(|key| known.get(key));
        let told = told.into_iter().flatten();
        told.filter(|(name, _)| get(message, name).is_none())
            .cloned()
            .collect()
    };
    let fill = |message: &mut Value| {
        let lacked = lacked(message);
        if let Some(fields) = message.as_object_mut() {
            for (name, mark) in lacked {
                fields.insert(name.into(), mark);
            }
        }
    };
    copies.map(|copy| {
        let copy = copy?;
        let mut all = messages(&copy)
            .iter()
            .chain(list_in(copy.get("rewind"), "removed"));
        if all.all(|message| lacked(message).is_empty()) {
            return Some(copy);
        }
        let mut filled = copy.into_owned();
        if let Some(Value::Array(items)) = filled.get_mut("messages") {
            items.iter_mut().for_each(fill);
        }
        let removed = filled.get_mut("rewind");
        if let Some(Value::Array(items)) = removed.and_then(|own| own.get_mut("removed")) {
            items.iter_mut().for_each(fill);
        }
        Some(Cow::Owned(filled))
    })
}

fn list_in<'a>(value: Option<&'a Value>, key: &str) -> &'a [Value] {
    value.map(|value| list(value, key)).unwrap_or(&[])
}

/// `backgroundUpdate`: whether `updated` is `before` with only its replies or its generated title
/// further along, which a deletion on the other side outranks.
fn background_update(before: &Value, updated: &Value) -> bool {
    let mut metadata = object(updated);
    put(&mut metadata, "updatedAt", before.get("updatedAt").cloned());
    put(&mut metadata, "messages", before.get("messages").cloned());
    let pending = text(before, "titleStatus") == Some("pending");
    let generated =
        text(updated, "titleStatus") == Some("generated") && truthy(updated.get("titleSource"));
    let fallback = text(updated, "titleStatus") == Some("fallback")
        && same_opt(updated.get("title"), before.get("title"));
    if pending && (generated || fallback) {
        for key in ["title", "titleStatus", "titleSource"] {
            put(&mut metadata, key, before.get(key).cloned());
        }
    }
    let (old, new) = (messages(before), messages(updated));
    if !same(&Value::Object(metadata), before) || old.len() != new.len() {
        return false;
    }
    if old.iter().zip(new).all(|(a, b)| same(a, b)) {
        return true;
    }
    same_run(before, updated, Some(before), &Options::default()).is_some()
        && old.iter().zip(new).all(|(message, later)| {
            same(message, later)
                || (status(message) == Some("running")
                    && run_id(message).is_some()
                    && id(message) == id(later))
        })
}

/// What a sync merged of chats (`merged`), merged again with what changed in them here since it read
/// them.
pub fn merge_since(read: &[&Value], now: &[&Value], merged: &[&Value]) -> Vec<Value> {
    let options = Options {
        newer_here: true,
        ..Options::default()
    };
    merge(read, now, merged, &options)
}

/// The conversations `mergeShared` gives for three copies of a workspace's: the one both sides last
/// agreed on (`base`), this computer's (`local`) and the relay's (`remote`), restricted to the
/// same chats. A chat missing from a side is one that side does not hold. The copies are borrowed,
/// so the relay's copy that still is the baseline's compares with it at once.
pub fn merge(
    base: &[&Value],
    local: &[&Value],
    remote: &[&Value],
    options: &Options,
) -> Vec<Value> {
    let index = |list: &[&Value]| -> HashMap<String, usize> {
        let mut map = HashMap::new();
        for (at, item) in list.iter().enumerate() {
            if let Some(key) = id(item) {
                // A later item of the same id replaces an earlier one, as in a Map built from them.
                map.insert(key.to_owned(), at);
            }
        }
        map
    };
    let (b, l, r) = (index(base), index(local), index(remote));
    let mut ids: Vec<&str> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in base.iter().chain(local).chain(remote).copied() {
        if let Some(key) = id(item) {
            if seen.insert(key) {
                ids.push(key);
            }
        }
    }
    let mut result = Vec::new();
    for key in ids {
        let copies = [
            b.get(key).map(|&at| Cow::Borrowed(base[at])),
            l.get(key).map(|&at| Cow::Borrowed(local[at])),
            r.get(key).map(|&at| Cow::Borrowed(remote[at])),
        ];
        let copies = same_marks(same_persistence(same_origin(copies)));
        let [before, left, right] = same_choice(copies, !options.newer_here);
        let (before, left, right) = (before.as_deref(), left.as_deref(), right.as_deref());
        if let (Some(left_copy), Some(received_here)) = (left, options.received) {
            if !same_opt(left, right) && received_here(key) {
                if let Some(right) = right {
                    result.push(received(left_copy, right, options));
                }
                continue;
            }
        }
        if same_opt(left, right) || same_opt(before, right) {
            if let Some(left) = left {
                result.push(retain(Cow::Borrowed(left), right));
            }
            continue;
        }
        if same_opt(before, left) {
            if let Some(right) = right {
                result.push(retain(Cow::Borrowed(right), left));
            }
            continue;
        }
        if let Some(before) = before {
            if (left.is_none() || right.is_none())
                && background_update(before, left.or(right).unwrap())
            {
                continue;
            }
        }
        if let (Some(a), Some(b)) = (left, right) {
            let history = |c: &Value| number_or(Some(c), "historyRevision", 0.0);
            if history(a) != history(b) {
                // Rewind and file Undo replace the history: an older copy yields unless it holds
                // deliberate edits. Its one-sided archive change still applies, as for replies.
                let (newer, older) = if history(a) > history(b) {
                    (a, b)
                } else {
                    (b, a)
                };
                let archived = |c: &Value| truthy(c.get("archived"));
                let archived_older = before.is_some_and(|original| {
                    archived(older) != archived(original) && archived(newer) == archived(original)
                });
                if archived_older {
                    let mut kept = object(newer);
                    put(&mut kept, "archived", older.get("archived").cloned());
                    result.push(Value::Object(kept));
                } else {
                    result.push(newer.clone());
                }
                let yields = before.is_some_and(|original| {
                    let mut unarchived = object(older);
                    put(
                        &mut unarchived,
                        "archived",
                        original.get("archived").cloned(),
                    );
                    background_update(original, &Value::Object(unarchived))
                });
                if !yields {
                    result.push(conflict_copy(older));
                }
                continue;
            }
            if let Some(response) = same_run(a, b, before, options) {
                result.push(response);
                continue;
            }
        }
        if let Some(right) = right {
            result.push(right.clone());
        }
        if let Some(left) = left {
            result.push(conflict_copy(left));
        }
    }
    let own = |chat: Value| {
        let key = id(&chat).map(str::to_owned).unwrap_or_default();
        let (left, right) = (l.get(&key), r.get(&key));
        let (left, right) = (left.map(|&at| local[at]), right.map(|&at| remote[at]));
        with_own_replies(chat, left, right, options)
    };
    // Whichever side a conversation came from, a reply that ran no longer reads as ended.
    result.into_iter().map(own).map(settled).collect()
}

/// Whether a chat holds this message, as `holds` in sends/letter.rs tells of a saved one.
pub fn holds(chat: &Value, message: &str) -> bool {
    let removed = get(chat, "rewind").map_or(&[][..], |rewind| list(rewind, "removed"));
    let mut held = messages(chat).iter().chain(removed);
    held.any(|one| id(one) == Some(message))
}

/// `onlyRepliesMoved`: whether `after` is `before` with only its replies further along, which a
/// merge reconciles by itself. Any other change has to reach the sync checkpoint at once.
pub fn only_replies_moved(before: Option<&Value>, after: &Value) -> bool {
    let Some(before) = before else {
        return false;
    };
    let (old, new) = (messages(before), messages(after));
    if old.len() != new.len() {
        return false;
    }
    for (a, b) in old.iter().zip(new) {
        if id(a) != id(b) || role(a) != role(b) || (role(a) != Some("assistant") && !same(a, b)) {
            return false;
        }
    }
    let named = [before, after].map(|chat| chat.as_object().into_iter().flatten());
    let mut names = named.into_iter().flatten().map(|(name, _)| name.as_str());
    names.all(|name| {
        matches!(name, "messages" | "updatedAt") || same_opt(before.get(name), after.get(name))
    })
}
