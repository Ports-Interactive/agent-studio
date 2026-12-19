//! Scheduled local turns. Keep only candidate IDs between ticks. A saved
//! reply is always re-read before dispatch, including after a quota poll.
//! No timer can charge an account while the service is unauthenticated.
use super::*;
use application::Controller;
use studio_domain::{Fleet, Provider, compaction as sizes};
use studio_usage::{self as quota, UsageReadings};
use studio_workflow::WorkflowIndex;

#[cfg(test)]
mod tests;

const PERIOD: Duration = Duration::from_secs(15);

struct Poll {
    scope: Settings,
    revision: Option<quota::AccountRevision>,
    requested_at: u64,
}

#[derive(Default)]
pub(crate) struct Maintenance {
    pub next: Option<Instant>,
    pub synced: bool,
    limits: HashSet<String>,
    idle: HashSet<String>,
    threshold: Option<u64>,
    own: HashMap<String, sizes::OwnTurns>,
    workflow: Option<HashSet<String>>,
    readings: UsageReadings,
    pending: HashMap<String, Poll>,
    // Only chats waiting for an in-flight poll. An unrelated chat edit never
    // invalidates a reading just because the workspace revision changed.
    requests: HashMap<String, quota::ResetTarget>,
    // Time of the successful request, not its completion time. A poll which
    // crossed a later decision cannot authorize an earlier reset.
    checked: HashMap<String, u64>,
    attempted: HashMap<String, u64>,
}

fn scope(settings: &Settings) -> Settings {
    Settings {
        provider: settings.provider,
        connection_id: settings.connection_id.clone(),
        ..Settings::default()
    }
}

fn scheduled(chat: &Chat) -> bool {
    chat.messages.last().is_some_and(|reply| {
        let plan = reply.get("autoContinue");
        reply.status == Status::Error
            && !reply.flag("compact")
            && plan.is_object()
            && plan["off"] != true
    })
}

impl Maintenance {
    pub fn accounts_changed(&mut self) {
        self.readings.clear();
        self.pending.clear();
        self.requests.clear();
        self.checked.clear();
        self.attempted.clear();
    }

    pub fn retire_login(&mut self, id: &str) {
        self.readings.forget_connection(id);
        self.withdraw(id);
    }

    fn withdraw(&mut self, id: &str) {
        self.requests.retain(|_, target| target.connection() != id);
        self.checked.remove(id);
        self.attempted.remove(id);
        self.pending
            .retain(|_, poll| poll.scope.connection_id.as_deref() != Some(id));
    }

    pub fn reset(&mut self) {
        self.synced = false;
        self.accounts_changed();
        self.clear_workflows();
    }

    /// Returns whether this accepted event replaced the login.
    pub fn live(&mut self, value: &Value, fleet: &Fleet) -> Option<bool> {
        let id = value["connectionId"].as_str()?;
        let previous = self.readings.revision(id).cloned();
        if self
            .readings
            .update_from(value.clone(), millis(), |id, provider| {
                fleet.owner(id).is_some_and(|a| a.provider == provider)
            })
            != Ok(true)
        {
            return None;
        }
        self.checked.remove(id);
        let changed = self.readings.revision(id)?.login_changed(previous.as_ref());
        if changed {
            self.withdraw(id);
        }
        Some(changed)
    }

    /// Observe each merge, not just the latest coalesced disk write. Otherwise
    /// a rapid A → B → A change can look like an unchanged conversation.
    pub fn reconcile_reads(&mut self, store: &studio_domain::Store) {
        let stale = self
            .requests
            .iter()
            .filter(|(id, target)| store.get(id).is_none_or(|chat| !target.matches(chat)))
            .map(|(_, target)| target.connection().to_owned())
            .collect::<Vec<_>>();
        for connection in stale {
            self.withdraw(&connection);
        }
    }

    fn reconcile_read(&mut self, id: &str, chat: Option<&Chat>) {
        if let Some(old) = self.requests.get(id)
            && chat.is_none_or(|c| !old.matches(c))
        {
            let conn = old.connection().to_owned();
            self.withdraw(&conn);
        }
    }

    pub fn clear_workflows(&mut self) {
        self.workflow = None;
    }

    pub fn workflows(&mut self, index: &WorkflowIndex) {
        // Match the desktop Registry, including chats a run wrote to
        // without owning, assistants and legacy kept worker chats.
        let mut chats = HashSet::new();
        for item in index.summaries.values() {
            chats.extend(item.conversations.iter().cloned());
            if item.kind == "run" || item.mode.as_deref() == Some("dynamic") {
                chats.extend(item.listed.iter().cloned());
            }
            if item.parent.is_none() {
                chats.extend(item.chat.iter().cloned());
            }
        }
        self.workflow = Some(chats);
    }

    fn drives(&self, chat: &Chat, fleet: &Fleet, env: &str) -> bool {
        quota::drives_continue(
            chat,
            fleet,
            Some(env),
            self.workflow
                .as_ref()
                .is_none_or(|ids| ids.contains(&chat.id)),
        )
    }

    pub fn remove(&mut self, id: &str) {
        self.reconcile_read(id, None);
        self.limits.remove(id);
        self.idle.remove(id);
        self.own.remove(id);
    }

    fn plan<'a>(&self, chat: &'a Chat) -> Option<sizes::Plan<'a>> {
        sizes::idle(
            chat,
            self.threshold?,
            self.own.get(&chat.id).copied().unwrap_or_default(),
        )
    }

    fn track(&mut self, chat: &Chat, now: u64) {
        self.reconcile_read(&chat.id, Some(chat));
        if scheduled(chat) {
            self.limits.insert(chat.id.clone());
        } else {
            self.limits.remove(&chat.id);
        }
        if self.plan(chat).is_some_and(|plan| now < plan.until) {
            self.idle.insert(chat.id.clone());
        } else {
            self.idle.remove(&chat.id);
        }
        if self.next.is_none() && (!self.limits.is_empty() || !self.idle.is_empty()) {
            self.next = Some(Instant::now() + PERIOD);
        }
    }

    pub fn record(&mut self, patch: &Patch) {
        // The server has no preferences UI. idleCompactTokens is local to
        // this installation and cannot be changed by a remote workspace.
        self.threshold = sizes::idle_size(&patch.index);
        let now = millis();
        for id in &patch.removed {
            self.remove(id);
        }
        for chat in &patch.upsert {
            self.track(chat, now);
        }
    }

    pub fn background(&mut self, chat: &Chat, value: &Value) {
        if self.threshold.is_none() || chat.settings.provider != Provider::Claude {
            return;
        }
        let own = sizes::OwnTurns::read(value);
        if own == sizes::OwnTurns::default() {
            self.own.remove(&chat.id);
        } else {
            self.own.insert(chat.id.clone(), own);
        }
        self.track(chat, millis());
    }

    fn step(&self, chat: &Chat, conn: &str, now: u64) -> quota::ContinueStep {
        let read = self.checked.get(conn).is_some_and(|checked| {
            quota::waiting_plan(chat)
                .or_else(|| quota::held_until(chat))
                .and_then(studio_domain::timestamp)
                .is_some_and(|at| at <= *checked)
        });
        let snapshot = self.readings.get(&scope(&chat.settings));
        quota::scheduled_step(chat, snapshot.as_ref(), now, read)
    }

    fn poll(&mut self, bridge: &Bridge, chat: &Chat, conn: &str, now: u64) -> ResultOf<()> {
        let Some(target) = quota::ResetTarget::capture(chat) else {
            return Ok(());
        };
        if self
            .pending
            .values()
            .any(|poll| poll.scope.connection_id.as_deref() == Some(conn))
        {
            self.requests.insert(chat.id.clone(), target);
            return Ok(());
        }
        if self
            .attempted
            .get(conn)
            .is_some_and(|t| now.saturating_sub(*t) < 60_000)
        {
            return Ok(());
        }
        let settings = &chat.settings;
        let id = new_id();
        bridge.send(Command::Request {
            id: id.clone(),
            method: "usage".into(),
            args: json!({"provider":settings.provider,"connectionId":conn,"model":"","force":true}),
        })?;
        self.requests.insert(chat.id.clone(), target);
        self.attempted.insert(conn.to_owned(), now);
        self.pending.insert(
            id,
            Poll {
                scope: scope(settings),
                revision: self.readings.revision(conn).cloned(),
                requested_at: now,
            },
        );
        Ok(())
    }

    pub fn answered(&mut self, ticket: &str, result: &Answer) -> bool {
        let Some(poll) = self.pending.remove(ticket) else {
            return false;
        };
        if let Some(id) = poll.scope.connection_id.as_deref() {
            self.requests.retain(|_, target| target.connection() != id);
        }
        if let Ok(value) = result
            && let Ok(snapshot) = decode::<quota::UsageSnapshot>(value.clone())
            && !snapshot.kept
            && !snapshot.partial
            && self
                .readings
                .insert_if_current(&poll.scope, snapshot, poll.revision.as_ref())
            && let Some(id) = poll.scope.connection_id
        {
            self.checked.insert(id, poll.requested_at);
            self.next = Some(Instant::now());
        }
        true
    }
}

impl Controller {
    pub fn plan_limit(&mut self, id: &str) {
        let Some(chat) = self.store.get(id) else {
            return;
        };
        let Some(reply) = quota::limited_reply(chat) else {
            return;
        };
        if !self
            .maintenance
            .drives(chat, &self.store.meta.fleet, &self.environment)
            || reply.flag("compact")
            || reply.get("autoContinue").is_object()
            || chat
                .messages
                .iter()
                .rev()
                .nth(1)
                .is_some_and(|sent| sent.string("sentBy") == "workflow")
        {
            return;
        }
        let reply = reply.id.clone();
        if let Some(chat) = self.store.edit(id)
            && quota::plan_continue(chat, &reply, millis(), false)
            && chat.archived()
        {
            quota::hold_continue(chat);
        }
    }

    pub fn maintain(&mut self, now: Instant) -> ResultOf<()> {
        if self.maintenance.next.is_none_or(|time| time > now) {
            return Ok(());
        }
        if !self.ready
            || !self.maintenance.synced
            || self.maintenance.workflow.is_none()
            || self.persistence.failed
        {
            self.maintenance.next = Some(now + PERIOD);
            return Ok(());
        }
        self.maintenance.next = None;
        for id in self.maintenance.limits.iter().cloned().collect::<Vec<_>>() {
            self.limit_step(&id)?;
        }
        if !self.maintenance.idle.is_empty() {
            for id in self.maintenance.idle.iter().cloned().collect::<Vec<_>>() {
                if self.sequences.can_idle(&id) {
                    self.idle_step(&id)?;
                }
            }
        }
        if !self.maintenance.idle.is_empty() || !self.maintenance.limits.is_empty() {
            self.maintenance.next = Some(now + PERIOD);
        }
        Ok(())
    }

    fn eligible<'a>(&self, chat: &'a Chat) -> Option<&'a str> {
        let fleet = &self.store.meta.fleet;
        if self.store.unsaved_chat(&chat.id)
            || !self.maintenance.drives(chat, fleet, &self.environment)
            || self.turns.offering(&chat.id)
            || chat.running().is_some()
            || fleet
                .validate_selection(&chat.settings, chat.location.as_ref())
                .is_err()
        {
            return None;
        }
        chat.settings
            .connection_id
            .as_deref()
            .filter(|id| self.local(id))
    }

    fn limit_step(&mut self, id: &str) -> ResultOf<()> {
        let Some(chat) = self.store.get(id).filter(|chat| scheduled(chat)) else {
            self.maintenance.limits.remove(id);
            return Ok(());
        };
        let Some(conn) = self.eligible(chat) else {
            return Ok(());
        };
        let Some(reply) = quota::limited_reply(chat) else {
            return Ok(());
        };
        let now = millis();
        match self.maintenance.step(chat, conn, now) {
            quota::ContinueStep::Wait => {}
            quota::ContinueStep::Plan(plan) => {
                let reply = reply.id.clone();
                if let Some(chat) = self.store.edit(id) {
                    quota::apply_plan(chat, &reply, plan);
                    self.schedule(true);
                }
            }
            quota::ContinueStep::Read => {
                if self.authenticated(conn) {
                    self.maintenance.poll(&self.bridge, chat, conn, now)?;
                }
            }
            quota::ContinueStep::Send => {
                if chat.archived() {
                    if let Some(chat) = self.store.edit(id) {
                        quota::hold_continue(chat);
                        self.schedule(true);
                    }
                    return Ok(());
                }
                if !self.authenticated(conn) || !quota::goes_on_by_itself(chat) {
                    return Ok(());
                }
                if self.store.is_light(id) {
                    self.hydrate(id)?;
                    // Re-check ownership, reply, cancellation and the latest
                    // reset decision against the complete saved history.
                    return self.limit_step(id);
                }
                let options = RunOptions {
                    sent_by: TurnSource::Limit,
                    ..Default::default()
                };
                if let Ok(run) =
                    self.store
                        .start(id, Some(Input::from(quota::CONTINUE_TEXT)), options, now)
                {
                    self.store.set_snooze(id, None);
                    self.enqueue(run)?;
                }
            }
        }
        Ok(())
    }

    fn idle_step(&mut self, id: &str) -> ResultOf<()> {
        let now = millis();
        let Some(chat) = self.store.get(id) else {
            self.maintenance.remove(id);
            return Ok(());
        };
        let Some(plan) = self.maintenance.plan(chat).filter(|p| now < p.until) else {
            self.maintenance.idle.remove(id);
            return Ok(());
        };
        if !plan.ready(now) || self.store.queue(id).next().is_some() {
            return Ok(());
        }
        let Some(conn) = self.eligible(chat) else {
            return Ok(());
        };
        if !self.authenticated(conn) {
            return Ok(());
        }
        let reading = self.maintenance.readings.get(&scope(&chat.settings));
        if quota::exhausted_until(reading.as_ref(), &chat.settings, now).is_some() {
            return Ok(());
        }
        if self.store.is_light(id) {
            self.hydrate(id)?;
            return self.idle_step(id);
        }
        let options = RunOptions {
            compact: true,
            idle: true,
            ..Default::default()
        };
        if let Ok(run) = self
            .store
            .start(id, Some(Input::from("/compact")), options, now)
        {
            self.enqueue(run)?;
        }
        Ok(())
    }
}
