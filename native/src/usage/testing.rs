//! Readings and replies the tests of this area make.
use crate::model::{
    Provider,
    accounts::{LimitWindow, UsageSnapshot},
};
use serde_json::Value;

pub fn limit(
    id: &str,
    label: &str,
    used: Option<f64>,
    resets_at: Value,
    minutes: f64,
    model: Option<&str>,
) -> LimitWindow {
    LimitWindow {
        id: id.to_owned().into(),
        label: label.to_owned().into(),
        used_percent: used,
        resets_at,
        window_minutes: Some(minutes),
        model: model.map(|model| model.to_owned().into()),
        ..LimitWindow::default()
    }
}

pub fn reading(provider: Provider, checked_at: f64, windows: Vec<LimitWindow>) -> UsageSnapshot {
    let named = |mut window: LimitWindow| {
        if window.bucket.is_empty() {
            window.bucket = provider.id().into();
        }
        window
    };
    UsageSnapshot {
        provider: provider.id().into(),
        checked_at,
        windows: windows.into_iter().map(named).collect(),
        ..UsageSnapshot::default()
    }
}
