//! A workflow that Claude Code ran for a reply, inside the panel (NativeWorkflowPanel.svelte): its phases
//! with their agents, each of which opens to what it came to, and where its script is.
use super::{Inside, Of, Side};
use crate::{
    format,
    frame::At,
    kit::{self, Child, El, el, icon, time},
    model::{NativeAgent, NativeRun, Status, StepStatus},
    text::markdown,
    work::plan::native_label,
};
use gpui_kit::{App, SharedString};
use std::collections::HashSet;

/// The agents its reader opened, by their runs and numbers.
#[derive(Default)]
pub struct Shows {
    open: HashSet<(SharedString, u64)>,
}

/// What the panel knows the run `run` of the reply `message` by.
pub fn at(message: &str, run: &str) -> At {
    At::of("native", format!("{message}/{run}"))
}

/// What a run is called.
pub fn name(run: &NativeRun) -> SharedString {
    match run.name.is_empty() {
        true => "Claude workflow".into(),
        false => run.name.clone(),
    }
}

/// The phases of a run, each with its agents. Those of no phase that is known stand under a heading of
/// their own.
fn phases(run: &NativeRun) -> Vec<(SharedString, Vec<&NativeAgent>)> {
    let known = |agent: &NativeAgent| {
        run.phases
            .iter()
            .any(|phase| Some(phase.index) == agent.phase_index)
    };
    let phases = run.phases.iter().map(|phase| {
        let of = |agent: &&NativeAgent| agent.phase_index == Some(phase.index);
        (phase.title.clone(), run.agents.iter().filter(of).collect())
    });
    let mut phases: Vec<(SharedString, Vec<&NativeAgent>)> = phases.collect();
    let others: Vec<&NativeAgent> = run.agents.iter().filter(|agent| !known(agent)).collect();
    if !others.is_empty() {
        phases.push(("Agents".into(), others));
    }
    phases
}

/// How a run stands, and how many of its agents are done.
pub fn says(run: &NativeRun, reply: Status) -> String {
    let label = native_label(run.status, reply);
    let done = run
        .agents
        .iter()
        .filter(|own| own.status == StepStatus::Complete)
        .count();
    match run.agents.is_empty() {
        true => label.to_owned(),
        false => format!("{label}, {done} of {} agents", run.agents.len()),
    }
}

fn facts(tokens: Option<u64>, ms: Option<u64>) -> Vec<String> {
    let tokens = tokens.map(|count| format!("{} tokens", kit::tokens(count as f64)));
    let ms = ms.map(|ms| time(ms as f64 / 1000.));
    tokens.into_iter().chain(ms).collect()
}

fn agent(of: &Of, run: &NativeRun, own: &NativeAgent, reply: Status, cx: &App) -> Vec<Child> {
    let label = native_label(own.status, reply);
    let key = (run.id.clone(), own.index);
    let open = of.side.read(cx).native.open.contains(&key);
    let called: SharedString = match own.label.is_empty() {
        true => format!("Agent {}", own.index).into(),
        false => own.label.clone(),
    };
    let mark: Child = match label {
        "Running" => el("i.light.work").into(),
        "Complete" => icon("check", 14.).into(),
        "Failed" => icon("x", 14.).into(),
        _ => icon("circle", 14.).into(),
    };
    let model = Some(own.model.to_string()).filter(|model| !model.is_empty());
    let facts = facts(own.tokens, own.duration_ms);
    let mut small: Vec<String> = model.into_iter().chain(facts).collect();
    small.insert(0, label.to_owned());
    let small = small.join(", ");
    let side = of.side.clone();
    let row = el("button.line")
        .key(SharedString::from(format!("native/{}", own.index)))
        .expanded(open)
        .says(format!("{called}, {small}"))
        .child(mark)
        .child(
            el("span.name")
                .child(el("span").child(called))
                .child(el("small").child(small)),
        )
        .child(
            icon("chevron-right", 13.)
                .class("turn")
                .class_if(open, "down"),
        )
        .press(move |_, _, cx| {
            Side::change(&side, cx, |side| {
                if !side.native.open.remove(&key) {
                    side.native.open.insert(key.clone());
                }
            });
        });
    let mut all: Vec<Child> = vec![row.into()];
    if open {
        let result: El = match own.result.trim().is_empty() {
            true => el("p.none").child("Nothing told yet."),
            false => {
                let id = SharedString::from(format!("native/{}/{}/result", run.id, own.index));
                el("div.pr-note").put(markdown(id, own.result.clone()).plain())
            }
        };
        all.push(result.into());
    }
    all
}

pub fn inside(of: &Of, at: &At, cx: &mut App) -> Option<Inside> {
    let (message, id) = at.id.split_once('/')?;
    let (run, reply) = {
        let message = of.chat.read(cx).message(message)?;
        let flows = message.native_workflows.as_ref()?;
        (
            flows.runs.iter().find(|run| run.id == id)?.clone(),
            message.status,
        )
    };
    let mut head = vec![says(&run, reply)];
    head.extend(facts(run.tokens, run.duration_ms));
    let mut all: Vec<Child> = vec![el("p.none").child(head.join(", ")).into()];
    if !run.description.is_empty() {
        all.push(el("p").child(run.description.clone()).into());
    }
    if !run.error.is_empty() {
        let error = run.error.clone();
        all.push(
            el("p.error")
                .role("alert")
                .says(error.clone())
                .child(error)
                .into(),
        );
    }
    let phases = phases(&run);
    for (title, agents) in &phases {
        let count = el("small").child(agents.len().to_string());
        all.push(el("h4").child(title.clone()).child(count).into());
        for own in agents {
            all.extend(agent(of, &run, own, reply, cx));
        }
    }
    if phases.is_empty() {
        let waits = matches!(run.status, StepStatus::Pending | StepStatus::Running);
        let says = match waits && reply == Status::Running {
            true => "Waiting for its first agents…",
            false => "Nothing was told of its agents.",
        };
        all.push(el("p.none").child(says).into());
    }
    if run.limited == Some(true) {
        all.push(el("p.none").child("There may be more than these.").into());
    }
    if !run.script_path.is_empty() {
        let path = run.script_path.clone();
        let own = el("dd.path").title(path.clone()).child(path);
        let row = el("div").child(el("dt").child("Script")).child(own);
        all.push(el("dl").child(row).into());
    }
    Some(Inside {
        name: name(&run),
        bare: false,
        children: all,
    })
}

/// When a run of a reply that began then ended, where that is known.
pub fn ended(began: Option<format::Millis>, run: &NativeRun) -> Option<format::Millis> {
    Some(began? + run.duration_ms? as format::Millis)
}
