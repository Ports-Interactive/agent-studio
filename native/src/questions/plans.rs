//! Plans a reply waits with or ends in: Claude asking to enter or leave plan mode, and a plan Codex
//! proposes, which it asks to implement. The plan stands whole in its card until it is decided, and a
//! line opens it again from then on.
use super::Asker;
use crate::{
    chat::Of,
    composer,
    kit::{El, el, go, icon, soft},
    model::{
        HasModel, Place, PlanApproval, ProposedPlan, Question, QuestionAnswer, QuestionValues,
    },
    sidebar,
    text::{Artifacts, Said, markdown},
};
use gpui_kit::{App, Context, Entity, SharedString, Window};

/// What the user decided about a plan's request, until the request says so itself.
#[derive(Default)]
pub struct Decision {
    busy: bool,
    sent: Option<&'static str>,
    error: SharedString,
    /// The user writes what should change of it.
    changing: bool,
    /// The plan of one that is decided shows whole.
    open: bool,
    changes: u64,
}

const APPROVE: &str = "Approve";
const DECLINE: &str = "Decline";

impl Decision {
    pub fn changes(&self) -> u64 {
        self.changes
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }

    pub fn is_sent(&self) -> bool {
        self.sent.is_some()
    }

    pub fn is_changing(&self) -> bool {
        self.changing
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.changes += 1;
        cx.notify();
    }

    /// The user writes what should change of the plan, or no longer.
    pub fn change(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.changing != on {
            self.changing = on;
            self.changed(cx);
        }
    }

    /// Sends the plan back, with `words` that say what should change where there are any.
    pub fn send_back(
        &mut self,
        asker: &Asker,
        request: &SharedString,
        words: &str,
        cx: &mut Context<Self>,
    ) {
        let words = Some(words.trim()).filter(|words| !words.is_empty());
        self.send(asker, request, DECLINE, words, cx);
    }

    fn send(
        &mut self,
        asker: &Asker,
        request: &SharedString,
        value: &'static str,
        words: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.sent.is_some() {
            return;
        }
        self.busy = true;
        self.error = SharedString::default();
        self.changed(cx);
        let words = words.map(|words| words.to_owned().into());
        let answer = QuestionAnswer {
            request_id: request.clone(),
            answers: vec![QuestionValues {
                id: "approval".into(),
                values: std::iter::once(value.into()).chain(words).collect(),
            }],
            skipped: false,
        };
        let sent = asker.deliver(answer, cx);
        cx.spawn(async move |decision, cx| {
            let sent = sent.await;
            let _ = decision.update(cx, |decision, cx| {
                decision.busy = false;
                match sent {
                    Ok(()) => (decision.sent, decision.changing) = (Some(value), false),
                    Err(error) => decision.error = error.into(),
                }
                decision.changed(cx);
            });
        })
        .detach();
    }
}

/// What a plan is called: its first heading, or the first words of one without any.
fn title(plan: &str) -> SharedString {
    let lines = || plan.lines().map(str::trim).filter(|line| !line.is_empty());
    let heading = lines().find(|line| line.starts_with('#'));
    let line = heading.or_else(|| lines().next()).unwrap_or_default();
    let line = line.trim_start_matches(['#', '*', '-', ' ']);
    let line = line.strip_prefix("Plan:").unwrap_or(line);
    let line = line.trim().trim_end_matches([':', '.', '*']);
    let mut letters = line.chars();
    // As the end of a sentence, unless it begins with a name in capitals.
    match (letters.next(), letters.next()) {
        (Some(first), Some(second)) if !second.is_uppercase() => {
            let rest = &line[first.len_utf8()..];
            format!("{}{rest}", first.to_lowercase()).into()
        }
        _ => line.to_owned().into(),
    }
}

fn error(key: &str, error: &SharedString) -> Option<El> {
    (!error.is_empty()).then(|| {
        el("p.aside.is-bad")
            .key(format!("{key}/error"))
            .role("alert")
            .says(error.clone())
            .child(error.clone())
    })
}

/// The text of a plan in its card.
pub fn said(text: &SharedString, cx: &mut App) -> Said {
    Said::markdown(text, Artifacts::default(), cx)
}

/// Whether Claude's request `approval` shows the text of its plan.
pub fn shows(asker: &Asker, request: &Question, decision: &Entity<Decision>, cx: &App) -> bool {
    let decision = decision.read(cx);
    decision.open || (asker.is_waited_for(request) && decision.sent.is_none())
}

/// Claude's request to enter plan mode or to leave it, and what became of it.
pub fn approval(
    asker: &Asker,
    request: &Question,
    approval: &PlanApproval,
    decision: &Entity<Decision>,
    cx: &mut App,
) -> El {
    let key = super::name("plan", &request.id);
    let enters = approval.action == "enter";
    let state = decision.read(cx);
    let (busy, sent, open) = (state.busy, state.sent, state.open);
    let failed = error(&key, &state.error);
    let waits = asker.is_waited_for(request) && sent.is_none();
    let plan =
        |text: &SharedString| el("div").put(markdown(format!("{key}/text"), text.clone()).card());
    if !waits {
        let answered = request.response.as_ref().and_then(|response| {
            if response.skipped {
                return Some(DECLINE);
            }
            let value = response.answers.first()?.values.first()?;
            [APPROVE, DECLINE].into_iter().find(|known| value == known)
        });
        let decided = sent.or(answered);
        let named = approval.text.as_ref().map(|text| title(text));
        let became = match (decided, enters, named) {
            (Some(APPROVE), true, _) => "Plan mode".to_owned(),
            (Some(_), true, _) => "Plan mode declined".to_owned(),
            (None, true, _) => "Plan mode without an answer".to_owned(),
            (Some(APPROVE), false, Some(named)) => format!("Plan approved: {named}"),
            (Some(_), false, Some(named)) => format!("Plan sent back: {named}"),
            (None, false, Some(named)) => format!("Plan without an answer: {named}"),
            (Some(APPROVE), false, None) => "Plan approved".to_owned(),
            (_, false, None) => "Plan sent back".to_owned(),
        };
        let line = |own: El| {
            own.child(icon("list-checks", 14.))
                .child(el("span").child(became))
        };
        let Some(text) = &approval.text else {
            return line(el("p.aside").key(key.clone()).role("status"));
        };
        let flips = decision.clone();
        let head = line(el("button.aside"))
            .key(format!("{key}/decided"))
            .expanded(open);
        return el("div.asides")
            .key(key.clone())
            .role("status")
            .child(head.press(move |_, _, cx| {
                flips.update(cx, |decision, cx| {
                    decision.open = !decision.open;
                    decision.changed(cx);
                });
            }))
            .children(open.then(|| el("div.ask.is-told").child(plan(text))));
    }
    let decides = |own: El, name: &str, value: &'static str| {
        let (asker, id, decision) = (asker.clone(), request.id.clone(), decision.clone());
        own.key(format!("{key}/{name}"))
            .disabled(busy)
            .press(move |_, _, cx| {
                decision.update(cx, |decision, cx| {
                    decision.send(&asker, &id, value, None, cx)
                });
            })
    };
    let (changes, chat) = (decision.clone(), asker.chat.clone());
    let other = match enters {
        true => decides(soft("Decline"), "decline", DECLINE),
        // The message box takes what should change.
        false if asker.send.is_none() => soft("Change it")
            .key(format!("{key}/change"))
            .disabled(busy)
            .press(move |_, _, cx| {
                changes.update(cx, |decision, cx| decision.change(true, cx));
                write_to(&chat, cx);
            }),
        false => decides(soft("Keep planning"), "decline", DECLINE),
    };
    let yes = go(if enters { "Enter plan mode" } else { "Approve" });
    el("div.ask")
        .key(key.clone())
        .role("region")
        .says("Plan mode approval")
        .children(enters.then(|| el("p").child("Claude wants to enter plan mode.")))
        .children(approval.text.as_ref().map(plan))
        .children(failed)
        .child(
            el("div.acts")
                .child(decides(yes, "approve", APPROVE))
                .child(other),
        )
}

/// Has the message box of `chat` take what should change, wherever that was asked for: Now is no chat.
fn write_to(chat: &SharedString, cx: &mut App) {
    if *cx.model().nav.read(cx).place() != Place::Chat(chat.clone()) {
        sidebar::open(chat, cx);
    }
    composer::focus(cx);
}

/// A plan the reply `of` proposes, as far as it is written, with what implements it where it `asks`.
pub fn proposed(of: &Of, plan: &ProposedPlan, running: bool, asks: bool) -> El {
    let key = super::name("proposal", &of.key(&plan.id));
    let note = match (plan.complete, running) {
        (true, _) => None,
        (_, true) => Some("Writing…"),
        _ => Some("The plan was not completed."),
    };
    let short = plan.truncated.then_some("Only part of this plan was kept.");
    let (chat, written) = (of.chat_id.clone(), of.chat_id.clone());
    let acts = asks.then(|| {
        let yes = go("Approve").key(super::name("implement", &of.message));
        let change = soft("Change it").key(format!("{key}/change"));
        el("div.acts")
            .child(yes.press(move |_, _: &mut Window, cx| composer::implement_plan(&chat, cx)))
            .child(change.press(move |_, _, cx| write_to(&written, cx)))
    });
    el("div.ask")
        .key(key.clone())
        .class_if(!asks, "is-told")
        .role("region")
        .says("Proposed plan")
        .child(el("div").put(markdown(format!("{key}/text"), plan.text.clone()).card()))
        .children(note.or(short).map(|note| el("small").child(note)))
        .children(acts)
}

/// Whether implementing the plan the reply `of` proposed is offered: nothing followed it yet, and its
/// chat can go on.
pub fn is_implementable(of: &Of, cx: &App) -> bool {
    let message = of.read(cx).filter(|_| of.last && !of.read_only);
    message.is_some_and(composer::is_plan) && composer::can_send(&of.chat_id, cx)
}

#[cfg(test)]
mod tests {
    use super::title;

    #[test]
    fn a_plan_is_called_by_its_first_heading() {
        let named = |plan: &str| title(plan).to_string();
        assert_eq!(
            named("Some words first.\n\n# Fix the login\n\n1. Look"),
            "fix the login"
        );
        assert_eq!(named("## Plan: Move the lamp\n"), "move the lamp");
        assert_eq!(named("# API keys rotate"), "API keys rotate");
        assert_eq!(named("**Do this:**\n- a"), "do this");
        assert_eq!(named(""), "");
    }
}
