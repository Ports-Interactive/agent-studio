//! A relay may publish a reply before the job that owns it. Leave its
//! transcript alone until the execution host has confirmed both absences.
use crate::{ABANDONED, Chat, Role, Status, Store, new_id};
use std::{collections::HashMap, sync::Arc, time::Duration};
use web_time::Instant;

const GRACE: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct ReplyKey {
    pub chat: String,
    pub run: String,
    message: String,
}
#[derive(Clone, Debug)]
pub struct ReplyCheck {
    pub key: ReplyKey,
    request: String,
    stop: bool,
}

#[derive(Default)]
struct Observation {
    absent: Option<Instant>,
    pending: Option<String>,
}

#[derive(Default)]
pub struct UnclaimedReplies(HashMap<ReplyKey, Observation>);

// A handoff can have two running replies at the end. Never inspect the
// history preceding them just to find work for the next heartbeat.
fn tail(chat: &Chat) -> impl Iterator<Item = (usize, &crate::Message)> {
    chat.messages
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, m)| m.role == Role::Assistant)
        .take_while(|(_, m)| m.running())
        .map(|(index, m)| (index, m.as_ref()))
}
impl ReplyKey {
    fn index(&self, store: &Store, host: &str) -> Option<usize> {
        let chat = store.get(&self.chat)?;
        let (index, message) = tail(chat)
            .find(|(_, m)| m.id == self.message && m.run_id.as_deref() == Some(&self.run))?;
        // The toolbar may have been changed since this turn was sent.
        let fleet = &store.meta.fleet;
        let target = message
            .settings
            .as_ref()
            .and_then(|s| s.connection_id.as_deref())
            .and_then(|id| fleet.connection(id))
            .map(|c| c.environment_id.as_str())
            .or_else(|| chat.location.as_ref().map(|l| l.target()))?;
        let environment = fleet.environment(target)?;
        (fleet.host_of(&environment.id) == host).then_some(index)
    }
}

impl UnclaimedReplies {
    pub fn observe(&mut self, chat: &Chat) {
        for (_, m) in tail(chat) {
            if let Some(run) = &m.run_id {
                self.0
                    .entry(ReplyKey {
                        chat: chat.id.clone(),
                        message: m.id.clone(),
                        run: run.clone(),
                    })
                    .or_default();
            }
        }
    }

    /// Called on a heartbeat and on a deliberate Stop. Skip a live id even
    /// when the relay sent a second chat that accidentally reused that id.
    pub fn due(
        &mut self,
        store: &Store,
        host: &str,
        stop: Option<&str>,
        now: Instant,
        owned: impl Fn(&str) -> bool,
    ) -> Vec<ReplyCheck> {
        let mut checks = Vec::new();
        self.0.retain(|key, observation| {
            if key.index(store, host).is_none() {
                return false;
            }
            if store.owner(&key.run).is_some() || owned(&key.run) {
                *observation = Observation::default();
                return true;
            }
            let immediate = stop == Some(&key.chat);
            if !immediate
                && (observation.pending.is_some()
                    || observation
                        .absent
                        .is_some_and(|first| now.saturating_duration_since(first) < GRACE))
            {
                return true;
            }
            let request = new_id();
            observation.pending = Some(request.clone());
            checks.push(ReplyCheck {
                key: key.clone(),
                request,
                stop: immediate,
            });
            true
        });
        checks
    }

    /// Only a definitive absence counts. A missing session, stale response,
    /// job still awaiting a claim, live process or read failure proves nothing.
    pub fn checked(
        &mut self,
        check: ReplyCheck,
        absent: bool,
        store: &mut Store,
        host: &str,
        now: Instant,
    ) -> Option<ReplyKey> {
        let key = check.key;
        let observation = self.0.get_mut(&key)?;
        if observation.pending.as_deref() != Some(&check.request) {
            return None;
        }
        observation.pending = None;
        if !absent || store.owner(&key.run).is_some() || store.is_light(&key.chat) {
            observation.absent = None;
            return None;
        }
        let Some(index) = key.index(store, host) else {
            self.0.remove(&key);
            return None;
        };
        let first = *observation.absent.get_or_insert(now);
        if !check.stop && now.saturating_duration_since(first) < GRACE {
            return None;
        }
        self.0.remove(&key);
        let chat = store.edit(&key.chat)?;
        Arc::make_mut(&mut chat.messages[index]).finish(Status::Cancelled, Some(ABANDONED), None);
        Some(key)
    }
}
