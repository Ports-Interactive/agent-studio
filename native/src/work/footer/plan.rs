//! A reply's plan, step by step (PlanPanel.svelte).
use super::{Shows, quiet};
use crate::{
    look::{HasLook, Tokens},
    model::{Status, StepStatus},
    ui::{Hinted, TextStyles, icon, spinner},
    work::{
        marks::{text_width, told},
        plan::{Step, plan_steps, step_label, steps},
    },
};
use gpui_kit::{
    AnyElement, App, Div, Hsla, IntoElement, ParentElement, Pixels, SharedString, Stateful, Styled,
    Window, div, prelude::*, px,
};
use std::rc::Rc;

/// How a step reads in a reply that stands so: one in progress as its reply ended stopped with it,
/// or nobody knows.
fn standing(step: StepStatus, reply: Status) -> (StepStatus, &'static str) {
    let status = match (step, reply) {
        (StepStatus::Running, Status::Running) => StepStatus::Running,
        (StepStatus::Running, Status::Cancelled) => StepStatus::Cancelled,
        (StepStatus::Running, _) => StepStatus::Unknown,
        (step, _) => step,
    };
    let label = match status {
        StepStatus::Error => "Failed",
        StepStatus::Cancelled => "Stopped",
        _ => step_label(step, reply),
    };
    (status, label)
}

fn line(step: &Step, reply: Status, space: Pixels, look: &Tokens, cx: &App) -> Stateful<Div> {
    let (status, label) = standing(step.status, reply);
    let (mark, title) = match status {
        StepStatus::Complete => (icon("check", 15.).color(look.success), look.text_muted),
        StepStatus::Error => (
            icon("circle-alert", 15.).color(look.text_faint),
            look.text_secondary,
        ),
        StepStatus::Cancelled => (
            icon("square", 13.).color(look.text_faint),
            look.text_secondary,
        ),
        StepStatus::Running => (icon("circle", 14.), look.text),
        _ => (
            icon("circle", 14.).color(look.text_faint),
            look.text_secondary,
        ),
    };
    let mark = match status {
        StepStatus::Running => spinner(15., look.accent_strong, cx),
        _ => mark.into_any_element(),
    };
    row(mark, step.title.clone(), title, label, space, look)
}

/// A step's mark, its title and how it stands, whose words are `space` apart.
fn row(
    mark: AnyElement,
    said: SharedString,
    color: Hsla,
    label: &'static str,
    space: Pixels,
    look: &Tokens,
) -> Stateful<Div> {
    told(div(), format!("{said}, {label}"))
        .flex()
        .items_start()
        .gap(px(9.))
        .text_size(look.text_sm)
        .leading(look.leading_snug)
        .child(
            // Its middle is on that of the first line.
            div()
                .id("mark")
                .flex()
                .flex_none()
                .pt(look.text_px(8.5) - look.control_px(7.5))
                .hint(label)
                .child(mark),
        )
        .child(div().flex_1().min_w(px(0.)).text_color(color).child(said))
        .child(
            // Word by word: GPUI sets a line that wraps off its right edge by the space that ends it.
            div()
                .flex()
                .flex_wrap()
                .flex_shrink(1.)
                .justify_end()
                .gap_x(space)
                .max_w(look.text_px(110.))
                .text_size(look.text_2xs)
                .text_color(look.text_muted)
                .children(label.split(' ')),
        )
}

pub fn panel(shows: &Rc<Shows>, window: &Window, cx: &App) -> AnyElement {
    let look = cx.look();
    let space = text_width(" ", look.text_2xs, look.font(400.), window);
    let Some(message) = shows.message(cx) else {
        return div().into_any_element();
    };
    let reply = message.status;
    let legacy = message.workflow.is_some();
    let steps = steps(message).unwrap_or_default();
    let complete = |step: &&Step| step.status == StepStatus::Complete;
    let unfinished = !message.is_running() && steps.iter().filter(complete).count() < steps.len();
    let explanation = message
        .plan
        .as_ref()
        .and_then(|plan| plan.explanation.clone());
    let explanation = explanation.filter(|said| !legacy && !said.is_empty());
    let note = |said: SharedString| quiet(said, &look).mb(px(10.));
    let list = |lines: Vec<Stateful<Div>>| div().flex().flex_col().gap(px(8.)).children(lines);
    // A sequence that another release drove stands over the plan the agent keeps.
    let own = legacy.then(|| plan_steps(message)).flatten();
    let own = own.filter(|steps| !steps.is_empty()).map(|steps| {
        let lines = steps.iter().map(|step| {
            let label = step_label(step.status, reply);
            let done = step.status == StepStatus::Complete;
            let running = step.status == StepStatus::Running && reply == Status::Running;
            let title = step.active.clone().filter(|_| running);
            let mark = if done {
                icon("check", 15.)
            } else {
                icon("circle", 14.)
            };
            let mark = mark.color(look.text_faint).into_any_element();
            let title = title.unwrap_or(step.title.clone());
            row(mark, title, look.text_secondary, label, space, &look)
        });
        div()
            .border_t_1()
            .border_color(look.border)
            .pt(px(12.))
            .mt(px(14.))
            .child(
                quiet("Agent’s current plan", &look)
                    .weight(500.)
                    .sized(look.text_xs, &look)
                    .mb(px(10.)),
            )
            .child(list(lines.collect()))
    });
    let ended = match (reply, legacy) {
        (Status::Cancelled, true) => "Stopped. Remaining steps were not run.",
        (Status::Cancelled, false) => "Stopped. Unfinished steps remain unconfirmed.",
        _ => "Unfinished steps remain as reported.",
    };
    let content = div()
        .px(px(14.))
        .py(px(10.))
        .children(legacy.then(|| note("Legacy prompt sequence (saved history).".into())))
        .children(
            steps
                .is_empty()
                .then(|| note("The agent cleared its plan.".into())),
        )
        .children(explanation.map(note))
        .child(list(
            steps
                .iter()
                .map(|step| line(step, reply, space, &look, cx))
                .collect(),
        ))
        .children(own)
        .children(unfinished.then(|| quiet(ended, &look).mt(px(12.))));
    let name = shows.of.key("footer/plan-panel");
    super::panel(name, "Plan", content, &look)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_under_way_as_its_reply_ended_never_reads_as_done_or_at_work() {
        use StepStatus::*;
        assert_eq!(standing(Running, Status::Running), (Running, "In progress"));
        assert_eq!(standing(Running, Status::Cancelled), (Cancelled, "Stopped"));
        let unknown = (Unknown, "Not confirmed complete");
        assert_eq!(standing(Running, Status::Complete), unknown);
        assert_eq!(standing(Running, Status::Error), (Unknown, "Unfinished"));
        assert_eq!(standing(Error, Status::Complete), (Error, "Failed"));
        assert_eq!(standing(Pending, Status::Running), (Pending, "Pending"));
    }
}
