//! Match the v1 rules for revisioned reply records. Activity and reasoning are indexed once
//! per reply, including long histories where every invocation has its own id.
use crate::wire::array;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

fn revision(v: &Value) -> Option<u64> {
    v["revision"].as_u64()
}

pub(crate) fn copy_field(dest: &mut Value, src: &Value, key: &str) {
    if let Some(v) = src.get(key) {
        dest[key] = v.clone();
    } else if let Some(obj) = dest.as_object_mut() {
        obj.remove(key);
    }
}

fn block_key(v: &Value) -> Option<(&'static str, String)> {
    let (kind, key) = match v["type"].as_str()? {
        "reasoning" => ("reasoning", &v["id"]),
        "activity" if v.get("tool").is_some() => ("tool", &v["tool"]["id"]),
        "activity" if v.get("progress").is_some() => ("progress", &v["progress"]["id"]),
        "activity" => ("note", &v["text"]),
        _ => return None,
    };
    Some((kind, key.as_str()?.into()))
}

pub(crate) fn blocks(dst: &mut Value, other: &Value, all: bool) {
    let Some(list) = dst["blocks"].as_array_mut() else {
        return;
    };
    let mut index = HashMap::new();
    for (i, block) in list.iter().enumerate() {
        if let Some(key) = block_key(block) {
            index.entry(key).or_insert(i);
        }
    }
    // Append missing reasoning before missing tool records. Markdown belongs exclusively
    // to the chosen step, since a new turn can intentionally empty the answer.
    for kind in ["reasoning", "activity"] {
        if !all && kind == "activity" {
            break;
        }
        for block in array(&other["blocks"]).iter().filter(|v| v["type"] == kind) {
            let Some(key) = block_key(block) else {
                continue;
            };
            if let Some(&i) = index.get(&key) {
                let rev = |b: &Value| match key.0 {
                    "reasoning" => revision(b),
                    "tool" | "progress" => revision(&b[key.0]),
                    _ => None,
                };
                if rev(block) > rev(&list[i]) {
                    list[i] = block.clone();
                }
            } else {
                index.insert(key, list.len());
                list.push(block.clone());
            }
        }
    }
}

fn record(k: &str, held: &mut Value, next: &Value) {
    let newer = revision(next) > revision(held);
    match k {
        "steering" | "images" => {}
        "steeringPlaces" => {
            if next["after"].as_u64() > held["after"].as_u64() {
                held["after"] = next["after"].clone();
            }
            if let Some(at) = next["at"].as_str()
                && held["at"].as_str().is_none_or(|old| old > at)
            {
                held["at"] = at.into();
            }
            if held.get("images").is_none() {
                copy_field(held, next, "images");
            }
        }
        "interim" => {
            if held.get("at").is_none() {
                *held = next.clone();
            }
        }
        "elicitations" => {
            if newer && held["runId"] == next["runId"] && held["status"] == "pending" {
                *held = next.clone();
            }
        }
        "proposedPlans" => {
            if newer && held["complete"] != true {
                *held = next.clone();
            }
        }
        "compactions" => {
            let after = held["after"].as_u64().max(next["after"].as_u64());
            if newer {
                *held = next.clone();
            }
            if let Some(n) = after {
                held["after"] = n.into();
            }
        }
        _ => {
            if newer {
                *held = next.clone();
            }
        }
    }
}

fn records(a: &Value, b: &Value, k: &str) -> Value {
    let mut list = array(&a[k]).to_vec();
    let mut index = HashMap::new();
    let mut sequences = HashSet::new();
    for (i, v) in list.iter().enumerate() {
        if let Some(id) = v["id"].as_str() {
            index.insert(id.to_owned(), i);
        }
        if k == "steering" {
            sequences.insert(v["sequence"].as_u64());
        }
    }
    for item in array(&b[k]) {
        let Some(id) = item["id"].as_str() else {
            continue;
        };
        if let Some(&i) = index.get(id) {
            record(k, &mut list[i], item);
        } else if k != "steering" || sequences.insert(item["sequence"].as_u64()) {
            index.insert(id.to_owned(), list.len());
            list.push(item.clone());
        }
    }
    if k == "steering" {
        list.sort_by_key(|v| v["sequence"].as_u64());
    }
    if k == "interim" {
        list.sort_by(|a, b| {
            a["at"]
                .as_str()
                .cmp(&b["at"].as_str())
                .then_with(|| a["id"].as_str().cmp(&b["id"].as_str()))
        });
    }
    Value::Array(list)
}

fn merge_files(dest: &mut Value, a: &Value, b: &Value) {
    // An edited group can move between compatibility fields when another type of file
    // is added. An id may appear once only, under the field of its latest revision.
    const FIELDS: [&str; 3] = ["sentFiles", "extraSentFiles", "laterSentFiles"];
    let mut groups: Vec<(&str, &Value)> = Vec::new();
    let mut index: HashMap<&str, usize> = HashMap::new();
    for side in [a, b] {
        for k in FIELDS {
            for group in array(&side[k]) {
                let Some(id) = group["id"].as_str() else {
                    continue;
                };
                if let Some(&i) = index.get(id) {
                    if revision(group) > revision(groups[i].1) {
                        groups[i] = (k, group);
                    }
                } else {
                    index.insert(id, groups.len());
                    groups.push((k, group));
                }
            }
        }
    }
    for k in FIELDS {
        if a.get(k).is_some() || b.get(k).is_some() {
            dest[k] = Value::Array(
                groups
                    .iter()
                    .filter(|(field, _)| *field == k)
                    .map(|(_, v)| (*v).clone())
                    .collect(),
            );
        }
    }
}

fn auto_continue(a: &Value, b: &Value) -> Value {
    if a.is_null() {
        return b.clone();
    }
    if b.is_null() {
        return a.clone();
    }
    if (a["off"] == true) != (b["off"] == true) {
        return if a["off"] == true { a } else { b }.clone();
    }
    let mut value = if b["changedAt"].as_str() > a["changedAt"].as_str() {
        b
    } else {
        a
    }
    .clone();
    if a["held"] == true || b["held"] == true {
        value["held"] = true.into();
    }
    value
}

/// For a selected reply, retain newer records that an older app may not know to carry.
/// A concurrent merge also combines live tools, plans and attached previews.
pub(crate) fn combine(a: &Value, b: &Value, selected: &Value, all: bool) -> Value {
    let other = if std::ptr::eq(a, selected) { b } else { a };
    let mut merged = selected.clone();
    if a.get("tookOver").is_some() {
        copy_field(&mut merged, a, "tookOver");
    } else if b.get("tookOver").is_some() {
        copy_field(&mut merged, b, "tookOver");
    }
    if a["filesUndone"] == true || b["filesUndone"] == true {
        merged["filesUndone"] = true.into();
    }
    if selected["rerouted"].is_null() {
        copy_field(&mut merged, other, "rerouted");
    }
    if a.get("autoContinue").is_some() || b.get("autoContinue").is_some() {
        merged["autoContinue"] = auto_continue(&a["autoContinue"], &b["autoContinue"]);
    }
    for k in [
        "accountUsage",
        "fileChanges",
        "usageLimit",
        "goal",
        "timeSpent",
        "resting",
        "plan",
        "workflow",
        "nativeWorkflows",
    ] {
        if (k == "resting" && selected["status"] != "running")
            || (!all && matches!(k, "plan" | "workflow" | "nativeWorkflows"))
        {
            continue;
        }
        if a.get(k).is_some() || b.get(k).is_some() {
            let preferred = if revision(&b[k]) > revision(&a[k]) {
                b
            } else {
                a
            };
            copy_field(&mut merged, preferred, k);
        }
    }
    if revision(&other["usage"]) > revision(&selected["usage"]) {
        copy_field(&mut merged, other, "usage");
    }
    for k in [
        "proposedPlans",
        "compactions",
        "questions",
        "elicitations",
        "steering",
        "steeringPlaces",
        "images",
        "interim",
        "visualizations",
        "artifacts",
        "screens",
    ] {
        if !all && matches!(k, "visualizations" | "artifacts" | "screens") {
            continue;
        }
        if a.get(k).is_some() || b.get(k).is_some() {
            merged[k] = records(a, b, k);
        }
    }
    if all {
        merge_files(&mut merged, a, b);
        if a.get("durationMs").is_some() || b.get("durationMs").is_some() {
            let longer = if b["durationMs"].as_f64().unwrap_or(0.0)
                > a["durationMs"].as_f64().unwrap_or(0.0)
                || a.get("durationMs").is_none()
            {
                b
            } else {
                a
            };
            copy_field(&mut merged, longer, "durationMs");
        }
    }
    blocks(&mut merged, other, all);
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_stale_reply_can_hold_newer_records_without_replacing_the_answer() {
        let a = json!({"status":"complete","blocks":[{"type":"markdown","text":"answer"},{"type":"activity","tool":{"id":"t","revision":1}}],
            "elicitations":[{"id":"x","revision":1,"runId":"ok","status":"declined"}],
            "compactions":[{"id":"c","after":12,"revision":0}],"usage":{"revision":1},
            "autoContinue":{"changedAt":"2020","held":true},"sentFiles":[{"id":"f","revision":1}]});
        let b = json!({"status":"running","blocks":[{"type":"markdown","text":"old"},{"type":"activity","tool":{"id":"t","revision":2}},{"type":"reasoning","id":"r","revision":1}],
            "elicitations":[{"id":"x","revision":2,"runId":"ok","status":"pending"}],
            "compactions":[{"id":"c","after":9,"revision":1}],"usage":{"revision":2},
            "autoContinue":{"changedAt":"2021"},"extraSentFiles":[{"id":"f","revision":2}]});
        let m = combine(&a, &b, &a, true);
        assert_eq!(m["blocks"][0]["text"], "answer");
        assert_eq!(m["blocks"][1]["tool"]["revision"], 2);
        assert_eq!(m["blocks"][2]["type"], "reasoning");
        assert_eq!(m["usage"]["revision"], 2);
        assert_eq!(
            m["compactions"][0],
            json!({"id":"c","after":12,"revision":1})
        );
        assert_eq!(m["elicitations"][0]["status"], "declined");
        assert_eq!(m["autoContinue"], json!({"held":true,"changedAt":"2021"}));
        assert_eq!(m["sentFiles"], json!([]));
        assert_eq!(m["extraSentFiles"], b["extraSentFiles"]);
    }
}
