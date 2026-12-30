//! How two copies of one reply's records merge, field by field, as the window's modules merge them
//! (each function names the TypeScript one it follows). A reply is written by the computer that
//! runs it, so its copies differ in time, never in content: each record is taken by its id at its
//! later revision.
use super::json::{compare, get, id, larger, list, list_of, number_or, put, text, truthy};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

fn same_id(a: &Value, b: &Value) -> bool {
    id(a).is_some() && id(a) == id(b)
}
fn revision(value: &Value) -> f64 {
    number_or(Some(value), "revision", f64::NAN)
}
fn find(list: &[Value], item: &Value) -> Option<usize> {
    let wanted = id(item);
    list.iter().position(|v| id(v) == wanted)
}

/// The saved block an incoming one updates: reasoning, a call or a progress message by its id, a
/// note by its text (`blockKey` in src/lib/activity.ts).
fn block_key(block: &Value) -> Option<String> {
    match text(block, "type") {
        Some("reasoning") => Some(format!("reasoning\n{}", id(block).unwrap_or(""))),
        Some("activity") => {
            if let Some(tool) = get(block, "tool") {
                return Some(format!("tool\n{}", id(tool).unwrap_or("")));
            }
            if let Some(progress) = get(block, "progress") {
                return Some(format!("progress\n{}", id(progress).unwrap_or("")));
            }
            Some(format!("note\n{}", text(block, "text").unwrap_or("")))
        }
        _ => None,
    }
}

/// `mergeReasoningBlocks` in src/lib/reasoning.ts.
fn merge_reasoning(left: &[&Value], right: &[&Value]) -> Vec<Value> {
    let mut result: Vec<Value> = left.iter().map(|b| (*b).clone()).collect();
    for block in right {
        match result.iter().position(|b| same_id(b, block)) {
            Some(index) => {
                if revision(block) > revision(&result[index]) {
                    result[index] = (*block).clone();
                }
            }
            None => result.push((*block).clone()),
        }
    }
    result
}

/// `mergeActivityBlocks` in src/lib/activity.ts: `left`'s blocks, each call, progress message and
/// reasoning block at the later revision either holds, and `right`'s new ones after them.
pub fn activity_blocks(left: &[Value], right: &[Value]) -> Vec<Value> {
    let mut result = left.to_vec();
    let mut places: HashMap<String, usize> = HashMap::new();
    for (index, block) in result.iter().enumerate() {
        if let Some(key) = block_key(block) {
            places.entry(key).or_insert(index);
        }
    }
    let reasoning = |blocks: &[Value]| -> Vec<Value> {
        blocks
            .iter()
            .filter(|b| text(b, "type") == Some("reasoning"))
            .cloned()
            .collect()
    };
    let (ours, theirs) = (reasoning(left), reasoning(right));
    let merged = merge_reasoning(
        &ours.iter().collect::<Vec<_>>(),
        &theirs.iter().collect::<Vec<_>>(),
    );
    for block in merged {
        let key = block_key(&block).unwrap_or_default();
        match places.get(&key) {
            Some(&index) => result[index] = block,
            None => {
                places.entry(key).or_insert(result.len());
                result.push(block);
            }
        }
    }
    for block in right {
        if text(block, "type") != Some("activity") {
            continue;
        }
        let key = block_key(block).unwrap_or_default();
        match places.get(&key) {
            None => {
                places.entry(key).or_insert(result.len());
                result.push(block.clone());
            }
            Some(&index) => {
                let held = &result[index];
                if let Some(tool) = get(block, "tool") {
                    if revision(tool) > number_or(get(held, "tool"), "revision", -1.0) {
                        result[index] = block.clone();
                        continue;
                    }
                }
                if let Some(progress) = get(block, "progress") {
                    if revision(progress) > number_or(get(held, "progress"), "revision", -1.0) {
                        result[index] = block.clone();
                    }
                }
            }
        }
    }
    result
}

/// Records by id, each at its later revision, a record whose revision is not later left as it is:
/// `mergeQuestions`, `mergeVisualizations`, `mergeArtifactRecords` and `mergeSentFiles`.
fn later_by_revision(left: &[Value], right: &[Value]) -> Vec<Value> {
    let mut result = left.to_vec();
    for item in right {
        match find(&result, item) {
            Some(index) if revision(&result[index]) >= revision(item) => {}
            Some(index) => result[index] = item.clone(),
            None => result.push(item.clone()),
        }
    }
    result
}

/// `mergeQuestions` in src/lib/questions.ts: each at its later revision, and one its user answered after
/// a stop cut off its reply over a copy in which that stop had withdrawn it (questions.rs).
pub fn questions(left: Option<&Value>, right: Option<&Value>) -> Value {
    let answered = |question: &Value| text(question, "status") == Some("answered");
    let mut result = list_of(left).to_vec();
    for item in list_of(right) {
        match find(&result, item) {
            Some(index) => {
                let held = &result[index];
                let later = revision(item) > revision(held)
                    || (revision(item) == revision(held) && answered(item) && !answered(held));
                if later {
                    result[index] = item.clone();
                }
            }
            None => result.push(item.clone()),
        }
    }
    Value::Array(result)
}

/// `mergeCutOff` in src/lib/cut-off.ts: the mark of a stop that goes with a reply that ended with
/// `status`. One that completed was cut off by none, whatever a copy that saw less of it took it for,
/// unless its agent had saved where it stood and ended it for a restart.
pub fn cut_off<'a>(status: Option<&str>, a: &'a Value, b: &'a Value) -> Option<&'a Value> {
    let goes = |mark: &&Value| match status {
        Some("running") => true,
        Some("cancelled") => !truthy(mark.get("saved")),
        Some("complete") => truthy(mark.get("saved")),
        _ => false,
    };
    let marks = [a, b].into_iter();
    marks
        .filter_map(|copy| get(copy, crate::cut_off::MARK))
        .find(goes)
}

/// `mergeVisualizations` in src/lib/visualizations.ts.
pub fn visualizations(left: Option<&Value>, right: Option<&Value>) -> Value {
    Value::Array(later_by_revision(list_of(left), list_of(right)))
}

/// `mergeArtifactRecords` in src/lib/artifact-records.ts.
pub fn artifact_records(left: Option<&Value>, right: Option<&Value>) -> Value {
    Value::Array(later_by_revision(list_of(left), list_of(right)))
}

/// `mergeElicitations` in src/lib/elicitations.ts: a form's later revision replaces it only while
/// it is pending.
pub fn elicitations(left: Option<&Value>, right: Option<&Value>) -> Value {
    let mut result = list_of(left).to_vec();
    for item in list_of(right) {
        match find(&result, item) {
            None => result.push(item.clone()),
            Some(index) => {
                let held = &result[index];
                if text(held, "runId") == text(item, "runId")
                    && revision(held) < revision(item)
                    && text(held, "status") == Some("pending")
                {
                    result[index] = item.clone();
                }
            }
        }
    }
    Value::Array(result)
}

/// `mergeSteering` in src/lib/steering.ts: each receipt once, in the order of their sequence.
pub fn steering(left: Option<&Value>, right: Option<&Value>) -> Value {
    let mut result = list_of(left).to_vec();
    for item in list_of(right) {
        if result.iter().any(|held| id(held) == id(item)) {
            continue;
        }
        result.push(item.clone());
        // A stable sort, as JavaScript's.
        result.sort_by(|a, b| {
            number_or(Some(a), "sequence", f64::NAN)
                .partial_cmp(&number_or(Some(b), "sequence", f64::NAN))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }
    Value::Array(result)
}

/// `mergeSteeringPlaces` in src/lib/steering.ts: one place per steer, sorted by id, with the larger
/// count of what came before it and the earlier time.
pub fn steering_places(left: Option<&Value>, right: Option<&Value>) -> Value {
    let mut order: Vec<String> = Vec::new();
    let mut places: HashMap<String, Map<String, Value>> = HashMap::new();
    for next in list_of(left).iter().chain(list_of(right)) {
        let key = id(next).unwrap_or("").to_owned();
        let held = places.get(&key);
        let zero = Value::from(0);
        let held_after = held
            .and_then(|h| h.get("after"))
            .filter(|v| !v.is_null())
            .unwrap_or(&zero);
        let after = larger(held_after, next.get("after").unwrap_or(&zero));
        let held_at = held
            .and_then(|h| h.get("at"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        let next_at = text(next, "at").filter(|s| !s.is_empty());
        let at = match (held_at, next_at) {
            (Some(a), Some(b)) => Some(if super::json::precedes(a, b) { a } else { b }),
            _ => held
                .and_then(|h| h.get("at"))
                .and_then(Value::as_str)
                .or_else(|| text(next, "at")),
        }
        .map(str::to_owned);
        let images = held
            .and_then(|h| h.get("images"))
            .filter(|v| !v.is_null())
            .or_else(|| get(next, "images"))
            .cloned();
        let about = held
            .and_then(|h| h.get("about"))
            .filter(|v| !v.is_null())
            .or_else(|| get(next, "about"))
            .cloned();
        let mut place = Map::new();
        place.insert("id".into(), next.get("id").cloned().unwrap_or(Value::Null));
        place.insert("after".into(), after);
        if let Some(at) = at.filter(|at| !at.is_empty()) {
            place.insert("at".into(), Value::String(at));
        }
        if let Some(images) = images {
            place.insert("images".into(), images);
        }
        if let Some(about) = about {
            place.insert("about".into(), about);
        }
        if !places.contains_key(&key) {
            order.push(key.clone());
        }
        places.insert(key, place);
    }
    order.sort_by(|a, b| compare(a, b));
    Value::Array(
        order
            .into_iter()
            .filter_map(|key| places.remove(&key).map(Value::Object))
            .collect(),
    )
}

/// `mergeImages` in src/lib/images.ts: each image once.
pub fn images(left: Option<&Value>, right: Option<&Value>) -> Value {
    let left = list_of(left);
    let held: HashSet<Option<&str>> = left.iter().map(id).collect();
    Value::Array(
        left.iter()
            .chain(
                list_of(right)
                    .iter()
                    .filter(|image| !held.contains(&id(image))),
            )
            .cloned()
            .collect(),
    )
}

/// `mergeCompactions` in src/lib/compaction.ts: each marker at its later revision, in the larger
/// place either copy gives it.
pub fn compactions(left: Option<&Value>, right: Option<&Value>) -> Value {
    let mut result = list_of(left).to_vec();
    for next in list_of(right) {
        match find(&result, next) {
            Some(index) => {
                let held = &result[index];
                let kept = if revision(next) > revision(held) {
                    next
                } else {
                    held
                };
                let after = match (get(held, "after"), get(next, "after")) {
                    (None, b) => b.cloned(),
                    (a, None) => a.cloned(),
                    (Some(a), Some(b)) => Some(larger(a, b)),
                };
                let kept_after = get(kept, "after");
                let same = match (&after, kept_after) {
                    (None, None) => true,
                    (Some(a), Some(b)) => a.as_f64() == b.as_f64(),
                    _ => false,
                };
                result[index] = if same {
                    kept.clone()
                } else {
                    let mut copy = super::json::object(kept);
                    put(&mut copy, "after", after);
                    Value::Object(copy)
                };
            }
            None => result.push(next.clone()),
        }
    }
    Value::Array(result)
}

/// `mergeProposedPlans` in src/lib/proposed-plans.ts: a plan at its later revision until it is
/// complete.
pub fn proposed_plans(left: Option<&Value>, right: Option<&Value>) -> Value {
    let mut result = list_of(left).to_vec();
    for next in list_of(right) {
        match find(&result, next) {
            Some(index) => {
                if !truthy(result[index].get("complete"))
                    && revision(next) > revision(&result[index])
                {
                    result[index] = next.clone();
                }
            }
            None => result.push(next.clone()),
        }
    }
    Value::Array(result)
}

/// `mergeScreenCards` in src/lib/screens.ts.
pub fn screen_cards(left: Option<&Value>, right: Option<&Value>) -> Value {
    let mut result = list_of(left).to_vec();
    for card in list_of(right) {
        match find(&result, card) {
            Some(index) => {
                if revision(&result[index]) < revision(card) {
                    result[index] = card.clone();
                }
            }
            None => result.push(card.clone()),
        }
    }
    Value::Array(result)
}

/// `mergeInterim` in src/lib/persistent-mode.ts: each message once, the first copy that tells when
/// it was sent, in the order they were sent.
pub fn interim(left: Option<&Value>, right: Option<&Value>) -> Value {
    let mut order: Vec<String> = Vec::new();
    let mut sent: HashMap<String, &Value> = HashMap::new();
    for message in list_of(left).iter().chain(list_of(right)) {
        let key = id(message).unwrap_or("").to_owned();
        let has_at = sent.get(&key).is_some_and(|held| truthy(held.get("at")));
        if !has_at {
            if !sent.contains_key(&key) {
                order.push(key.clone());
            }
            sent.insert(key, message);
        }
    }
    let mut items: Vec<&Value> = order
        .iter()
        .filter_map(|key| sent.get(key).copied())
        .collect();
    items.sort_by(|a, b| {
        let at = |v: &Value| text(v, "at").unwrap_or("").to_owned();
        compare(&at(a), &at(b)).then_with(|| compare(id(a).unwrap_or(""), id(b).unwrap_or("")))
    });
    Value::Array(items.into_iter().cloned().collect())
}

/// `(a?.revision ?? -1) >= (b?.revision ?? -1) ? a : b`, as `latestFileChanges`, `latestResting`
/// and a reply's plan and workflows choose.
pub fn at_least<'a>(a: Option<&'a Value>, b: Option<&'a Value>) -> Option<&'a Value> {
    if number_or(a, "revision", -1.0) >= number_or(b, "revision", -1.0) {
        a
    } else {
        b
    }
}

/// `latestTokenUsage` in src/lib/spend.ts: the later by revision, `a` unless `b`'s is later.
pub fn token_usage<'a>(a: Option<&'a Value>, b: Option<&'a Value>) -> Option<&'a Value> {
    if number_or(b, "revision", -1.0) > number_or(a, "revision", -1.0) {
        b
    } else {
        a
    }
}

/// `latestAccountUsage` in src/lib/spend.ts.
pub fn account_usage<'a>(a: Option<&'a Value>, b: Option<&'a Value>) -> Option<&'a Value> {
    match (a, b) {
        (None, b) => b,
        (Some(a), None) => Some(a),
        (Some(x), Some(y)) => {
            if text(x, "runId") != text(y, "runId") || revision(x) >= revision(y) {
                a
            } else {
                b
            }
        }
    }
}

/// The later of two records by revision when both hold one, else the one there is:
/// `latestUsageLimit`, `latestGoal` and `latestTimeSpent`.
pub fn later_record<'a>(left: Option<&'a Value>, right: Option<&'a Value>) -> Option<&'a Value> {
    match (left, right) {
        (Some(l), Some(r)) => Some(if revision(r) > revision(l) { r } else { l }),
        _ => left.or(right),
    }
}

/// `mergeAutoContinue` in src/lib/usage-limits.ts: one turned off stays off, and one held for the
/// user stays held.
pub fn auto_continue(left: Option<&Value>, right: Option<&Value>) -> Option<Value> {
    let (Some(l), Some(r)) = (left, right) else {
        return left.or(right).cloned();
    };
    let (l_off, r_off) = (truthy(l.get("off")), truthy(r.get("off")));
    if l_off != r_off {
        return Some(if l_off { l } else { r }.clone());
    }
    let changed = |v: &Value| text(v, "changedAt").unwrap_or("").to_owned();
    let later = if super::json::precedes(&changed(l), &changed(r)) {
        r
    } else {
        l
    };
    if (truthy(l.get("held")) || truthy(r.get("held"))) && !truthy(later.get("held")) {
        let mut copy = super::json::object(later);
        copy.insert("held".into(), Value::Bool(true));
        return Some(Value::Object(copy));
    }
    Some(later.clone())
}

/// The field of a reply that keeps a group of files it showed (`filesField` in
/// src/lib/sent-files.ts): the oldest every release reading it can read.
fn files_field(group: &Value) -> &'static str {
    const IMAGES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];
    const MODELS: [&str; 5] = [
        "model/gltf-binary",
        "model/gltf+json",
        "model/obj",
        "model/stl",
        "model/fbx",
    ];
    const OTHERS: [&str; 8] = [
        "text/csv",
        "text/tab-separated-values",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "application/vnd.ms-excel.sheet.macroEnabled.12",
        "text/markdown",
        "video/mp4",
        "video/webm",
        "video/quicktime",
    ];
    let kinds: Vec<&str> = list(group, "files")
        .iter()
        .map(|file| text(file, "mediaType").unwrap_or(""))
        .collect();
    let picture = |kind: &&str| IMAGES.contains(kind) || MODELS.contains(kind);
    if kinds.iter().all(picture) {
        "sentFiles"
    } else if kinds
        .iter()
        .all(|kind| picture(kind) || OTHERS.contains(kind))
    {
        "extraSentFiles"
    } else {
        "laterSentFiles"
    }
}
const FILES_FIELDS: [&str; 3] = ["sentFiles", "extraSentFiles", "laterSentFiles"];

/// Every group a reply showed, from all its fields, each once at its latest revision
/// (`messageFiles` in src/lib/sent-files.ts).
fn message_files(message: &Value) -> Vec<Value> {
    files_of(|field| list(message, field))
}

/// `messageFiles` over a message's fields as `field` reads them.
fn files_of<'a>(field: impl Fn(&str) -> &'a [Value]) -> Vec<Value> {
    let sent = field("sentFiles");
    let (extra, later) = (field("extraSentFiles"), field("laterSentFiles"));
    if extra.is_empty() && later.is_empty() {
        return sent.to_vec();
    }
    let mut groups = sent.to_vec();
    for group in extra.iter().chain(later) {
        match find(&groups, group) {
            None => groups.push(group.clone()),
            Some(index) => {
                if revision(group) > revision(&groups[index]) {
                    groups[index] = group.clone();
                }
            }
        }
    }
    groups
}

/// `mergeMessageFiles` in src/lib/sent-files.ts: the fields of two copies of a reply's groups, each
/// group at its later revision in the field that suits it. A field either copy had stays.
pub fn message_file_fields(a: &Value, b: &Value) -> Vec<(&'static str, Value)> {
    let groups = later_by_revision(&message_files(a), &message_files(b));
    let mut fields = Vec::new();
    for field in FILES_FIELDS {
        let kept: Vec<Value> = groups
            .iter()
            .filter(|group| files_field(group) == field)
            .cloned()
            .collect();
        if truthy(a.get(field)) || truthy(b.get(field)) || !kept.is_empty() {
            fields.push((field, Value::Array(kept)));
        }
    }
    fields
}

/// Whether a message holds any of the groups of files a reply showed.
pub fn holds_files(message: &Value) -> bool {
    FILES_FIELDS.iter().any(|field| truthy(message.get(*field)))
}

/// `placeSentFiles` in src/lib/sent-files.ts: a group added to the reply, or a later revision of
/// one, in the field that suits it; a group sent again with another kind of file moves there.
pub fn place_sent_files(message: &mut Map<String, Value>, group: &Value) {
    let known = files_of(|field| list_of(message.get(field)))
        .iter()
        .any(|g| same_id(g, group) && revision(g) >= revision(group));
    if known {
        return;
    }
    let into = files_field(group);
    for field in FILES_FIELDS {
        if field == into {
            continue;
        }
        if let Some(Value::Array(groups)) = message.get_mut(field) {
            if groups.iter().any(|g| same_id(g, group)) {
                groups.retain(|g| !same_id(g, group));
            }
        }
    }
    let kept = later_by_revision(list_of(message.get(into)), std::slice::from_ref(group));
    message.insert(into.into(), Value::Array(kept));
}

/// `mergePublishedArtifacts` in src/lib/published-artifacts.ts: each by id, replaced only by a
/// later revision.
pub fn published_artifacts(left: Option<&Value>, right: Option<&Value>) -> Value {
    let mut result = list_of(left).to_vec();
    for item in list_of(right) {
        match find(&result, item) {
            None => result.push(item.clone()),
            Some(index) => {
                if revision(&result[index]) < revision(item) {
                    result[index] = item.clone();
                }
            }
        }
    }
    Value::Array(result)
}

/// The other copy's field, for a field merged by taking one of two copies' values.
pub fn either<'a>(a: &'a Value, b: &'a Value, key: &str) -> Option<&'a Value> {
    get(a, key).or_else(|| get(b, key))
}

/// Whether either of two messages holds a field, as `a.key || b.key` reads it.
pub fn holds(a: &Value, b: &Value, key: &str) -> bool {
    truthy(a.get(key)) || truthy(b.get(key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn calls_and_reasoning_take_their_later_revision_in_place() {
        let left = vec![
            json!({"type": "reasoning", "id": "r", "revision": 1, "text": "a", "truncated": false}),
            json!({"type": "activity", "text": "", "tool": {"id": "t", "revision": 1}}),
            json!({"type": "markdown", "text": "done"}),
        ];
        let right = vec![
            json!({"type": "reasoning", "id": "r", "revision": 2, "text": "ab", "truncated": false}),
            json!({"type": "activity", "text": "", "tool": {"id": "t", "revision": 3}}),
            json!({"type": "activity", "text": "", "tool": {"id": "u", "revision": 1}}),
            json!({"type": "markdown", "text": "other"}),
        ];
        let merged = activity_blocks(&left, &right);
        assert_eq!(merged.len(), 4);
        assert_eq!(merged[0]["revision"], 2);
        assert_eq!(merged[1]["tool"]["revision"], 3);
        assert_eq!(merged[2], json!({"type": "markdown", "text": "done"}));
        assert_eq!(merged[3]["tool"]["id"], "u");
        // An older revision changes nothing.
        assert_eq!(activity_blocks(&right, &left)[1]["tool"]["revision"], 3);
    }

    #[test]
    fn steering_places_keep_one_per_steer_with_the_larger_count_and_earlier_time() {
        let left = json!([{"id": "b", "after": 3, "at": "2"}, {"id": "a", "after": 1}]);
        let right = json!([{"id": "b", "after": 2, "at": "1", "images": ["x"]}]);
        assert_eq!(
            steering_places(Some(&left), Some(&right)),
            json!([{"id": "a", "after": 1}, {"id": "b", "after": 3, "at": "1", "images": ["x"]}])
        );
        // Whom it is about stays, though a copy from before lacks that.
        let about = json!([{"id": "a", "after": 1, "about": {"id": "s", "name": "S"}}]);
        for (one, other) in [(&about, &left), (&left, &about)] {
            let both = steering_places(Some(one), Some(other));
            assert_eq!(both[0], about[0]);
        }
    }

    #[test]
    fn continuation_turned_off_or_held_stays_so() {
        let on = json!({"at": "x", "changedAt": "2"});
        let off = json!({"off": true, "changedAt": "1"});
        assert_eq!(auto_continue(Some(&on), Some(&off)), Some(off.clone()));
        let held = json!({"at": "x", "held": true, "changedAt": "1"});
        assert_eq!(
            auto_continue(Some(&held), Some(&on)),
            Some(json!({"at": "x", "changedAt": "2", "held": true}))
        );
    }

    #[test]
    fn groups_of_files_move_to_the_field_that_suits_them() {
        let image = json!({"id": "g", "revision": 1, "files": [{"mediaType": "image/png"}]});
        let audio = json!({"id": "g", "revision": 2, "files": [{"mediaType": "audio/mpeg"}]});
        let fields = message_file_fields(
            &json!({"sentFiles": [image]}),
            &json!({"laterSentFiles": [audio.clone()]}),
        );
        assert_eq!(
            fields,
            vec![("sentFiles", json!([])), ("laterSentFiles", json!([audio]))]
        );
    }
}
