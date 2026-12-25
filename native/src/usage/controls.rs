//! AccountControls.svelte: what an account says beside its limits. Claude's own word on a limit it
//! refuses at, and for Codex the plan, its workspace's notices, and a reset credit, which is used only
//! after a confirmation and never twice for one.
use super::{credits::Credits, state};
use crate::{
    format::{self, Look},
    kit::{self, Child, el},
    model::{
        HasModel, Provider,
        accounts::{UsageKey, UsageSnapshot},
        live_usage::LimitStatus,
    },
};
use gpui_kit::{App, Context, ElementId, Entity, SharedString, Task, Window};
use serde::Deserialize;
use serde_json::json;

/// What the service answers to a reset.
#[derive(Deserialize)]
struct Reset {
    #[serde(default)]
    outcome: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Notices {
    #[serde(default)]
    messages: Vec<Notice>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Notice {
    message_body: SharedString,
}

/// The account whose controls these are.
#[derive(Clone, Debug, PartialEq)]
pub struct Whose {
    pub provider: Provider,
    pub connection: SharedString,
    pub name: SharedString,
    /// It cannot be asked now.
    pub disabled: bool,
}

/// What the controls of an account hold while they are drawn.
pub struct Controls {
    whose: Whose,
    /// Which login they were made for.
    login: SharedString,
    notices: Vec<SharedString>,
    result: Option<SharedString>,
    busy: bool,
    asking: Option<Task<()>>,
}

/// Whether a reset credit helps: one is there, and a limit is nearly used up (`canResetUsage`).
fn can_reset(snapshot: Option<&UsageSnapshot>) -> bool {
    let Some(snapshot) = snapshot.filter(|snapshot| snapshot.provider == "codex") else {
        return false;
    };
    let has_credit = matches!(
        Credits::of(snapshot),
        Some(Credits::Codex { reset_credits: Some(count), .. }) if count > 0.
    );
    has_credit
        && snapshot.windows.iter().any(|window| {
            window.bucket == "codex"
                && matches!(window.window_minutes, Some(300. | 10_080.))
                && window.used_percent.unwrap_or(0.) >= 90.
        })
}

/// What Claude said of a limit, unless it lets the account go on.
fn claude_says(status: &LimitStatus) -> Option<String> {
    let said = match status.status.as_ref() {
        "allowed" => return None,
        "rejected" => "Claude reported a rate limit.",
        _ => "Claude reports that usage is approaching a limit.",
    };
    let extra = match status.using_overage {
        Some(true) => " Extra usage is active.",
        _ => "",
    };
    let resets = status.resets_at.filter(|at| *at > 0.).map(|at| {
        let at = format::time((at * 1000.) as format::Millis, Look::Moment);
        format!(" Resets {at}.")
    });
    Some(format!("{said}{extra}{}", resets.unwrap_or_default()))
}

impl Controls {
    fn new(whose: Whose, login: SharedString, cx: &mut Context<Self>) -> Self {
        let mut controls = Self {
            whose,
            login,
            notices: Vec::new(),
            result: None,
            busy: false,
            asking: None,
        };
        controls.read_notices(cx);
        controls
    }

    /// Begins anew once they are another account's, another login's, or it can be asked again.
    fn follow(&mut self, whose: Whose, login: SharedString, cx: &mut Context<Self>) {
        let same = self.whose.connection == whose.connection
            && self.whose.provider == whose.provider
            && self.whose.disabled == whose.disabled
            && self.login == login;
        if same {
            self.whose = whose;
        } else {
            *self = Self::new(whose, login, cx);
        }
    }

    fn ask<T: serde::de::DeserializeOwned + Send + 'static>(
        &self,
        input: serde_json::Value,
        cx: &App,
    ) -> futures::future::BoxFuture<'static, Result<T, String>> {
        let id = &self.whose.connection;
        let model = cx.model();
        let host = model.workspace.read(cx).host_of(Some(id));
        let arguments = json!({ "connectionId": id, "input": input });
        model.client.at(&host, "manage_account", arguments)
    }

    /// Asks for the notices of the account's workspace. They are optional: one without them shows
    /// none.
    fn read_notices(&mut self, cx: &mut Context<Self>) {
        if self.whose.provider != Provider::Codex || self.whose.disabled {
            return;
        }
        let asked = self.ask::<Notices>(json!({ "action": "workspaceMessages" }), cx);
        self.asking = Some(cx.spawn(async move |controls, cx| {
            let Ok(notices) = asked.await else { return };
            let _ = controls.update(cx, |controls, cx| {
                let notices = notices.messages.into_iter();
                controls.notices = notices.map(|notice| notice.message_body).collect();
                cx.notify();
            });
        }));
    }

    /// Uses one reset credit. An attempt whose outcome is unknown is made again as the same one, so
    /// no second credit goes.
    fn redeem(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.whose.disabled {
            return;
        }
        self.busy = true;
        self.result = None;
        let id = self.whose.connection.clone();
        let attempt = state::attempt(&id, cx);
        let input = json!({
            "action": "consumeResetCredit", "idempotencyKey": attempt, "confirmed": true,
        });
        let asked = self.ask::<Reset>(input, cx);
        self.asking = Some(cx.spawn(async move |controls, cx| {
            let answer = asked.await;
            let _ = controls.update(cx, |controls, cx| {
                controls.busy = false;
                controls.result = Some(controls.answered(answer, cx));
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn answered(&mut self, answer: Result<Reset, String>, cx: &mut Context<Self>) -> SharedString {
        let outcome = match answer {
            Ok(reset) => reset.outcome.unwrap_or_default(),
            Err(error) => return error.into(),
        };
        let said = match outcome.as_str() {
            "reset" => "One reset credit used. Refreshing account limits…",
            "alreadyRedeemed" => "This reset was already applied. Refreshing account limits…",
            "noCredit" => "No reset credit is available.",
            "nothingToReset" => "No usage window is eligible for a reset.",
            _ => return "Reset outcome is unconfirmed. Retry this same attempt.".into(),
        };
        let id = self.whose.connection.clone();
        state::settled(&id, cx);
        let key = UsageKey {
            provider: self.whose.provider,
            connection: Some(id),
            ..UsageKey::default()
        };
        let accounts = cx.model().accounts.clone();
        accounts.update(cx, |accounts, cx| accounts.read_usage(&key, true, cx));
        said.into()
    }
}

/// Asks before a reset credit is used. One whose outcome is not known is asked for as the same again.
fn asks(own: &Entity<Controls>, left: Option<f64>, window: &mut Window, cx: &mut App) {
    let whose = own.read(cx).whose.clone();
    let asks = match state::has_attempt(&whose.connection, cx) {
        true => {
            kit::sure("Try the same reset again?", "Try again").text("No second credit is used.")
        }
        false => {
            let stay = match left.map(|left| left - 1.) {
                Some(1.) => " One credit stays.".to_owned(),
                Some(stay) if stay > 0. => format!(" {stay} credits stay."),
                _ => String::new(),
            };
            kit::sure("Use one reset credit?", "Use it").text(format!(
                "The limits of {} start again now.{stay}",
                whose.name
            ))
        }
    };
    let own = own.clone();
    let redeems = move |_: &mut Window, cx: &mut App| {
        own.update(cx, |controls, cx| controls.redeem(cx));
    };
    asks.ask(redeems, window, cx);
}

/// As the side panel has them: what the account says of itself, and a reset credit to use.
pub fn inside(
    whose: Whose,
    snapshot: Option<&UsageSnapshot>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<Child> {
    let live = snapshot.and_then(|snapshot| snapshot.live.clone());
    let live = live.unwrap_or_default();
    let note = |text: String| -> Child { el("p.none").child(text).into() };
    if whose.provider == Provider::Claude {
        let says = live.limit_status.as_ref().and_then(claude_says);
        return says.map(note).into_iter().collect();
    }
    if whose.provider != Provider::Codex {
        return Vec::new();
    }
    let login = live.account_changed.clone();
    let kept = window.use_keyed_state("limits/controls", cx, |_, cx| {
        Controls::new(whose.clone(), login.clone(), cx)
    });
    kept.update(cx, |controls, cx| controls.follow(whose.clone(), login, cx));
    let retries = state::has_attempt(&whose.connection, cx);
    let shown = kept.read(cx);
    let left = match snapshot.and_then(Credits::of) {
        Some(Credits::Codex { reset_credits, .. }) => reset_credits,
        _ => None,
    };
    let offers = can_reset(snapshot) || retries;
    let label = if retries {
        "Retry the reset"
    } else {
        "Use a reset credit"
    };
    let (own, busy) = (kept.clone(), shown.busy);
    let mut all: Vec<Child> = Vec::new();
    if offers || left.is_some_and(|left| left > 0.) {
        let button = el("button.soft")
            .key("limits/reset")
            .disabled(!offers || whose.disabled || busy)
            .child(label)
            .press(move |_, window, cx| asks(&own, left, window, cx));
        let left = left.map(|left| el("small").child(format!("{left} left")));
        all.push(el("div.acts").child(button).children(left).into());
    }
    let result = shown.result.clone();
    all.extend(result.map(|result| note(result.to_string())));
    all.extend(shown.notices.iter().map(|notice| {
        let text = el("p").child(notice.clone());
        let own = el("div.pr-note")
            .child(el("b").child("Workspace notice"))
            .child(text);
        Child::from(own)
    }));
    all
}

/// The same as lines of a page, each a name with what is said of it: a limit Claude refuses at, and of
/// Codex the plan, its workspace's notices and what came of a reset. And the button that uses a reset
/// credit, once that was asked about.
pub fn lines(
    whose: Whose,
    snapshot: Option<&UsageSnapshot>,
    window: &mut Window,
    cx: &mut App,
) -> (Vec<(&'static str, SharedString)>, Option<kit::El>) {
    let live = snapshot.and_then(|snapshot| snapshot.live.clone());
    let live = live.unwrap_or_default();
    if whose.provider == Provider::Claude {
        let says = live.limit_status.as_ref().and_then(claude_says);
        return (
            says.map(|says| ("Claude", says.into()))
                .into_iter()
                .collect(),
            None,
        );
    }
    if whose.provider != Provider::Codex {
        return (Vec::new(), None);
    }
    let login = live.account_changed.clone();
    let id = ElementId::from(SharedString::from(format!(
        "account updates {}",
        whose.connection
    )));
    let kept = window.use_keyed_state(id, cx, |_, cx| {
        Controls::new(whose.clone(), login.clone(), cx)
    });
    kept.update(cx, |controls, cx| controls.follow(whose.clone(), login, cx));
    let retries = state::has_attempt(&whose.connection, cx);
    let shown = kept.read(cx);
    let plan = live.plan_type.filter(|plan| !plan.is_empty());
    let mut lines: Vec<(&'static str, SharedString)> = Vec::new();
    lines.extend(plan.map(|plan| ("Plan", plan)));
    lines.extend(
        shown
            .notices
            .iter()
            .map(|notice| ("Notice", notice.clone())),
    );
    lines.extend(shown.result.clone().map(|result| ("Reset", result)));
    let offers = can_reset(snapshot) || retries;
    let off = whose.disabled || shown.busy;
    let label = match (shown.busy, retries) {
        (true, _) => "Resets…",
        (_, true) => "Try the reset again",
        _ => "Use a reset credit",
    };
    let own = kept.clone();
    let left = match snapshot.and_then(Credits::of) {
        Some(Credits::Codex { reset_credits, .. }) => reset_credits,
        _ => None,
    };
    let button = offers.then(|| {
        kit::soft(label)
            .class("small")
            .key(SharedString::from(format!(
                "reset-credit/{}",
                whose.connection
            )))
            .disabled(off)
            .press(move |_, window, cx| asks(&own, left, window, cx))
    });
    (lines, button)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::testing::{limit, reading};
    use serde_json::{Value, json};

    #[test]
    fn a_reset_is_offered_for_a_credit_and_a_limit_nearly_used_up() {
        let codex = |used: f64, resets: Value| UsageSnapshot {
            credits: json!({ "kind": "codex", "balance": 0, "resetCredits": resets }),
            ..reading(
                Provider::Codex,
                1.,
                vec![limit(
                    "week",
                    "Weekly",
                    Some(used),
                    Value::Null,
                    10_080.,
                    None,
                )],
            )
        };
        assert!(can_reset(Some(&codex(90., json!(1)))));
        assert!(!can_reset(Some(&codex(89.9, json!(1)))));
        assert!(!can_reset(Some(&codex(95., json!(0)))));
        assert!(!can_reset(Some(&codex(95., Value::Null))));
        assert!(!can_reset(None));
    }

    #[test]
    fn claude_says_what_it_refuses() {
        let says = |status: Value| claude_says(&serde_json::from_value(status).unwrap());
        assert_eq!(says(json!({ "status": "allowed" })), None);
        let warned = says(json!({ "status": "allowed_warning", "usingOverage": true }));
        let expected = "Claude reports that usage is approaching a limit. Extra usage is active.";
        assert_eq!(warned.as_deref(), Some(expected));
        let refused = says(json!({ "status": "rejected", "resetsAt": 1_788_868_800 })).unwrap();
        assert!(refused.starts_with("Claude reported a rate limit. Resets "));
    }
}
