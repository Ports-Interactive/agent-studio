//! Persist only the changed preference keys. A later edit from another
//! device wins over a failed save on this one.
use super::*;

#[derive(Debug)]
struct Change {
    key: &'static str,
    before: Option<Value>,
    after: Option<Value>,
}
impl Change {
    fn new(preferences: &Value, key: &'static str, after: Option<Value>) -> Self {
        Self {
            key,
            before: preferences.get(key).cloned(),
            after,
        }
    }
}

#[derive(Debug)]
struct Edit(Vec<Change>);
#[cfg(test)]
mod tests;
impl Edit {
    fn new(meta: &domain::Meta, toggle: &Toggle) -> Option<Self> {
        let prefs = &meta.preferences;
        if !prefs.is_object() {
            return None;
        }
        let changes = match toggle {
            Toggle::Enabled => vec![Change::new(
                prefs,
                ENABLED,
                (prefs[ENABLED] != true).then_some(Value::Bool(true)),
            )],
            Toggle::Include(target) => {
                let fleet = &meta.fleet;
                fleet.connection(target)?;
                let excluded = quota::excluded_connections(prefs, fleet);
                let mut next = Vec::new();
                let mut seen = HashSet::new();
                // Preserve the 1.x Set insertion order. The legacy form
                // excludes the account on every computer, in fleet order.
                if let Some(stored) = prefs[EXCLUDE].as_array() {
                    let known = fleet
                        .connections
                        .iter()
                        .map(|c| c.id.as_str())
                        .collect::<HashSet<_>>();
                    for id in stored.iter().filter_map(Value::as_str) {
                        if id != target && known.contains(id) && seen.insert(id) {
                            next.push(id);
                        }
                    }
                } else {
                    for c in &fleet.connections {
                        if &c.id != target && excluded.contains(&c.id) && seen.insert(c.id.as_str())
                        {
                            next.push(&c.id);
                        }
                    }
                }
                if !excluded.contains(target) {
                    next.push(target);
                }
                vec![
                    Change::new(prefs, EXCLUDE, (!next.is_empty()).then(|| json!(next))),
                    Change::new(prefs, LEGACY, None),
                ]
            }
        };
        Some(Self(changes))
    }
    fn current(&self, prefs: &Value) -> bool {
        self.0
            .iter()
            .all(|change| prefs.get(change.key) == change.after.as_ref())
    }
    fn write(&self, prefs: &mut Value, rollback: bool) {
        let Some(fields) = prefs.as_object_mut() else {
            return;
        };
        for change in &self.0 {
            match if rollback {
                &change.before
            } else {
                &change.after
            } {
                Some(v) => {
                    fields.insert(change.key.into(), v.clone());
                }
                None => {
                    fields.remove(change.key);
                }
            }
        }
    }
}

impl Studio {
    pub(super) fn change_balance(
        &mut self,
        toggle: &Toggle,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        if ws.balance.busy || !ws.ready || ws.sync.closing {
            return;
        }
        let Some(edit) = Edit::new(&ws.store.meta, toggle) else {
            self.ws_mut().balance.failed = true;
            return;
        };
        let scope = ws.instance.clone();
        let current = ws.active.clone();
        let revision = ws.balance.intent;
        let master = matches!(toggle, Toggle::Enabled);
        let ws = self.ws_mut();
        ws.balance.busy = true;
        ws.balance.failed = false;
        edit.write(&mut ws.store.meta_mut().preferences, false);
        self.after_save(
            w,
            cx,
            Box::new(move |s, result, _, cx| {
                if s.ws().instance != scope {
                    return;
                }
                let filled = s.draft_has_content(cx);
                let ws = s.ws_mut();
                ws.balance.busy = false;
                ws.balance.failed = result.is_err();
                if edit.current(&ws.store.meta.preferences) {
                    if result.is_err() {
                        edit.write(&mut ws.store.meta_mut().preferences, true);
                    } else if master
                        && ws.active == current
                        && ws.balance.intent == revision
                        && !current.is_empty()
                        && ws.selected().is_none()
                    {
                        if !ws.balance_enabled() {
                            ws.pin_balance();
                        } else if !filled {
                            let computer = ws.computer_id().to_owned();
                            ws.balance.follow(&current, &computer);
                        }
                    }
                }
                if !ws.balance_enabled() {
                    ws.balance.settings_targets.clear();
                    ws.balance.pools.get_mut().clear();
                }
                ws.balance.changed();
                cx.notify();
            }),
        );
    }
}
