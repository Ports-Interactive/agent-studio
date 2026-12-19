//! Optional CLI notices and confirmed account operations. Reset keys stay in
//! memory on the originating client for the lifetime of one account binding.
use crate::{DateLabels, DateStyle, UsageSnapshot, can_reset_usage};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;
use studio_domain::Provider;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Messages {
    feature_enabled: bool,
    messages: Vec<Message>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Message {
    message_id: String,
    message_body: String,
    archived_at: Option<Value>,
}

pub fn workspace_notices(reply: Value) -> Vec<String> {
    let Ok(Messages {
        feature_enabled: true,
        messages,
    }) = serde_json::from_value(reply)
    else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    messages
        .into_iter()
        .filter_map(|mut message| {
            if message.archived_at.is_some()
                || message.message_id.is_empty()
                || message.message_body.is_empty()
                || !seen.insert(message.message_id)
            {
                return None;
            }
            message
                .message_body
                .retain(|c| !c.is_control() || matches!(c, '\n' | '\t'));
            (!message.message_body.is_empty()).then_some(message.message_body)
        })
        .collect()
}

pub fn account_note(snapshot: Option<&UsageSnapshot>) -> Option<String> {
    let snap = snapshot?;
    let live = snap.live.as_ref()?;
    if snap.provider == Provider::Codex {
        return live["planType"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|p| format!("Plan: {p}"));
    }
    if snap.provider != Provider::Claude {
        return None;
    }
    let limit = &live["limitStatus"];
    let mut text = match limit["status"].as_str()? {
        "rejected" => "Claude reported a rate limit.",
        "allowed_warning" => "Claude reports that usage is approaching a limit.",
        _ => return None,
    }
    .to_owned();
    if limit["usingOverage"] == true {
        text.push_str(" Extra usage is active.");
    }
    if let Some(ms) = limit["resetsAt"]
        .as_i64()
        .filter(|v| *v > 0)
        .and_then(|v| v.checked_mul(1000))
    {
        let labels = DateLabels::default();
        if let (Some(date), Some(time)) = (
            labels.local(ms, DateStyle::NumericDate),
            labels.local(ms, DateStyle::TimeWithSeconds),
        ) {
            text.push_str(&format!(" Resets {date}, {time}."));
        }
    }
    Some(text)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum ResetOutcome {
    Reset,
    AlreadyRedeemed,
    NoCredit,
    NothingToReset,
}

#[derive(Default)]
enum Attempt {
    #[default]
    Ready,
    Waiting {
        key: String,
        ticket: String,
    },
    Uncertain {
        key: String,
        error: String,
    },
    Received(ResetOutcome),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetReceipt {
    RefreshLimits,
    Unconfirmed,
}

/// A delivery failure cannot be retried with a fresh key. The host owns
/// eligibility and performs the check on the same process as the redemption.
#[derive(Default)]
pub struct ResetCredit(Attempt);

impl ResetCredit {
    pub fn pending(&self) -> bool {
        matches!(self.0, Attempt::Waiting { .. })
    }
    pub fn retry(&self) -> bool {
        matches!(self.0, Attempt::Uncertain { .. })
    }
    pub fn eligible(&self, snapshot: Option<&UsageSnapshot>) -> bool {
        self.retry() || can_reset_usage(snapshot)
    }
    pub fn message(&self) -> Option<&str> {
        use ResetOutcome::*;
        match &self.0 {
            Attempt::Ready | Attempt::Waiting { .. } => None,
            Attempt::Uncertain { error, .. } => Some(error),
            Attempt::Received(outcome) => Some(match outcome {
                Reset => "One reset credit used. Refreshing account limits…",
                AlreadyRedeemed => "This reset was already applied. Refreshing account limits…",
                NoCredit => "No reset credit is available.",
                NothingToReset => "No usage window is eligible for a reset.",
            }),
        }
    }
    pub fn confirmed(&mut self, snapshot: Option<&UsageSnapshot>, ticket: String) -> Option<Value> {
        if self.pending() || !self.eligible(snapshot) {
            return None;
        }
        let key = match &self.0 {
            Attempt::Uncertain { key, .. } => key.clone(),
            _ => studio_domain::new_id(),
        };
        let args = json!({"action":"consumeResetCredit","confirmed":true,"idempotencyKey":key});
        self.0 = Attempt::Waiting { key, ticket };
        Some(args)
    }
    /// None for late replies from a different request or retired profile.
    pub fn receive(&mut self, ticket: &str, reply: Result<Value, String>) -> Option<ResetReceipt> {
        let Attempt::Waiting {
            key,
            ticket: current,
        } = &self.0
        else {
            return None;
        };
        if ticket != current {
            return None;
        }
        let reason = "Reset outcome is unconfirmed. Retry this same attempt.";
        match reply.and_then(|mut value| {
            serde_json::from_value(value.get_mut("outcome").map_or(Value::Null, Value::take))
                .map_err(|_| reason.to_owned())
        }) {
            Ok(outcome) => {
                self.0 = Attempt::Received(outcome);
                Some(ResetReceipt::RefreshLimits)
            }
            Err(error) => {
                let error = error.strip_prefix("Error: ").unwrap_or(&error).trim();
                let error = if error.is_empty() { reason } else { error };
                self.0 = Attempt::Uncertain {
                    key: key.clone(),
                    error: error.to_owned(),
                };
                Some(ResetReceipt::Unconfirmed)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ResetCredit, ResetReceipt, account_note, workspace_notices};
    use crate::{LimitWindow, UsageSnapshot};
    use serde_json::{Value, json};
    use studio_domain::Provider;

    fn sample() -> UsageSnapshot {
        UsageSnapshot {
            provider: Provider::Codex,
            windows: vec![LimitWindow {
                window_minutes: Some(300),
                used_percent: Some(90.),
                bucket: "codex".into(),
                ..Default::default()
            }],
            credits: Some(json!({"kind":"codex","resetCredits":1})),
            ..Default::default()
        }
    }

    #[test]
    fn only_core_windows_enable_a_new_confirmation() {
        let mut reset = ResetCredit::default();
        let mut reading = sample();
        for (provider, credits, bucket, minutes, used, allowed) in [
            (Provider::Claude, 1, "codex", 300, 100., false),
            (Provider::Codex, 0, "codex", 300, 100., false),
            (Provider::Codex, 1, "spark", 300, 100., false),
            (Provider::Codex, 1, "codex", 301, 100., false),
            (Provider::Codex, 1, "codex", 300, 89.99, false),
            (Provider::Codex, 1, "codex", 300, 90., true),
            (Provider::Codex, 1, "codex", 10080, 100., true),
        ] {
            reading.provider = provider;
            reading.credits.as_mut().unwrap()["resetCredits"] = json!(credits);
            reading.windows[0].bucket = bucket.into();
            reading.windows[0].window_minutes = Some(minutes);
            reading.windows[0].used_percent = Some(used);
            assert_eq!(reset.eligible(Some(&reading)), allowed);
            if !allowed {
                assert_eq!(reset.confirmed(Some(&reading), "no".into()), None);
            }
        }
        assert_eq!(reset.confirmed(None, "no".into()), None);
        assert!(!reset.pending() && !reset.retry());
    }

    #[test]
    fn late_duplicate_and_unknown_receipts_never_open_a_second_redemption() {
        let mut reset = ResetCredit::default();
        let first = reset.confirmed(Some(&sample()), "a".into()).unwrap();
        assert!(uuid::Uuid::parse_str(first["idempotencyKey"].as_str().unwrap()).is_ok());
        assert_eq!(first["confirmed"], true);
        assert!(reset.pending());
        assert_eq!(reset.confirmed(Some(&sample()), "b".into()), None);
        assert_eq!(reset.receive("other", Ok(json!({"outcome":"reset"}))), None);
        assert_eq!(
            reset.receive("a", Err("Error: Lost connection.".into())),
            Some(ResetReceipt::Unconfirmed)
        );
        assert_eq!(reset.message(), Some("Lost connection."));
        assert!(reset.retry());
        let replay = reset.confirmed(None, "b".into()).unwrap();
        assert_eq!(first, replay);
        assert_eq!(reset.receive("a", Ok(json!({"outcome":"reset"}))), None);
        assert!(reset.pending());
        assert_eq!(
            reset.receive("b", Ok(json!({"outcome":"unknown"}))),
            Some(ResetReceipt::Unconfirmed)
        );
        assert_eq!(reset.confirmed(None, "c".into()), Some(first.clone()));
        assert_eq!(
            reset.receive("c", Ok(Value::Null)),
            Some(ResetReceipt::Unconfirmed)
        );
        assert_eq!(reset.confirmed(None, "d".into()), Some(first.clone()));
        assert_eq!(
            reset.receive("d", Ok(json!({"outcome":"alreadyRedeemed"}))),
            Some(ResetReceipt::RefreshLimits)
        );
        assert!(!reset.retry() && !reset.pending());
        assert!(!reset.eligible(None));
        assert_ne!(reset.confirmed(Some(&sample()), "e".into()), Some(first));
    }

    #[test]
    fn explicit_outcomes_are_distinct_and_do_not_retry() {
        for (wire, message) in [
            ("reset", "One reset credit used."),
            ("alreadyRedeemed", "This reset was already applied."),
            ("noCredit", "No reset credit is available."),
            ("nothingToReset", "No usage window is eligible"),
        ] {
            let mut reset = ResetCredit::default();
            assert!(reset.confirmed(Some(&sample()), "a".into()).is_some());
            assert_eq!(
                reset.receive("a", Ok(json!({"outcome":wire}))),
                Some(ResetReceipt::RefreshLimits)
            );
            assert!(reset.message().unwrap().starts_with(message));
            assert!(!reset.retry());
        }
    }

    #[test]
    fn plain_deduplicated_notices_only_from_enabled_workspaces() {
        let long = "ü".repeat(48_000);
        let mut reply = json!({"featureEnabled":true,"messages":[
            {"messageId":"a","messageBody":"<script>\u{0}\n\t</script>"},
            {"messageId":"b","messageBody":long},
            {"messageId":"a","messageBody":"duplicate"},
            {"messageId":"archived","messageBody":"old","archivedAt":1}
        ]});
        assert_eq!(
            workspace_notices(reply.clone()),
            ["<script>\n\t</script>", &long]
        );
        reply["featureEnabled"] = json!(false);
        assert!(workspace_notices(reply.clone()).is_empty());
        reply["featureEnabled"] = json!(true);
        reply["messages"][0]["messageBody"] = json!(7);
        assert!(workspace_notices(reply).is_empty());
    }

    #[test]
    fn live_claude_limit_notices_and_codex_plan_are_separate() {
        let mut snap = sample();
        snap.live = Some(
            json!({"planType":"enterprise","limitStatus":{"status":"rejected","usingOverage":true,"resetsAt":1797739642}}),
        );
        assert_eq!(account_note(Some(&snap)).unwrap(), "Plan: enterprise");
        snap.provider = Provider::Claude;
        assert!(
            account_note(Some(&snap))
                .unwrap()
                .starts_with("Claude reported a rate limit. Extra usage is active. Resets ")
        );
        snap.live = Some(json!({"limitStatus":{"status":"allowed_warning"}}));
        assert_eq!(
            account_note(Some(&snap)).unwrap(),
            "Claude reports that usage is approaching a limit."
        );
        for status in ["allowed", "unknown"] {
            snap.live = Some(json!({"limitStatus":{"status":status}}));
            assert!(account_note(Some(&snap)).is_none());
        }
    }
}
