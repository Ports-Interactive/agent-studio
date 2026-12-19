//! A connection id can survive a change of login on another computer. A
//! request belongs to the exact login it started with, even when the new
//! login is the same provider and uses the same model.
use super::{AccountRevision, HashMap, Poll, Provider, Usage, Value};
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Ownership {
    // Model key -> request ticket. Retired tickets still resolve their own
    // callers, but no subsequent call can join a retired request.
    active: HashMap<String, String>,
    invalidated: HashSet<String>,
    cold: HashSet<String>,
    previous: HashMap<String, Vec<AccountRevision>>,
}

impl Usage {
    pub(super) fn checking(&self, key: &str) -> bool {
        self.ownership.active.contains_key(key)
    }

    pub(super) fn current(&mut self, key: &str) -> Option<&mut Poll> {
        self.pending.get_mut(self.ownership.active.get(key)?)
    }

    pub(super) fn begin(&mut self, key: String, ticket: String, poll: Poll) {
        self.ownership.active.insert(key, ticket.clone());
        self.pending.insert(ticket, poll);
    }

    pub(super) fn finish(&mut self, key: &str, ticket: &str) -> Option<(Poll, bool)> {
        let poll = self.pending.remove(ticket)?;
        let current = self
            .ownership
            .active
            .get(key)
            .is_some_and(|active| active == ticket);
        if current {
            self.ownership.active.remove(key);
        }
        Some((poll, current))
    }

    #[cfg(not(target_family = "wasm"))]
    pub(in crate::workspace) fn host_lost(&mut self) {
        // The accounting cache, user decisions and drafts stay intact.
        // Draining callbacks can no longer act on the old transport.
        self.ownership.active.clear();
        self.clear_limit_reads();
    }

    pub(in crate::workspace) fn retire_login(&mut self, id: &str) {
        #[cfg(not(target_family = "wasm"))]
        self.retire_limit_reads(id);
        self.accounts.remove(id);
        self.ownership.active.retain(|_, ticket| {
            self.pending
                .get(ticket)
                .is_some_and(|poll| poll.connection != id)
        });
        if let Some(old) = self.readings.revision(id) {
            let previous = self.ownership.previous.entry(id.to_owned()).or_default();
            previous.retain(|v| v.epoch != old.epoch);
            previous.push(old.clone());
        }
        if self.cache.is_none() {
            self.ownership.cold.insert(id.to_owned());
        }
        self.ownership.invalidated.insert(id.to_owned());
        #[cfg(not(target_family = "wasm"))]
        self.updates.remove(id);
    }

    pub(super) fn retired_logins(&self) -> impl Iterator<Item = &String> {
        self.ownership.invalidated.iter()
    }

    /// The same presence snapshot can be repeated until its next heartbeat.
    /// An older peer can also continue the same epoch at a higher revision.
    pub(super) fn current_update(&self, id: &str, data: &Value) -> bool {
        let Some(recent) = self.ownership.previous.get(id) else {
            return true;
        };
        let Some(old) = recent.last() else {
            return true;
        };
        let at = data["snapshot"]["checkedAt"].as_u64().unwrap_or(0);
        if at < old.checked_at {
            return false;
        }
        if data["epoch"] != old.epoch {
            return !recent.iter().any(|v| data["epoch"] == v.epoch);
        }
        // Older hosts can change a login without rotating the epoch. Only
        // allow that continuation until the first different epoch appears.
        self.readings
            .revision(id)
            .is_none_or(|active| active.epoch == old.epoch)
            && data["revision"].as_u64().is_some_and(|v| v > old.revision)
    }

    pub(super) fn prune(&mut self, mut known: HashMap<String, Provider>, now: u64) -> (bool, bool) {
        // Keep the retired revision only while the relay can replay it.
        self.ownership.previous.retain(|_, recent| {
            recent.retain(|old| now.saturating_sub(old.checked_at.saturating_mul(1000)) <= 180_000);
            !recent.is_empty()
        });
        for id in self.ownership.invalidated.drain() {
            known.remove(&id);
        }
        self.errors.retain(|_, (id, _)| known.contains_key(id));
        #[cfg(not(target_family = "wasm"))]
        self.updates.retain(|id, _| known.contains_key(id));
        (
            self.readings.retain_connections(&known),
            self.shown.retain_connections(&known),
        )
    }

    pub(super) fn cache_owners(
        &mut self,
        mut known: HashMap<String, Provider>,
    ) -> HashMap<String, Provider> {
        for id in self.ownership.cold.drain() {
            known.remove(&id);
        }
        known
    }
}

#[cfg(test)]
mod tests {
    use super::{HashMap, Poll, Provider, Usage};
    use serde_json::{Value, json};
    use studio_domain::Settings;
    use studio_usage::{LimitSlot, UsageSnapshot, usage_key};

    const CHANGED: &str = "33333333-3333-4333-8333-333333333333";
    const STABLE: &str = "55555555-5555-4555-8555-555555555555";
    const EPOCH: &str = "77777777-7777-4777-8777-777777777777";

    fn known() -> HashMap<String, Provider> {
        [CHANGED, STABLE]
            .map(|id| (id.into(), Provider::Codex))
            .into_iter()
            .collect()
    }
    fn settings(id: &str) -> Settings {
        Settings {
            provider: Provider::Codex,
            connection_id: Some(id.into()),
            model: "synthetic".into(),
            ..Default::default()
        }
    }
    fn live(id: &str) -> Value {
        json!({"epoch":EPOCH, "connectionId":id,"revision":3,"accountChanged":0,
        "authMode":null,"planType":null,"creditsCheckedAt":null,"limitStatus":null,
        "snapshot":{"provider":"codex","checkedAt":42,"windows":[],"credits":null,"context":null,"detail":"previous"}})
    }

    fn poll(id: &str) -> Poll {
        Poll {
            connection: id.into(),
            host: "shared".into(),
            owner: "account".into(),
            force: false,
            callbacks: vec![],
            again: false,
            superseded: false,
            revision: None,
        }
    }

    #[test]
    fn a_retired_poll_never_consumes_the_new_request_or_its_answer() {
        let mut usage = Usage::default();
        let key = usage_key(&settings(CHANGED));
        let stable = usage_key(&settings(STABLE));
        for old_first in [false, true] {
            usage.begin(key.clone(), "old".into(), poll(CHANGED));
            usage.begin(stable.clone(), "other".into(), poll(STABLE));
            usage.retire_login(CHANGED);
            assert!(!usage.checking(&key));
            assert!(usage.checking(&stable));
            usage.begin(key.clone(), "new".into(), poll(CHANGED));
            let mut received = Vec::new();
            for ticket in if old_first {
                ["old", "new"]
            } else {
                ["new", "old"]
            } {
                let (poll, current) = usage.finish(&key, ticket).unwrap();
                if current {
                    received.push(ticket);
                    assert_eq!(poll.connection, CHANGED);
                }
                assert_eq!(usage.checking(&key), old_first && ticket == "old");
            }
            assert_eq!(received, ["new"]);
            assert!(usage.finish(&stable, "other").unwrap().1);
            assert!(usage.pending.is_empty());
        }
    }

    #[test]
    fn replacing_a_profile_discards_live_and_cached_reports_only_for_that_login() {
        let mut usage = Usage::default();
        for id in [CHANGED, STABLE] {
            let settings = settings(id);
            assert!(usage.readings.insert(
                &settings,
                UsageSnapshot {
                    provider: Provider::Codex,
                    checked_at: 41,
                    ..Default::default()
                }
            ));
            assert!(usage.readings.update(live(id)).unwrap());
            usage
                .shown
                .remember(Provider::Codex, id, &[LimitSlot::FiveHour], None);
            usage
                .errors
                .insert(usage_key(&settings), (id.into(), "previous".into()));
            #[cfg(not(target_family = "wasm"))]
            usage.updates.insert(id.into(), live(id));
        }
        assert_eq!(usage.prune(known(), 44_000), (false, false));
        assert!(usage.readings.get(&settings(CHANGED)).is_some());
        let before = usage.readings.get(&settings(STABLE)).unwrap();
        usage.retire_login(CHANGED);
        assert_eq!(usage.prune(known(), 45_000), (true, true));
        assert_eq!(usage.readings.get(&settings(CHANGED)), None);
        assert!(usage.readings.revision(CHANGED).is_none());
        assert_eq!(usage.readings.get(&settings(STABLE)), Some(before));
        assert_eq!(usage.readings.revision(STABLE).unwrap().revision, 3);
        let slots: Value = serde_json::from_str(&usage.shown.cache()).unwrap();
        assert!(slots[CHANGED].is_null() && slots[STABLE].is_object());
        assert!(usage.errors.contains_key(&usage_key(&settings(STABLE))));
        assert!(!usage.errors.contains_key(&usage_key(&settings(CHANGED))));
        #[cfg(not(target_family = "wasm"))]
        assert!(usage.updates.contains_key(STABLE) && !usage.updates.contains_key(CHANGED));

        // A read started before the roster update can complete afterwards.
        let restorable = usage.cache_owners(known());
        assert!(restorable.contains_key(STABLE));
        assert!(!restorable.contains_key(CHANGED));
        assert!(!usage.current_update(CHANGED, &live(CHANGED)));
        assert!(usage.current_update(STABLE, &live(STABLE)));
        let mut fresh = live(CHANGED);
        fresh["epoch"] = json!("cccccccc-cccc-4ccc-8ccc-cccccccccccc");
        fresh["revision"] = json!(1);
        fresh["snapshot"]["checkedAt"] = json!(46);
        assert!(usage.current_update(CHANGED, &fresh));
        // A legacy peer can continue the same process with a new revision.
        let mut legacy = live(CHANGED);
        legacy["revision"] = json!(4);
        assert!(usage.current_update(CHANGED, &legacy));
        assert!(usage.readings.update(fresh.clone()).unwrap());
        assert!(!usage.current_update(CHANGED, &live(CHANGED)));
        legacy["snapshot"]["checkedAt"] = json!(46);
        assert!(!usage.current_update(CHANGED, &legacy));

        // The relay can replay A even after A -> B -> C within one heartbeat.
        usage.retire_login(CHANGED);
        assert_eq!(usage.prune(known(), 47_000), (true, false));
        assert!(!usage.current_update(CHANGED, &legacy));
        assert!(!usage.current_update(CHANGED, &fresh));
        let mut latest = fresh;
        latest["epoch"] = json!("dddddddd-dddd-4ddd-8ddd-dddddddddddd");
        assert!(usage.current_update(CHANGED, &latest));
        assert!(usage.current_update(STABLE, &live(STABLE)));
    }
}
