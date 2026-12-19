//! Per-workspace account readings. Only the owning host can publish live
//! updates. Provider tokens never enter the controller or the preference store.
use super::*;
use std::time::Duration;
use studio_usage::{
    self as quota, AccountRevision, LimitSlot, LimitWindow, ShownLimits, UsageReadings,
    UsageSnapshot, usage_key,
};
mod accounts;
mod cache;
mod changes;
pub(super) mod continuation;
mod credit;
mod measurement;
mod ownership;
mod shares;
mod spend;
mod view;

#[derive(Default)]
pub(super) struct Usage {
    pub(super) readings: UsageReadings,
    accounts: HashMap<String, accounts::Account>,
    plans: continuation::Plans,
    pub(super) shown: ShownLimits,
    ownership: ownership::Ownership,
    shares: std::cell::RefCell<shares::Shares>,
    context: std::cell::RefCell<measurement::Measurements>,
    pending: HashMap<String, Poll>,
    errors: HashMap<String, (String, String)>,
    cache: Option<device_prefs::Store>,
    dirty: bool,
    saving: bool,
    stamp: String,
    #[cfg(not(target_family = "wasm"))]
    updates: HashMap<String, Value>,
}
struct Poll {
    connection: String,
    host: String,
    owner: String,
    revision: Option<AccountRevision>,
    force: bool,
    callbacks: Vec<Callback>,
    again: bool,
    superseded: bool,
}

impl Poll {
    fn join(&mut self, force: bool) {
        self.again |= self.superseded || (force && !self.force);
    }
}

impl Workspace {
    pub(super) fn usage_settings(&self, id: &str) -> Settings {
        Settings {
            connection_id: Some(id.to_owned()),
            provider: self.provider(id).unwrap_or_default(),
            model: if id == self.connection() {
                self.settings().model.clone()
            } else {
                String::new()
            },
            ..Default::default()
        }
    }
    fn usage_identity(&self, id: &str) -> Option<(&str, &str)> {
        let fleet = &self.store.meta.fleet;
        let c = fleet.connection(id)?;
        Some((fleet.host_of(&c.environment_id), c.account_id.as_str()))
    }
    pub(super) fn usage_probe(&self) -> Value {
        if !self.ready {
            return Value::Null;
        }
        let settings = self.settings();
        let snap = self.reading(settings);
        let windows = self.limits_for(settings, snap.as_ref());
        json!({"checking":self.checking(settings),"error":self.usage_error(settings).is_some(),
            "limits":windows.iter().filter(|w|w.used_percent.is_some()).count(),
            "exhausted":windows.iter().any(|w|w.used_percent.is_some_and(|p|p>=100.)),
            "kept":snap.as_ref().is_some_and(|v|v.kept),
            "controls":self.control_probe(snap.as_ref()),
            "chatSpend":self.spend().and_then(Result::ok),
            "spendLimits":self.spend_limits().len(),
            "available":snap.is_some(),"credits":snap.is_some_and(|v|v.credits.is_some()),
            "live":self.usage.readings.revision(self.connection()).is_some(),
            "cache":self.usage.cache.is_some() && !self.usage.saving && !self.usage.dirty})
    }
    fn reading(&self, settings: &Settings) -> Option<UsageSnapshot> {
        self.usage.readings.get(settings)
    }
    pub(super) fn usage_error(&self, settings: &Settings) -> Option<&str> {
        self.usage
            .errors
            .get(&usage_key(settings))
            .map(|(_, e)| e.as_str())
    }
    pub(super) fn checking(&self, settings: &Settings) -> bool {
        self.usage.checking(&usage_key(settings))
    }
    fn renewing(&self, settings: &Settings) -> bool {
        self.usage_error(settings).is_none()
            && (self.checking(settings)
                || settings
                    .connection_id
                    .as_ref()
                    .is_some_and(|id| self.authenticated(id)))
    }
    pub(super) fn limits_for(
        &self,
        settings: &Settings,
        snapshot: Option<&UsageSnapshot>,
    ) -> Vec<LimitWindow> {
        let id = settings.connection_id.as_deref().unwrap_or_default();
        let expected = self.usage.shown.expected(settings.provider, id);
        quota::visible_limits(
            snapshot,
            settings,
            self.checking(settings),
            expected.as_deref(),
        )
    }
    fn known(&self) -> HashMap<String, Provider> {
        self.store
            .meta
            .fleet
            .connections
            .iter()
            .filter_map(|c| Some((c.id.clone(), self.provider(&c.id)?)))
            .collect()
    }
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn live_readings(&self) -> Vec<&Value> {
        let now = millis();
        let mut items = self
            .usage
            .updates
            .iter()
            .filter_map(|(id, v)| {
                let checked = v["snapshot"]["checkedAt"].as_u64()?;
                (self.local(id) && now.saturating_sub(checked.saturating_mul(1000)) <= 180_000)
                    .then_some(v)
            })
            .collect::<Vec<_>>();
        items.sort_by_key(|v| std::cmp::Reverse(v["snapshot"]["checkedAt"].as_u64()));
        items
    }
}
impl Studio {
    /// Coalesce identical polls. If a new force request arrives during a normal
    /// poll, finish the forced check before releasing its waiting consumers.
    pub(super) fn poll_usage(
        &mut self,
        settings: Settings,
        force: bool,
        done: Option<Callback>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = settings.connection_id.clone().unwrap_or_default();
        let ws = self.ws();
        let Some((host, owner)) = ws
            .usage_identity(&id)
            .filter(|_| ws.authenticated(&id) && ws.provider(&id) == Some(settings.provider))
        else {
            if let Some(done) = done {
                done(self, Err("Account unavailable.".into()), w, cx)
            }
            return;
        };
        let key = usage_key(&settings);
        if ws.usage.checking(&key) {
            let pending = self.ws_mut().usage.current(&key).unwrap();
            pending.join(force);
            pending.callbacks.extend(done);
            return;
        }
        let poll = Poll {
            connection: id.clone(),
            host: host.to_owned(),
            owner: owner.to_owned(),
            revision: ws.usage.readings.revision(&id).cloned(),
            force,
            callbacks: done.into_iter().collect(),
            again: false,
            superseded: false,
        };
        let scope = ws.usage.stamp.clone();
        let ticket = new_id();
        self.ws_mut().usage.begin(key.clone(), ticket.clone(), poll);
        self.request_with_id(
            ticket.clone(),
            "read_usage",
            json!({
                "connectionId":id,"provider":settings.provider,"model":settings.model,"force":force
            }),
            w,
            cx,
            move |s, result, w, cx| {
                if s.ws().usage.stamp != scope {
                    return;
                }
                let Some((poll, current)) = s.ws_mut().usage.finish(&key, &ticket) else {
                    return;
                };
                s.ws_mut().balance.changed();
                let ws = s.ws();
                let known = current
                    && ws.provider(&id) == Some(settings.provider)
                    && ws.usage_identity(&id) == Some((&poll.host, &poll.owner));
                let latest = ws.usage.readings.revision(&id);
                let stale = latest != poll.revision.as_ref();
                let changed = latest.is_some_and(|r| r.login_changed(poll.revision.as_ref()));
                let available = known && ws.authenticated(&id);
                let mut answer = Ok(Value::Null);
                if !available || poll.superseded {
                    #[cfg(not(target_family = "wasm"))]
                    if current && !available {
                        s.ws_mut().usage.retire_limit_reads(&id);
                    }
                    answer = Err("Account unavailable.".into());
                } else if !stale {
                    let parsed = result.and_then(|v| {
                        decode::<UsageSnapshot>(v)
                            .map_err(|_| "Usage was not reported by this CLI.".to_string())
                    });
                    match parsed {
                        Ok(snapshot) => {
                            if s.ws_mut().usage.readings.insert_if_current(
                                &settings,
                                snapshot,
                                poll.revision.as_ref(),
                            ) {
                                s.ws_mut().usage.errors.remove(&key);
                                s.keep_reading(&id, settings.model.is_empty(), cx);
                            } else {
                                #[cfg(not(target_family = "wasm"))]
                                s.ws_mut().usage.retire_limit_reads(&id);
                                answer = Err("The account changed.".into());
                            }
                        }
                        Err(e) => {
                            let first = s
                                .ws_mut()
                                .usage
                                .errors
                                .insert(key, (id.clone(), e.clone()))
                                .is_none();
                            answer = Err(e);
                            // Authentication may have lapsed. Only one recheck per
                            // failed period, so a permanently failing usage endpoint
                            // cannot create a login/usage cycle.
                            if first && s.ws().local(&id) {
                                s.check_account(id.clone(), w, cx)
                            }
                        }
                    }
                }
                if available && (poll.again || changed) {
                    let callbacks = poll.callbacks;
                    s.poll_usage(
                        settings,
                        true,
                        Some(Box::new(move |s, r, w, cx| {
                            for done in callbacks {
                                done(s, r.clone(), w, cx)
                            }
                        })),
                        w,
                        cx,
                    );
                } else {
                    for done in poll.callbacks {
                        done(s, answer.clone(), w, cx);
                    }
                }
                cx.notify();
            },
        );
    }
    fn keep_reading(&mut self, id: &str, remember: bool, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        ws.balance.changed();
        let settings = Settings {
            model: String::new(),
            ..ws.usage_settings(id)
        };
        let Some(snapshot) = ws.reading(&settings) else {
            return;
        };
        if remember && !snapshot.partial {
            let slots = quota::visible_limits(Some(&snapshot), &settings, false, None)
                .iter()
                .map(quota::limit_slot)
                .collect::<Vec<LimitSlot>>();
            let known = ws.known().into_keys().collect();
            ws.usage
                .shown
                .remember(settings.provider, id, &slots, Some(&known));
        }
        let _ = ws.workflow_action(studio_workflow::WorkflowAction::Usage {
            connection_id: id.to_string(),
            snapshot: json!(snapshot),
        });
        ws.report_changes(&[], cx);
        self.persist_usage(cx);
    }

    pub(super) fn live_usage(
        &mut self,
        host: &str,
        data: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = data["connectionId"].as_str().map(str::to_owned) else {
            return;
        };
        let ws = self.ws_mut();
        if !ws.usage.current_update(&id, &data) {
            return;
        }
        let previous = ws.usage.readings.revision(&id).cloned();
        let fleet = &ws.store.meta.fleet;
        if ws
            .usage
            .readings
            .update_from(data.clone(), millis(), |id, p| {
                fleet.owner(id).is_some_and(|a| a.provider == p)
                    && fleet
                        .connection(id)
                        .is_some_and(|c| fleet.host_of(&c.environment_id) == host)
            })
            != Ok(true)
        {
            return;
        }
        let changed = ws
            .usage
            .readings
            .revision(&id)
            .is_some_and(|r| r.login_changed(previous.as_ref()));
        ws.usage
            .errors
            .retain(|_, (connection, _)| connection != &id);
        let local = ws.local(&id);
        #[cfg(not(target_family = "wasm"))]
        if local {
            ws.usage.updates.insert(id.clone(), data.clone());
        }
        if changed {
            #[cfg(not(target_family = "wasm"))]
            ws.usage.retire_limit_reads(&id);
            ws.balance.retire_login(&id);
            ws.usage.accounts.remove(&id);
            ws.store.models.remove(&id);
            if local {
                ws.statuses.insert(
                    id.clone(),
                    json!({
                        "id":data["snapshot"]["provider"],"installed":true,
                        "auth":if data["authMode"].is_null(){"login"}else{"unknown"},
                        "detail":"Account changed. Checking sign-in…"
                    }),
                );
            }
        }
        #[cfg(not(target_family = "wasm"))]
        if local {
            ws.advertise();
        }
        self.keep_reading(&id, false, cx);
        if changed {
            if local {
                self.check_account(id, w, cx);
            } else if self.ws().authenticated(&id) {
                self.poll_usage(self.ws().usage_settings(&id), true, None, w, cx);
                if self.ws().connection() == id {
                    self.account_info(id, w, cx);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn refresh_readings(&mut self, force: bool, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if !ws.ready || ws.sync.closing {
            return;
        }
        let all = ws.page == Page::Connections || ws.panel == Some(Panel::Usage);
        let mut targets = Vec::new();
        if all {
            for c in &ws.store.meta.fleet.connections {
                if ws.authenticated(&c.id) {
                    targets.push(Settings {
                        model: String::new(),
                        ..ws.usage_settings(&c.id)
                    });
                }
            }
        }
        if ws.page == Page::Settings {
            targets.extend(ws.settings_balance_targets());
        }
        if ws.page == Page::Chats
            && (!all || !ws.settings().model.is_empty())
            && ws.authenticated(ws.connection())
        {
            targets.push(ws.usage_settings(ws.connection()));
        }
        for settings in targets {
            self.poll_usage(settings, force, None, w, cx);
        }
    }
    pub(super) fn refresh_usage(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.refresh_readings(true, w, cx)
    }
}
