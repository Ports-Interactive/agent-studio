//! The native host resolves CLI permissions from the last *saved* fleet.
//! A viewer can change the selected context while another save is in flight.
//! Rechecking on the relay event would still inspect the retired profile.
use std::collections::HashMap;
use studio_domain::Fleet;

#[derive(Default)]
pub(in crate::workspace) struct PendingProfiles {
    changed: HashMap<String, u64>,
}

impl PendingProfiles {
    pub(in crate::workspace) fn waiting(&self, id: &str) -> bool {
        self.changed.contains_key(id)
    }

    /// Context changes require new CLI checks even when the same account
    /// continues to own the login and the previous usage still belongs to it.
    pub(super) fn stage(
        &mut self,
        before: &Fleet,
        after: &Fleet,
        retired: &[String],
        host: &str,
        revision: u64,
    ) -> Vec<String> {
        let local = before.changed_profiles(after, retired, host);
        for id in &local {
            self.changed.insert(id.clone(), revision);
        }
        local
    }

    /// Called only on successful local writes. Failure leaves the checks
    /// pending for the user's retry, and an older receipt cannot release them.
    pub(in crate::workspace) fn saved(&mut self, revision: u64) -> Vec<String> {
        self.changed
            .extract_if(|_, rev| *rev <= revision)
            .map(|(id, _)| id)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{Fleet, PendingProfiles};
    use serde_json::json;

    fn fleet() -> Fleet {
        serde_json::from_value(json!({
            "computers":[{"id":"pc","name":"Home"},{"id":"remote","name":"Other"}],
            "environments":[
                {"id":"host","platform":"windows","computerId":"pc","name":"Windows"},
                {"id":"other","platform":"linux","computerId":"remote","name":"Ubuntu"}
            ],
            "accounts":[
                {"id":"one","provider":"codex","purpose":"work","name":"Main"},
                {"id":"two","provider":"codex","purpose":"work","name":"Secondary"}
            ],
            "connections":[
                {"id":"a","accountId":"one","environmentId":"host","profile":"isolated"},
                {"id":"b","accountId":"two","environmentId":"host","profile":"isolated",
                 "sharedContextConnectionId":"a"},
                {"id":"c","accountId":"two","environmentId":"other","profile":"isolated"}
            ]
        }))
        .unwrap()
    }

    #[test]
    fn only_the_receipt_for_the_latest_source_can_release_a_recheck() {
        let mut pending = PendingProfiles::default();
        let base = fleet();
        let mut off = base.clone();
        off.connections[1].extra.remove("sharedContextConnectionId");
        off.connections[1]
            .extra
            .insert("sharedContext".into(), json!("none"));
        assert_eq!(pending.stage(&base, &off, &[], "host", 5), ["b"]);
        assert!(pending.waiting("b"));
        assert!(!pending.waiting("a"));
        assert!(pending.saved(4).is_empty());
        assert_eq!(pending.stage(&off, &base, &[], "host", 7), ["b"]);
        assert!(pending.saved(5).is_empty());
        assert_eq!(pending.saved(8), ["b"]);
        assert!(!pending.waiting("b"));
        assert!(pending.saved(8).is_empty());
    }

    #[test]
    fn new_profiles_and_dependents_wait_but_labels_and_remote_accounts_do_not() {
        let mut pending = PendingProfiles::default();
        let base = fleet();
        assert_eq!(
            pending.stage(&Fleet::default(), &base, &[], "host", 1),
            ["a", "b"]
        );
        assert_eq!(pending.saved(1).len(), 2);
        let mut next = base.clone();
        next.accounts[0].name = "Other name".into();
        next.connections[2]
            .extra
            .insert("sharedContext".into(), json!("none"));
        assert!(pending.stage(&base, &next, &[], "host", 2).is_empty());
        next.connections[0]
            .extra
            .insert("sharedContextConnectionId".into(), json!("b"));
        assert_eq!(pending.stage(&base, &next, &[], "host", 3), ["a", "b"]);
        let mut removed = next.clone();
        removed.connections.remove(0);
        assert_eq!(
            pending.stage(&next, &removed, &["a".into()], "host", 4),
            ["b"]
        );
        assert_eq!(pending.saved(3), ["a"]);
        assert_eq!(pending.saved(4), ["b"]);
    }
}
