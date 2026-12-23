//! Two writers of one run, the computer driving it and anyone answering, commanding or writing a
//! note, compare-and-set the same document. When one write loses, its changes are merged over the
//! newer copy: lists by id, each item by its own revision, so progress, answers, commands and notes
//! never overwrite each other (`mergeRun` in src/lib/workflow-merge.ts; change both together).
use super::{
    js,
    model::{fresh_key, KEPT_ALERTS},
};
use crate::relay_sync::json::{list, number_or, put, same_opt, text, truthy};
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet};

/// What tells an item of a run's list, and which of two copies of it is the later one.
type Rank = fn(&Value) -> f64;
fn by_revision(item: &Value) -> f64 {
    number_or(Some(item), "revision", 0.0)
}
fn by_turns(session: &Value) -> f64 {
    let ended = if truthy(session.get("endedAt")) {
        1.0
    } else {
        0.0
    };
    ended + number_or(Some(session), "turns", 0.0) / 1e9
}
fn by_firing(timer: &Value) -> f64 {
    if timer["status"] == "pending" {
        0.0
    } else {
        1.0
    }
}

/// `mine` over `theirs`, each a run as its schema reads it; `base` is the copy `mine` started from.
pub fn merge_run(base: &Value, mine: &Value, theirs: &Value) -> Value {
    let mut merged: Map<String, Value> = theirs.as_object().cloned().unwrap_or_default();
    let keys: BTreeSet<&String> = [mine, theirs]
        .into_iter()
        .filter_map(Value::as_object)
        .flat_map(Map::keys)
        .collect();
    for key in keys {
        let (b, m, t) = (base.get(key), mine.get(key), theirs.get(key));
        if same_opt(m, t) || same_opt(m, b) {
            continue;
        }
        if same_opt(t, b) {
            put(&mut merged, key, m.cloned());
            continue;
        }
        let (m, t) = (list(mine, key), list(theirs, key));
        let items = match key.as_str() {
            "commands" => union(m, t, "id"),
            "handled" => handled(m, t),
            "questions" | "notes" | "activations" | "tasks" => latest(m, t, "id", by_revision),
            "agents" => latest(m, t, "conversationId", by_revision),
            "children" => latest(m, t, "runId", by_revision),
            "alerts" => {
                let mut alerts = union(m, t, "id");
                let at = |alert: &Value| text(alert, "at").unwrap_or_default().to_owned();
                alerts.sort_by(|a, b| js::compare(&at(a), &at(b)));
                alerts.split_off(alerts.len().saturating_sub(KEPT_ALERTS))
            }
            "sessions" => latest(m, t, "conversationId", by_turns),
            "timers" => latest(m, t, "id", by_firing),
            "inbox" => inbox(list(base, key), m, t),
            "status" => {
                merged.insert(key.clone(), later_status(mine, theirs).into());
                continue;
            }
            // A field both sides changed in their own way: the newer copy keeps its value.
            _ => continue,
        };
        merged.insert(key.clone(), items.into());
    }
    let ended = !matches!(
        merged.get("status").and_then(Value::as_str),
        Some("running" | "paused")
    );
    if ended && !truthy(merged.get("endedAt")) {
        let at = [mine, theirs]
            .into_iter()
            .find_map(|run| run.get("endedAt"));
        put(&mut merged, "endedAt", at.cloned());
    }
    merged.into()
}

fn union(mine: &[Value], theirs: &[Value], id: &str) -> Vec<Value> {
    let seen: HashSet<Option<&str>> = theirs.iter().map(|item| text(item, id)).collect();
    let added = mine.iter().filter(|item| !seen.contains(&text(item, id)));
    theirs.iter().chain(added).cloned().collect()
}

fn handled(mine: &[Value], theirs: &[Value]) -> Vec<Value> {
    let mut seen = HashSet::new();
    let all = theirs.iter().chain(mine);
    all.filter(|id| seen.insert(id.as_str())).cloned().collect()
}

fn latest(mine: &[Value], theirs: &[Value], id: &str, rank: Rank) -> Vec<Value> {
    let mut result = theirs.to_vec();
    let mut at: HashMap<Option<String>, usize> = HashMap::new();
    let key = |item: &Value| text(item, id).map(str::to_owned);
    for (index, item) in theirs.iter().enumerate() {
        at.insert(key(item), index);
    }
    for item in mine {
        match at.get(&key(item)) {
            None => {
                at.insert(key(item), result.len());
                result.push(item.clone());
            }
            Some(index) if rank(item) > rank(&result[*index]) => result[*index] = item.clone(),
            Some(_) => {}
        }
    }
    result
}

/// Items delivered on one side are gone from it; an item only one side added stays.
fn inbox(base: &[Value], mine: &[Value], theirs: &[Value]) -> Vec<Value> {
    let has = |items: &[Value], item: &Value| items.iter().any(|other| other["id"] == item["id"]);
    let mut items = union(mine, theirs, "id");
    items.retain(|item| !has(base, item) || has(mine, item) && has(theirs, item));
    items
}

/// An ended run stays ended; a stop wins over a pause, and either over running on.
fn later_status<'a>(mine: &'a Value, theirs: &'a Value) -> &'a str {
    let status = |run: &'a Value| text(run, "status").unwrap_or("running");
    let rank = |status: &str| match status {
        "paused" => 1,
        "failed" | "completed" => 2,
        "stopped" => 3,
        _ => 0,
    };
    let (mine, theirs) = (status(mine), status(theirs));
    if rank(mine) > rank(theirs) {
        mine
    } else {
        theirs
    }
}

/// You and an agent edit one workflow at the same time: a save that lost to a newer revision goes
/// again over it (`mergeDefinition`). Each field, step and connection takes the side that changed it
/// since `base`, the copy `mine` started from; a step both changed takes each of its fields and
/// settings the same way, and yours win where both changed the same one. A step either side deleted
/// stays deleted, and one you added under a key the other side took meanwhile gets a key of its own.
pub fn merge_definition(base: &Value, mine: &Value, theirs: &Value) -> Value {
    let graph = |of: &Value, items: &str| list(&of["graph"], items).to_vec();
    let mut merged = picked(base, mine, theirs);
    let mut nodes = items(
        &graph(base, "nodes"),
        &graph(mine, "nodes"),
        &graph(theirs, "nodes"),
        step,
    );
    let kept: HashSet<String> = graph(theirs, "nodes").iter().map(name_of("id")).collect();
    let mut used = HashSet::new();
    for node in &nodes {
        if kept.contains(&name_of("id")(node)) {
            used.insert(name_of("key")(node));
        }
    }
    for node in &mut nodes {
        if kept.contains(&name_of("id")(node)) {
            continue;
        }
        if used.contains(&name_of("key")(node)) {
            let key = fresh_key(text(node, "type").unwrap_or_default(), &used);
            node["key"] = key.into();
        }
        used.insert(name_of("key")(node));
    }
    let ids: HashSet<String> = nodes.iter().map(name_of("id")).collect();
    let mut edges = items(
        &graph(base, "edges"),
        &graph(mine, "edges"),
        &graph(theirs, "edges"),
        either,
    );
    edges.retain(|edge| {
        ids.contains(&name_of("source")(edge)) && ids.contains(&name_of("target")(edge))
    });
    merged.insert("graph".into(), json!({ "nodes": nodes, "edges": edges }));
    merged.into()
}

fn name_of(key: &'static str) -> impl Fn(&Value) -> String {
    move |item| text(item, key).unwrap_or_default().to_owned()
}

/// Each field of two copies of an object from the side that changed it since `base`: `mine` when
/// both did.
fn picked(base: &Value, mine: &Value, theirs: &Value) -> Map<String, Value> {
    let mut merged = Map::new();
    let keys = [mine, theirs].into_iter().filter_map(Value::as_object);
    for key in keys.flat_map(Map::keys) {
        let own = mine.get(key);
        let changed = !same_opt(own, base.get(key));
        put(
            &mut merged,
            key,
            if changed { own } else { theirs.get(key) }.cloned(),
        );
    }
    merged
}
fn either(base: Option<&Value>, mine: &Value, theirs: &Value) -> Value {
    base.map_or_else(|| mine.clone(), |base| picked(base, mine, theirs).into())
}
fn step(base: Option<&Value>, mine: &Value, theirs: &Value) -> Value {
    let mut step = either(base, mine, theirs);
    if let Some(base) = base {
        // Its settings merge one by one too, so an agent's prompt and your retries both stay.
        step["config"] = picked(&base["config"], &mine["config"], &theirs["config"]).into();
    }
    step
}

fn items(
    base: &[Value],
    mine: &[Value],
    theirs: &[Value],
    merge: impl Fn(Option<&Value>, &Value, &Value) -> Value,
) -> Vec<Value> {
    let find =
        |items: &'_ [Value], item: &Value| items.iter().position(|other| other["id"] == item["id"]);
    let mut result: Vec<Value> = theirs
        .iter()
        .filter_map(|item| {
            let old = find(base, item).map(|at| &base[at]);
            match find(mine, item).map(|at| &mine[at]) {
                Some(own) => Some(merge(old, own, item)),
                // Deleted on your side: gone, whatever the other side did.
                None => old.is_none().then(|| item.clone()),
            }
        })
        .collect();
    // Those only you hold are new, or were deleted on their side.
    let added = |item: &&Value| find(theirs, item).is_none() && find(base, item).is_none();
    result.extend(mine.iter().filter(added).cloned());
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn definition(nodes: Value, edges: Value) -> Value {
        json!({ "name": "Flow", "description": "", "graph": { "nodes": nodes, "edges": edges } })
    }

    #[test]
    fn your_edits_and_an_agents_go_into_one_workflow() {
        let step = |id: &str, key: &str, config: Value| json!({ "id": id, "key": key, "type": "agent", "title": key, "config": config });
        let link = |id: &str, from: &str, to: &str| json!({ "id": id, "source": from, "sourcePort": "out", "target": to });
        let base = definition(
            json!([
                step("a", "one", json!({ "prompt": "x", "json": false })),
                step("b", "two", json!({})),
                step("c", "three", json!({}))
            ]),
            json!([link("ab", "a", "b"), link("bc", "b", "c")]),
        );
        let mut mine = base.clone();
        mine["name"] = json!("Mine");
        mine["graph"]["nodes"] = json!([
            step("a", "one", json!({ "prompt": "x", "json": true })),
            step("b", "renamed", json!({})),
            step("mine", "agent_1", json!({})),
        ]);
        mine["graph"]["edges"] = json!([link("ab", "a", "b"), link("bm", "b", "mine")]);
        let mut theirs = base.clone();
        theirs["name"] = json!("Theirs");
        theirs["description"] = json!("What it does");
        theirs["graph"]["nodes"] = json!([
            step("a", "one", json!({ "prompt": "y", "json": false })),
            step("b", "two", json!({ "prompt": "z" })),
            step("c", "three", json!({ "prompt": "changed" })),
            step("theirs", "agent_1", json!({})),
        ]);
        let merged = merge_definition(&base, &mine, &theirs);
        assert_eq!(merged["name"], "Mine", "both changed it");
        assert_eq!(merged["description"], "What it does");
        let nodes = &merged["graph"]["nodes"];
        let ids: Vec<&str> = list(&merged["graph"], "nodes")
            .iter()
            .filter_map(|node| node["id"].as_str())
            .collect();
        assert_eq!(ids, ["a", "b", "theirs", "mine"], "c was deleted");
        assert_eq!(nodes[0]["config"], json!({ "prompt": "y", "json": true }));
        assert_eq!(nodes[1]["key"], "renamed");
        assert_eq!(nodes[1]["config"], json!({ "prompt": "z" }));
        assert_eq!(
            (&nodes[2]["key"], &nodes[3]["key"]),
            (&json!("agent_1"), &json!("agent_2"))
        );
        let edges: Vec<&str> = list(&merged["graph"], "edges")
            .iter()
            .filter_map(|edge| edge["id"].as_str())
            .collect();
        assert_eq!(edges, ["ab", "bm"], "none leads to a step that is gone");
    }

    #[test]
    fn each_item_of_a_run_takes_its_later_copy() {
        let base = json!({
            "status": "running", "detail": "", "handled": [], "commands": [],
            "activations": [{"id": "a", "revision": 1}], "inbox": [{"id": "1"}, {"id": "2"}],
            "alerts": [], "questions": [{"id": "q", "revision": 0, "status": "pending"}],
        });
        // The driver went on, and heard an item of its inbox.
        let mut mine = base.clone();
        mine["activations"] = json!([{"id": "a", "revision": 3}, {"id": "b", "revision": 1}]);
        mine["inbox"] = json!([{"id": "2"}, {"id": "3"}]);
        mine["detail"] = json!("Waiting");
        // Meanwhile another device answered and stopped it.
        let mut theirs = base.clone();
        theirs["questions"] = json!([{"id": "q", "revision": 1, "status": "answered"}]);
        theirs["activations"] = json!([{"id": "a", "revision": 2}]);
        theirs["inbox"] = json!([{"id": "1"}, {"id": "2"}, {"id": "4"}]);
        theirs["status"] = json!("stopped");
        theirs["endedAt"] = json!("2026-12-20T10:00:00.000Z");
        let merged = merge_run(&base, &mine, &theirs);
        assert_eq!(merged["questions"][0]["status"], "answered");
        assert_eq!(
            merged["activations"],
            json!([{"id": "a", "revision": 3}, {"id": "b", "revision": 1}])
        );
        assert_eq!(
            merged["inbox"],
            json!([{"id": "2"}, {"id": "4"}, {"id": "3"}])
        );
        assert_eq!(
            (&merged["status"], &merged["detail"]),
            (&json!("stopped"), &json!("Waiting"))
        );
        assert_eq!(merged["endedAt"], "2026-12-20T10:00:00.000Z");
    }

    #[test]
    fn a_run_one_side_ended_stays_ended() {
        let base = json!({"status": "running"});
        let mine = json!({"status": "completed", "endedAt": "b"});
        let theirs = json!({"status": "paused"});
        let merged = merge_run(&base, &mine, &theirs);
        assert_eq!(merged, json!({"status": "completed", "endedAt": "b"}));
    }
}
