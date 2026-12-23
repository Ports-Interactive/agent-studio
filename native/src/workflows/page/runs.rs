//! The runs of a workflow, the newest first, in a picker beside Run, which moves between them
//! (WorkflowView.svelte).
use crate::{
    format::{self, Millis},
    look::HasLook,
    model::{Clock, HasModel},
    ui::{Choice, icon, picker, spinner},
    workflows::{
        flows::{Runs, made},
        going,
        words::{dotted, run_time, status_name},
    },
};
use agent_studio_core::workflows::model::{RunStatus, Summary, TriggerKind};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, SharedString, Styled, Window, div, px,
};
use std::{rc::Rc, sync::Arc};

/// What a trigger's kind is called.
pub fn trigger_name(kind: TriggerKind) -> &'static str {
    match kind {
        TriggerKind::Manual => "Manual",
        TriggerKind::Schedule => "Schedule",
        TriggerKind::Chat => "Chat",
        TriggerKind::Workflow => "Workflow ends",
        TriggerKind::Webhook => "Webhook",
        TriggerKind::Computer => "Computer",
        TriggerKind::Usage => "Usage reset",
        TriggerKind::Watch => "Watch",
    }
}

/// Every kind of trigger, in the order its picker lists them.
pub const TRIGGERS: [TriggerKind; 8] = [
    TriggerKind::Manual,
    TriggerKind::Schedule,
    TriggerKind::Chat,
    TriggerKind::Workflow,
    TriggerKind::Webhook,
    TriggerKind::Computer,
    TriggerKind::Usage,
    TriggerKind::Watch,
];

/// The kind the store calls `word`.
pub fn kind_of(word: &str) -> Option<TriggerKind> {
    TRIGGERS.into_iter().find(|kind| kind.word() == word)
}

/// How long a run took, or has taken so far.
pub fn took(from: Option<&str>, to: Option<&str>, goes_on: bool, now: Millis) -> String {
    let began = from.and_then(format::parse);
    let ended = match to {
        Some(to) => format::parse(to),
        None => goes_on.then_some(now),
    };
    match (began, ended) {
        (Some(began), Some(ended)) if ended >= began => format::reply_time((ended - began) as f64),
        _ => String::new(),
    }
}

/// The sign of how a run stands (`.run-mark`).
fn sign(run: &Summary, cx: &App) -> AnyElement {
    let look = cx.look();
    let (glyph, color) = match run.status {
        _ if run.questions > 0 => ("message-circle-question-mark", look.warning),
        Some(RunStatus::Running) => return spinner(15., look.accent_text, cx),
        Some(RunStatus::Paused) => ("circle-pause", look.warning),
        Some(RunStatus::Completed) => ("circle-check", look.success),
        Some(RunStatus::Failed) => ("circle-x", look.danger),
        _ => ("circle-stop", look.text_muted),
    };
    icon(glyph, 15.).color(color).into_any_element()
}

fn choice(run: &Arc<Summary>, now: Millis) -> Choice {
    let stands = match run.questions {
        0 => run.status.map(status_name).unwrap_or_default(),
        _ => "Waiting for you",
    };
    let goes_on = run.active();
    let trigger = run.trigger.as_deref().and_then(kind_of);
    let trigger = trigger.filter(|kind| *kind != TriggerKind::Manual);
    let detail = dotted([
        stands.to_owned(),
        took(
            run.created_at.as_deref(),
            run.ended_at.as_deref(),
            goes_on,
            now,
        ),
        trigger.map(trigger_name).unwrap_or_default().to_owned(),
    ]);
    let name = run_time(Some(made(run)), now);
    let own = run.clone();
    Choice::new(run.id.clone(), name)
        .detail(detail)
        .sign(move |cx| sign(&own, cx))
}

/// The runs of a workflow as its picker lists them. There may be thousands, so they are worded as they
/// change rather than with each frame.
#[derive(Default)]
struct Listed {
    runs: Runs,
    options: Rc<Vec<Choice>>,
    /// The day the others are told from, and until when those that go on have taken.
    day: Millis,
    now: Millis,
}

impl Listed {
    fn options(&mut self, runs: &Runs, now: Millis) -> Rc<Vec<Choice>> {
        let day = format::start_of_day(now);
        if !Rc::ptr_eq(&self.runs, runs) || self.day != day {
            let options = runs.iter().map(|run| choice(run, now));
            self.options = Rc::new(options.collect());
        } else if self.now != now && runs.iter().any(|run| run.active()) {
            let options = Rc::make_mut(&mut self.options).iter_mut().zip(&**runs);
            for (option, run) in options.filter(|(_, run)| run.active()) {
                *option = choice(run, now);
            }
        }
        self.runs = runs.clone();
        (self.day, self.now) = (day, now);
        self.options.clone()
    }
}

/// The runs of the workflow `workflow`, of which `shown` is on screen. None while it has none.
pub fn run_picker(
    workflow: &SharedString,
    shown: Option<&SharedString>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let runs = cx.model().flows.read(cx).runs_of(workflow)?.clone();
    let goes_on = runs.iter().any(|run| run.active());
    let clock = cx.model().clock.clone();
    // The time of those that go on is told as it passes.
    let now = match goes_on {
        true => Clock::read(&clock, cx),
        false => clock.read(cx).now(),
    };
    let listed = window.use_keyed_state((workflow.clone().into(), "runs"), cx, |_, _| {
        Listed::default()
    });
    let options = listed.update(cx, |listed, _| listed.options(&runs, now));
    let workflow = workflow.clone();
    let look = cx.look();
    let chosen = shown.cloned().unwrap_or_default();
    let picker = picker("runs", "Runs", options, chosen)
        .placeholder(format!("Runs · {}", runs.len()))
        .width(px(320.))
        .at_most(look.text_px(200.))
        .on_change(move |run, _, cx| going::show_run(&workflow, Some(run.clone()), cx));
    let picker = match goes_on {
        true => picker.mark(spinner(15., look.accent_text, cx)),
        false => picker.icon(icon("rotate-ccw-clock", 15.)),
    };
    Some(
        div()
            .min_w(px(0.))
            .max_w(look.text_px(200.))
            .child(picker)
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn a_run_takes_as_long_as_it_did_or_does() {
        let (from, to) = ("2026-12-22T10:00:00.000Z", "2026-12-22T10:01:05.000Z");
        assert_eq!(took(Some(from), Some(to), false, 0), "1m 5s");
        let now = format::parse(from).unwrap() + 12_000;
        assert_eq!(took(Some(from), None, true, now), "12.0s");
        // One that ended without saying when, or began after it ended, says nothing.
        assert_eq!(took(Some(from), None, false, now), "");
        assert_eq!(took(Some(to), Some(from), false, now), "");
        assert_eq!(took(None, Some(to), false, now), "");
    }

    #[test]
    fn only_the_runs_that_go_on_are_worded_again_as_time_passes() {
        let run = |id: &str, status: &str, more: Value| {
            let mut whole = json!({
                "id": id, "kind": "run", "revision": 1, "title": "x", "status": status,
                "createdAt": "2026-12-22T10:00:00.000Z", "updatedAt": "2026-12-22T10:00:00.000Z",
            });
            let fields = more.as_object().unwrap().clone();
            whole.as_object_mut().unwrap().extend(fields);
            Arc::new(serde_json::from_value::<Summary>(whole).unwrap())
        };
        let ended = json!({ "endedAt": "2026-12-22T10:00:09.000Z" });
        let runs = Rc::new(vec![
            run("goes", "running", json!({})),
            run("ended", "completed", ended),
        ]);
        let began = format::parse("2026-12-22T10:00:00.000Z").unwrap();
        let mut listed = Listed::default();
        let detail = |options: &Rc<Vec<Choice>>, at: usize| options[at].detail.clone().unwrap();
        let first = listed.options(&runs, began + 1_000);
        assert_eq!(detail(&first, 0), "Running · 1.0s");
        assert_eq!(detail(&first, 1), "Completed · 9.0s");
        assert!(Rc::ptr_eq(&first, &listed.options(&runs, began + 1_000)));
        let second = listed.options(&runs, began + 2_000);
        assert_eq!(detail(&second, 0), "Running · 2.0s");
        assert_eq!(detail(&second, 1), "Completed · 9.0s");
        // Another list of them is worded anew.
        let fewer = Rc::new(vec![runs[1].clone()]);
        assert_eq!(listed.options(&fewer, began + 2_000).len(), 1);
    }
}
