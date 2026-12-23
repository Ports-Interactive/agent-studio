//! What a CLI at work tells of its account (src/lib/live-usage.ts, the core's live_usage.rs): the
//! limits its replies use, merged into the account's last reading limit by limit, so that its bars
//! move without the account being asked, and what is known of it only then.
use super::accounts::{LimitWindow, UsageSnapshot};
use gpui_kit::SharedString;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// What Claude last said of a limit it refused at, or is about to.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitStatus {
    /// `allowed`, `allowed_warning` or `rejected`.
    pub status: SharedString,
    /// Which limit, as its CLI names it: `five_hour` and `seven_day` are the whole account's.
    #[serde(default)]
    pub limit_type: Option<SharedString>,
    /// In seconds since 1970.
    #[serde(default)]
    pub resets_at: Option<f64>,
    #[serde(default)]
    pub using_overage: Option<bool>,
}

/// What is known of an account only while its CLIs run, which is never kept.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveAccount {
    /// Another once the login is another account's.
    #[serde(default)]
    pub account_changed: SharedString,
    #[serde(default)]
    pub plan_type: Option<SharedString>,
    #[serde(default)]
    pub limit_status: Option<LimitStatus>,
}

/// What a connection's CLI told (`AccountUpdate`), its limits and credits as a reading has them.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountUpdate {
    pub connection_id: SharedString,
    /// The start of its computer's app, within which `revision` counts up.
    pub epoch: SharedString,
    pub revision: u64,
    /// Counts the times the login changed.
    pub account_changed: u64,
    #[serde(default)]
    pub auth_mode: Option<SharedString>,
    #[serde(default)]
    pub plan_type: Option<SharedString>,
    #[serde(default)]
    pub credits_checked_at: Option<f64>,
    #[serde(default)]
    pub limit_status: Option<LimitStatus>,
    pub snapshot: UsageSnapshot,
}

/// Where an update stands among those of its connection.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    epoch: SharedString,
    revision: u64,
    account_changed: u64,
    checked_at: f64,
}

impl Mark {
    fn of(update: &AccountUpdate) -> Self {
        Self {
            epoch: update.epoch.clone(),
            revision: update.revision,
            account_changed: update.account_changed,
            checked_at: update.snapshot.checked_at,
        }
    }

    /// Whether the login changed since `earlier`.
    pub fn moved_since(&self, earlier: Option<&Mark>) -> bool {
        let same = |earlier: &Mark| {
            earlier.epoch == self.epoch && earlier.account_changed == self.account_changed
        };
        self.account_changed > 0 && !earlier.is_some_and(same)
    }
}

/// The newest update of each connection, so that one that comes late, or from a start of its
/// computer's app that is over, changes nothing (`AccountUpdateGate`).
#[derive(Debug, Default)]
pub struct Gate {
    latest: HashMap<SharedString, Mark>,
    over: HashMap<SharedString, HashSet<SharedString>>,
}

impl Gate {
    pub fn latest(&self, connection: &str) -> Option<&Mark> {
        self.latest.get(connection)
    }

    /// Whether `update` is newer than what was heard, as it is from now on.
    pub fn accepts(&mut self, update: &AccountUpdate) -> bool {
        let connection = &update.connection_id;
        let over = self.over.get(connection);
        if over.is_some_and(|over| over.contains(&update.epoch)) {
            return false;
        }
        if let Some(latest) = self.latest.get(connection) {
            let same = latest.epoch == update.epoch;
            if same && latest.revision >= update.revision {
                return false;
            }
            if !same {
                if update.snapshot.checked_at < latest.checked_at {
                    return false;
                }
                let over = self.over.entry(connection.clone()).or_default();
                over.insert(latest.epoch.clone());
            }
        }
        self.latest.insert(connection.clone(), Mark::of(update));
        true
    }
}

/// `next`, with what it leaves out as it was before.
fn credits(previous: Option<&Value>, next: &Value) -> Value {
    let Some(changed) = next.as_object() else {
        return previous.cloned().unwrap_or_default();
    };
    let previous = previous.filter(|previous| previous["kind"] == next["kind"]);
    let kept = |name: &str| previous.and_then(|previous| previous.get(name)).cloned();
    let merged = changed.iter().map(|(name, value)| {
        let value = match value {
            Value::Null => kept(name).unwrap_or_default(),
            value => value.clone(),
        };
        (name.clone(), value)
    });
    Value::Object(merged.collect())
}

/// A limit as `old` had it, with what `new` says of it.
fn renewed(old: Option<&LimitWindow>, new: &LimitWindow, at: f64) -> LimitWindow {
    let mut limit = new.clone();
    limit.checked_at = Some(at);
    let Some(old) = old else {
        return limit;
    };
    if new.used_percent.is_none() {
        limit.used_percent = old.used_percent;
        limit.checked_at = old.checked_at.or(Some(at));
    }
    if new.window_minutes.is_none() {
        limit.label = old.label.clone();
        limit.window_minutes = old.window_minutes;
    }
    if new.model.is_none() {
        limit.model = old.model.clone();
    }
    if new.resets_at.is_null() {
        limit.resets_at = old.resets_at.clone();
    }
    limit
}

/// The reading of an account after `update` (`mergeLiveUsage`): the limits it names as it has them,
/// the others as they were read. Without a reading before it, which limits the account has stays
/// unknown until it is asked, so what is made of the update alone is `partial`.
pub fn merged(previous: Option<&UsageSnapshot>, update: &AccountUpdate) -> UsageSnapshot {
    let told = &update.snapshot;
    let previous = previous.filter(|previous| {
        previous.connection_id.as_ref() == Some(&update.connection_id)
            && previous.provider == told.provider
    });
    let mut windows: Vec<LimitWindow> = Vec::new();
    for window in previous.into_iter().flat_map(|previous| {
        let read = Some(previous.checked_at);
        previous.windows.iter().map(move |window| LimitWindow {
            checked_at: window.checked_at.or(read),
            ..window.clone()
        })
    }) {
        windows.push(window);
    }
    for window in &told.windows {
        let at = window.checked_at.unwrap_or(told.checked_at);
        match windows.iter_mut().find(|known| known.id == window.id) {
            Some(old) if old.checked_at.is_some_and(|read| at < read) => {}
            Some(old) => *old = renewed(Some(old), window, at),
            None => windows.push(renewed(None, window, at)),
        }
    }
    let credits_read = previous.map(|previous| {
        let read = previous.credits_checked_at;
        read.unwrap_or(previous.checked_at)
    });
    let credits_told = update
        .credits_checked_at
        .filter(|told| *told >= credits_read.unwrap_or(0.));
    let before = previous.map(|previous| &previous.credits);
    UsageSnapshot {
        credits_checked_at: credits_told
            .or(previous.and_then(|previous| previous.credits_checked_at)),
        partial: previous.is_none_or(|previous| previous.partial),
        kept: previous.is_some_and(|previous| previous.kept),
        live: Some(LiveAccount {
            account_changed: format!("{}:{}", update.epoch, update.account_changed).into(),
            plan_type: update.plan_type.clone(),
            limit_status: update.limit_status.clone(),
        }),
        connection_id: Some(update.connection_id.clone()),
        provider: told.provider.clone(),
        checked_at: previous.map_or(told.checked_at, |previous| {
            previous.checked_at.max(told.checked_at)
        }),
        windows,
        context: previous.and_then(|previous| previous.context.clone()),
        credits: match credits_told {
            Some(_) => credits(before, &told.credits),
            None => before.cloned().unwrap_or_default(),
        },
        detail: told.detail.clone(),
    }
}

/// How an account's reading and the updates of it stand together (`snapshotFor` in
/// src/lib/usage.ts): the newest of `readings`, whichever model each was read for, since limits are
/// the account's. Live updates name only the limits they concern, so the account's others are
/// those its newest reading of all of them lists, each as old as that.
pub fn latest<'a>(
    readings: impl Iterator<Item = &'a UsageSnapshot> + Clone,
) -> Option<UsageSnapshot> {
    let newest = |readings: &mut dyn Iterator<Item = &'a UsageSnapshot>| {
        readings.reduce(|one, other| match other.checked_at > one.checked_at {
            true => other,
            false => one,
        })
    };
    let mut latest = newest(&mut readings.clone())?.clone();
    if latest.partial
        && let Some(whole) = newest(&mut readings.filter(|reading| !reading.partial))
    {
        let known = |window: &LimitWindow| latest.windows.iter().any(|own| own.id == window.id);
        let others = whole.windows.iter().filter(|window| !known(window));
        let others = others.map(|window| LimitWindow {
            checked_at: window.checked_at.or(Some(whole.checked_at)),
            ..window.clone()
        });
        let others: Vec<LimitWindow> = others.collect();
        latest.windows.extend(others);
        latest.partial = false;
    }
    Some(latest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn update(more: Value) -> AccountUpdate {
        let mut update = json!({
            "connectionId": "c", "epoch": "one", "revision": 1, "accountChanged": 0,
            "authMode": null, "planType": null, "creditsCheckedAt": null, "limitStatus": null,
            "snapshot": {
                "provider": "codex", "checkedAt": 100, "credits": null, "context": null,
                "detail": "Live", "windows": [],
            },
        });
        let more = more.as_object().unwrap().clone();
        update.as_object_mut().unwrap().extend(more);
        serde_json::from_value(update).unwrap()
    }

    fn snapshot(checked_at: f64, windows: Value) -> Value {
        json!({ "provider": "codex", "checkedAt": checked_at, "connectionId": "c",
            "credits": null, "context": null, "detail": "", "windows": windows })
    }

    fn week(used: Value, more: Value) -> Value {
        let mut week = json!({
            "id": "week", "label": "Weekly", "usedPercent": used, "resetsAt": 900,
            "windowMinutes": 10080, "model": null, "bucket": "codex",
        });
        let more = more.as_object().unwrap().clone();
        week.as_object_mut().unwrap().extend(more);
        week
    }

    #[test]
    fn only_a_newer_update_of_the_same_start_or_of_a_later_one_counts() {
        let mut gate = Gate::default();
        let at = |epoch: &str, revision: u64, checked: u64| {
            update(json!({ "epoch": epoch, "revision": revision,
                "snapshot": snapshot(checked as f64, json!([])) }))
        };
        assert!(gate.accepts(&at("one", 2, 100)));
        assert!(!gate.accepts(&at("one", 2, 100)), "told twice");
        assert!(!gate.accepts(&at("one", 1, 100)), "late");
        assert!(!gate.accepts(&at("two", 1, 90)), "of an earlier start");
        assert!(gate.accepts(&at("two", 1, 110)));
        assert!(!gate.accepts(&at("one", 9, 120)), "that start is over");
        let two = gate.latest("c").unwrap().clone();
        let moved = Mark {
            account_changed: 1,
            ..two.clone()
        };
        assert!(moved.moved_since(Some(&two)) && moved.moved_since(None));
        assert!(!moved.moved_since(Some(&moved)) && !two.moved_since(None));
    }

    #[test]
    fn an_update_changes_the_limits_it_names_and_keeps_the_others() {
        let read: UsageSnapshot = serde_json::from_value(snapshot(
            50.,
            json!([
                week(json!(40), json!({})),
                week(
                    json!(7),
                    json!({ "id": "short", "label": "5-hour", "windowMinutes": 300 })
                ),
            ]),
        ))
        .unwrap();
        let sparse = week(
            json!(41),
            json!({ "label": "1-week", "windowMinutes": null, "resetsAt": null }),
        );
        let told = update(json!({ "snapshot": snapshot(100., json!([sparse])) }));
        let after = merged(Some(&read), &told);
        assert!(!after.partial);
        assert_eq!(after.checked_at, 100.);
        let of = |id: &str| after.windows.iter().find(|window| window.id == id).unwrap();
        let week_now = of("week");
        assert_eq!(week_now.used_percent, Some(41.));
        assert_eq!(
            (week_now.label.as_ref(), week_now.window_minutes),
            ("Weekly", Some(10_080.))
        );
        assert_eq!(
            (&week_now.resets_at, week_now.checked_at),
            (&json!(900), Some(100.))
        );
        assert_eq!(
            (of("short").used_percent, of("short").checked_at),
            (Some(7.), Some(50.))
        );

        // Without a share, what was read of it stays, as old as it was.
        let silent = week(Value::Null, json!({ "resetsAt": 950 }));
        let told = update(json!({ "snapshot": snapshot(120., json!([silent])) }));
        let silent = merged(Some(&after), &told);
        assert_eq!(silent.windows[0].used_percent, Some(41.));
        assert_eq!(silent.windows[0].checked_at, Some(100.));
        assert_eq!(silent.windows[0].resets_at, json!(950));

        // One older than what is known changes nothing.
        let told =
            update(json!({ "snapshot": snapshot(90., json!([week(json!(12), json!({}))])) }));
        assert_eq!(
            merged(Some(&after), &told).windows[0].used_percent,
            Some(41.)
        );

        let alone = merged(None, &told);
        assert!(alone.partial, "which limits the account has stays unknown");
        let other = UsageSnapshot {
            connection_id: Some("other".into()),
            ..read
        };
        assert_eq!(merged(Some(&other), &told).windows.len(), 1);
    }

    #[test]
    fn credits_change_with_an_update_that_read_them() {
        let codex = |balance: Value, resets: Value| {
            json!({ "kind": "codex", "balance": balance, "hasCredits": true, "unlimited": null,
                "resetCredits": resets })
        };
        let mut read = snapshot(50., json!([]));
        read["credits"] = codex(json!(12), json!(2));
        let read: UsageSnapshot = serde_json::from_value(read).unwrap();
        let told = |at: Value, credits: Value| {
            let mut told = snapshot(100., json!([]));
            told["credits"] = credits;
            update(json!({ "creditsCheckedAt": at, "snapshot": told }))
        };
        let after = merged(
            Some(&read),
            &told(json!(100), codex(json!(11), Value::Null)),
        );
        assert_eq!(after.credits, codex(json!(11), json!(2)));
        assert_eq!(after.credits_checked_at, Some(100.));
        let late = merged(Some(&read), &told(json!(40), codex(json!(1), json!(0))));
        assert_eq!(
            (late.credits, late.credits_checked_at),
            (read.credits.clone(), None)
        );
        let silent = merged(Some(&read), &told(Value::Null, Value::Null));
        assert_eq!(silent.credits, read.credits);
    }

    #[test]
    fn the_newest_reading_stands_with_the_limits_it_leaves_out() {
        let read = |at: f64, partial: bool, windows: Value| -> UsageSnapshot {
            let mut read = snapshot(at, windows);
            read["partial"] = partial.into();
            serde_json::from_value(read).unwrap()
        };
        let whole = read(
            50.,
            false,
            json!([
                week(json!(40), json!({})),
                week(json!(3), json!({ "id": "short" }))
            ]),
        );
        let told = read(
            90.,
            true,
            json!([week(json!(44), json!({ "checkedAt": 90 }))]),
        );
        let readings = [whole.clone(), told.clone()];
        let stands = latest(readings.iter()).unwrap();
        assert!(!stands.partial);
        let shares: Vec<_> = stands
            .windows
            .iter()
            .map(|window| (window.used_percent, window.checked_at))
            .collect();
        assert_eq!(shares, [(Some(44.), Some(90.)), (Some(3.), Some(50.))]);
        assert!(latest([told].iter()).unwrap().partial);
        let newer = read(95., false, json!([]));
        let stands = latest([newer, whole].iter()).unwrap();
        assert!(stands.windows.is_empty());
        assert!(latest([].iter()).is_none());
    }
}
