//! A login check is scoped to the exact plan, including its next account.
//! Retire a shared poll before another chat can reuse the old answer.
use super::{Conversation, HashMap, Usage, new_id, quota};

struct Check {
    target: quota::ResetTarget,
    key: String,
    at: u64,
    ticket: Option<String>,
}

#[derive(Default)]
pub(super) struct Checks(HashMap<String, Check>);

impl Checks {
    pub(super) fn pending(&self, id: &str) -> bool {
        self.0.get(id).is_some_and(|p| p.ticket.is_some())
    }

    pub(super) fn begin(&mut self, chat: &Conversation, key: String, now: u64) -> Option<String> {
        if self.0.get(&chat.id).is_some_and(|last| {
            last.target.matches(chat)
                && (last.ticket.is_some() || now.saturating_sub(last.at) < 60_000)
        }) {
            return None;
        }
        let target = quota::ResetTarget::capture(chat)?;
        let ticket = new_id();
        self.0.insert(
            chat.id.clone(),
            Check {
                target,
                key,
                at: now,
                ticket: Some(ticket.clone()),
            },
        );
        Some(ticket)
    }

    pub(super) fn finish(&mut self, chat: &Conversation, ticket: &str) -> bool {
        let Some(current) = self.0.get_mut(&chat.id) else {
            return false;
        };
        if current.ticket.as_deref() != Some(ticket) || !current.target.matches(chat) {
            return false;
        }
        current.ticket = None;
        true
    }
}

impl Usage {
    pub(in crate::workspace::usage) fn retire_limit_reads(&mut self, id: &str) {
        self.plans
            .checks
            .0
            .retain(|_, request| request.target.connection() != id);
    }

    pub(in crate::workspace::usage) fn clear_limit_reads(&mut self) {
        self.plans.checks.0.clear();
    }

    pub(super) fn reconcile_limit(&mut self, id: &str, chat: Option<&Conversation>) {
        let all = &mut self.plans.checks.0;
        if all
            .get(id)
            .is_none_or(|p| chat.is_some_and(|c| p.target.matches(c)))
        {
            return;
        }
        // The account may remain connected and otherwise usable. A different
        // decision (including A → B → A) gets a *new* answer, never a callback
        // attached to the earlier attempt. Other pending consumers share the
        // replacement read. A lone cancellation does not trigger another poll.
        if let Some(request) = all.remove(id).filter(|p| p.ticket.is_some())
            && let Some(poll) = self.current(&request.key)
        {
            poll.superseded = true;
            poll.again |= poll.callbacks.len() > 1;
        }
    }

    pub(super) fn reconcile_limits(&mut self, store: &studio_domain::Store) {
        let ids = self.plans.checks.0.keys().cloned().collect::<Vec<_>>();
        for id in ids {
            self.reconcile_limit(&id, store.get(&id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{Poll, Usage};
    use serde_json::json;
    use studio_domain::{Chat, Message, Provider, Settings, Status, iso};
    use studio_usage::{UsageSnapshot, cancel_continue, usage_key};

    const NOW: u64 = 1_790_000_000_000;

    fn limited(conn: &str) -> Chat {
        let settings = Settings {
            provider: Provider::Codex,
            connection_id: Some(conn.into()),
            ..Default::default()
        };
        let mut chat = Chat::new(settings.clone(), None, NOW);
        let mut reply = Message::reply(settings, NOW);
        reply.finish(Status::Error, None, None);
        reply.extra.insert(
            "usageLimit".into(),
            json!({"text":"usage limit","revision":1}),
        );
        reply.extra.insert(
            "autoContinue".into(),
            json!({"at":iso(NOW),"changedAt":iso(NOW-2000)}),
        );
        chat.messages.push(reply.into());
        chat
    }

    fn read(usage: &mut Usage, chat: &Chat, ticket: &str) -> String {
        let key = usage_key(&chat.settings);
        let read = usage.plans.checks.begin(chat, key.clone(), NOW).unwrap();
        assert!(usage.plans.checks.pending(&chat.id));
        if let Some(existing) = usage.current(&key) {
            existing.join(true);
        } else {
            usage.begin(
                key,
                ticket.into(),
                Poll {
                    connection: chat.settings.connection_id.clone().unwrap(),
                    host: "local".into(),
                    owner: "local account".into(),
                    revision: None,
                    force: true,
                    callbacks: vec![],
                    again: false,
                    superseded: false,
                },
            );
        }
        read
    }

    #[test]
    fn switching_back_retires_the_old_answer_and_coalesces_only_a_new_read() {
        let mut usage = Usage::default();
        let mut chat = limited("a");
        let mut old = Vec::new();
        for account in ["a", "b", "a", "b"] {
            chat.settings.connection_id = Some(account.into());
            usage.reconcile_limit(&chat.id, Some(&chat));
            old.push(read(&mut usage, &chat, account));
        }
        chat.settings.connection_id = Some("a".into());
        usage.reconcile_limit(&chat.id, Some(&chat));
        let last = read(&mut usage, &chat, "a");
        let (first, active) = usage.finish(&usage_key(&chat.settings), "a").unwrap();
        assert!(active && first.superseded && first.again);
        for ticket in old {
            assert!(!usage.plans.checks.finish(&chat, &ticket));
            assert!(usage.plans.checks.pending(&chat.id));
        }
        assert!(usage.plans.checks.finish(&chat, &last));
        assert!(!usage.plans.checks.finish(&chat, &last));
        // A failed attempt on this still-current login retains normal pacing.
        assert!(
            usage
                .plans
                .checks
                .begin(&chat, "a".into(), NOW + 59999)
                .is_none()
        );
        assert!(
            usage
                .plans
                .checks
                .begin(&chat, "a".into(), NOW + 60000)
                .is_some()
        );
    }

    #[test]
    fn cancellation_and_switch_to_a_missing_login_retire_without_repolling() {
        for cancel in [true, false] {
            let mut usage = Usage::default();
            let mut chat = limited("a");
            let key = usage_key(&chat.settings);
            let ticket = read(&mut usage, &chat, "first");
            if cancel {
                let id = chat.messages.last().unwrap().id.clone();
                assert!(cancel_continue(&mut chat, &id, NOW));
            } else {
                chat.settings.connection_id = None;
            }
            usage.reconcile_limit(&chat.id, Some(&chat));
            assert!(!usage.plans.checks.finish(&chat, &ticket));
            assert!(!usage.plans.checks.pending(&chat.id));
            let (poll, current) = usage.finish(&key, "first").unwrap();
            assert!(current && poll.superseded && !poll.again);
        }
    }

    #[test]
    fn login_replacement_and_host_reconnect_reject_late_success_and_failure_callbacks() {
        for disconnect in [true, false] {
            for old_first in [true, false] {
                let mut usage = Usage::default();
                let chat = limited("a");
                let peer = limited("b");
                let key = usage_key(&chat.settings);
                let old = read(&mut usage, &chat, "old");
                let other = read(&mut usage, &peer, "peer");
                let snapshot = UsageSnapshot {
                    provider: Provider::Codex,
                    checked_at: 42,
                    ..Default::default()
                };
                assert!(usage.readings.insert(&peer.settings, snapshot));
                if disconnect {
                    usage.host_lost();
                } else {
                    usage.retire_login("a");
                }
                assert!(!usage.checking(&key));
                assert_eq!(usage.plans.checks.finish(&peer, &other), !disconnect);
                assert!(usage.readings.get(&peer.settings).is_some());
                let next = read(&mut usage, &chat, "new");
                for (id, ticket) in if old_first {
                    [("old", &old), ("new", &next)]
                } else {
                    [("new", &next), ("old", &old)]
                } {
                    let (_, current) = usage.finish(&key, id).unwrap();
                    assert_eq!(current, id == "new");
                    assert_eq!(usage.plans.checks.finish(&chat, ticket), id == "new");
                }
            }
        }
    }
}
