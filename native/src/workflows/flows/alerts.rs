//! The alerts of runs, which this device shows once each.
use super::Flows;
use crate::{
    format::{self, Millis},
    settings::{Tells, tells_of},
};
use agent_studio_core::workflows::model::{Alert, AlertKind, Summary};
use gpui_kit::{AppContext as _, Context};
use serde_json::{Value, json};
use std::sync::Arc;

/// Which alerts this device has shown, by their ids.
const RECEIPTS: &str = "agent-studio.workflow-alerts";
/// An alert older than this says nothing new.
const ALERT_AGE: Millis = 10 * 60 * 1000;
const RECEIPTS_KEPT: usize = 500;

impl Flows {
    /// Shows each alert a run raised once on this device, unless the run is on screen in front of
    /// the user already.
    pub(super) fn alert_once(&mut self, alerts: &[(Arc<Summary>, Alert)], cx: &mut Context<Self>) {
        let mut seen: Vec<String> = self.device.read(cx).read(RECEIPTS).unwrap_or_default();
        let known = seen.len();
        for (summary, alert) in alerts {
            if seen.contains(&alert.id) {
                continue;
            }
            seen.push(alert.id.clone());
            let at = format::parse(&alert.at);
            let recent = at.is_some_and(|at| at > self.now(cx) - ALERT_AGE);
            let in_view = cx.active_window().is_some() && self.shows(&summary.id, cx);
            if !recent || in_view || !tells_of(Tells::Workflows, cx) {
                continue;
            }
            let body = match alert.kind {
                AlertKind::Question => format!("Question: {}", alert.text),
                _ => alert.text.clone(),
            };
            let kind = match alert.kind {
                AlertKind::Question => "attention",
                AlertKind::Failed => "error",
                _ => "complete",
            };
            let notice = json!({ "notice": {
                "kind": kind, "workflowId": summary.id,
                "tag": format!("{}:workflow:{}", summary.id, alert.id),
                "title": alert.title, "body": body,
            } });
            let shown = self.client.call::<Value>("desktop_notification", notice);
            cx.background_spawn(shown).detach();
        }
        if seen.len() > known {
            let kept = seen.split_off(seen.len().saturating_sub(RECEIPTS_KEPT));
            let device = self.device.clone();
            device.update(cx, |device, cx| device.write(RECEIPTS, &kept, cx));
        }
    }
}
