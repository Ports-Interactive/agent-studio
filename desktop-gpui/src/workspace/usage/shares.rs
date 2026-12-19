//! The selected chat's measured shares can also appear in the compact
//! composer. They change when the worker replaces a ledger, a period rolls
//! over, or the current account changes. Avoid walking it on each frame.
use super::{HashMap, LimitWindow, Value, quota};
use std::sync::Weak;

#[derive(Default)]
pub(super) struct Shares {
    ledger: Weak<Vec<quota::LimitUse>>,
    account: String,
    windows: HashMap<String, (Value, f64)>,
}

impl Shares {
    pub(super) fn for_window(
        &mut self,
        ledger: &quota::LimitUses,
        owner: String,
        window: &LimitWindow,
    ) -> f64 {
        if self.ledger.as_ptr() != std::sync::Arc::as_ptr(ledger) || self.account != owner {
            self.ledger = std::sync::Arc::downgrade(ledger);
            self.account = owner;
            self.windows.clear();
        }
        if let Some((reset, share)) = self.windows.get(&window.id)
            && *reset == window.resets_at
        {
            return *share;
        }
        let share = quota::window_share(ledger, &self.account, window);
        self.windows
            .insert(window.id.clone(), (window.resets_at.clone(), share));
        share
    }
}

#[cfg(test)]
mod tests {
    use super::{LimitWindow, Shares, quota};
    use serde_json::json;
    use std::sync::Arc;

    #[test]
    fn a_reset_account_or_worker_revision_replaces_only_current_shares() {
        let mut uses = Arc::new(vec![quota::LimitUse {
            account: "owner".into(),
            account_name: "My account".into(),
            window: "weekly".into(),
            label: "Weekly".into(),
            reset: Some(1800000000000),
            percent: 4.,
            alone: 4.,
            left: 4.,
        }]);
        let mut window = LimitWindow {
            id: "weekly".into(),
            label: "Weekly".into(),
            resets_at: json!(1800000000),
            used_percent: Some(50.),
            ..Default::default()
        };
        let mut cache = Shares::default();
        assert_eq!(cache.for_window(&uses, "owner".into(), &window), 4.);
        assert_eq!(cache.for_window(&uses, "owner".into(), &window), 4.);
        assert_eq!(cache.for_window(&uses, "changed".into(), &window), 0.);
        assert_eq!(cache.for_window(&uses, "owner".into(), &window), 4.);
        Arc::make_mut(&mut uses)[0].left = 2.;
        assert_eq!(cache.for_window(&uses, "owner".into(), &window), 2.);
        window.resets_at = json!(1800000600);
        assert_eq!(cache.for_window(&uses, "owner".into(), &window), 0.);
    }
}
