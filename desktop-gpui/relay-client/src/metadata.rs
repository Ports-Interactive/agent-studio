//! Routing conflicts require an explicit decision. User-owned documents can be kept as
//! conflict copies. Other lists reconcile by item, independent of the ordering on a device.
use crate::{
    Error, Result,
    wire::{FLEET, META, array, empty},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use uuid::Uuid;
const ORDER: [&str; 4] = ["chats", "pinned", "folders", "computers"];
const COLORS: [&str; 10] = [
    "blue", "orange", "green", "pink", "violet", "yellow", "teal", "red", "brown", "gray",
];
const NAMED: [&str; 2] = ["workflows", "inputTemplates"];
const EXTENSIONS: [&str; 9] = [
    "autoCompactDefaults",
    "appSessions",
    "folderIcons",
    "accountColors",
    "snoozes",
    "pins",
    "sidebarOrder",
    "comparisons",
    "queuedMessages",
];

/// Stable identity shared by the folder picker, sidebar and replica merge.
/// Windows drives and UNC names are case-insensitive, POSIX folders are not.
pub fn folder_icon_key(environment: &str, path: &str) -> String {
    let path = path.trim();
    let drive = matches!(path.as_bytes(),[b'a'..=b'z'|b'A'..=b'Z',b':'] | [b'a'..=b'z'|b'A'..=b'Z',b':',b'/'|b'\\',..]);
    let path = if drive || path.starts_with("\\\\") {
        let mut folder = path
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase();
        if folder.ends_with(':') {
            folder.push('\\');
        }
        folder
    } else {
        let folder = path.trim_end_matches('/');
        if folder.is_empty() {
            "/".into()
        } else {
            folder.into()
        }
    };
    format!("{environment}:{path}")
}

fn key(k: &str, v: &Value) -> Result<String> {
    let id = match k {
        "folderIcons" => {
            let host = v["environmentId"].as_str().ok_or(Error::InvalidRequest)?;
            let path = v["path"].as_str().ok_or(Error::InvalidRequest)?;
            return Ok(folder_icon_key(host, path));
        }
        "accountColors" => "accountId",
        "pins" | "snoozes" => "conversationId",
        _ => "id",
    };
    v[id]
        .as_str()
        .map(str::to_owned)
        .ok_or(Error::InvalidRequest)
}

fn indexed<'a>(k: &str, v: &'a Value) -> Result<HashMap<String, &'a Value>> {
    let mut map = HashMap::new();
    for item in array(v) {
        if map.insert(key(k, item)?, item).is_some() {
            return Err(Error::InvalidRequest);
        }
    }
    Ok(map)
}
fn same(k: &str, a: &Value, b: &Value) -> bool {
    if a == b {
        return true;
    }
    if array(a).len() != array(b).len() {
        return false;
    }
    let Ok(index) = indexed(k, a) else {
        return false;
    };
    array(b)
        .iter()
        .all(|v| key(k, v).is_ok_and(|id| index.get(&id) == Some(&v)))
}
pub(crate) fn equal(a: &Value, b: &Value) -> bool {
    a == b
        || META.iter().all(|k| match *k {
            "fleet" => FLEET
                .iter()
                .all(|field| same(field, &a[*k][*field], &b[*k][*field])),
            "sidebarOrder" => ORDER
                .iter()
                .all(|field| same("order", &a[*k][*field], &b[*k][*field])),
            "autoCompactDefaults" => ["claude", "codex"]
                .into_iter()
                .all(|agent| a[*k][agent] == b[*k][agent]),
            "claudeInstructions" | "codexInstructions" => a[*k] == b[*k],
            _ => same(k, &a[*k], &b[*k]),
        })
}
/// Whole-state relays may discard unknown fields on every write. Retain
/// only the last confirmed values there, before merging any local edits.
/// For incremental sync, leave the actual server baseline intact and ask
/// the normal three-way merge for a single repair. Empty lists are clears.
pub(crate) fn reconcile_omissions(base: &Value, remote: &mut Value, whole: bool) -> bool {
    let inherit = |old: &Value, next: &mut Value, fields: &[&str]| {
        for &field in fields {
            if let Some(value) = old.get(field)
                && next.get(field).is_none()
            {
                if !whole {
                    return true;
                }
                next[field] = value.clone();
            }
        }
        false
    };
    inherit(base, remote, &EXTENSIONS)
        || (remote["sidebarOrder"].is_object()
            && inherit(&base["sidebarOrder"], &mut remote["sidebarOrder"], &ORDER))
}

fn stamp<'a>(v: &'a Value, field: &str) -> &'a str {
    let stamp = v[field].as_str().unwrap_or_default().trim_end_matches('Z');
    if stamp.contains('.') {
        stamp.trim_end_matches('0').trim_end_matches('.')
    } else {
        stamp
    }
}
fn later<'a>(k: &str, a: &'a Value, b: &'a Value) -> &'a Value {
    let field = if k == "folderIcons" || k == "accountColors" {
        "chosenAt"
    } else {
        "at"
    };
    let left = stamp(a, field);
    let right = stamp(b, field);
    let ordered = || {
        let left = a.to_string();
        let right = b.to_string();
        left <= right
    };
    if left > right || (left == right && k != "accountColors" && ordered()) {
        a
    } else {
        b
    }
}

fn list(k: &str, base: &Value, local: &Value, remote: &Value) -> Result<Value> {
    let strict = FLEET.contains(&k) || NAMED.contains(&k);
    if !strict {
        if remote.is_null() {
            return Ok(local.clone());
        }
        if local.is_null() {
            return Ok(remote.clone());
        }
    }
    let (old, a, b) = (indexed(k, base)?, indexed(k, local)?, indexed(k, remote)?);
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for row in array(base).iter().chain(array(local)).chain(array(remote)) {
        let id = key(k, row)?;
        if !seen.insert(id.clone()) {
            continue;
        }
        let (before, left, right) = (
            old.get(&id).copied(),
            a.get(&id).copied(),
            b.get(&id).copied(),
        );
        if matches!(k, "queuedMessages" | "appSessions") {
            if before.is_some() && (left.is_none() || right.is_none()) {
                continue;
            }
            let Some(mut item) = left.or(right).cloned() else {
                continue;
            };
            if k == "queuedMessages"
                && [left, right]
                    .into_iter()
                    .flatten()
                    .any(|v| v["held"] == true)
            {
                item["held"] = true.into();
            }
            result.push(item);
            continue;
        }
        let value = if k == "accountColors"
            && let (Some(l), Some(r)) = (left, right)
        {
            Some(later(k, l, r))
        } else if left == right || before == right {
            left
        } else if before == left {
            right
        } else if FLEET.contains(&k) {
            return Err(Error::Conflict);
        } else if NAMED.contains(&k) {
            if let Some(r) = right {
                result.push(r.clone());
            }
            if let Some(l) = left {
                let mut copy = l.clone();
                copy["id"] = Uuid::new_v4().to_string().into();
                copy["name"] =
                    format!("{} (conflict copy)", l["name"].as_str().unwrap_or_default()).into();
                result.push(copy);
            }
            continue;
        } else if let (Some(l), Some(r)) = (left, right) {
            Some(later(k, l, r))
        } else {
            left.or(right)
        };
        if let Some(item) = value {
            result.push(item.clone());
        }
    }
    let by_time = match k {
        "appSessions" => Some("startedAt"),
        "queuedMessages" => Some("at"),
        _ => None,
    };
    if let Some(field) = by_time {
        result.sort_by(|a, b| {
            stamp(a, field)
                .cmp(stamp(b, field))
                .then_with(|| a["id"].as_str().cmp(&b["id"].as_str()))
        });
    } else if !strict {
        result.sort_by_cached_key(|row| key(k, row).unwrap_or_default());
    }
    Ok(Value::Array(result))
}

struct Palette<'a> {
    agents: BTreeMap<&'a str, &'a str>,
    places: HashMap<&'a str, HashSet<&'a str>>,
}
impl<'a> Palette<'a> {
    fn from(fleet: &'a Value) -> Self {
        let agents = array(&fleet["accounts"])
            .iter()
            .filter_map(|v| Some((v["id"].as_str()?, v["provider"].as_str()?)))
            .collect();
        let mut places: HashMap<&str, HashSet<&str>> = HashMap::new();
        for edge in array(&fleet["connections"]) {
            if let (Some(id), Some(host)) =
                (edge["accountId"].as_str(), edge["environmentId"].as_str())
            {
                places.entry(id).or_default().insert(host);
            }
        }
        Self { agents, places }
    }
    fn choose(
        &self,
        id: &str,
        colors: &BTreeMap<String, Value>,
        current: Option<&str>,
    ) -> Option<&'static str> {
        let mut scores = HashMap::<&str, [usize; 4]>::new();
        for (other, entry) in colors {
            let Some(color) = entry["color"].as_str() else {
                continue;
            };
            if id == other {
                continue;
            }
            let agent = self.agents.get(id) == self.agents.get(other.as_str());
            let host = self
                .places
                .get(id)
                .zip(self.places.get(other.as_str()))
                .is_some_and(|(x, y)| !x.is_disjoint(y));
            let weights = scores.entry(color).or_default();
            weights[0] += usize::from(agent && host);
            weights[1] += usize::from(host);
            weights[2] += usize::from(agent);
            weights[3] += 1;
        }
        let score = |color: &str| scores.get(color).copied().unwrap_or_default();
        let best = COLORS.into_iter().min_by_key(|color| score(color))?;
        if current.is_some_and(|color| score(color) <= score(best)) {
            None
        } else {
            Some(best)
        }
    }
}

/// Keep known assignments intact, including future colors and extension
/// fields. Missing accounts take the same colors as a relay reconciliation.
/// Absent or null accountColors means that no color has been selected.
pub fn assign_account_colors(stored: &Value, fleet: &Value) -> Result<Value> {
    colors(stored, stored, fleet)
}

fn colors(merged: &Value, remote: &Value, fleet: &Value) -> Result<Value> {
    let palette = Palette::from(fleet);
    let remote = indexed("accountColors", remote)?;
    let mut colors: BTreeMap<_, _> = indexed("accountColors", merged)?
        .into_iter()
        .filter(|(id, _)| palette.agents.contains_key(id.as_str()))
        .map(|(id, v)| (id, v.clone()))
        .collect();
    let unseen: BTreeSet<_> = colors
        .iter()
        .filter(|(id, v)| !remote.contains_key(*id) && !v["chosenAt"].is_string())
        .map(|(id, _)| id.clone())
        .collect();
    for id in unseen {
        if let Some(color) = palette.choose(&id, &colors, colors[&id]["color"].as_str()) {
            colors.insert(id.clone(), json!({"accountId":id,"color":color}));
        }
    }
    let mut missing: Vec<_> = palette
        .agents
        .keys()
        .copied()
        .filter(|id| !colors.contains_key(*id))
        .collect();
    missing.sort_by_key(|id| !palette.places.contains_key(id));
    for id in missing {
        if let Some(color) = palette.choose(id, &colors, None) {
            colors.insert(id.to_owned(), json!({"accountId":id,"color":color}));
        }
    }
    Ok(Value::Array(colors.into_values().collect()))
}

pub(crate) fn merge(base: &Value, local: &Value, remote: &Value) -> Result<Value> {
    let mut result = empty();
    for field in FLEET {
        result["fleet"][field] = list(
            field,
            &base["fleet"][field],
            &local["fleet"][field],
            &remote["fleet"][field],
        )?;
    }
    for k in META.into_iter().skip(1) {
        let (old, a, b) = (&base[k], &local[k], &remote[k]);
        if a.is_null() && b.is_null() && old.is_null() {
            continue;
        }
        let value = match k {
            "claudeInstructions" | "codexInstructions" => {
                if a == old {
                    b.clone()
                } else {
                    a.clone()
                }
            }
            "sidebarOrder" | "autoCompactDefaults" if a.is_null() => b.clone(),
            "sidebarOrder" | "autoCompactDefaults" if b.is_null() => a.clone(),
            "sidebarOrder" => {
                let mut ranks = json!({});
                for space in ORDER {
                    let rows = list("order", &old[space], &a[space], &b[space])?;
                    if !rows.is_null() {
                        ranks[space] = rows;
                    }
                }
                ranks
            }
            "autoCompactDefaults" => {
                let mut defaults = json!({});
                for agent in ["claude", "codex"] {
                    let v = if a[agent] == old[agent] {
                        &b[agent]
                    } else {
                        &a[agent]
                    };
                    if !v.is_null() {
                        defaults[agent] = v.clone();
                    }
                }
                defaults
            }
            "accountColors" if a.is_array() && b.is_array() => {
                colors(&list(k, old, a, b)?, b, &result["fleet"])?
            }
            _ => list(k, old, a, b)?,
        };
        if !value.is_null() {
            result[k] = value;
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn omitted_fields_do_not_clear_old_devices_but_explicit_empties_do() {
        let mut before = empty();
        before["claudeInstructions"] = "older".into();
        before["inputTemplates"] = json!([{"id":"t"}]);
        before["pins"] = json!([{"conversationId":"row"}]);
        before["sidebarOrder"] = json!({"folders":[{"id":"project"}], "chats":[{"id":"row"}]});
        before["autoCompactDefaults"] = json!({"claude": 177000});
        for whole in [false, true] {
            let mut received = empty();
            received["sidebarOrder"] = json!({"chats":[]});
            received["autoCompactDefaults"] = json!({});
            assert_eq!(reconcile_omissions(&before, &mut received, whole), !whole);
            let next = if whole {
                received
            } else {
                assert!(received.get("pins").is_none());
                assert!(received["sidebarOrder"].get("folders").is_none());
                merge(&before, &before, &received).unwrap()
            };
            assert_eq!(next["pins"], before["pins"]);
            assert_eq!(
                next["sidebarOrder"]["folders"],
                before["sidebarOrder"]["folders"]
            );
            assert_eq!(next["sidebarOrder"]["chats"], json!([]));
            assert_eq!(next["autoCompactDefaults"], json!({}));
            assert!(next["claudeInstructions"].is_null());
            assert!(array(&next["inputTemplates"]).is_empty());
        }
        let mut empty_defaults = empty();
        empty_defaults["autoCompactDefaults"] = json!({});
        assert!(equal(&empty(), &empty_defaults));
    }

    #[test]
    fn fleet_conflicts_fail_closed_and_never_choose_a_different_profile() {
        let mut a = empty();
        a["fleet"]["connections"] = json!([{"id":"e","profile":"isolated"}]);
        let mut b = a.clone();
        b["fleet"]["connections"][0]["profile"] = "existing".into();
        assert_eq!(merge(&empty(), &a, &b), Err(Error::Conflict));
    }
    #[test]
    fn reordering_computers_or_chats_never_starts_an_upload() {
        let mut a = empty();
        a["fleet"]["computers"] = json!([{"id":"a"},{"id":"b"}]);
        a["pins"] = json!([{"conversationId":"aa"},{"conversationId":"bb"}]);
        let mut b = a.clone();
        b["fleet"]["computers"].as_array_mut().unwrap().reverse();
        b["pins"].as_array_mut().unwrap().reverse();
        assert!(equal(&a, &b));
        b["pins"][0]["at"] = "later".into();
        assert!(!equal(&a, &b));
    }
    #[test]
    fn queue_removals_and_holds_win_and_user_documents_have_conflict_copies() {
        let mut base = empty();
        base["queuedMessages"] = json!([{"id":"q"},{"id":"x"}]);
        let mut a = base.clone();
        a["queuedMessages"][1]["held"] = true.into();
        a["workflows"] = json!([{"id":"w","name":"local"}]);
        let mut b = base.clone();
        b["queuedMessages"] = json!([{"id":"x"}]);
        b["workflows"] = json!([{"id":"w","name":"remote"}]);
        let out = merge(&base, &a, &b).unwrap();
        assert_eq!(out["queuedMessages"], json!([{"id":"x","held":true}]));
        assert_eq!(out["workflows"][0]["name"], "remote");
        assert_eq!(out["workflows"][1]["name"], "local (conflict copy)");
    }
    #[test]
    fn opening_assigns_connections_first_and_keeps_present_and_future_account_colors() {
        let mut fleet = json!({
            "accounts":[{"id":"c","provider":"codex"},{"id":"b","provider":"codex"},{"id":"a","provider":"claude"}],
            "connections":[{"accountId":"c","environmentId":"desktop"},{"accountId":"b","environmentId":"desktop"}]
        });
        let expected = json!([
            {"accountId":"a","color":"green"},
            {"accountId":"b","color":"blue"},
            {"accountId":"c","color":"orange"}
        ]);
        for missing in [&Value::Null, &json!({})["accountColors"], &json!([])] {
            assert_eq!(assign_account_colors(missing, &fleet).unwrap(), expected);
        }
        fleet["accounts"].as_array_mut().unwrap().reverse();
        fleet["connections"].as_array_mut().unwrap().reverse();
        assert_eq!(
            assign_account_colors(&Value::Null, &fleet).unwrap(),
            expected
        );
        let custom = json!([
            {"accountId":"removed","color":"red"},
            {"accountId":"c","color":"ultraviolet","next":{"palette":3}},
            {"accountId":"a","color":"red","chosenAt":"2026"},
            {"accountId":"b","color":"red"}
        ]);
        let opened = assign_account_colors(&custom, &fleet).unwrap();
        assert_eq!(opened, json!([custom[2], custom[3], custom[1]]));
        assert_eq!(assign_account_colors(&opened, &fleet).unwrap(), opened);
        assert_eq!(
            assign_account_colors(&custom, &Value::Null).unwrap(),
            json!([])
        );
        assert_eq!(
            assign_account_colors(&json!([custom[1], custom[1]]), &fleet),
            Err(Error::InvalidRequest)
        );
    }
    #[test]
    fn folder_identity_is_platform_sensitive_and_colors_respect_explicit_choices() {
        assert_eq!(folder_icon_key("env", " C:/ "), r"env:c:\");
        assert_eq!(
            folder_icon_key("env", r"\\Host\SHARE/"),
            r"env:\\host\share"
        );
        assert_eq!(folder_icon_key("wsl", " /Folder// "), "wsl:/Folder");
        assert_eq!(folder_icon_key("wsl", "/"), "wsl:/");
        assert_ne!(folder_icon_key("other", "/"), folder_icon_key("wsl", "/"));
        let mut a = empty();
        a["fleet"]["accounts"] =
            json!([{"id":"a","provider":"codex"},{"id":"b","provider":"codex"}]);
        a["accountColors"] = json!([{"accountId":"a","color":"red","chosenAt":"2026"},{"accountId":"b","color":"red"}]);
        a["folderIcons"] =
            json!([{"environmentId":"w","path":"C:/Studio/","icon":"a","chosenAt":"2026"}]);
        let mut b = a.clone();
        b["accountColors"] = json!([{"accountId":"a","color":"green"}]);
        b["folderIcons"] =
            json!([{"environmentId":"w","path":"c:\\studio","icon":"b","chosenAt":"2027"}]);
        let out = merge(&empty(), &a, &b).unwrap();
        assert_eq!(out["folderIcons"], b["folderIcons"]);
        assert_eq!(out["accountColors"][0]["color"], "red");
        assert_ne!(out["accountColors"][1]["color"], "red");
    }
}
