//! New-chat account balancing. Per-scratch follow state is intentionally
//! session-only. A restored draft keeps the account it was saved with.
use super::*;
use std::cell::RefCell;
use studio_domain::Connection;
use studio_usage::{
    self as quota, BalanceDrafts, BalanceState, BalanceStatus, PaceState, PaceTone, PoolHold,
    PoolLimit, PoolReading,
};

mod pool;
mod preferences;
mod view;
const ENABLED: &str = "balanceAccounts";
const EXCLUDE: &str = "balanceExcludedConnections";
const LEGACY: &str = "balanceExcluded";

#[derive(Default)]
pub(super) struct Balance {
    following: HashMap<String, String>,
    last_scratch: Option<String>,
    candidates: usize,
    intent: u64,
    mounted: Option<Page>,
    inline: bool,
    drafts: BalanceDrafts,
    settings_targets: Vec<String>,
    stamp: Option<Stamp>,
    queued: bool,
    busy: bool,
    failed: bool,
    pools: RefCell<HashMap<String, PoolHold>>,
}

#[derive(PartialEq, Eq)]
struct Stamp {
    settings: bool,
    scratch: Option<Key>,
}

#[derive(PartialEq, Eq)]
struct Key {
    id: String,
    selected: String,
    provider: Provider,
    model: String,
    environment: String,
    computer: String,
    state: BalanceState,
}

#[derive(Clone)]
enum Toggle {
    Enabled,
    Include(String),
}

impl Balance {
    /// Invalidate once per changed status, usage result, restored cache or
    /// fleet. Simultaneous account updates share the next UI pass.
    pub(super) fn changed(&mut self) {
        self.stamp = None;
    }
    pub(super) fn retire_login(&mut self, id: &str) {
        for pool in self.pools.get_mut().values_mut() {
            pool.forget_connection(id);
        }
        self.changed();
    }
    fn pin(&mut self, id: &str) {
        self.following.remove(id);
        self.candidates = 0;
        self.drafts.afresh(id);
        self.changed();
    }
    fn follow(&mut self, id: &str, computer: &str) {
        self.following.insert(id.into(), computer.into());
        self.candidates = 0;
        self.drafts.afresh(id);
        self.changed();
    }
}

impl Workspace {
    fn balance_enabled(&self) -> bool {
        self.store.meta.preferences[ENABLED] == true
    }
    pub(super) fn balance_follows(&self) -> bool {
        !self.active.is_empty()
            && self.selected().is_none()
            && self.balance.following.contains_key(&self.active)
    }
    pub(super) fn account_chosen_by_usage(&self) -> bool {
        self.balance_enabled() && self.balance_follows() && self.balance.candidates > 1
    }
    /// Called after activating a chat or an unsent draft. Never opt a restored
    /// scratch into automatic balancing on its first appearance.
    pub(super) fn activate_balance(&mut self) {
        if let Some(old) = self.balance.last_scratch.take()
            && old != self.active
            && self.scratch_draft(&format!("scratch:{old}")).is_none()
        {
            self.balance.pin(&old);
        }
        self.balance.candidates = 0;
        if self.selected().is_some() || self.active.is_empty() {
            self.balance.changed();
            return;
        }
        self.balance.last_scratch = Some(self.active.clone());
        if !self.balance_enabled() {
            self.pin_balance();
        } else if self.scratch_draft(&self.key()).is_none() && !self.balance_follows() {
            let computer = self.computer_id().to_owned();
            self.balance.follow(&self.active, &computer);
        } else {
            self.balance.changed();
        }
    }
    pub(super) fn pin_balance(&mut self) {
        self.balance.intent = self.balance.intent.wrapping_add(1);
        self.balance.pin(&self.active)
    }
    fn balance_status(&self, c: &Connection) -> BalanceStatus {
        let state = self.status(&c.id);
        if state.is_null() && self.local(&c.id) {
            return BalanceStatus::Unknown;
        }
        if state["installed"] != true
            || state["auth"] == "login"
            || !self.environment_online(&c.environment_id)
        {
            BalanceStatus::Unavailable
        } else if state["auth"] == "ready" {
            BalanceStatus::Ready
        } else {
            BalanceStatus::Known
        }
    }
    fn account_reading(&self, provider: Provider, c: &Connection) -> PoolReading {
        let settings = account_settings(provider, c);
        let snapshot = self.usage.readings.get(&settings);
        let ready = self.authenticated(&c.id) && self.environment_online(&c.environment_id);
        let awaiting = !ready
            && self.status(&c.id).is_null()
            && (self.local(&c.id) || (self.link.connected() && self.link.computers.is_empty()));
        let error = self.usage_error(&settings).is_some();
        let loading =
            self.checking(&settings) || ((ready || awaiting) && snapshot.is_none() && !error);
        let failed = error || (!ready && !awaiting);
        let pending = !failed && (loading || awaiting || snapshot.as_ref().is_some_and(|r| r.kept));
        PoolReading {
            connection_id: Some(c.id.clone()),
            snapshot,
            loading,
            failed,
            pending,
            expected: self.usage.shown.expected(provider, &c.id),
        }
    }
    fn balance_included(&self, c: &Connection, excluded: &HashSet<String>) -> bool {
        !excluded.contains(&c.id) && self.balance_status(c) != BalanceStatus::Unavailable
    }
    fn balance_excluded(&self) -> HashSet<String> {
        quota::excluded_connections(&self.store.meta.preferences, &self.store.meta.fleet)
    }
    fn balance_here(&self, key: &Key) -> Vec<&Connection> {
        let fleet = &self.store.meta.fleet;
        let here = fleet.connections.iter().filter(|c| {
            c.environment_id == key.environment
                && fleet
                    .account(&c.account_id)
                    .is_some_and(|a| a.provider == key.provider)
        });
        quota::balance_pool(here, &self.balance_excluded(), |c| self.balance_status(c))
    }
    pub(super) fn settings_balance_targets(&self) -> Vec<Settings> {
        if !self.balance_enabled() {
            return vec![];
        }
        let excluded = self.balance_excluded();
        let mut all = Vec::new();
        for group in quota::balance_groups(&self.store.meta.fleet) {
            for connection in group.connections {
                if self.balance_included(connection, &excluded)
                    && self.authenticated(&connection.id)
                {
                    all.push(account_settings(group.provider, connection));
                }
            }
        }
        all
    }
    fn balance_round(&mut self, key: &Key) -> Vec<Settings> {
        if self.balance.following.get(&key.id) != Some(&key.computer) {
            self.balance.follow(&key.id, &key.computer);
        }
        let mut drafts = std::mem::take(&mut self.balance.drafts);
        let pool = self.balance_here(key);
        let count = pool.len();
        let mut request = vec![];
        if !pool.is_empty() {
            let eligible = pool.into_iter().filter(|c| self.authenticated(&c.id));
            for c in drafts.refresh(&key.id, eligible) {
                request.push(account_settings(key.provider, c));
            }
        }
        self.balance.drafts = drafts;
        self.balance.candidates = count;
        request
    }
    fn balance_pick(&mut self, key: &Key) -> Option<String> {
        if !self.balance.drafts.can_choose(&key.id, key.state) {
            return None;
        }
        let pool = self.balance_here(key);
        if pool.is_empty() {
            return None;
        }
        let activity = quota::account_activity(self.store.chats(), &self.store.meta.fleet);
        let candidates = quota::balance_candidates(
            pool.iter().copied(),
            key.provider,
            &self.usage.readings,
            &activity,
        );
        let mut state = key.state;
        state.waiting = pool.iter().zip(&candidates).any(|(c, candidate)| {
            let settings = account_settings(key.provider, c);
            self.balance_status(c).waiting(
                self.authenticated(&c.id),
                self.checking(&settings),
                candidate.snapshot.is_some(),
                self.usage_error(&settings).is_some(),
            )
        });
        let settings = self.settings().clone();
        self.balance
            .drafts
            .choose(&key.id, state, &settings, &candidates, millis())
    }
}

fn account_settings(provider: Provider, c: &Connection) -> Settings {
    Settings {
        provider,
        connection_id: Some(c.id.clone()),
        ..Default::default()
    }
}

impl Studio {
    fn draft_has_content(&self, cx: &App) -> bool {
        let ws = self.ws();
        self.compose.read(cx).text().len() != 0
            || (!ws.attachments.is_empty()
                && ws
                    .attachments
                    .get(&ws.key())
                    .is_some_and(|images| !images.is_empty()))
    }
    fn pick_state(&self, cx: &App) -> BalanceState {
        let ws = self.ws();
        BalanceState {
            picking: ws.agent_picker_open(cx),
            filled: self.draft_has_content(cx),
            mentions: !ws.balance.drafts.settled(&ws.active) && ws.has_composer_mentions(cx),
            waiting: false,
        }
    }
    fn balance_unchanged(&self, stamp: &Stamp, cx: &App) -> bool {
        let ws = self.ws();
        if stamp.settings != (ws.page == Page::Settings) {
            return false;
        }
        if let Some(key) = &stamp.scratch {
            ws.balance_follows()
                && key.id == ws.active
                && key.selected == ws.connection()
                && key.provider == ws.settings().provider
                && key.model == ws.settings().model
                && key.environment == ws.location().map(|l| l.target()).unwrap_or_default()
                && key.computer == ws.computer_id()
                && key.state == self.pick_state(cx)
        } else {
            !ws.balance_follows()
        }
    }
    fn balance_stamp(&self, cx: &App) -> Option<Stamp> {
        let ws = self.ws();
        if !ws.ready || ws.sync.closing || !ws.balance_enabled() || ws.balance.busy {
            return None;
        }
        let settings = ws.page == Page::Settings;
        let scratch = ws.balance_follows().then(|| {
            let account = ws.settings();
            Key {
                id: ws.active.clone(),
                selected: ws.connection().to_owned(),
                provider: account.provider,
                model: account.model.clone(),
                environment: ws
                    .location()
                    .map(|l| l.target())
                    .unwrap_or_default()
                    .to_owned(),
                computer: ws.computer_id().to_owned(),
                state: self.pick_state(cx),
            }
        });
        (settings || scratch.is_some()).then_some(Stamp { settings, scratch })
    }
    /// Called from the product render entry. Never issue an account call,
    /// copy a conversation, or alter the composer while the frame is drawn.
    pub(super) fn balance_accounts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.ws_mut().balance.inline = w.viewport_size().width > zoom_px(1000.);
        if self.ws().balance.queued {
            return;
        }
        let page = self.ws().page;
        if self.ws().balance.mounted != Some(page) {
            let b = &mut self.ws_mut().balance;
            b.pools.get_mut().clear();
            b.settings_targets.clear();
            b.mounted = Some(page);
        }
        let ws = self.ws();
        if !ws.ready
            || ws.sync.closing
            || ws.balance.busy
            || !ws.balance_enabled()
            || (page != Page::Settings && !ws.balance_follows())
        {
            if ws.balance.stamp.is_some() {
                self.ws_mut().balance.stamp = None;
            }
            return;
        }
        if ws
            .balance
            .stamp
            .as_ref()
            .is_some_and(|stamp| self.balance_unchanged(stamp, cx))
        {
            return;
        }
        self.ws_mut().balance.queued = true;
        let scope = self.ws().instance.clone();
        cx.defer_in(w, move |s, w, cx| {
            if s.ws().instance != scope {
                return;
            }
            s.ws_mut().balance.queued = false;
            let Some(stamp) = s.balance_stamp(cx) else {
                return;
            };
            s.apply_balance(stamp, w, cx);
        });
    }
    fn apply_balance(&mut self, stamp: Stamp, w: &mut Window, cx: &mut Context<Self>) {
        let count = self.ws().balance.candidates;
        let mut requests = Vec::new();
        if stamp.settings {
            let targets = self.ws().settings_balance_targets();
            let readable = targets.iter().map(quota::usage_key).collect::<Vec<_>>();
            if self.ws().balance.settings_targets != readable {
                self.ws_mut().balance.settings_targets = readable;
                requests = targets;
            }
        }
        if let Some(key) = &stamp.scratch {
            requests.extend(self.ws_mut().balance_round(key));
        }
        for settings in requests {
            self.poll_usage(settings, false, None, w, cx);
        }
        let choice = stamp
            .scratch
            .as_ref()
            .and_then(|key| self.ws_mut().balance_pick(key));
        self.ws_mut().balance.stamp = Some(stamp);
        if count != self.ws().balance.candidates {
            cx.notify()
        }
        let Some(id) = choice else { return };
        let mut settings = self.ws().settings().clone();
        settings.connection_id = Some(id.clone());
        if self
            .ws()
            .store
            .meta
            .fleet
            .validate_selection(&settings, self.ws().location())
            .is_err()
        {
            return;
        }
        self.ws_mut().fresh.settings = Some(settings);
        self.capture_draft(cx);
        self.update_hint(w, cx);
        self.check_limits(w, cx);
        if self.ws().authenticated(&id) {
            self.account_info(id, w, cx);
        }
        self.schedule_save(w, cx);
        cx.notify();
    }
    /// On returning to a visible window, refresh an empty, still-following
    /// scratch. The periodic settings refresh is routed through refresh_readings.
    pub(super) fn refresh_balance(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self
            .balance_stamp(cx)
            .and_then(|s| s.scratch)
            .filter(|k| !k.state.filled)
        else {
            return;
        };
        let ws = self.ws();
        let targets = ws
            .balance_here(&key)
            .into_iter()
            .filter(|c| ws.authenticated(&c.id))
            .map(|c| account_settings(key.provider, c))
            .collect::<Vec<_>>();
        for target in targets {
            self.poll_usage(target, false, None, w, cx)
        }
    }
    pub(super) fn balance_probe(&self, cx: &App) -> Value {
        let ws = self.ws();
        if ws.inspect.is_none() {
            return Value::Null;
        }
        let pools = ws.balance.pools.borrow().iter().map(|(key,hold)|{
            let windows=hold.limits().iter().map(|v|json!({"label":v.label,"used":v.used_percent,"count":v.counted,"state":v.pace.state})).collect::<Vec<_>>();
            (key.clone(),Value::Array(windows))
        }).collect::<serde_json::Map<_,_>>();
        json!({"enabled":ws.balance_enabled(),"following":ws.balance_follows(),"balanced":ws.account_chosen_by_usage(),
            "settled":ws.balance.drafts.settled(&ws.active),"busy":ws.balance.busy,
            "failed":ws.balance.failed,"picking":ws.agent_picker_open(cx),
            "inline":ws.balance.inline,"pools":pools,
            "selected":(ws.ready && !ws.active.is_empty()).then(||ws.connection()),
            "excluded":ws.store.meta.preferences[EXCLUDE]})
    }
}
