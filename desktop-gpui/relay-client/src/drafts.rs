//! Drafts have their own clock and access path. They are never part of a state patch.
use crate::{DraftStore, Error, Relay, Result, transport::verify_id, wire};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use uuid::Uuid;
use web_time::{SystemTime, UNIX_EPOCH};

#[cfg(any(test, target_family = "wasm"))]
pub(crate) mod receipts;

const RETENTION_MS: u64 = 30 * 24 * 60 * 60 * 1000;
const JS_INTEGER: u64 = (1 << 53) - 1;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn next_stamp(known: u64) -> Result<u64> {
    let at = now().max(known.saturating_add(1));
    if at <= JS_INTEGER {
        Ok(at)
    } else {
        Err(Error::InvalidRequest)
    }
}
fn at(item: &Value) -> u64 {
    item["updatedAt"].as_u64().unwrap_or(0)
}
fn text(item: &Value) -> &str {
    item["text"].as_str().unwrap_or("")
}
fn shared(key: &str) -> bool {
    key.split_once(':')
        .is_some_and(|(kind, id)| matches!(kind, "chat" | "scratch") && verify_id(id).is_ok())
}
fn follow(first: &str, then: &str) -> String {
    if then.trim().is_empty() {
        first.trim_end().into()
    } else {
        format!("{}\n\n{}", first.trim_end(), then.trim_start())
    }
}

/// Match the original composer's merge order, including a restored queued message that
/// prepended the old draft while another device edited or sent it.
pub fn merge_drafts(before: Option<&str>, theirs: &str, mine: &str) -> String {
    if Some(mine) == before || mine == theirs {
        return theirs.into();
    }
    if Some(theirs) == before {
        return mine.into();
    }
    if let Some(before) = before.map(str::trim).filter(|s| !s.is_empty()) {
        let tail = format!("\n\n{before}");
        for (ahead, other) in [(theirs, mine), (mine, theirs)] {
            if let Some(prefix) = ahead.trim_end().strip_suffix(&tail) {
                return follow(prefix, other);
            }
        }
    }
    if theirs.contains(mine.trim()) {
        return theirs.into();
    }
    if mine.contains(theirs.trim()) {
        return mine.into();
    }
    follow(theirs, mine)
}

fn has_mention(text: &str, token: &str) -> bool {
    !token.is_empty()
        && text.match_indices(token).any(|(start, _)| {
            text[..start]
                .chars()
                .next_back()
                .is_none_or(|c| c.is_whitespace() || "([".contains(c))
                && text[start + token.len()..].chars().next().is_none_or(|c| {
                    c.is_whitespace()
                        || ")],;!?".contains(c)
                        || (c == '.' && token.starts_with('$'))
                })
        })
}
fn valid_mention(m: &Value) -> bool {
    let (Some(name), Some(path), Some(token)) =
        (m["name"].as_str(), m["path"].as_str(), m["token"].as_str())
    else {
        return false;
    };
    if [name, path, token]
        .iter()
        .any(|s| s.is_empty() || s.chars().any(char::is_control))
    {
        return false;
    }
    let word = |c: char| c.is_ascii_alphanumeric() || "_-".contains(c);
    match m["kind"].as_str() {
        Some("app") => {
            path.strip_prefix("app://")
                .is_some_and(|s| !s.is_empty() && s.chars().all(|c| word(c) || c == '.'))
                && token
                    .strip_prefix('$')
                    .is_some_and(|s| !s.is_empty() && s.chars().all(word))
        }
        Some("file") => {
            let absolute = path.starts_with('/')
                || path.starts_with("\\\\")
                || matches!(
                    path.as_bytes(),
                    [b'a'..=b'z' | b'A'..=b'Z', b':', b'/' | b'\\', ..]
                );
            let quoted = name
                .chars()
                .any(|c| c.is_whitespace() || "()[]\u{60}".contains(c));
            absolute
                && !name.contains('"')
                && token
                    == if quoted {
                        format!("@\"{name}\"")
                    } else {
                        format!("@{name}")
                    }
        }
        _ => false,
    }
}
fn scratch(mut v: Value) -> Option<Value> {
    wire::fields(
        &mut v,
        &[
            "computerId",
            "location",
            "settings",
            "createdAt",
            "branch",
            "worktree",
            "workflow",
        ],
    )
    .ok()?;
    v["computerId"].as_str()?;
    v["createdAt"].as_u64()?;
    if let Some(location) = v.get_mut("location") {
        wire::location(location).ok()?;
    }
    let object = v.as_object_mut()?;
    if object
        .get_mut("settings")
        .is_some_and(|s| wire::settings(s).is_err())
    {
        object.remove("settings");
    }
    if object.get("worktree").is_some_and(|s| !s.is_boolean()) {
        object.remove("worktree");
    }
    if object
        .get("branch")
        .is_some_and(|s| s.as_str().is_none_or(str::is_empty))
    {
        object.remove("branch");
    }
    if let Some(w) = object.get_mut("workflow")
        && (wire::fields(w, &["mode", "id"]).is_err()
            || !matches!(w["mode"].as_str(), Some("workflow" | "mission"))
            || w.get("id")
                .is_some_and(|id| verify_id(id.as_str().unwrap_or_default()).is_err()))
    {
        object.remove("workflow");
    }
    Some(v)
}
fn entry(key: &str, text: &str, at: u64, details: &Value) -> Value {
    let mut item = json!({"key":key,"updatedAt":at});
    if text.is_empty() {
        item["cleared"] = true.into();
        return item;
    }
    item["text"] = text.into();
    if key.starts_with("scratch:")
        && let Some(s) = details.get("scratch").cloned().and_then(scratch)
    {
        item["scratch"] = s;
    }
    let mut seen = HashSet::new();
    let mentions: Vec<_> = wire::array(&details["mentions"])
        .iter()
        .filter_map(|m| {
            let token = m["token"].as_str()?;
            if !valid_mention(m) || !has_mention(text, token) || !seen.insert(token) {
                return None;
            }
            let mut clean = m.clone();
            wire::fields(&mut clean, &["kind", "name", "path", "token"]).ok()?;
            Some(clean)
        })
        .collect();
    if !mentions.is_empty() {
        item["mentions"] = Value::Array(mentions);
        if details["mentionScope"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
        {
            item["mentionScope"] = details["mentionScope"].clone();
        }
    }
    let stale: Vec<_> = wire::array(&details["staleMentions"])
        .iter()
        .filter_map(Value::as_str)
        .filter(|s| has_mention(text, s) && seen.insert(s))
        .map(Value::from)
        .collect();
    if !stale.is_empty() {
        item["staleMentions"] = Value::Array(stale);
    }
    item
}
fn parse(item: &Value, cleared: bool) -> Option<Value> {
    let key = item["key"].as_str()?;
    let stamp = item["updatedAt"].as_u64()?;
    if !shared(key) || stamp > JS_INTEGER {
        return None;
    }
    let body = if cleared {
        ""
    } else {
        item["text"].as_str().filter(|s| !s.is_empty())?
    };
    Some(entry(key, body, stamp, item))
}

/// Only a pending edit can be journaled. Project the same safe draft fields
/// as a normal save, plus timestamps used exclusively for local recovery.
#[cfg(any(test, target_family = "wasm"))]
pub(crate) fn pending(raw: &Value) -> Option<Value> {
    let mut row = parse(raw, raw["text"] == "")?;
    for field in ["before", "submitted", "shared"] {
        if let Some(stamp) = raw[field].as_u64().filter(|n| *n < at(&row)) {
            row[field] = stamp.into();
        }
    }
    for (field, digest) in [("before", "beforeHash"), ("submitted", "submittedHash")] {
        if row.get(field).is_some()
            && let Some(hash) = raw[digest].as_str()
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            row[digest] = hash.into();
        }
    }
    Some(row)
}

#[derive(Deserialize)]
struct Answer {
    #[serde(flatten)]
    store: DraftStore,
    drafts: Vec<Value>,
}
struct Version {
    at: u64,
    text: Option<String>,
}
#[derive(Default)]
pub(crate) struct Drafts {
    entries: BTreeMap<String, Value>,
    agreed: BTreeMap<String, Version>,
    sent: BTreeMap<String, Vec<Version>>,
    changed: BTreeSet<String>,
    taken: BTreeSet<String>,
    // A tab can continue typing after its IndexedDB save failed. The UI has
    // not seen a concurrent edit reconciled by that failed save yet.
    #[cfg(any(test, target_family = "wasm"))]
    unseen: BTreeMap<String, String>,
    // When typing continues offline the last text in IndexedDB can be
    // newer than the last relay receipt. Move that previous value here
    // for the duration of the local write, only for edited pending drafts.
    #[cfg(any(test, target_family = "wasm"))]
    before_edit: BTreeMap<String, String>,
    store: Option<DraftStore>,
    pub(crate) unsaved: BTreeSet<String>,
}

impl Drafts {
    pub(crate) fn committed(&mut self) {
        self.unsaved.clear();
        #[cfg(any(test, target_family = "wasm"))]
        self.before_edit.clear();
    }
    #[cfg(target_family = "wasm")]
    pub(crate) fn current(&self, found: Option<&DraftStore>) -> bool {
        found.is_none_or(|head| self.store.as_ref() == Some(head))
    }
    pub(crate) fn iter(&self) -> impl Iterator<Item = &Value> {
        self.entries.values().filter(|d| d["cleared"] != true)
    }
    pub(crate) fn has(&self, key: &str) -> bool {
        self.entries.get(key).is_some_and(|v| v["cleared"] != true)
    }
    pub(crate) fn put(&mut self, key: &str, body: &str, details: &Value) -> Result<()> {
        self.edit(key, body, details, None)
    }
    pub(crate) fn edit(
        &mut self,
        key: &str,
        body: &str,
        details: &Value,
        stamp: Option<u64>,
    ) -> Result<()> {
        if !shared(key) {
            return Err(Error::InvalidId);
        }
        let old = self.entries.get(key);
        #[cfg(any(test, target_family = "wasm"))]
        let combined = self
            .unseen
            .get(key)
            .and_then(|base| old.map(|old| merge_drafts(Some(base), text(old), body)));
        let known = old
            .map(at)
            .unwrap_or(0)
            .max(self.agreed.get(key).map(|v| v.at).unwrap_or(0));
        #[cfg(any(test, target_family = "wasm"))]
        let mut new = entry(key, combined.as_deref().unwrap_or(body), known, details);
        #[cfg(not(any(test, target_family = "wasm")))]
        let mut new = entry(key, body, known, details);
        if old == Some(&new) && stamp.is_none_or(|t| t <= known) {
            return Ok(());
        }
        let next = match stamp {
            Some(t) if t > JS_INTEGER => return Err(Error::InvalidRequest),
            Some(t) if t > known => t,
            _ => next_stamp(known)?,
        };
        new["updatedAt"] = next.into();
        #[cfg(any(test, target_family = "wasm"))]
        if let Some(base) = self.unseen.get_mut(key) {
            body.clone_into(base);
        }
        let previous = self.entries.insert(key.into(), new);
        #[cfg(any(test, target_family = "wasm"))]
        if self.changed.contains(key)
            && !self.unsaved.contains(key)
            && let Some(mut previous) = previous
        {
            let old = match previous["text"].take() {
                Value::String(value) => value,
                _ => String::new(),
            };
            self.before_edit.insert(key.to_owned(), old);
        }
        #[cfg(not(any(test, target_family = "wasm")))]
        drop(previous);
        self.changed.insert(key.into());
        self.unsaved.insert(key.into());
        Ok(())
    }
    pub(crate) fn save(&self, key: &str) -> Option<Value> {
        let mut item = self.entries.get(key)?.clone();
        if let Some(version) = self.agreed.get(key) {
            item["shared"] = version.at.into();
        }
        Some(item)
    }
    pub(crate) fn file(&self) -> Value {
        let mut drafts = Vec::new();
        let mut cleared = Vec::new();
        for key in self.entries.keys() {
            let Some(mut item) = self.save(key) else {
                continue;
            };
            if item["cleared"] == true {
                if now().saturating_sub(at(&item)) <= RETENTION_MS {
                    item.as_object_mut().unwrap().remove("cleared");
                    cleared.push(item);
                }
            } else {
                drafts.push(item);
            }
        }
        drafts.sort_by_key(|d| std::cmp::Reverse(at(d)));
        cleared.sort_by_key(|d| std::cmp::Reverse(at(d)));
        let mut file = json!({"version":1});
        file["drafts"] = Value::Array(drafts);
        if !cleared.is_empty() {
            file["cleared"] = Value::Array(cleared);
        }
        file
    }
    pub(crate) fn restore(&mut self, file: &Value) -> Result<()> {
        if file["version"] != 1 || !file["drafts"].is_array() {
            return Err(Error::Storage);
        }
        for key in ["drafts", "cleared"] {
            for item in wire::array(&file[key]) {
                if key == "drafts"
                    && let Some(legacy) = legacy_scratch(item)
                {
                    self.restore_entry(&legacy, false);
                    self.unsaved.insert(legacy["key"].as_str().unwrap().into());
                    continue;
                }
                self.restore_entry(item, key == "cleared");
            }
        }
        Ok(())
    }
    pub(crate) fn restore_entry(&mut self, raw: &Value, cleared: bool) {
        let Some(item) = parse(raw, cleared) else {
            return;
        };
        let key = item["key"].as_str().unwrap().to_owned();
        let stamp = at(&item);
        if (cleared && now().saturating_sub(stamp) > RETENTION_MS)
            || self.entries.get(&key).is_some_and(|old| at(old) >= stamp)
        {
            return;
        }
        if let Some(known) = raw["shared"].as_u64().filter(|n| *n <= stamp) {
            self.agreed.insert(
                key.clone(),
                Version {
                    at: known,
                    text: (known == stamp).then(|| text(&item).into()),
                },
            );
            if known == stamp {
                self.changed.remove(&key);
            } else {
                self.changed.insert(key.clone());
            }
        } else {
            self.changed.insert(key.clone());
        }
        self.entries.insert(key, item);
    }

    fn take(&mut self, answer: Answer, whole: bool) -> Result<()> {
        verify_id(&answer.store.id)?;
        let mut held = BTreeMap::new();
        for raw in answer.drafts {
            if let Some(item) = parse(&raw, raw["cleared"] == true) {
                if whole {
                    held.insert(item["key"].as_str().unwrap().to_owned(), at(&item));
                }
                self.take_entry(item)?;
            }
        }
        if whole {
            for (key, item) in &self.entries {
                if held.get(key).is_none_or(|stamp| *stamp < at(item)) {
                    self.changed.insert(key.clone());
                }
            }
        }
        self.store = Some(answer.store);
        Ok(())
    }

    fn take_entry(&mut self, item: Value) -> Result<()> {
        let key = item["key"].as_str().unwrap().to_owned();
        let stamp = at(&item);
        let old = self.agreed.get(&key);
        if old.is_some_and(|v| v.at >= stamp) {
            // A rollback or new store can require publishing a version
            // already acknowledged by the previous store. Retire that
            // exact echo even after a lost response. A new local edit,
            // a conflicting timestamp, or an older value stays pending.
            if old.is_some_and(|v| v.at == stamp) && self.entries.get(&key) == Some(&item) {
                self.changed.remove(&key);
                self.sent.remove(&key);
            }
            return Ok(());
        }
        let theirs = text(&item);
        let local = self.entries.get(&key);
        let mine = local.map(text).unwrap_or_default();
        let own = self.sent.get(&key).is_some_and(|versions| {
            versions
                .iter()
                .any(|v| v.at == stamp && v.text.as_deref() == Some(theirs))
        });
        let before = old.map_or(Some(""), |v| v.text.as_deref());
        let together = if own {
            String::new()
        } else {
            merge_drafts(before, theirs, mine)
        };
        let next = if own || together == theirs {
            None
        } else {
            let details = if !mine.is_empty() {
                local.unwrap()
            } else {
                &item
            };
            Some(entry(
                &key,
                &together,
                next_stamp(stamp.max(local.map(at).unwrap_or(0)))?,
                details,
            ))
        };
        self.agreed.insert(
            key.clone(),
            Version {
                at: stamp,
                text: Some(theirs.into()),
            },
        );
        if let Some(versions) = self.sent.get_mut(&key) {
            versions.retain(|v| v.at > stamp);
        }
        self.unsaved.insert(key.clone());
        // Deliver our own receipt too. Native editors persist the shared timestamp in
        // their own draft file. Without this an acknowledged clear can be replayed.
        self.taken.insert(key.clone());
        if own {
            if local.is_some_and(|v| at(v) > stamp) {
                self.changed.insert(key);
            } else {
                self.changed.remove(&key);
            }
            return Ok(());
        }
        if let Some(next) = next {
            self.entries.insert(key.clone(), next);
            self.changed.insert(key);
        } else {
            self.changed.remove(&key);
            self.entries.insert(key, item);
        }
        Ok(())
    }

    pub(crate) async fn exchange(
        &mut self,
        relay: &Relay,
        found: Option<&DraftStore>,
    ) -> Result<()> {
        let Some(found) = found else { return Ok(()) };
        let mut whole = self.store.as_ref().is_none_or(|s| s.id != found.id);
        if whole || self.store.as_ref() != Some(found) {
            let since = if whole {
                0
            } else {
                self.store.as_ref().unwrap().revision
            };
            let read = async |since: u64| {
                relay
                    .post::<Answer, _>("v1/drafts/read", &json!({"since":since}))
                    .await
            };
            let mut answer = read(since).await?;
            if !whole && (answer.store.id != found.id || answer.store.revision < since) {
                whole = true;
                answer = read(0).await?;
            }
            self.take(answer, whole)?;
        }
        if self.changed.is_empty() {
            return Ok(());
        }
        let read = self.store.clone().unwrap();
        let mut drafts = Vec::new();
        for key in &self.changed {
            let Some(mut item) = self.entries.get(key).cloned() else {
                continue;
            };
            let sent = self.sent.entry(key.clone()).or_default();
            if sent.last().is_none_or(|v| v.at != at(&item)) {
                sent.push(Version {
                    at: at(&item),
                    text: Some(text(&item).into()),
                });
            }
            if let Some(old) = self.agreed.get(key) {
                item["base"] = old.at.into();
            }
            drafts.push(item);
        }
        let mut body = json!({"since":read.revision});
        body["drafts"] = Value::Array(drafts);
        // If delivery is ambiguous read the whole store before another write. An echoed entry
        // with our stamp but someone else's text is a genuine concurrent edit.
        self.store = None;
        let answer: Answer = relay.post("v1/drafts/write", &body).await?;
        let switched = answer.store.id != read.id;
        let returned: HashSet<_> = answer
            .drafts
            .iter()
            .filter_map(|v| v["key"].as_str())
            .collect();
        if self.changed.iter().any(|k| !returned.contains(k.as_str())) {
            return Err(Error::InvalidResponse);
        }
        self.take(answer, false)?;
        if switched {
            self.store = None;
        }
        Ok(())
    }
    /// Replay the edit against the last durable cache, before any UI can
    /// display the old text. An older departure cannot undo a newer clear.
    #[cfg(any(test, target_family = "wasm"))]
    pub(crate) fn resume_pending(&mut self, raw: Value) -> Result<()> {
        let Some(row) = parse(&raw, raw["cleared"] == true) else {
            return Ok(());
        };
        let key = row["key"].as_str().ok_or(Error::Storage)?;
        let mut body = text(&row).to_owned();
        if let Some(previous) = self.entries.get(key) {
            let prior = at(previous);
            if prior > at(&row) || *previous == row {
                return Ok(());
            }
            // Equal millisecond clocks in two tabs do not imply equal edits.
            // Old journals and server bases have only a timestamp. Prefer
            // an exact local receipt over that fallback whenever available.
            let digest = [("before", "beforeHash"), ("submitted", "submittedHash")]
                .into_iter()
                .filter(|(field, _)| raw[*field] == prior)
                .find_map(|(_, hash)| raw[hash].as_str());
            let known = match digest {
                Some(hash) => hash == crate::content_hash(text(previous).as_bytes()),
                None => ["before", "submitted", "shared"]
                    .iter()
                    .any(|field| raw[*field] == prior),
            };
            if known {
                // A local save may have reached the relay as the old page
                // exited. Its exact echo is not an independent remote edit.
                if self.changed.contains(key) {
                    self.sent.entry(key.into()).or_default().push(Version {
                        at: prior,
                        text: Some(text(previous).to_owned()),
                    });
                }
            } else {
                // A writer committed something this tab never saw. Keep both
                // edits and never clear the other tab's independent work.
                body = merge_drafts(None, text(previous), &body);
                if body == text(previous) {
                    return Ok(());
                }
            }
        }
        self.edit(key, &body, &row, Some(at(&row)))
    }
    #[cfg(any(test, target_family = "wasm"))]
    pub(crate) fn other_tab(&mut self, mut other: Self) -> Result<()> {
        for (key, theirs) in other.entries {
            let mine = self.entries.get(&key);
            let latest = other.agreed.remove(&key);
            let last = self.agreed.get(&key);
            let changed = self.changed.contains(&key);
            let both = changed && other.changed.contains(&key);
            let newer = mine.is_none_or(|v| at(&theirs) > at(v));
            let acknowledged = latest.as_ref().is_some_and(|v| v.at == at(&theirs));
            if !self.unsaved.contains(&key) {
                // Another tab committed a newer cache transaction. A saved
                // but unacknowledged draft in this tab is not another writer.
                // Follow the durable clear or edit instead of resurrecting it.
                if mine != Some(&theirs) {
                    if !text(&theirs).is_empty() {
                        self.unseen
                            .entry(key.clone())
                            .or_insert_with(|| mine.map(text).unwrap_or_default().to_owned());
                    }
                    self.taken.insert(key.clone());
                    self.entries.insert(key.clone(), theirs);
                } else if changed && acknowledged {
                    self.taken.insert(key.clone());
                }
                if other.changed.contains(&key) {
                    self.changed.insert(key.clone());
                } else {
                    self.changed.remove(&key);
                }
            } else if both
                && let Some(mine) = mine
                && text(mine) != text(&theirs)
            {
                let before = self
                    .before_edit
                    .get(&key)
                    .map(String::as_str)
                    .or_else(|| last.and_then(|v| v.text.as_deref()));
                let body = merge_drafts(before, text(&theirs), text(mine));
                let at = next_stamp(at(mine).max(at(&theirs)))?;
                let next = entry(&key, &body, at, mine);
                if body != text(mine) {
                    self.unseen
                        .entry(key.clone())
                        .or_insert_with(|| text(mine).to_owned());
                }
                self.before_edit
                    .insert(key.clone(), text(&theirs).to_owned());
                self.entries.insert(key.clone(), next);
                self.unsaved.insert(key.clone());
                self.taken.insert(key.clone());
            } else if changed && acknowledged && mine != Some(&theirs) {
                self.take_entry(theirs)?;
                continue;
            } else if newer || (mine == Some(&theirs) && acknowledged) {
                if newer {
                    self.taken.insert(key.clone());
                    self.entries.insert(key.clone(), theirs);
                }
                if acknowledged {
                    self.changed.remove(&key);
                } else {
                    self.changed.insert(key.clone());
                }
            }
            if let Some(latest) = latest
                && last.is_none_or(|v| v.at < latest.at)
            {
                self.agreed.insert(key, latest);
            }
        }
        Ok(())
    }

    pub(crate) fn drain(&mut self) -> Vec<Value> {
        #[cfg(any(test, target_family = "wasm"))]
        self.unseen.clear();
        std::mem::take(&mut self.taken)
            .iter()
            .filter_map(|k| self.save(k))
            .collect()
    }
}

fn legacy_scratch(raw: &Value) -> Option<Value> {
    let (kind, place) = raw["key"].as_str()?.split_once(':')?;
    let mut item = raw.clone();
    let mut scratch = json!({"createdAt":at(raw)});
    match kind {
        "computer" => scratch["computerId"] = place.into(),
        "folder" => {
            let mut parts = place.splitn(4, '/');
            let computer = parts.next()?;
            let execution = parts.next()?;
            let environment = parts.next()?;
            let path = parts.next()?;
            let mut location =
                json!({"computerId":computer,"environmentId":environment,"path":path});
            if execution != environment {
                location["executionEnvironmentId"] = execution.into();
            }
            wire::location(&mut location).ok()?;
            scratch["computerId"] = computer.into();
            scratch["location"] = location;
        }
        _ => return None,
    }
    item["key"] = format!("scratch:{}", Uuid::new_v4()).into();
    item["scratch"] = scratch;
    Some(item)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn departure_recovers_a_clear_without_leaking_extra_fields_or_losing_a_receipt() {
        let key = format!("scratch:{}", Uuid::new_v4());
        let time = now();
        let mut drafts = Drafts::default();
        let old = entry(&key, "Old", time, &Value::Null);
        drafts.restore_entry(&old, false);
        let row = pending(
            &json!({"key":key,"text":"","updatedAt":time+1, "submitted":time,
            "images":["not persisted"], "unknown":"private", "before":time+2}),
        )
        .unwrap();
        assert_eq!(
            row,
            json!({"key":key,"cleared":true,"updatedAt":time+1,"submitted":time})
        );
        drafts.resume_pending(row.clone()).unwrap();
        assert!(!drafts.has(&key));
        assert!(drafts.changed.contains(&key));
        assert_eq!(
            drafts.save(&key).unwrap(),
            entry(&key, "", time + 1, &Value::Null)
        );
        drafts.take_entry(old).unwrap();
        assert!(!drafts.has(&key));
        assert_eq!(drafts.save(&key).unwrap()["shared"], time);
        drafts.committed();
        drafts.resume_pending(row).unwrap();
        assert!(drafts.unsaved.is_empty());
        drafts
            .take_entry(entry(&key, "", time + 1, &Value::Null))
            .unwrap();
        assert!(!drafts.changed.contains(&key));
    }
    #[test]
    fn departure_replaces_a_known_base_and_protects_independent_edits_and_clears() {
        let key = format!("chat:{}", Uuid::new_v4());
        let time = now();
        let leaving = |body: &str, before| {
            pending(&json!({"key":key,"text":body,"updatedAt":time+5,
            "before":before,"shared":time}))
            .unwrap()
        };
        let mut drafts = Drafts::default();
        drafts
            .take_entry(entry(&key, "Other", time + 2, &Value::Null))
            .unwrap();
        drafts.committed();
        drafts.resume_pending(leaving("", time)).unwrap();
        assert_eq!(drafts.entries[&key]["text"], "Other");
        assert!(drafts.unsaved.is_empty());
        drafts.resume_pending(leaving("Mine", time)).unwrap();
        assert_eq!(drafts.entries[&key]["text"], "Other\n\nMine");
        assert_eq!(drafts.save(&key).unwrap()["shared"], time + 2);
        let mut known = Drafts::default();
        known
            .take_entry(entry(&key, "Earlier", time + 3, &Value::Null))
            .unwrap();
        known
            .resume_pending(leaving("Replacement", time + 3))
            .unwrap();
        assert_eq!(known.entries[&key]["text"], "Replacement");
        known.edit(&key, "", &Value::Null, Some(time + 6)).unwrap();
        known.committed();
        known
            .resume_pending(leaving("Stale tab", time + 3))
            .unwrap();
        assert!(!known.has(&key));
        assert!(known.unsaved.is_empty());
        assert!(pending(&json!({"key":"foreign","text":"any","updatedAt":1})).is_none());
    }
    #[test]
    fn a_republished_echo_cannot_retire_a_different_pending_edit() {
        let key = format!("chat:{}", Uuid::new_v4());
        let mut drafts = Drafts::default();
        let known = entry(&key, "Sent", now(), &Value::Null);
        drafts.take_entry(known.clone()).unwrap();
        drafts.committed();
        drafts.changed.insert(key.clone());
        let other = entry(&key, "Concurrent", at(&known), &Value::Null);
        drafts.take_entry(other).unwrap();
        assert!(drafts.changed.contains(&key));
        drafts.put(&key, "Replacement", &Value::Null).unwrap();
        drafts.take_entry(known).unwrap();
        assert!(drafts.changed.contains(&key));
        assert_eq!(drafts.entries[&key]["text"], "Replacement");
    }
    #[test]
    fn an_untouched_pending_draft_follows_a_saved_clear() {
        let key = format!("chat:{}", Uuid::new_v4());
        let mut prior = Drafts::default();
        prior.put(&key, "Pending draft", &Value::Null).unwrap();
        prior.committed();
        let mut cleared = Drafts::default();
        cleared.restore(&prior.file()).unwrap();
        cleared.put(&key, "", &Value::Null).unwrap();
        cleared.committed();
        prior.other_tab(cleared).unwrap();
        assert!(!prior.has(&key));
        let change = prior.drain();
        assert_eq!(change[0]["cleared"], true);
        assert!(prior.changed.contains(&key));
        assert!(!prior.unsaved.contains(&key));
    }
    #[test]
    fn an_earlier_local_text_is_not_a_second_edit() {
        let key = format!("chat:{}", Uuid::new_v4());
        let mut first = Drafts::default();
        first.put(&key, "Earlier title", &Value::Null).unwrap();
        first.committed();
        let mut other = Drafts::default();
        other.restore(&first.file()).unwrap();
        first.put(&key, "New", &Value::Null).unwrap();
        first.put(&key, "Replacement", &Value::Null).unwrap();
        first.other_tab(other).unwrap();
        assert_eq!(first.save(&key).unwrap()["text"], "Replacement");
        first.committed();
        assert!(first.before_edit.is_empty());
        let mut other = Drafts::default();
        other.restore(&first.file()).unwrap();
        first.put(&key, "First independent", &Value::Null).unwrap();
        other.put(&key, "Second independent", &Value::Null).unwrap();
        other.committed();
        first.other_tab(other).unwrap();
        assert_eq!(
            first.drain()[0]["text"],
            "Second independent\n\nFirst independent"
        );
    }
    #[test]
    fn failed_reconciled_save_preserves_the_other_tab_until_the_ui_receives_it() {
        let key = format!("chat:{}", Uuid::new_v4());
        let mut local = Drafts::default();
        let mut other = Drafts::default();
        local.put(&key, "Editing", &Value::Null).unwrap();
        other.put(&key, "Other tab", &Value::Null).unwrap();
        local.other_tab(other).unwrap();
        // Storage failed, so no changes were drained to the editor yet.
        local.put(&key, "Typing", &Value::Null).unwrap();
        local.put(&key, "Still editing", &Value::Null).unwrap();
        assert_eq!(local.drain()[0]["text"], "Other tab\n\nStill editing");
        local.put(&key, "Replacement", &Value::Null).unwrap();
        assert_eq!(local.save(&key).unwrap()["text"], "Replacement");
    }
    #[test]
    fn composing_on_two_devices_retains_both_edits_and_keeps_the_order() {
        for (before, theirs, mine, expected) in [
            (Some("a"), "one", "two", "one\n\ntwo"),
            (Some("a"), "one\n\na", "two", "one\n\ntwo"),
            (Some("a"), "", "two\n\na", "two"),
            (Some("a"), "", "a", ""),
            (Some("a"), "a", "b", "b"),
            (None, "first\n\nlast", "last", "first\n\nlast"),
        ] {
            assert_eq!(merge_drafts(before, theirs, mine), expected);
        }
    }
    #[test]
    fn saves_only_live_mentions_and_the_scratch_location() {
        let id = Uuid::new_v4().to_string();
        let key = format!("scratch:{id}");
        let mut drafts = Drafts::default();
        drafts.put(&key,"$calc. @file",&json!({
            "images":[{}],"profile":{},"mentionScope":"scope","staleMentions":["@gone","@file"],
            "mentions":[{"kind":"app","name":"Calc","path":"app://calc","token":"$calc","extra":[]},
                {"kind":"file","name":"old","path":"/a","token":"@old"}],
            "scratch":{"computerId":id,"createdAt":0,"settings":{"profile":{}},"other":[]}
        })).unwrap();
        let file = drafts.file();
        let item = &file["drafts"][0];
        assert!(item.get("images").is_none() && item.get("profile").is_none());
        assert_eq!(
            item["mentions"],
            json!([{"kind":"app","name":"Calc","path":"app://calc","token":"$calc"}])
        );
        assert_eq!(item["staleMentions"], json!(["@file"]));
        assert_eq!(item["scratch"], json!({"computerId":id,"createdAt":0}));
        let mut other = Drafts::default();
        other.restore(&file).unwrap();
        assert_eq!(other.file(), file);
        other.put(&key, "", &Value::Null).unwrap();
        assert!(other.iter().next().is_none());
        assert_eq!(other.file()["cleared"][0]["key"], key);
    }
    #[test]
    fn legacy_folder_scratch_preserves_paths_and_computers() {
        let [computer, execution, environment] =
            std::array::from_fn(|_| Uuid::new_v4().to_string());
        let mut d = Drafts::default();
        d.restore(&json!({"version":1,"drafts":[{"key":format!("folder:{computer}/{execution}/{environment}//a/b"),"text":"text","updatedAt":12}]})).unwrap();
        let item = d.iter().next().unwrap();
        assert!(item["key"].as_str().unwrap().starts_with("scratch:"));
        assert_eq!(
            item["scratch"]["location"]["executionEnvironmentId"],
            execution
        );
        assert_eq!(item["scratch"]["location"]["path"], "/a/b");
    }
}
