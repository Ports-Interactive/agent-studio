//! One workspace's transient cache. A local size scan never starts the CLI
//! or fills the full inventory used by slash commands and source pickers.
use super::{Key, Snapshot, Warning, instruction_warnings};
use serde_json::Value;
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

const SLOTS: usize = 32;
const CHECK_INTERVAL: u64 = 120_000;

pub(super) fn ticket() -> u64 {
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed) as u64
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Read {
    Inventory,
    Sizes,
}
impl Read {
    pub fn method(self) -> &'static str {
        match self {
            Self::Inventory => "read_context",
            Self::Sizes => "read_instruction_files",
        }
    }
}

struct Kept {
    key: Key,
    data: Arc<Snapshot>,
    stamp: u64,
    ticket: u64,
}

#[derive(Default)]
struct Recent(VecDeque<Kept>);
impl Recent {
    fn find(&self, key: &Key) -> Option<&Kept> {
        self.0.iter().find(|s| &s.key == key)
    }
    fn touch(&mut self, key: &Key) {
        if let Some(index) = self.0.iter().position(|s| &s.key == key)
            && let Some(row) = self.0.remove(index)
        {
            self.0.push_back(row)
        }
    }
    fn save(&mut self, entry: Kept) {
        if self
            .find(&entry.key)
            .is_some_and(|old| old.ticket > entry.ticket)
        {
            return;
        }
        self.0.retain(|s| s.key != entry.key);
        self.0.push_back(entry);
        if self.0.len() > SLOTS {
            self.0.pop_front();
        }
    }
}

#[derive(Default)]
pub(super) struct Inventory {
    snapshots: Recent,
    checks: Recent,
    pending: HashMap<u64, (Key, Read)>,
}

impl Inventory {
    pub fn peek(&self, key: &Key) -> Option<&Arc<Snapshot>> {
        self.snapshots.find(key).map(|entry| &entry.data)
    }
    pub fn touch(&mut self, key: &Key) {
        self.snapshots.touch(key);
        self.checks.touch(key);
    }
    pub fn warnings(&self, key: &Key, window: Option<u64>) -> Vec<Warning> {
        self.checks.find(key).map_or_else(Vec::new, |entry| {
            instruction_warnings(&entry.data, key.place(), window)
        })
    }
    pub fn busy(&self, key: &Key) -> bool {
        self.pending
            .values()
            .any(|(k, which)| k == key && *which == Read::Inventory)
    }
    pub fn request(&mut self, key: &Key, which: Read, now: u64) -> Option<u64> {
        if self.busy(key) {
            return None;
        }
        if which == Read::Sizes
            && (self.pending.values().any(|(k, _)| k == key)
                || self
                    .checks
                    .find(key)
                    .is_some_and(|e| now.saturating_sub(e.stamp) < CHECK_INTERVAL))
        {
            return None;
        }
        let id = ticket();
        self.pending.insert(id, (key.clone(), which));
        Some(id)
    }
    pub fn expects(&self, id: u64) -> bool {
        self.pending.contains_key(&id)
    }
    /// Return errors only for a full manual inspection. A failed background
    /// size scan cannot replace an earlier report or pop an unrelated alert.
    pub fn finish(
        &mut self,
        id: u64,
        response: Result<Value, String>,
        now: u64,
    ) -> Option<(Key, Read, Option<String>)> {
        let (key, which) = self.pending.remove(&id)?;
        let result = response.and_then(|value| {
            if which == Read::Sizes && value.is_null() {
                return Ok(None);
            }
            let scan: Snapshot =
                serde_json::from_value(value).map_err(|_| "Unsupported inventory response.")?;
            if scan.provider != key.provider || scan.model != key.model {
                return Err("The inventory belongs to a different selection.".into());
            }
            Ok(Some(Arc::new(scan)))
        });
        let mut error = None;
        match result {
            Ok(Some(data)) => {
                let keep = || Kept {
                    key: key.clone(),
                    data: data.clone(),
                    stamp: now,
                    ticket: id,
                };
                if which == Read::Inventory {
                    self.snapshots.save(keep())
                }
                self.checks.save(keep());
            }
            Err(reason) if which == Read::Inventory => error = Some(reason),
            _ => {}
        }
        Some((key, which, error))
    }
    pub fn clear(&mut self) {
        *self = Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contexts::Selection;
    use serde_json::json;
    fn key(id: usize) -> Key {
        let mut k = Selection::default().key();
        k.conversation_id = Some(format!("chat-{id}"));
        k
    }
    fn data(n: u64) -> Result<Value, String> {
        Ok(
            json!({"provider":"codex","model":"","checkedAt":n,"execution":"host","folder":"dir","profile":"separate","entries":[
                {"kind":"instructions","scope":"Project","status":"reported","name":"instructions","path":"config","bytes":n}
            ]}),
        )
    }
    #[test]
    fn coalesced_scans_keep_their_captured_selection_and_last_success() {
        let (a, b) = (key(1), key(2));
        let mut cache = Inventory::default();
        let first = cache.request(&a, Read::Inventory, 0).unwrap();
        assert_eq!(cache.request(&a, Read::Inventory, 5), None);
        assert_eq!(cache.request(&a, Read::Sizes, 5), None);
        let other = cache.request(&b, Read::Inventory, 1).unwrap();
        cache.finish(other, data(200), 12);
        cache.finish(first, data(100), 15);
        assert_eq!(cache.peek(&b).unwrap().checked_at, 200);
        let retry = cache.request(&a, Read::Inventory, 18).unwrap();
        assert_eq!(cache.peek(&a).unwrap().checked_at, 100);
        assert_eq!(
            cache
                .finish(retry, Err("offline".into()), 19)
                .unwrap()
                .2
                .as_deref(),
            Some("offline")
        );
        assert_eq!(cache.peek(&a).unwrap().checked_at, 100);
        let bad = cache.request(&a, Read::Inventory, 20).unwrap();
        let mut wrong = data(1000).unwrap();
        wrong["provider"] = json!("claude");
        assert!(cache.finish(bad, Ok(wrong), 24).unwrap().2.is_some());
        assert_eq!(cache.peek(&a).unwrap().checked_at, 100);
    }
    #[test]
    fn shared_sources_clear_both_caches_and_ignore_late_completions() {
        let k = key(1);
        let mut c = Inventory::default();
        let first = c.request(&k, Read::Inventory, 0).unwrap();
        c.clear();
        let second = c.request(&k, Read::Inventory, 0).unwrap();
        assert!(c.finish(first, data(50000), 5).is_none());
        assert!(c.peek(&k).is_none() && c.busy(&k));
        c.finish(second, data(40000), 10);
        assert_eq!(c.warnings(&k, None).len(), 1);
        c.clear();
        assert!(c.warnings(&k, None).is_empty() && c.peek(&k).is_none());
    }
    #[test]
    fn check_interval_is_per_key_and_old_light_scan_cannot_replace_new_inspection() {
        let mut c = Inventory::default();
        let k = key(1);
        let old = c.request(&k, Read::Sizes, 0).unwrap();
        let latest = c.request(&k, Read::Inventory, 2).unwrap();
        c.finish(latest, data(50000), 8);
        c.finish(old, data(200), 12);
        assert_eq!(c.warnings(&k, None).len(), 1);
        assert!(c.request(&k, Read::Sizes, 120_007).is_none());
        let new = c.request(&k, Read::Sizes, 120_008).unwrap();
        c.finish(new, data(600), 120_010);
        assert_eq!(c.peek(&k).unwrap().checked_at, 50000);
        assert!(c.warnings(&k, None).is_empty());
        let empty = c.request(&key(2), Read::Sizes, 0).unwrap();
        c.finish(empty, Ok(Value::Null), 0);
        assert!(c.peek(&key(2)).is_none());
    }
    #[test]
    fn lru_policy_bounds_cached_selections_without_limiting_sources() {
        let mut c = Inventory::default();
        for i in 0..=SLOTS {
            if i == SLOTS {
                c.touch(&key(0));
            }
            let q = c.request(&key(i), Read::Inventory, 0).unwrap();
            let mut v = data(44_000).unwrap();
            if i == 0 {
                v["entries"] = Value::Array(vec![v["entries"][0].clone(); 1025]);
            }
            c.finish(q, Ok(v), 0);
        }
        assert_eq!(c.peek(&key(0)).unwrap().entries.len(), 1025);
        assert_eq!(c.warnings(&key(0), None).len(), 1025);
        assert!(c.peek(&key(1)).is_none());
        assert!(c.peek(&key(SLOTS)).is_some());
    }
}
