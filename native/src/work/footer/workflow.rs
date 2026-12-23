//! A workflow that Claude Code ran for a reply: its phases and agents (NativeWorkflowPanel.svelte).
use super::{Shows, quiet};
use crate::{
    format,
    look::{HasLook, Tokens},
    model::{NativeAgent, NativeRun, Status, StepStatus},
    motion::fading,
    text::Said,
    ui::{
        Held, TextStyles, Touchable, disclosure, icon, ringed, selectable, spinner, spoken_heading,
    },
    work::{
        marks::{figures, told},
        moves, opened,
        plan::native_label,
    },
};
use gpui_kit::{
    AnyElement, App, Div, FontWeight, IntoElement, ParentElement, Role, SharedString, Stateful,
    Styled, Window, base, div, prelude::*, px,
};
use std::rc::Rc;

/// Where its agents are open or closed, among what is open of the message.
fn part(run: &NativeRun) -> SharedString {
    format!("footer/workflow:{}", run.id).into()
}

/// Facts about a run or an agent, one after another.
fn facts(facts: Vec<String>, look: &Tokens) -> Div {
    div()
        .flex()
        .flex_wrap()
        .gap_x(px(14.))
        .gap_y(px(6.))
        .sized(look.text_xs, look)
        .font_features(figures(look))
        .text_color(look.text_muted)
        .children(
            facts
                .into_iter()
                .map(|fact| told(div(), fact.clone()).child(fact)),
        )
}

fn paragraph(said: SharedString, look: &Tokens) -> Stateful<Div> {
    told(div(), said.clone())
        .text_size(look.text_sm)
        .leading(look.leading_normal)
        .text_color(look.text_secondary)
        .child(said)
}

fn tokens(tokens: Option<u64>) -> Option<String> {
    Some(format!("{} tokens", format::count(tokens? as i64)))
}

/// The phases of a run, each with its agents. Those of no phase that is known stand under a heading of
/// their own.
fn phases(run: &NativeRun) -> Vec<(SharedString, Vec<&NativeAgent>)> {
    let known = |agent: &NativeAgent| {
        run.phases
            .iter()
            .any(|p| Some(p.index) == agent.phase_index)
    };
    let mut phases: Vec<(SharedString, Vec<&NativeAgent>)> = run
        .phases
        .iter()
        .map(|phase| {
            let of = |agent: &&NativeAgent| agent.phase_index == Some(phase.index);
            (phase.title.clone(), run.agents.iter().filter(of).collect())
        })
        .collect();
    let others: Vec<&NativeAgent> = run.agents.iter().filter(|agent| !known(agent)).collect();
    if !others.is_empty() {
        phases.push(("Agents".into(), others));
    }
    phases
}

/// The name an agent is open under.
fn agent_name(agent: &NativeAgent) -> SharedString {
    format!("agent:{}", agent.index).into()
}

/// What the panel of the workflow `id` says: what its open agents came to, and where its script is.
pub fn said(shows: &Rc<Shows>, id: &str, cx: &App) -> Vec<Said> {
    let run = shows.message(cx).and_then(|message| {
        let flows = message.native_workflows.as_ref()?;
        flows.runs.iter().find(|run| run.id == id)
    });
    let Some(run) = run else {
        return Vec::new();
    };
    let is_open = |name: &str| opened::is_open(&shows.of.message, &part(run), name, cx);
    let agents = phases(run).into_iter().flat_map(|(_, agents)| agents);
    let open = agents.filter(|agent| is_open(&agent_name(agent)));
    let results = open.flat_map(|agent| Said::one(agent.result.clone()));
    let script = is_open("script").then(|| Said::one(run.script_path.clone()));
    results.chain(script.into_iter().flatten()).collect()
}

pub fn panel(shows: &Rc<Shows>, id: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let found = shows.message(cx).and_then(|message| {
        let flows = message.native_workflows.as_ref()?;
        let run = flows.runs.iter().find(|run| run.id == id)?.clone();
        Some((message.status, run, flows.limited == Some(true)))
    });
    let Some((reply, run, limited)) = found else {
        return div().into_any_element();
    };
    let complete = |agent: &&NativeAgent| agent.status == StepStatus::Complete;
    let done = run.agents.iter().filter(complete).count();
    let head = [
        Some("Native Claude workflow".to_owned()),
        Some(format!("{done}/{} agents complete", run.agents.len())),
        tokens(run.tokens),
        run.duration_ms.map(|ms| format::reply_time(ms as f64)),
    ];
    let sections: Vec<Div> = phases(&run)
        .into_iter()
        .map(|(title, agents)| {
            let agents: Vec<AnyElement> = agents
                .into_iter()
                .map(|native| agent(shows, &run, native, reply, window, cx))
                .collect();
            div()
                .child(
                    spoken_heading(title.clone())
                        .mt(px(16.))
                        .mb(px(4.))
                        .sized(look.text_xs, &look)
                        .weight(600.)
                        .text_color(look.text_muted)
                        .child(title),
                )
                .children(agents)
        })
        .collect();
    let nothing = run.phases.is_empty() && run.agents.is_empty();
    let waits = matches!(run.status, StepStatus::Pending | StepStatus::Running);
    let muted = |said: &'static str| paragraph(said.into(), &look).text_color(look.text_muted);
    let error =
        (!run.error.is_empty()).then(|| paragraph(run.error.clone(), &look).role(Role::Alert));
    let described = !run.description.is_empty();
    let content = div()
        .px(px(14.))
        .py(px(10.))
        .child(facts(head.into_iter().flatten().collect(), &look))
        .children(described.then(|| paragraph(run.description.clone(), &look)))
        .children(sections)
        .children(nothing.then(|| {
            muted(match waits && reply == Status::Running {
                true => "Waiting for phases and agents…",
                false => "No phase or agent details reported.",
            })
        }))
        .children(error)
        .children(
            (run.limited == Some(true)).then(|| muted("Display limit reached; more may exist.")),
        )
        .children((!run.script_path.is_empty()).then(|| script(shows, &run, &look, cx)))
        .children(limited.then(|| muted("Only the first 16 native workflow runs are shown.")));
    let name = shows.of.key(format_args!("footer/workflow:{id}-panel"));
    let called = match run.name.is_empty() {
        true => "Claude workflow".into(),
        false => run.name.clone(),
    };
    super::panel(name, called, content, &look)
}

/// Where the script of a workflow is.
fn script(shows: &Rc<Shows>, run: &NativeRun, look: &Tokens, cx: &App) -> Div {
    let place = part(run);
    let open = opened::is_open(&shows.of.message, &place, "script", cx);
    let (sizes, path, of) = (look.clone(), run.script_path.clone(), shows.of.clone());
    let heading = look.clone();
    let id = shows.of.key(format_args!("{place}/script"));
    let text = shows.of.key(format_args!("{place}/script-path"));
    let details = disclosure(id, "Workflow script", open)
        .heading(move |_, _| {
            div()
                .py(px(4.))
                .sized(heading.text_sm, &heading)
                .text_color(heading.text_muted)
                .child("Workflow script")
        })
        .content(move |_, _| {
            div()
                .font(sizes.code.font(FontWeight(400.)))
                .text_size(sizes.text_xs)
                .line_height(sizes.code.line(sizes.text_xs, sizes.scale))
                .child(selectable(text, path))
        })
        .on_change(move |open, _, cx| opened::set_open(&of, &place, &"script".into(), open, cx));
    div().mt(px(12.)).child(details)
}

/// An agent of the workflow, which opens to what it ran on and came to.
fn agent(
    shows: &Rc<Shows>,
    run: &NativeRun,
    agent: &NativeAgent,
    reply: Status,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let label = native_label(agent.status, reply);
    let place = part(run);
    let name = agent_name(agent);
    let open = opened::is_open(&shows.of.message, &place, &name, cx);
    let id = shows.of.key(format_args!("{place}/{name}"));
    let held = Held::new(id, None, true, window, cx);
    let ground = match held.hovered() {
        true => look.hover,
        false => gpui_kit::transparent_black(),
    };
    let ground = fading(&held.id, "background", ground, window, cx);
    let mark = match label {
        "Complete" => icon("check", 14.).color(look.text_muted).into_any_element(),
        "Running" => spinner(14., look.text_muted, cx),
        _ => icon("circle", 14.)
            .color(look.text_muted)
            .into_any_element(),
    };
    let called: SharedString = match agent.label.is_empty() {
        true => format!("Agent {}", agent.index).into(),
        false => agent.label.clone(),
    };
    let (of, toggles) = (shows.of.clone(), name.clone());
    let button = base::Button::new(held.id.clone())
        .track_focus(&held.focus)
        .touches(&held.touch)
        .accessibility_label(format!("{called}, {label}"))
        .aria_expanded(open)
        .relative()
        .block()
        .rounded(look.radius_md)
        .bg(ground)
        .cursor_pointer()
        .on_click({
            let place = place.clone();
            move |_, _, cx| opened::set_open(&of, &place, &toggles, !open, cx)
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(9.))
                .px(px(8.))
                .py(px(6.))
                .sized(look.text_sm, &look)
                .text_color(look.text_secondary)
                .child(mark)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .weight(600.)
                        .child(called.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .sized(look.text_xs, &look)
                        .text_color(look.text_muted)
                        .child(label),
                )
                .child(icon("chevron-down", 12.).color(look.text_faint)),
        );
    let detail = open.then(|| {
        let model = Some(agent.model.to_string()).filter(|model| !model.is_empty());
        let ran = [
            model.clone(),
            tokens(agent.tokens),
            agent.duration_ms.map(|ms| format::reply_time(ms as f64)),
        ];
        // One at work has no result yet, only its model and tokens to show.
        let at_work =
            matches!(label, "Running" | "Pending") && (model.is_some() || agent.tokens.is_some());
        let result = shows.of.key(format_args!("{place}/{name}/result"));
        div()
            .px(px(22.))
            .py(px(6.))
            .child(facts(ran.into_iter().flatten().collect(), &look))
            .children((!agent.result.is_empty()).then(|| {
                div()
                    .text_size(look.text_sm)
                    .leading(look.leading_normal)
                    .text_color(look.text_secondary)
                    .child(selectable(result, agent.result.clone()))
            }))
            .children(
                (agent.result.is_empty() && !at_work)
                    .then(|| quiet("No result preview.", &look).text_size(look.text_sm)),
            )
    });
    let opened = opened::since(&shows.of.message, &place, &name, cx);
    let detail =
        detail.map(|detail| moves::revealed(opened, detail.into_any_element(), window, cx));
    div()
        .child(
            div()
                .mx(px(-8.))
                .child(ringed(button, &held, look.radius_md)),
        )
        .children(detail)
        .into_any_element()
}
