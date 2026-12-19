//! An authenticated page can have a cache write in flight while the
//! reader changes the draft again. Keep both possible local versions
//! until the editor receives the corresponding authoritative entry.
use super::*;

/// Only the timestamp and a content digest survive the save. Both stay
/// in the local journal. Never send receipts to the server.
#[derive(Default)]
pub struct DraftReceipts {
    revision: Option<u64>,
    committed: BTreeMap<String, (u64, String)>,
    writing: BTreeMap<String, (u64, String)>,
}
impl DraftReceipts {
    pub fn version(stamp: u64, body: &str) -> (u64, String) {
        (stamp, crate::content_hash(body.as_bytes()))
    }

    pub fn submitted(&mut self, revision: u64, key: String, version: (u64, String)) {
        if self.revision != Some(revision) {
            self.revision = Some(revision);
            self.writing.clear();
        }
        self.writing.insert(key, version);
    }

    pub fn completed(&mut self, revision: u64, saved: bool) {
        if self.revision != Some(revision) {
            return;
        }
        self.revision = None;
        if saved {
            self.committed.extend(std::mem::take(&mut self.writing));
        } else {
            self.writing.clear();
        }
    }

    pub fn received(&mut self, key: &str) {
        self.committed.remove(key);
        self.writing.remove(key);
    }

    /// The last committed item
    /// may be newer than the server base but older than a pending write.
    pub fn departure(&self, mut row: Value, before: Option<u64>) -> Value {
        if let Some(key) = row["key"].as_str() {
            let saved = self
                .committed
                .get(key)
                .filter(|(at, _)| Some(*at) >= before);
            let sent = self.writing.get(key);
            row["before"] = json!(saved.map(|v| v.0).or(before));
            if let Some((_, hash)) = saved {
                row["beforeHash"] = json!(hash);
            }
            if let Some((at, hash)) = sent {
                row["submitted"] = json!(at);
                row["submittedHash"] = json!(hash);
            }
        }
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reload(key: &str, text: &str, at: u64, row: Value) -> Drafts {
        let mut cached = Drafts::default();
        let mut old = entry(key, text, at, &Value::Null);
        old["shared"] = at.into();
        cached.restore_entry(&old, false);
        cached.resume_pending(pending(&row).unwrap()).unwrap();
        cached
    }

    #[test]
    fn a_clear_supersedes_both_the_last_cache_commit_and_the_replacement_in_flight() {
        let t = now();
        let key = format!("scratch:{}", Uuid::new_v4());
        let mut log = DraftReceipts::default();
        // The same order as an edit delivered just before a delayed relay receipt:
        // cache A, submit B, clear in the next key event, reload before B commits.
        log.submitted(5, key.clone(), DraftReceipts::version(t, "A"));
        log.completed(5, true);
        log.submitted(6, key.clone(), DraftReceipts::version(t + 1, "B"));
        let row = log.departure(json!({"key":key,"text":"","updatedAt":t+2}), Some(0));
        for (at, body) in [(t, "A"), (t + 1, "B")] {
            let cached = reload(&key, body, at, row.clone());
            assert!(
                !cached.has(&key),
                "Clearing after a replacement must not restore {body}"
            );
            assert_eq!(cached.save(&key).unwrap()["shared"], at);
            assert_eq!(cached.save(&key).unwrap()["updatedAt"], t + 2);
        }
        // An independent tab's intervening or newer entry still wins.
        for at in [t - 1, t + 3] {
            assert!(reload(&key, "Sibling", at, row.clone()).has(&key));
        }
    }

    #[test]
    fn a_receipt_only_retires_its_own_draft_in_a_batch() {
        let t = now();
        let first = format!("chat:{}", Uuid::new_v4());
        let second = format!("scratch:{}", Uuid::new_v4());
        let clear = |log: &DraftReceipts, key: &str| {
            log.departure(json!({"key":key,"text":"","updatedAt":t+3}), Some(0))
        };
        let mut page = DraftReceipts::default();
        for (rev, stamp) in [(1, t), (2, t + 1)] {
            for key in [&first, &second] {
                let body = if key == &first { "A" } else { "B" };
                page.submitted(rev, key.clone(), DraftReceipts::version(stamp, body));
            }
            if rev == 1 {
                page.completed(rev, true);
            }
        }
        let new_page = DraftReceipts::default();
        page.received(&first);
        for stamp in [t, t + 1] {
            assert!(reload(&first, "A", stamp, clear(&page, &first)).has(&first));
            assert!(!reload(&second, "B", stamp, clear(&page, &second)).has(&second));
            assert!(reload(&second, "B", stamp, clear(&new_page, &second)).has(&second));
        }
        page.completed(2, true);
        assert!(reload(&first, "A", t + 1, clear(&page, &first)).has(&first));
        assert!(!reload(&second, "B", t + 1, clear(&page, &second)).has(&second));
    }

    #[test]
    fn independent_edits_do_not_share_millisecond_receipts() {
        let t = now();
        let key = format!("chat:{}", Uuid::new_v4());
        let mut log = DraftReceipts::default();
        log.submitted(5, key.clone(), DraftReceipts::version(t, "A"));
        log.completed(5, true);
        log.submitted(6, key.clone(), DraftReceipts::version(t + 1, "B"));
        let clear = log.departure(json!({"key":key,"text":"","updatedAt":t+2}), Some(0));
        let edited = log.departure(
            json!({"key":key,"text":"My last edit","updatedAt":t+3}),
            Some(0),
        );
        // A second tab happened to commit a distinct edit with one of the
        // timestamps held by the departing page. Preserve that edit on clear
        // and recover both texts if the departure was another edit.
        for stamp in [t, t + 1] {
            let other = reload(&key, "Sibling", stamp, clear.clone());
            assert_eq!(other.entries[&key]["text"], "Sibling");
            let both = reload(&key, "Sibling", stamp, edited.clone());
            assert_eq!(both.entries[&key]["text"], "Sibling\n\nMy last edit");
        }
    }

    #[test]
    fn failed_stale_and_unrelated_saves_never_promote_a_version() {
        let t = now();
        let key = format!("chat:{}", Uuid::new_v4());
        let other = format!("scratch:{}", Uuid::new_v4());
        let clear = |log: &DraftReceipts, key: &str| {
            log.departure(json!({"key":key,"text":"","updatedAt":t+3}), Some(0))
        };
        let mut log = DraftReceipts::default();
        log.submitted(1, key.clone(), DraftReceipts::version(t, "A"));
        log.completed(1, true);
        log.submitted(2, key.clone(), DraftReceipts::version(t + 1, "B"));
        log.completed(1, true);
        log.completed(2, false);
        log.submitted(3, key.clone(), DraftReceipts::version(t + 2, "C"));
        log.completed(2, true);
        assert!(!reload(&key, "A", t, clear(&log, &key)).has(&key));
        assert!(reload(&key, "Sibling", t + 1, clear(&log, &key)).has(&key));
        assert!(reload(&other, "Other", t, clear(&log, &other)).has(&other));
        log.received(&key);
        log.completed(3, true);
        assert!(reload(&key, "Dismissed", t + 2, clear(&log, &key)).has(&key));
        assert!(reload(&key, "Obsolete", t, clear(&DraftReceipts::default(), &key)).has(&key));
    }
}
