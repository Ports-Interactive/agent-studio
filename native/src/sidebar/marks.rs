//! What a chat's row tells beside its title: the step of its plan, until when its agent rests, and the
//! model and account it uses (src/lib/chat-uses.ts).
use crate::{
    format::{self, Look, Millis},
    model::{ChatSettings, Provider, Row, StepStatus, names},
    work::plan,
};
use gpui_kit::SharedString;

/// How far a chat's agent is with its plan, as the ring around its light shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// The steps done and the one under way.
    pub count: usize,
    pub complete: usize,
    pub total: usize,
}

impl Progress {
    /// What the plan counts that the chat's agent goes through (`Row::planned`).
    pub fn of(chat: &Row) -> Option<Self> {
        let steps = plan::steps(chat.planned()?)?;
        let count = |status: StepStatus| steps.iter().filter(|step| step.status == status).count();
        let complete = count(StepStatus::Complete);
        Some(Self {
            count: complete + count(StepStatus::Running),
            complete,
            total: steps.len(),
        })
    }

    /// How much of it the count is, from 0 to 1.
    pub fn share(self) -> f32 {
        self.count as f32 / self.total.max(1) as f32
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
    fn a_row_counts_the_plan_its_agent_goes_through() {
        let step = |status: &str| json!({ "id": status, "title": "x", "status": status });
        let plan = |status: &str, steps: &[&str]| {
            let steps: Vec<Value> = steps.iter().map(|status| step(status)).collect();
            reply(json!({ "status": status, "plan": { "revision": 1, "steps": steps } }))
        };
        let of = |message: Value| Progress::of(&row(json!({}), json!([message])));
        let progress = of(plan("running", &["complete", "running", "pending"])).unwrap();
        assert_eq!((progress.count, progress.total), (2, 3));
        assert_eq!(progress.share(), 2. / 3.);
        assert_eq!(progress.text(), "Plan step 2 of 3");
        let between = of(plan("running", &["complete", "pending", "pending"])).unwrap();
        assert_eq!(between.text(), "1 of 3 plan steps complete");
        // Its reply may have ended for now.
        let left = of(plan("complete", &["complete", "running", "pending"])).unwrap();
        assert_eq!((left.count, left.total), (2, 3));
        assert_eq!(of(plan("running", &["running"])).unwrap().total, 1);
        for status in ["running", "complete"] {
            assert_eq!(of(plan(status, &[])), None);
            assert_eq!(of(reply(json!({ "status": status }))), None);
        }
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
    }
}
