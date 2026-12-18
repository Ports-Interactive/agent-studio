//! Goal and retry actions deliberately leave the current unsent draft intact.
use super::*;
use std::{cell::RefCell, sync::Weak};
use studio_domain::Message;

#[derive(Default)]
struct Older {
    previous: Weak<Message>,
    id: String,
    latest: Option<Value>,
}
#[derive(Default)]
pub(super) struct Goals(RefCell<Older>);

fn goal_data(m: &Message) -> Option<&Value> {
    (m.role == domain::Role::Assistant)
        .then(|| m.get("goal"))
        .filter(|v| v.is_object())
}
impl Goals {
    // The streaming reply changes repeatedly. Scan the history behind it
    // only when a different prefix is selected or the previous item changes.
    fn get(&self, chat: &Conversation) -> Option<Value> {
        if chat.settings.provider != Provider::Codex {
            return None;
        }
        let (current, older) = chat.messages.split_last()?;
        let value = if let Some(goal) = goal_data(current) {
            goal.clone()
        } else {
            let prior = older.last()?;
            let mut cache = self.0.borrow_mut();
            if cache.id != chat.id || !cache.previous.ptr_eq(&Arc::downgrade(prior)) {
                cache.previous = Arc::downgrade(prior);
                cache.id = chat.id.clone();
                cache.latest = older.iter().rev().find_map(|item| goal_data(item)).cloned();
            }
            cache.latest.clone()?
        };
        (value["cleared"] != true
            && value["objective"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty()))
        .then_some(value)
    }
}
fn short(value: u64) -> String {
    let (divider, suffix) = match value {
        1_000_000..=u64::MAX => (1_000_000, "M"),
        1_000..=999_999 => (1_000, "K"),
        _ => return value.to_string(),
    };
    let tenths = value.saturating_add(divider / 20) / (divider / 10);
    if tenths.is_multiple_of(10) {
        format!("{}{suffix}", tenths / 10)
    } else {
        format!("{}.{:01}{suffix}", tenths / 10, tenths % 10)
    }
}
fn label_for(status: &str) -> &'static str {
    match status {
        "active" => "Pursuing goal",
        "paused" => "Paused goal",
        "complete" => "Goal achieved",
        "budgetLimited" => "Goal limited",
        "usageLimited" => "Goal usage limited",
        "blocked" => "Goal stalled",
        _ => "Goal",
    }
}
fn resumable(goal: &Value) -> bool {
    !matches!(goal["status"].as_str(), Some("active" | "complete"))
}
fn retry_source(chat: &Conversation, reply: &str) -> bool {
    let Some((attempt, past)) = chat.messages.split_last() else {
        return false;
    };
    attempt.id == reply
        && attempt.role == domain::Role::Assistant
        && matches!(attempt.status, Status::Error | Status::Cancelled)
        && past
            .last()
            .is_some_and(|m| m.get("fromChat").is_null() && m.get("fromWork").is_null())
        && chat.active_run().is_none()
}
fn continue_text(attempt: &Message) -> Option<&'static str> {
    if !attempt.list("steering").is_empty() {
        Some(
            "Continue the previous request, including my steering. Check existing results before repeating any work.",
        )
    } else if !attempt.list("interim").is_empty() {
        Some("Continue the previous request. Check existing results before repeating any work.")
    } else {
        None
    }
}
impl Studio {
    pub(in crate::workspace) fn can_retry_reply(&self, reply: &str, cx: &App) -> bool {
        let ws = self.ws();
        ws.page == Page::Chats
            && ws.can_compose(cx)
            && ws.selected().is_some_and(|chat| retry_source(chat, reply))
            && self.check_send(&ws.active).is_ok()
    }
    pub(in crate::workspace) fn retry_reply(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        let Some(attempt) = ws.selected().and_then(|c| c.messages.last()) else {
            return;
        };
        if !self.can_retry_reply(&attempt.id, cx) {
            return;
        }
        let id = ws.active.clone();
        let mut options = ws.flow_options(&id, cx);
        ws.retry_commands(&id, &mut options);
        if options.compact {
            let readiness = ws.command_context(cx);
            if !readiness.compact || readiness.attached {
                self.writing_error("Compaction needs an idle chat without attachments and a reply since any account switch or rewind.",cx);
                return;
            }
        }
        let next = continue_text(attempt).map(Submission::from);
        let store = &mut self.ws_mut().store;
        let Some(chat) = store.edit(&id) else {
            return;
        };
        let previous = next.is_none().then(|| chat.messages.pop()).flatten();
        let archived = chat.extra.insert("archived".into(), Value::Bool(false));
        let rewind = chat.extra.remove("rewind");
        match store.start(&id, next, options, millis()) {
            Ok(run) => self.start_send(run, false, w, cx),
            Err(e) => {
                if let Some(chat) = store.edit(&id) {
                    chat.messages.extend(previous);
                    if let Some(v) = rewind {
                        chat.extra.insert("rewind".into(), v);
                    }
                    if let Some(v) = archived {
                        chat.extra.insert("archived".into(), v);
                    } else {
                        chat.extra.remove("archived");
                    }
                }
                self.writing_error(e, cx);
            }
        }
    }
    fn goal_idle(&self, cx: &App) -> bool {
        let ws = self.ws();
        ws.can_compose(cx)
            && ws.active_run().is_none()
            && ws.store.queue(&ws.active).next().is_none()
            && self.check_send(&ws.active).is_ok()
    }
    fn control_goal(
        &mut self,
        owner: &str,
        revision: u64,
        action: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        if owner != ws.active || ws.panel.is_some() || !self.goal_idle(cx) {
            return;
        }
        let Some(goal) = ws.selected().and_then(|chat| ws.writing.goals.get(chat)) else {
            return;
        };
        if goal["revision"].as_u64() != Some(revision) || action == "resume" && !resumable(&goal) {
            return;
        }
        let options = RunOptions {
            rewound: ws.selected().is_some_and(|c| c.get("rewind").is_object()),
            goal: Some(json!({"action":action})),
            ..ws.flow_options(owner, cx)
        };
        let input = Submission::from(format!("/goal {action}").as_str());
        match self
            .ws_mut()
            .store
            .start(owner, Some(input), options, millis())
        {
            Ok(run) => self.start_send(run, false, w, cx),
            Err(e) => self.writing_error(e, cx),
        }
    }
    pub(super) fn goal_strip(&self, small: bool, cx: &Context<Self>) -> Option<Div> {
        let ws = self.ws();
        let goal = ws.writing.goals.get(ws.selected()?)?;
        let revision = goal["revision"].as_u64()?;
        let p = palette();
        let status = goal["status"].as_str().unwrap_or("");
        let objective = goal["objective"].as_str()?.to_owned();
        let used = short(goal["tokensUsed"].as_u64().unwrap_or_default());
        let tokens = if let Some(budget) = goal["tokenBudget"].as_u64() {
            format!("{used} / {}", short(budget))
        } else {
            format!("{used} tokens")
        };
        let mut line = row()
            .gap(zoom_px(8.))
            .flex_wrap()
            .w_full()
            .child(icon("target", 14., p.muted))
            .child(title(
                label_for(status),
                12.,
                if status == "active" {
                    token("accent-text")
                } else {
                    p.txt
                },
            ));
        let goal_text = label(objective.clone(), 12., p.sub)
            .min_w_0()
            .flex_1()
            .truncate()
            .id("goal-label")
            .tooltip(move |w, cx| Tooltip::new(objective.clone()).build(w, cx));
        let mut note = col()
            .w_full()
            .px(zoom_px(10.))
            .py(zoom_px(6.))
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.sheet))
            .rounded(radius(8.));
        if small {
            note = note.child(row().child(goal_text));
            line = line.child(fill_space());
        } else {
            line = line.child(goal_text);
        }
        line = line.child(label(tokens, 12., p.muted));
        if self.goal_idle(cx) {
            for (action, caption) in [("resume", "Resume goal"), ("clear", "Clear goal")] {
                if action == "resume" && !resumable(&goal) {
                    continue;
                }
                let id = ws.active.clone();
                line = line.child(
                    self.composer_button(format!("goal-{action}"), caption, cx, move |s, w, cx| {
                        s.control_goal(&id, revision, action, w, cx)
                    })
                    .min_h(control_px(24.))
                    .child(label(caption, 12., p.accent)),
                );
            }
        }
        Some(note.child(line))
    }
}
