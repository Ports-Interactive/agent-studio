//! What a chat's row tells beside its title: the one icon of what its chat does or waits for
//! (src/lib/row-icon.ts), what the row says on hover and to assistive technology, and the model and
//! account it uses (src/lib/chat-uses.ts).
use crate::{
    format::{self, Look, Millis},
    model::{ChatSettings, Message, Provider, Row, StepStatus, names},
    reservations::{Mark, MarkKind},
    work::Monitors,
};
use gpui_kit::SharedString;

/// The one icon of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Compacting,
    Snoozed,
    Limited,
    Monitor,
    Resting,
    /// A reservation, a wait or something that runs: the mark's own kind.
    Standing(usize),
}

/// What a row's icon is chosen from.
#[derive(Clone, Copy, Debug, Default)]
pub struct Doing<'a> {
    /// Where the chat stands with this computer, what runs first.
    pub marks: &'a [Mark],
    pub asking: bool,
    pub compacting: bool,
    pub snoozed: bool,
    pub limited: bool,
    pub monitored: bool,
    pub resting: bool,
}

/// Something the chat has under way on this computer, its own measurement included.
fn runs(mark: &Mark) -> bool {
    match mark.kind {
        MarkKind::Reserving => mark.measuring,
        kind => !matches!(kind, MarkKind::Waiting | MarkKind::Turn),
    }
}

/// Which icon a row shows. While its reply waits for an answer the question mark in its running
/// time's place is the one. Then, the first that holds: the running reply compacts its context; you
/// snoozed the chat; a usage limit holds it back; something of its own runs here, what began first
/// of several, so the icon stays until that ends; a Monitor of its own still watches; it waits for
/// the computer, a build slot, room or its turn, so that an hourglass says nothing of its own runs;
/// its agent rests between two checks, whose moon stands in the running time's place as the
/// question mark does; it holds a turn.
pub fn icon(row: Doing) -> Option<Icon> {
    if row.asking {
        return None;
    }
    if row.compacting {
        return Some(Icon::Compacting);
    }
    if row.snoozed {
        return Some(Icon::Snoozed);
    }
    if row.limited {
        return Some(Icon::Limited);
    }
    if let Some(at) = row.marks.iter().position(runs) {
        return Some(Icon::Standing(at));
    }
    if row.monitored {
        return Some(Icon::Monitor);
    }
    let first = row.marks.first();
    if row.resting && first.is_none_or(|mark| mark.kind == MarkKind::Turn) {
        return Some(Icon::Resting);
    }
    first.map(|_| Icon::Standing(0))
}

/// How far a running reply is with its plan, as its row counts it (2/3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// The steps done and the one under way.
    pub count: usize,
    pub complete: usize,
    pub total: usize,
}

impl Progress {
    /// What the newest running reply that reports steps counts, since a reply taking over another
    /// runs beside it (`runningPlanProgress`).
    pub fn of(chat: &Row) -> Option<Self> {
        let running = chat.tail().rev().filter(|message| message.is_running());
        running
            .filter_map(Self::of_reply)
            .find(|progress| progress.total > 0)
    }

    fn of_reply(reply: &Message) -> Option<Self> {
        let steps: Vec<StepStatus> = match (&reply.workflow, &reply.plan) {
            (Some(workflow), _) => workflow.steps.iter().map(|step| step.status).collect(),
            (None, Some(plan)) => plan.steps.iter().map(|step| step.status).collect(),
            (None, None) => return None,
        };
        let count = |status: StepStatus| steps.iter().filter(|step| **step == status).count();
        let complete = count(StepStatus::Complete);
        Some(Self {
            count: complete + count(StepStatus::Running),
            complete,
            total: steps.len(),
        })
    }

    /// What the count tells in full: the step it reached while one is under way, else those done.
    pub fn text(self) -> String {
        if self.count > self.complete {
            format!("Plan step {} of {}", self.count, self.total)
        } else {
            format!("{} of {} plan steps complete", self.complete, self.total)
        }
    }
}

/// What a row adds to its chat's title for its Monitors.
pub fn monitor_notes(monitors: Monitors) -> Option<String> {
    match monitors.running {
        0 => monitors.acting.then(|| "Acting on its monitor".to_owned()),
        1 => Some("Monitor still running".to_owned()),
        several => Some(format!("{several} monitors still running")),
    }
}

/// What a row says of its agent's rest between two checks.
pub fn resting_note(until: Millis, now: Millis) -> String {
    if until <= now {
        return "Resting".into();
    }
    let clock = format::time(until, Look::Time);
    if format::start_of_day(until) == format::start_of_day(now) {
        return format!("Resting until {clock}");
    }
    // Within the week a weekday names the day without doubt; further on, the date does.
    let near = until - now < 6 * 86_400_000;
    let day = if near { Look::Weekday } else { Look::MonthDay };
    format!("Resting until {} {clock}", format::time(until, day))
}

/// The model and account a chat uses.
#[derive(Clone, Debug, PartialEq)]
pub struct Uses {
    pub provider: Provider,
    pub model: SharedString,
    pub connection: Option<SharedString>,
}

impl Uses {
    /// What the chat uses: its running reply's model and account while one runs, else those of its
    /// next reply. A model its latest reply ran is named as that reply names it, any other by its
    /// id. `head` is the chat of a comparison's row, whose messages `voice` holds.
    pub fn of(settings: &ChatSettings, voice: &Row) -> Self {
        let chosen = &settings.connection_id;
        let running = voice.tail().find(|message| message.is_running());
        if let Some((reply, own)) =
            running.and_then(|reply| Some((reply, reply.settings.as_ref()?)))
        {
            return Self {
                provider: own.provider,
                model: names::reply_model_name(reply),
                connection: own.connection_id.clone().or_else(|| chosen.clone()),
            };
        }
        let mut replies = voice.tail().rev().filter(|message| message.is_reply());
        let latest = replies.find_map(|reply| Some((reply, reply.settings.as_ref()?)));
        let ran = latest
            .filter(|(_, own)| own.provider == settings.provider && own.model == settings.model);
        Self {
            provider: settings.provider,
            model: match ran {
                Some((reply, _)) => names::reply_model_name(reply),
                None => names::model_name(&settings.model),
            },
            connection: chosen.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn mark(kind: MarkKind, measuring: bool) -> Mark {
        Mark {
            kind,
            measuring,
            title: format!("{kind:?}").into(),
        }
    }

    #[test]
    fn a_row_shows_the_one_icon_that_matters_most() {
        let build = [mark(MarkKind::Build, false), mark(MarkKind::Waiting, false)];
        let of = |doing: Doing| icon(doing);
        let all = Doing {
            marks: &build,
            asking: true,
            compacting: true,
            snoozed: true,
            limited: true,
            monitored: true,
            resting: true,
        };
        assert_eq!(of(all), None);
        let compacting = Doing {
            asking: false,
            ..all
        };
        assert_eq!(of(compacting), Some(Icon::Compacting));
        let snoozed = Doing {
            compacting: false,
            ..compacting
        };
        assert_eq!(of(snoozed), Some(Icon::Snoozed));
        let limited = Doing {
            snoozed: false,
            ..snoozed
        };
        assert_eq!(of(limited), Some(Icon::Limited));
        let runs = Doing {
            limited: false,
            ..limited
        };
        assert_eq!(of(runs), Some(Icon::Standing(0)));
        // What waits for a slot beside something that runs says nothing of its own runs.
        let later = [mark(MarkKind::Waiting, false), mark(MarkKind::Tests, false)];
        assert_eq!(
            of(Doing {
                marks: &later,
                ..runs
            }),
            Some(Icon::Standing(1))
        );
        let waits = [mark(MarkKind::Waiting, false)];
        let monitored = Doing {
            marks: &waits,
            ..runs
        };
        assert_eq!(of(monitored), Some(Icon::Monitor));
        let resting = Doing {
            monitored: false,
            ..monitored
        };
        assert_eq!(of(resting), Some(Icon::Standing(0)));
        // A rest shows over a turn it holds, and a measurement over everything it waits for.
        let turn = [mark(MarkKind::Turn, false)];
        let holds = Doing {
            marks: &turn,
            ..resting
        };
        assert_eq!(of(holds), Some(Icon::Resting));
        assert_eq!(
            of(Doing {
                resting: false,
                ..holds
            }),
            Some(Icon::Standing(0))
        );
        let measures = [
            mark(MarkKind::Waiting, false),
            mark(MarkKind::Reserving, true),
        ];
        assert_eq!(
            of(Doing {
                marks: &measures,
                ..monitored
            }),
            Some(Icon::Standing(1))
        );
        assert_eq!(of(Doing::default()), None);
    }

    fn row(settings: Value, messages: Value) -> Row {
        let chat = json!({ "id": "a", "settings": settings, "messages": messages });
        Row::read(serde_json::from_value(chat).unwrap())
    }

    fn reply(more: Value) -> Value {
        let mut reply = json!({ "id": "r", "role": "assistant", "status": "complete" });
        let more = more.as_object().cloned().unwrap();
        reply.as_object_mut().unwrap().extend(more);
        reply
    }

    #[test]
    fn a_row_counts_its_running_reply_s_plan() {
        let step = |status: &str| json!({ "id": status, "title": "x", "status": status });
        let plan = |status: &str, steps: &[&str]| {
            let steps: Vec<Value> = steps.iter().map(|status| step(status)).collect();
            reply(json!({ "status": status, "plan": { "revision": 1, "steps": steps } }))
        };
        let of = |message: Value| Progress::of(&row(json!({}), json!([message])));
        let progress = of(plan("running", &["complete", "running", "pending"])).unwrap();
        assert_eq!((progress.count, progress.total), (2, 3));
        assert_eq!(progress.text(), "Plan step 2 of 3");
        let between = of(plan("running", &["complete", "pending", "pending"])).unwrap();
        assert_eq!(between.text(), "1 of 3 plan steps complete");
        assert_eq!(of(plan("complete", &["complete"])), None);
        assert_eq!(of(plan("running", &[])), None);
    }

    #[test]
    fn a_row_marks_the_model_and_account_its_chat_uses() {
        let settings = |model: &str, account: &str| json!({ "provider": "claude", "model": model, "connectionId": account });
        let uses = |settings: Value, messages: Value| {
            let row = row(settings, messages);
            let uses = Uses::of(&row.settings, &row);
            (
                uses.model.to_string(),
                uses.connection.map(|id| id.to_string()),
            )
        };
        let one = Some("one".to_owned());
        let two = Some("two".to_owned());
        let opus = reply(json!({ "settings": settings("opus", "one"), "modelName": "Opus 5.5" }));
        let of = uses(settings("opus", "one"), json!([opus]));
        assert_eq!(of, ("Opus 5.5".into(), one.clone()));
        // A model chosen for the next reply goes by its id.
        let next = uses(settings("sonnet", "two"), json!([opus]));
        assert_eq!(next, ("Sonnet".into(), two.clone()));
        assert_eq!(
            uses(settings("", "one"), json!([])),
            ("CLI default".into(), one.clone())
        );
        // A running reply's own model and account come first.
        let running = reply(json!({
            "status": "running", "settings": settings("opus", "two"), "modelName": "Opus 5.5",
        }));
        assert_eq!(
            uses(settings("sonnet", "one"), json!([running])),
            ("Opus 5.5".into(), two)
        );
        let older = reply(json!({
            "status": "running", "settings": { "provider": "claude", "model": "opus" },
        }));
        assert_eq!(uses(settings("opus", "one"), json!([older])).1, one);
    }

    #[test]
    fn a_rest_says_until_when() {
        format::set_locale("en-US");
        let now = format::parse("2026-12-22T15:00:00Z").unwrap();
        let clock = |at: Millis| format::time(at, Look::Time);
        let soon = now + 600_000;
        assert_eq!(
            resting_note(soon, now),
            format!("Resting until {}", clock(soon))
        );
        assert_eq!(resting_note(now, now), "Resting");
        let friday = now + 3 * 86_400_000;
        assert_eq!(
            resting_note(friday, now),
            format!("Resting until Friday {}", clock(friday))
        );
        let later = now + 10 * 86_400_000;
        assert_eq!(
            resting_note(later, now),
            format!("Resting until Jan 1 {}", clock(later))
        );
        let monitors = |running: usize, acting: bool| monitor_notes(Monitors { running, acting });
        assert_eq!(monitors(0, false), None);
        assert_eq!(monitors(0, true).as_deref(), Some("Acting on its monitor"));
        assert_eq!(monitors(1, false).as_deref(), Some("Monitor still running"));
        assert_eq!(
            monitors(2, true).as_deref(),
            Some("2 monitors still running")
        );
    }
}
