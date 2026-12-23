//! Plans a reply waits with or ends in: Claude asking to enter or leave plan mode
//! (PlanApproval.svelte), a plan it proposes (ProposedPlan.svelte), and Codex's own question after
//! one, whether to implement it (ImplementPlan.svelte, src/lib/plan-implementation.ts).
use super::Asker;
use crate::{
    chat::Of,
    composer,
    look::{HasLook, Tokens},
    model::{PlanApproval, ProposedPlan, Question, QuestionAnswer, QuestionValues},
    text::{Artifacts, Said, markdown},
    ui::{Button, Kind, TextStyles, aloud, measured, name_of, part},
};
use gpui_kit::{
    AnyElement, App, Context, Div, ElementId, Entity, InteractiveElement, IntoElement,
    ParentElement, Role, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::*,
    px,
};

/// What the user decided about a plan's request, until the request says so itself.
#[derive(Default)]
pub struct Decision {
    busy: bool,
    sent: Option<&'static str>,
    error: SharedString,
    changes: u64,
}

const APPROVE: &str = "Approve";
const DECLINE: &str = "Decline";

impl Decision {
    pub fn changes(&self) -> u64 {
        self.changes
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.changes += 1;
        cx.notify();
    }

    fn send(
        &mut self,
        asker: &Asker,
        request: &SharedString,
        value: &'static str,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.sent.is_some() {
            return;
        }
        self.busy = true;
        self.error = SharedString::default();
        self.changed(cx);
        let answer = QuestionAnswer {
            request_id: request.clone(),
            answers: vec![QuestionValues {
                id: "approval".into(),
                values: vec![value.into()],
            }],
            skipped: false,
        };
        let sent = asker.deliver(answer, cx);
        cx.spawn(async move |decision, cx| {
            let sent = sent.await;
            let _ = decision.update(cx, |decision, cx| {
                decision.busy = false;
                match sent {
                    Ok(()) => decision.sent = Some(value),
                    Err(error) => decision.error = error.into(),
                }
                decision.changed(cx);
            });
        })
        .detach();
    }
}

/// A card that asks something about a plan.
fn card(
    id: &ElementId,
    label: impl Into<SharedString>,
    waits: bool,
    look: &Tokens,
) -> gpui_kit::Stateful<Div> {
    let (border, background) = if waits {
        (look.warning, look.warning_soft)
    } else {
        (look.accent_border, look.accent_soft)
    };
    div()
        .id(id.clone())
        .role(Role::Region)
        .aria_label(label)
        .px(px(16.))
        .py(px(14.))
        .border_1()
        .border_color(border)
        .rounded(look.radius_xl)
        .bg(background)
}

/// What such a card asks, over its buttons.
fn asks(text: impl Into<SharedString>, look: &Tokens) -> Div {
    div()
        .text_size(look.text_md)
        .leading(look.leading_normal)
        .weight(500.)
        .text_color(look.text)
        .child(aloud(text))
}

fn buttons() -> Div {
    div().flex().flex_wrap().gap(px(8.)).mt(px(12.))
}

/// Claude's request to enter plan mode or to leave it, and what became of it.
pub fn approval(
    asker: &Asker,
    request: &Question,
    approval: &PlanApproval,
    decision: &Entity<Decision>,
    _: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let id = ElementId::from(super::name("plan", &request.id));
    let enters = approval.action == "enter";
    let (busy, sent, error) = {
        let decision = decision.read(cx);
        (decision.busy, decision.sent, decision.error.clone())
    };
    let waits = asker.is_waited_for(request) && sent.is_none();
    let answered = request.response.as_ref().and_then(|response| {
        if response.skipped {
            return Some(DECLINE);
        }
        let value = response.answers.first()?.values.first()?;
        [APPROVE, DECLINE].into_iter().find(|known| value == known)
    });
    let decided = match (sent.or(answered), enters) {
        (Some(APPROVE), true) => "Plan mode entry approved.",
        (Some(APPROVE), false) => "Plan approved for implementation.",
        (Some(_), _) => "Plan-mode change declined.",
        (None, _) => "Plan approval is no longer available.",
    };
    let button = |name: &'static str, label: &'static str, kind: Kind, value: &'static str| {
        let (asker, request) = (asker.clone(), request.id.clone());
        let decision = decision.clone();
        Button::new(part(&id, name), label)
            .kind(kind)
            .disabled(busy)
            .on_click(move |_, _, cx| {
                decision.update(cx, |decision, cx| {
                    decision.send(&asker, &request, value, cx);
                })
            })
    };
    let (yes, no) = match enters {
        true => ("Enter plan mode", "Decline"),
        false => ("Approve and implement", "Keep planning"),
    };
    let whole = card(&id, "Plan mode approval", waits, &look)
        .children(approval.text.clone().map(|text| {
            div()
                .mb(px(14.))
                .child(proposal(&part(&id, "proposal"), text, None, false, &look))
        }))
        .map(|card| match waits {
            true => card
                .child(asks(
                    match enters {
                        true => "Claude wants to enter plan mode.",
                        false => "Approve this plan and let Claude implement it?",
                    },
                    &look,
                ))
                .child(
                    buttons()
                        .child(button("approve", yes, Kind::Primary, APPROVE))
                        .child(button("decline", no, Kind::Secondary, DECLINE)),
                ),
            false => card.child(
                div()
                    .id(part(&id, "decided"))
                    .role(Role::Status)
                    .aria_label(decided)
                    .text_size(look.text_xs)
                    .leading(look.leading_normal)
                    .text_color(look.text_muted)
                    .child(decided),
            ),
        })
        .when(!error.is_empty(), |card| {
            card.child(
                asks(error.clone(), &look)
                    .id(part(&id, "error"))
                    .role(Role::Alert)
                    .aria_label(error),
            )
        });
    measured(name_of(&id), whole).into_any_element()
}

/// A plan's text in its own card, `note` over it saying how far it got, and `short` under it that
/// not all of it was kept, as in a reply an earlier release recorded.
fn proposal(
    id: &ElementId,
    text: SharedString,
    note: Option<&'static str>,
    short: bool,
    look: &Tokens,
) -> impl IntoElement + use<> {
    let quiet = |text: &'static str| {
        div()
            .text_size(look.text_xs)
            .leading(look.leading_normal)
            .text_color(look.text_muted)
            .child(aloud(text))
    };
    let plan = div()
        .id(id.clone())
        .role(Role::Region)
        .aria_label("Proposed plan")
        .min_w(px(0.))
        .px(px(16.))
        .py(px(14.))
        .border_1()
        .border_l(px(3.))
        .border_color(look.border)
        .rounded(look.radius_lg)
        .bg(look.surface_1)
        .child(
            div()
                .mb(px(8.))
                .sized(look.text_xs, look)
                .weight(600.)
                .letter_spacing(look.tracking_tight, look)
                .text_color(look.accent_text)
                .child("Proposed plan"),
        )
        .children(note.map(quiet))
        .child(markdown(part(id, "text"), text))
        .when(short, |plan| {
            plan.child(quiet(
                "This plan exceeds the display limit. Only part is shown.",
            ))
        });
    // The accent's line down its start, which gives way to the outline around its corners where a
    // page joins the two.
    let around = look.radius_lg;
    let line = div()
        .absolute()
        .top(around * 0.133)
        .bottom(around * 0.133)
        .left_0()
        .w((around * 0.63).max(px(3.)))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top(-around * 0.133)
                .bottom(-around * 0.133)
                .left_0()
                .w(px(60.))
                .border_1()
                .border_l(px(3.))
                .border_color(look.accent_strong)
                .rounded(around),
        );
    measured(name_of(id), div().relative().child(plan).child(line))
}

/// The text of a plan in its card.
pub fn said(text: &SharedString, cx: &mut App) -> Said {
    Said::markdown(text, Artifacts::default(), cx)
}

/// A plan the reply `of` proposes, as far as it is written.
pub fn proposed(of: &Of, plan: &ProposedPlan, running: bool, cx: &App) -> AnyElement {
    let note = match (plan.complete, running) {
        (true, _) => None,
        (_, true) => Some("Drafting plan…"),
        _ => Some("Plan was not completed."),
    };
    let look = cx.look();
    let id = ElementId::from(super::name("proposal", &of.key(&plan.id)));
    proposal(&id, plan.text.clone(), note, plan.truncated, &look).into_any_element()
}

/// Whether implementing the plan the reply `of` proposed is offered: nothing followed it yet, and its
/// chat can go on.
pub fn is_implementable(of: &Of, cx: &App) -> bool {
    let message = of.read(cx).filter(|_| of.last && !of.read_only);
    message.is_some_and(composer::is_plan) && composer::can_send(&of.chat_id, cx)
}

/// Codex's question after a plan, as its own app asks it.
pub fn implement(of: &Of, cx: &App) -> AnyElement {
    let look = cx.look();
    let id = ElementId::from(super::name("implement", &of.message));
    let chat = of.chat_id.clone();
    let whole = card(&id, "Implement this plan", false, &look)
        .child(asks("Implement this plan?", &look))
        .child(
            buttons().child(
                Button::new(part(&id, "yes"), "Yes, implement this plan")
                    .kind(Kind::Primary)
                    .on_click(move |_, _, cx| composer::implement_plan(&chat, cx)),
            ),
        );
    measured(name_of(&id), whole).into_any_element()
}
