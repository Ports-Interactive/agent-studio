//! How the replicated settings merge: the computers and accounts, workflows, templates,
//! instructions and the lists beside them (`mergeShared` in src/lib/sync.ts and the merge of each
//! module it names). Each keeps the changes either side made since the copy both last agreed on.
use super::json::{
    compare, get, id, list, list_of, object, precedes, same, same_opt, text, time, truthy,
};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

/// The settings that travel apart from the conversations, in the order the shared schema lists
/// them.
pub const FIELDS: [&str; 14] = [
    "fleet",
    "workflows",
    "inputTemplates",
    "claudeInstructions",
    "codexInstructions",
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
const FLEET: [&str; 4] = ["computers", "environments", "accounts", "connections"];
/// Told when a computer's or an account's settings changed on both sides.
pub const FLEET_CONFLICT: &str = "Computer or account settings changed on both devices. Export this workspace before resolving the conflicting settings.";

/// Items by id, the last of an id standing, and every id in the order the three lists first name it.
fn keyed(lists: [&[Value]; 3]) -> (Vec<&str>, [HashMap<&str, &Value>; 3]) {
    let mut order = Vec::new();
    let mut seen = HashSet::new();
    let maps = lists.map(|items| {
        let mut map = HashMap::new();
        for item in items {
            if let Some(key) = id(item) {
                map.insert(key, item);
            }
        }
        map
    });
    for items in lists {
        for item in items {
            if let Some(key) = id(item) {
                if seen.insert(key) {
                    order.push(key);
                }
            }
        }
    }
    (order, maps)
}

/// What becomes of an item both sides changed.
#[derive(Clone, Copy)]
enum Both {
    /// Both stay, the one from here as a conflict copy: a named item.
    Copy,
    /// The merge fails: a computer or an account.
    Refuse,
    /// The one from here stands, where it changed last.
    Here,
}

/// What each of these items has in `field`.
fn texts<'a>(items: &'a [Value], field: &str) -> Vec<&'a str> {
    items.iter().filter_map(|item| text(item, field)).collect()
}

/// The fleet's lists and the named ones: each item as the side that changed it has it.
fn merge_items(
    base: &[Value],
    local: &[Value],
    remote: &[Value],
    both: Both,
) -> Result<Vec<Value>, String> {
    let (order, [b, l, r]) = keyed([base, local, remote]);
    let mut result = Vec::new();
    for key in order {
        let (before, left, right) = (
            b.get(key).copied(),
            l.get(key).copied(),
            r.get(key).copied(),
        );
        if same_opt(left, right) || same_opt(before, right) {
            result.extend(left.cloned());
        } else if same_opt(before, left) {
            result.extend(right.cloned());
        } else {
            match both {
                Both::Copy => {
                    result.extend(right.cloned());
                    if let Some(left) = left {
                        let mut copy = object(left);
                        copy.insert("id".into(), uuid::Uuid::new_v4().to_string().into());
                        let name = text(left, "name").unwrap_or("");
                        copy.insert("name".into(), format!("{name} (conflict copy)").into());
                        result.push(Value::Object(copy));
                    }
                }
                Both::Refuse => return Err(FLEET_CONFLICT.into()),
                Both::Here => result.extend(left.cloned()),
            }
        }
    }
    Ok(result)
}

/// `local !== base ? local : remote`, as both instructions merge.
fn changed_here<'a>(
    base: Option<&'a Value>,
    local: Option<&'a Value>,
    remote: Option<&'a Value>,
) -> Option<&'a Value> {
    if same_opt(local, base) {
        remote
    } else {
        local
    }
}

/// `mergeAutoCompactDefaults` in src/lib/auto-compact-defaults.ts.
fn auto_compact(
    base: Option<&Value>,
    local: Option<&Value>,
    remote: Option<&Value>,
) -> Option<Value> {
    let (Some(local), Some(remote)) = (local, remote) else {
        return local.or(remote).cloned();
    };
    let mut merged = Map::new();
    for agent in ["claude", "codex"] {
        let mine = get(local, agent);
        let chosen = if same_opt(mine, base.and_then(|b| get(b, agent))) {
            get(remote, agent)
        } else {
            mine
        };
        if truthy(chosen) {
            merged.insert(agent.into(), chosen.unwrap().clone());
        }
    }
    Some(Value::Object(merged))
}

/// The sessions by when they started, the same order on every device (`sessionTimeline` in
/// src/lib/app-sessions.ts), leaving out those whose start is no time.
fn sessions_ordered(sessions: Vec<&Value>) -> Vec<Value> {
    let mut timed: Vec<(f64, &Value)> = sessions
        .into_iter()
        .map(|session| (time(text(session, "startedAt")), session))
        .filter(|(at, _)| at.is_finite())
        .collect();
    timed.sort_by(|(a, x), (b, y)| {
        a.partial_cmp(b)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                if precedes(id(x).unwrap_or(""), id(y).unwrap_or("")) {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Greater
                }
            })
    });
    timed
        .into_iter()
        .map(|(_, session)| session.clone())
        .collect()
}

/// `mergeAppSessions`: the sessions either side added since the base, without those either side
/// removed.
fn app_sessions(
    base: Option<&Value>,
    local: Option<&Value>,
    remote: Option<&Value>,
) -> Option<Value> {
    let (Some(local), Some(remote)) = (local, remote) else {
        return local.or(remote).cloned();
    };
    let ids = |items: &[Value]| {
        items
            .iter()
            .filter_map(id)
            .map(str::to_owned)
            .collect::<HashSet<_>>()
    };
    let had = ids(list_of(base));
    let (ours, theirs) = (ids(list_of(Some(local))), ids(list_of(Some(remote))));
    let mut all: Vec<&str> = Vec::new();
    let mut by_id: HashMap<&str, &Value> = HashMap::new();
    for session in list_of(Some(remote)).iter().chain(list_of(Some(local))) {
        let key = id(session).unwrap_or("");
        if !by_id.contains_key(key) {
            all.push(key);
        }
        by_id.insert(key, session);
    }
    let kept = all
        .into_iter()
        .filter(|key| (ours.contains(*key) && theirs.contains(*key)) || !had.contains(*key))
        .filter_map(|key| by_id.get(key).copied())
        .collect();
    Some(Value::Array(sessions_ordered(kept)))
}

/// `folderIconKey` in src/lib/folder-icons.ts: a folder whatever its spelling.
pub fn folder_key(icon: &Value) -> String {
    let environment = text(icon, "environmentId").unwrap_or("");
    let folder = text(icon, "path").unwrap_or("").trim();
    let bytes = folder.as_bytes();
    let drive = bytes.len() >= 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes.len() == 2 || bytes[2] == b'\\' || bytes[2] == b'/');
    if drive || folder.starts_with("\\\\") {
        let windows = folder.replace('/', "\\");
        let windows = windows.trim_end_matches('\\');
        let windows = if windows.ends_with(':') {
            format!("{windows}\\")
        } else {
            windows.to_owned()
        };
        return format!("{environment}:{}", windows.to_lowercase());
    }
    let trimmed = folder.trim_end_matches('/');
    format!(
        "{environment}:{}",
        if trimmed.is_empty() { "/" } else { trimmed }
    )
}

/// The later of two entries for one item by their time, else the one whose text comes first, so
/// every device picks the same (`later` in each module).
fn later<'a>(a: &'a Value, b: &'a Value, key: &str) -> &'a Value {
    let difference = time(text(a, key)) - time(text(b, key));
    if difference != 0.0 && !difference.is_nan() {
        return if difference > 0.0 { a } else { b };
    }
    if compare(&a.to_string(), &b.to_string()) != std::cmp::Ordering::Greater {
        a
    } else {
        b
    }
}

/// A list of entries one per item merged as snoozes, pins, folder icons, sidebar places and
/// comparisons merge: each side's change since the base, the later of two changes.
fn per_item(
    base: Option<&Value>,
    local: Option<&Value>,
    remote: Option<&Value>,
    key: &dyn Fn(&Value) -> String,
    same_entry: &dyn Fn(Option<&Value>, Option<&Value>) -> bool,
    time_key: &str,
) -> Option<Value> {
    let (Some(local), Some(remote)) = (local, remote) else {
        return local.or(remote).cloned();
    };
    let (had, ours, theirs) = (
        by_key(list_of(base), key),
        by_key(list_of(Some(local)), key),
        by_key(list_of(Some(remote)), key),
    );
    let mut keys: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for item in list_of(Some(local)).iter().chain(list_of(Some(remote))) {
        let k = key(item);
        if seen.insert(k.clone()) {
            keys.push(k);
        }
    }
    let mut merged = Vec::new();
    for k in keys {
        let (original, left, right) = (
            had.get(&k).copied(),
            ours.get(&k).copied(),
            theirs.get(&k).copied(),
        );
        let chosen = if same_entry(left, right) || same_entry(original, right) {
            left
        } else if same_entry(original, left) {
            right
        } else {
            match (left, right) {
                (Some(l), Some(r)) => Some(later(l, r, time_key)),
                _ => left.or(right),
            }
        };
        merged.extend(chosen.cloned());
    }
    Some(sorted_by(merged, key))
}

/// Entries by the text `key` gives each, the last of a key standing.
fn by_key<'a>(items: &'a [Value], key: &dyn Fn(&Value) -> String) -> HashMap<String, &'a Value> {
    items.iter().map(|item| (key(item), item)).collect()
}

/// A field of the settings, absent when it holds `null`.
fn field<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|v| !v.is_null())
}

/// Sorted as the window stores a list, by the text `key` gives each entry.
fn sorted_by(mut items: Vec<Value>, key: &dyn Fn(&Value) -> String) -> Value {
    items.sort_by(|a, b| compare(&key(a), &key(b)));
    Value::Array(items)
}

fn same_fields(a: Option<&Value>, b: Option<&Value>, fields: &[&str]) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => fields.iter().all(|f| same_opt(get(a, f), get(b, f))),
        _ => false,
    }
}
fn same_icon(a: Option<&Value>, b: Option<&Value>) -> bool {
    same_fields(a, b, &["environmentId", "path", "icon", "chosenAt"])
        && same_opt(
            a.and_then(|a| get(a, "source"))
                .and_then(|s| get(s, "provider")),
            b.and_then(|b| get(b, "source"))
                .and_then(|s| get(s, "provider")),
        )
        && same_opt(
            a.and_then(|a| get(a, "source"))
                .and_then(|s| get(s, "model")),
            b.and_then(|b| get(b, "source"))
                .and_then(|s| get(s, "model")),
        )
}
fn chat_key(item: &Value) -> String {
    text(item, "conversationId").unwrap_or("").to_owned()
}
fn item_key(item: &Value) -> String {
    id(item).unwrap_or("").to_owned()
}
fn same_snooze(a: Option<&Value>, b: Option<&Value>) -> bool {
    same_fields(a, b, &["conversationId", "lastMessageId", "at"])
}
fn same_pin(a: Option<&Value>, b: Option<&Value>) -> bool {
    same_fields(a, b, &["conversationId", "at"])
}
fn same_rank(a: Option<&Value>, b: Option<&Value>) -> bool {
    same_fields(a, b, &["id", "rank", "at"])
}
fn same_comparison(a: Option<&Value>, b: Option<&Value>) -> bool {
    same_opt(a, b)
}

const SPACES: [&str; 4] = ["chats", "pinned", "folders", "computers"];

/// `mergeSidebarOrder` in src/lib/sidebar-order.ts: list by list, item by item.
fn sidebar_order(
    base: Option<&Value>,
    local: Option<&Value>,
    remote: Option<&Value>,
) -> Option<Value> {
    let (Some(local), Some(remote)) = (local, remote) else {
        return local.or(remote).cloned();
    };
    let mut merged = Map::new();
    for space in SPACES {
        let list = per_item(
            base.and_then(|b| get(b, space)),
            get(local, space),
            get(remote, space),
            &item_key,
            &same_rank,
            "at",
        );
        if let Some(list) = list {
            merged.insert(space.into(), list);
        }
    }
    Some(Value::Object(merged))
}

/// `mergeQueued` in src/lib/queue.ts: what either side queued, without what either side sent or
/// took back since the base; held on either side, held.
fn queued(base: Option<&Value>, local: Option<&Value>, remote: Option<&Value>) -> Option<Value> {
    let (Some(local), Some(remote)) = (local, remote) else {
        return local.or(remote).cloned();
    };
    let had: HashSet<&str> = list_of(base).iter().filter_map(id).collect();
    let (order, [_, ours, theirs]) = keyed([&[], list_of(Some(local)), list_of(Some(remote))]);
    let mut merged = Vec::new();
    for key in order {
        let (left, right) = (ours.get(key).copied(), theirs.get(key).copied());
        if (left.is_none() || right.is_none()) && had.contains(key) {
            continue;
        }
        let mut message = object(left.or(right).unwrap());
        let either = |field: &str| {
            let sides = [left, right].into_iter().flatten();
            sides
                .filter_map(|side| side.get(field))
                .find(|own| truthy(Some(own)))
        };
        if either("held").is_some() {
            message.insert("held".into(), Value::Bool(true));
        }
        // Whom it is about stays, though a page from before lacks that.
        if let Some(about) = either("about") {
            message.insert("about".into(), about.clone());
        }
        merged.push(Value::Object(message));
    }
    merged.sort_by(|a, b| {
        let at = |v: &Value| text(v, "at").unwrap_or("").to_owned();
        compare(&at(a), &at(b)).then_with(|| compare(id(a).unwrap_or(""), id(b).unwrap_or("")))
    });
    Some(Value::Array(merged))
}

/// The palette in the order accounts take colors by themselves (src/lib/account-colors.ts).
const TAKEN_FIRST: [&str; 10] = [
    "blue", "orange", "green", "pink", "violet", "yellow", "teal", "red", "brown", "gray",
];

/// `chooser` in src/lib/account-colors.ts: a color suits an account less the more accounts beside
/// it in a list already have it.
struct Chooser<'a> {
    agent: HashMap<&'a str, &'a str>,
    places: HashMap<&'a str, HashSet<&'a str>>,
    taken: HashMap<String, String>,
}
impl<'a> Chooser<'a> {
    fn new(accounts: &'a [Value], connections: &'a [Value]) -> Self {
        let mut places: HashMap<&str, HashSet<&str>> = HashMap::new();
        for connection in connections {
            if let (Some(account), Some(environment)) = (
                text(connection, "accountId"),
                text(connection, "environmentId"),
            ) {
                places.entry(account).or_default().insert(environment);
            }
        }
        Self {
            agent: accounts
                .iter()
                .filter_map(|a| Some((id(a)?, text(a, "provider").unwrap_or(""))))
                .collect(),
            places,
            taken: HashMap::new(),
        }
    }
    fn together(&self, a: &str, b: &str) -> bool {
        match (self.places.get(a), self.places.get(b)) {
            (Some(x), Some(y)) => x.iter().any(|e| y.contains(e)),
            _ => false,
        }
    }
    fn cost(&self, account: &str, color: &str) -> [u32; 4] {
        let mut counts = [0; 4];
        for (other, held) in &self.taken {
            if other == account || held != color {
                continue;
            }
            let same_agent = self.agent.get(other.as_str()) == self.agent.get(account);
            let met = self.together(account, other);
            if met && same_agent {
                counts[0] += 1;
            }
            if met {
                counts[1] += 1;
            }
            if same_agent {
                counts[2] += 1;
            }
            counts[3] += 1;
        }
        counts
    }
    fn take(&mut self, account: &str, color: &str) {
        self.taken.insert(account.to_owned(), color.to_owned());
    }
    fn connected(&self, account: &str) -> bool {
        self.places.contains_key(account)
    }
    fn best(&self, account: &str) -> &'static str {
        let mut color = TAKEN_FIRST[0];
        let mut least = self.cost(account, color);
        for candidate in &TAKEN_FIRST[1..] {
            let counts = self.cost(account, candidate);
            if counts < least {
                color = candidate;
                least = counts;
            }
        }
        color
    }
    fn improves(&self, account: &str, color: &str, current: &str) -> bool {
        self.cost(account, color) < self.cost(account, current)
    }
}

fn account_of(color: &Value) -> &str {
    text(color, "accountId").unwrap_or("")
}
fn color_entry(account: &str, color: &str) -> Value {
    let mut entry = Map::new();
    entry.insert("accountId".into(), account.into());
    entry.insert("color".into(), color.into());
    Value::Object(entry)
}
fn colors_sorted(mut colors: Vec<Value>) -> Vec<Value> {
    colors.sort_by(|a, b| compare(account_of(a), account_of(b)));
    colors
}

/// `assignAccountColors`: a color for every account and none for accounts that are gone.
pub fn assign_colors(colors: Vec<Value>, accounts: &[Value], connections: &[Value]) -> Vec<Value> {
    let known: HashSet<&str> = accounts.iter().filter_map(id).collect();
    let kept: Vec<Value> = colors
        .into_iter()
        .filter(|color| known.contains(account_of(color)))
        .collect();
    let colored: HashSet<String> = kept.iter().map(|c| account_of(c).to_owned()).collect();
    let mut choose = Chooser::new(accounts, connections);
    let mut waiting: Vec<&str> = accounts
        .iter()
        .filter_map(id)
        .filter(|account| !colored.contains(*account))
        .collect();
    waiting.sort_by(|a, b| {
        (choose.connected(b) as i32 - choose.connected(a) as i32)
            .cmp(&0)
            .then_with(|| compare(a, b))
    });
    for color in &kept {
        choose.take(account_of(color), text(color, "color").unwrap_or(""));
    }
    let mut all = kept;
    for account in waiting {
        let color = choose.best(account);
        choose.take(account, color);
        all.push(color_entry(account, color));
    }
    colors_sorted(all)
}

/// `mergeAccountColors`: the user's choice over a color an account took by itself, then the later
/// choice, else the relay's; a color taken here that the relay never saw yields to a better one.
fn account_colors(
    base: Option<&Value>,
    local: Option<&Value>,
    remote: Option<&Value>,
    accounts: &[Value],
    connections: &[Value],
) -> Option<Value> {
    let (Some(local), Some(remote)) = (local, remote) else {
        return local.or(remote).cloned();
    };
    let index = |value: Option<&'_ Value>| -> HashMap<String, Value> {
        list_of(value)
            .iter()
            .map(|color| (account_of(color).to_owned(), color.clone()))
            .collect()
    };
    let (had, ours, theirs) = (index(base), index(Some(local)), index(Some(remote)));
    let chosen = |color: &Value| match text(color, "chosenAt") {
        Some(at) => time(Some(at)),
        None => f64::NEG_INFINITY,
    };
    let same_color = |a: Option<&Value>, b: Option<&Value>| {
        same_fields(a, b, &["accountId", "color", "chosenAt"])
    };
    let mut order: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for color in list_of(Some(local)).iter().chain(list_of(Some(remote))) {
        let key = account_of(color).to_owned();
        if seen.insert(key.clone()) {
            order.push(key);
        }
    }
    let mut merged: Vec<(String, Value)> = Vec::new();
    let mut unseen: Vec<String> = Vec::new();
    for key in order {
        let (original, left, right) = (had.get(&key), ours.get(&key), theirs.get(&key));
        let color = match (left, right) {
            (Some(l), Some(r)) => Some(if chosen(l) > chosen(r) { l } else { r }),
            (Some(l), None) => {
                let kept = (!same_color(original, Some(l))).then_some(l);
                if kept.is_some_and(|c| text(c, "chosenAt").is_none()) {
                    unseen.push(key.clone());
                }
                kept
            }
            (None, r) => r.filter(|r| !same_color(original, Some(r))),
        };
        if let Some(color) = color {
            merged.push((key, color.clone()));
        }
    }
    let known: HashSet<&str> = accounts.iter().filter_map(id).collect();
    merged.retain(|(key, _)| known.contains(key.as_str()));
    let mut choose = Chooser::new(accounts, connections);
    for (key, color) in &merged {
        choose.take(key, text(color, "color").unwrap_or(""));
    }
    unseen.retain(|key| merged.iter().any(|(k, _)| k == key));
    unseen.sort_by(|a, b| compare(a, b));
    for key in unseen {
        let best = choose.best(&key);
        let current = merged
            .iter()
            .find(|(k, _)| *k == key)
            .and_then(|(_, c)| text(c, "color"))
            .unwrap_or("")
            .to_owned();
        if !choose.improves(&key, best, &current) {
            continue;
        }
        choose.take(&key, best);
        if let Some(entry) = merged.iter_mut().find(|(k, _)| *k == key) {
            entry.1 = color_entry(&key, best);
        }
    }
    let colors = colors_sorted(merged.into_iter().map(|(_, c)| c).collect());
    Some(Value::Array(assign_colors(colors, accounts, connections)))
}

/// The replicated settings of three copies of a workspace merged (`mergeShared` but for the
/// conversations). Fails when a computer's or an account's settings changed on both sides.
pub fn merge(base: &Value, local: &Value, remote: &Value) -> Result<Map<String, Value>, String> {
    merge_with(base, local, remote, Both::Refuse)
}

/// What a poll merged of the settings (`merged`), merged again with what changed in them here since it
/// read them (`mergeSince`). Of a computer or an account both changed, the one from here stands: as a
/// conflict, all that came would be lost, and a message sent elsewhere meanwhile would pass for one
/// queued here since.
pub fn merge_since(
    read: &Value,
    now: &Value,
    merged: &Value,
) -> Result<Map<String, Value>, String> {
    merge_with(read, now, merged, Both::Here)
}

/// `merge`, where `fleet_both` says what becomes of a computer or an account both sides changed.
fn merge_with(
    base: &Value,
    local: &Value,
    remote: &Value,
    fleet_both: Both,
) -> Result<Map<String, Value>, String> {
    let fleet = |value: &Value, part: &str| -> Vec<Value> {
        value
            .get("fleet")
            .map(|fleet| list(fleet, part).to_vec())
            .unwrap_or_default()
    };
    // A computer or an account that one side let go of stays where the other connected it since:
    // `needed` are those that the connections and their computers name.
    let merge_fleet = |part: &str, needed: Vec<&str>| -> Result<Vec<Value>, String> {
        let (ours, theirs) = (fleet(local, part), fleet(remote, part));
        let mut kept = merge_items(&fleet(base, part), &ours, &theirs, fleet_both)?;
        for name in needed {
            if !kept.iter().any(|item| id(item) == Some(name)) {
                let mut sides = theirs.iter().chain(&ours);
                kept.extend(sides.find(|item| id(item) == Some(name)).cloned());
            }
        }
        Ok(kept)
    };
    let connections = merge_fleet("connections", vec![])?;
    let accounts = merge_fleet("accounts", texts(&connections, "accountId"))?;
    let environments = merge_fleet("environments", texts(&connections, "environmentId"))?;
    let computers = merge_fleet("computers", texts(&environments, "computerId"))?;
    let mut merged = Map::new();
    for key in ["workflows", "inputTemplates"] {
        let (b, l, r) = (field(base, key), field(local, key), field(remote, key));
        if b.is_some() || l.is_some() || r.is_some() {
            let items = merge_items(list_of(b), list_of(l), list_of(r), Both::Copy)?;
            merged.insert(key.into(), Value::Array(items));
        }
    }
    for key in ["claudeInstructions", "codexInstructions"] {
        if let Some(value) = changed_here(field(base, key), field(local, key), field(remote, key)) {
            merged.insert(key.into(), value.clone());
        }
    }
    let three = |key: &str| (field(base, key), field(local, key), field(remote, key));
    let (b, l, r) = three("autoCompactDefaults");
    if let Some(value) = auto_compact(b, l, r) {
        merged.insert("autoCompactDefaults".into(), value);
    }
    let (b, l, r) = three("appSessions");
    if let Some(value) = app_sessions(b, l, r) {
        merged.insert("appSessions".into(), value);
    }
    let (b, l, r) = three("folderIcons");
    if let Some(list) = per_item(b, l, r, &folder_key, &same_icon, "chosenAt") {
        merged.insert("folderIcons".into(), list);
    }
    let (b, l, r) = three("accountColors");
    if let Some(value) = account_colors(b, l, r, &accounts, &connections) {
        merged.insert("accountColors".into(), value);
    }
    let (b, l, r) = three("snoozes");
    if let Some(list) = per_item(b, l, r, &chat_key, &same_snooze, "at") {
        merged.insert("snoozes".into(), list);
    }
    let (b, l, r) = three("pins");
    if let Some(list) = per_item(b, l, r, &chat_key, &same_pin, "at") {
        merged.insert("pins".into(), list);
    }
    let (b, l, r) = three("sidebarOrder");
    if let Some(value) = sidebar_order(b, l, r) {
        merged.insert("sidebarOrder".into(), value);
    }
    let (b, l, r) = three("comparisons");
    if let Some(list) = per_item(b, l, r, &item_key, &same_comparison, "at") {
        merged.insert("comparisons".into(), list);
    }
    let (b, l, r) = three("queuedMessages");
    if let Some(value) = queued(b, l, r) {
        merged.insert("queuedMessages".into(), value);
    }
    let mut result = Map::new();
    result.insert(
        "fleet".into(),
        json!({"computers": computers, "environments": environments, "accounts": accounts, "connections": connections}),
    );
    for key in FIELDS.iter().skip(1) {
        if let Some(value) = merged.remove(*key) {
            result.insert((*key).into(), value);
        }
    }
    Ok(result)
}

/// Whether two lists hold the same items, by id: an absent list is an empty one (`same` in
/// src/lib/sync.ts).
fn same_by_id(a: Option<&Value>, b: Option<&Value>) -> bool {
    let (x, y) = (by_id_sorted(a), by_id_sorted(b));
    x.len() == y.len() && x.iter().zip(&y).all(|(a, b)| same(a, b))
}
fn by_id_sorted(value: Option<&Value>) -> Vec<&Value> {
    let mut items: Vec<&Value> = list_of(value).iter().collect();
    items.sort_by(|x, y| compare(id(x).unwrap_or(""), id(y).unwrap_or("")));
    items
}

/// Whether two lists of entries one per item hold the same entries, whatever their order.
fn same_entries(
    a: Option<&Value>,
    b: Option<&Value>,
    key: &dyn Fn(&Value) -> String,
    same_entry: &dyn Fn(Option<&Value>, Option<&Value>) -> bool,
) -> bool {
    let (x, y) = (list_of(a), list_of(b));
    if x.len() != y.len() {
        return false;
    }
    let other: HashMap<String, &Value> = y.iter().map(|item| (key(item), item)).collect();
    x.iter()
        .all(|item| same_entry(Some(item), other.get(&key(item)).copied()))
}

/// `sameMeta`: whether two copies of the replicated settings hold the same data, lists compared
/// by item whatever their order, since a merge keeps its own base's order.
pub fn same_meta(a: &Value, b: &Value) -> bool {
    fn fleet<'a>(value: &'a Value, part: &str) -> Option<&'a Value> {
        field(value, "fleet").and_then(|f| f.get(part))
    }
    FLEET
        .iter()
        .all(|part| same_by_id(fleet(a, part), fleet(b, part)))
        && same_by_id(field(a, "workflows"), field(b, "workflows"))
        && same_by_id(field(a, "inputTemplates"), field(b, "inputTemplates"))
        && same_opt(
            field(a, "claudeInstructions"),
            field(b, "claudeInstructions"),
        )
        && same_opt(field(a, "codexInstructions"), field(b, "codexInstructions"))
        && ["claude", "codex"].iter().all(|agent| {
            same_opt(
                field(a, "autoCompactDefaults").and_then(|d| get(d, agent)),
                field(b, "autoCompactDefaults").and_then(|d| get(d, agent)),
            )
        })
        && same_by_id(field(a, "appSessions"), field(b, "appSessions"))
        && same_entries(
            field(a, "folderIcons"),
            field(b, "folderIcons"),
            &folder_key,
            &same_icon,
        )
        && same_entries(
            field(a, "accountColors"),
            field(b, "accountColors"),
            &|c| account_of(c).to_owned(),
            &|x, y| same_fields(x, y, &["accountId", "color", "chosenAt"]),
        )
        && same_entries(
            field(a, "snoozes"),
            field(b, "snoozes"),
            &chat_key,
            &same_snooze,
        )
        && same_entries(field(a, "pins"), field(b, "pins"), &chat_key, &same_pin)
        && SPACES.iter().all(|space| {
            same_entries(
                field(a, "sidebarOrder").and_then(|o| get(o, space)),
                field(b, "sidebarOrder").and_then(|o| get(o, space)),
                &item_key,
                &same_rank,
            )
        })
        && same_entries(
            field(a, "comparisons"),
            field(b, "comparisons"),
            &item_key,
            &same_comparison,
        )
        && same_entries(
            field(a, "queuedMessages"),
            field(b, "queuedMessages"),
            &item_key,
            &|x, y| {
                // A page from before drops whom one is about, which the others then give back to it.
                let about = |own: Option<&Value>| {
                    let about = own.and_then(|own| own.get("about"));
                    about.and_then(|about| text(about, "id")).map(str::to_owned)
                };
                same_fields(x, y, &["id", "conversationId", "at"])
                    && about(x) == about(y)
                    && truthy(x.and_then(|x| x.get("held")))
                        == truthy(y.and_then(|y| y.get("held")))
            },
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uuid(n: u8) -> String {
        format!("{n:08x}-0000-4000-8000-000000000000")
    }

    #[test]
    fn what_changed_here_during_a_poll_merges_over_what_it_read() {
        let item = |n: u8, name: &str| json!({"id": uuid(n), "name": name});
        let with = |computers: &[Value], accounts: &[Value], queue: &[u8]| {
            let messages = queue
                .iter()
                .map(|n| json!({"id": uuid(*n), "conversationId": uuid(9), "at": n.to_string()}));
            json!({
                "fleet": {"computers": computers, "environments": [], "accounts": accounts, "connections": []},
                "queuedMessages": messages.collect::<Vec<_>>(),
            })
        };
        let merge = |read, now, merged| Value::Object(merge_since(&read, &now, &merged).unwrap());
        // One message was sent elsewhere, and another queued here meanwhile.
        let there = merge(
            with(&[item(1, "a")], &[], &[1]),
            with(&[item(1, "a")], &[], &[1, 2]),
            with(&[item(1, "b")], &[], &[]),
        );
        assert_eq!(there, with(&[item(1, "b")], &[], &[2]));
        // So it is where a computer got another name on both sides, which then stands as here. What
        // else either side added or let go of the computers and accounts stands as well.
        let both = merge(
            with(
                &[item(1, "a"), item(3, "gone here")],
                &[item(6, "gone there")],
                &[1],
            ),
            with(
                &[item(1, "c"), item(4, "new here")],
                &[item(6, "gone there")],
                &[1, 2],
            ),
            with(
                &[item(1, "b"), item(3, "gone here")],
                &[item(5, "new there")],
                &[],
            ),
        );
        let computers = [item(1, "c"), item(4, "new here")];
        assert_eq!(both, with(&computers, &[item(5, "new there")], &[2]));
    }

    #[test]
    fn an_account_removed_on_one_side_stays_where_the_other_connected_it() {
        let fleet = |held: bool, name: &str, connected: bool| {
            let some = |item: Value, here: bool| if here { json!([item]) } else { json!([]) };
            json!({"fleet": {
                "computers": some(json!({"id": uuid(1), "name": "Laptop"}), held),
                "environments": some(json!({"id": uuid(2), "computerId": uuid(1)}), held),
                "accounts": some(json!({"id": uuid(3), "name": name}), held),
                "connections": some(json!({"id": uuid(4), "environmentId": uuid(2), "accountId": uuid(3)}), connected),
            }})
        };
        let (base, removed) = (fleet(true, "a", false), fleet(false, "a", false));
        let connected = fleet(true, "a", true);
        for (local, remote) in [(&removed, &connected), (&connected, &removed)] {
            let merged = merge(&base, local, remote).unwrap();
            assert_eq!(merged["fleet"], connected["fleet"]);
        }
        // Also with another name there, as a poll is under way that reads both.
        let renamed = fleet(true, "b", true);
        let merged = merge_since(&base, &removed, &renamed).unwrap();
        assert_eq!(merged["fleet"], renamed["fleet"]);
        // Without a connection it goes.
        let merged = merge(&base, &removed, &base).unwrap();
        assert_eq!(merged["fleet"], removed["fleet"]);
    }

    #[test]
    fn a_computer_changed_on_both_sides_is_a_conflict_and_a_template_a_copy() {
        let computer = |name: &str| json!({"id": uuid(1), "name": name});
        let fleet = |name: &str| json!({"computers": [computer(name)], "environments": [], "accounts": [], "connections": []});
        let base = json!({"fleet": fleet("a"), "inputTemplates": [{"id": uuid(2), "name": "t", "body": "x"}]});
        let local = json!({"fleet": fleet("b"), "inputTemplates": [{"id": uuid(2), "name": "t", "body": "y"}]});
        let remote = json!({"fleet": fleet("c"), "inputTemplates": [{"id": uuid(2), "name": "t", "body": "z"}]});
        assert_eq!(merge(&base, &local, &remote).unwrap_err(), FLEET_CONFLICT);
        let one_sided = json!({"fleet": fleet("a"), "inputTemplates": [{"id": uuid(2), "name": "t", "body": "z"}]});
        let merged = merge(&base, &local, &one_sided).unwrap();
        assert_eq!(merged["fleet"]["computers"][0]["name"], "b");
        let templates = merged["inputTemplates"].as_array().unwrap();
        assert_eq!(templates.len(), 2);
        assert_eq!(templates[0]["body"], "z");
        assert_eq!(templates[1]["name"], "t (conflict copy)");
        assert_ne!(templates[1]["id"], json!(uuid(2)));
    }

    #[test]
    fn pins_snoozes_and_queued_messages_keep_each_sides_change() {
        let pin = |chat: u8, at: &str| json!({"conversationId": uuid(chat), "at": at});
        let base = json!({"pins": [pin(1, "2026-12-01T00:00:00Z")]});
        // Here a chat was unpinned, there another was pinned.
        let local = json!({"pins": []});
        let remote =
            json!({"pins": [pin(1, "2026-12-01T00:00:00Z"), pin(2, "2026-12-02T00:00:00Z")]});
        let merged = merge(&base, &local, &remote).unwrap();
        assert_eq!(merged["pins"], json!([pin(2, "2026-12-02T00:00:00Z")]));
        // An older relay without the list removes nothing.
        let merged = merge(&base, &local, &json!({})).unwrap();
        assert_eq!(merged["pins"], json!([]));
        let queued = |n: u8, held: bool| {
            let mut message = json!({"id": uuid(n), "conversationId": uuid(9), "text": "x", "from": uuid(8), "at": format!("2026-12-0{n}T00:00:00Z")});
            if held {
                message["held"] = true.into();
            }
            message
        };
        let base = json!({"queuedMessages": [queued(1, false)]});
        let local = json!({"queuedMessages": [queued(1, true), queued(2, false)]});
        let remote = json!({"queuedMessages": [queued(3, false)]});
        // Sent there meanwhile, it stays gone; what each side queued stays.
        let merged = merge(&base, &local, &remote).unwrap();
        assert_eq!(
            merged["queuedMessages"],
            json!([queued(2, false), queued(3, false)])
        );
        // Whom one is about stays, whichever side has it, and so does it that one is held.
        let mut about = queued(3, false);
        about["about"] = json!({"id": "s", "name": "S"});
        for own in [about, queued(3, true)] {
            let mine = json!({"queuedMessages": [own]});
            for (one, other) in [(&mine, &remote), (&remote, &mine)] {
                let both = merge(&json!({}), one, other).unwrap();
                assert_eq!(both["queuedMessages"], mine["queuedMessages"]);
            }
        }
        let remote = json!({"queuedMessages": [queued(1, false)]});
        assert_eq!(
            merge(&base, &local, &remote).unwrap()["queuedMessages"],
            json!([queued(1, true), queued(2, false)])
        );
    }

    #[test]
    fn folder_icons_name_windows_folders_whatever_their_spelling() {
        let icon = |path: &str| json!({"environmentId": "e", "path": path});
        assert_eq!(folder_key(&icon("C:/Users/Me/")), "e:c:\\users\\me");
        assert_eq!(folder_key(&icon("C:")), "e:c:\\");
        assert_eq!(folder_key(&icon("/home/me/")), "e:/home/me");
        assert_eq!(folder_key(&icon("/")), "e:/");
    }

    #[test]
    fn accounts_without_a_color_take_the_one_that_suits_them() {
        let account = |n: u8| json!({"id": uuid(n), "provider": "claude"});
        let connection =
            |n: u8| json!({"id": uuid(n + 100), "accountId": uuid(n), "environmentId": "e"});
        let accounts = [account(1), account(2)];
        let connections = [connection(1), connection(2)];
        let colors = assign_colors(vec![], &accounts, &connections);
        assert_eq!(
            colors,
            vec![
                color_entry(&uuid(1), "blue"),
                color_entry(&uuid(2), "orange")
            ]
        );
        // A color taken here that the relay never saw yields to a better one.
        let base = json!({"accountColors": []});
        let local = json!({"accountColors": [color_entry(&uuid(2), "blue")]});
        let remote = json!({"accountColors": [color_entry(&uuid(1), "blue")]});
        let merged = account_colors(
            base.get("accountColors"),
            local.get("accountColors"),
            remote.get("accountColors"),
            &accounts,
            &connections,
        )
        .unwrap();
        assert_eq!(
            merged,
            json!([
                color_entry(&uuid(1), "blue"),
                color_entry(&uuid(2), "orange")
            ])
        );
    }

    #[test]
    fn settings_compare_by_item_whatever_their_order() {
        let a = json!({"fleet": {"computers": [{"id": "1"}, {"id": "2"}], "environments": [], "accounts": [], "connections": []}});
        let b = json!({"fleet": {"computers": [{"id": "2"}, {"id": "1"}], "environments": [], "accounts": [], "connections": []}, "workflows": []});
        assert!(same_meta(&a, &b));
        let c = json!({"fleet": {"computers": [{"id": "2"}], "environments": [], "accounts": [], "connections": []}});
        assert!(!same_meta(&a, &c));
        // A page from before saved it without whom it is about, which goes back there.
        let mut told = json!({"queuedMessages": [{"id": "q", "conversationId": "c", "at": "t", "text": "Go"}]});
        let plain = told.clone();
        told["queuedMessages"][0]["about"] = json!({"id": "s", "name": "S"});
        assert!(same_meta(&told, &told.clone()));
        assert!(!same_meta(&told, &plain) && !same_meta(&plain, &told));
    }
}
