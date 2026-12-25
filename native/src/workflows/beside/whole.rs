//! The panel of a workflow as a whole: what it is for, what keeps it from running, what starts it, where
//! it runs and how that went so far; and of one that pursues a goal: that, who leads and helps, and what
//! has been handed out.
use super::{
    Side,
    last::long,
    parts::{adds, lines, plain, sect, sect_with, seg},
    runs, times,
    waiting::waiting,
};
use crate::{
    format,
    kit::{Child, Choice, El, el, icon, opt, pick, print, switch, time},
    model::HasModel,
    ui::ModelMark,
    workflows::{
        flows::{made, tried},
        graph::{self, Status, agent_status, child_status, choice_of, starts, who_of},
        live::Live,
        page::{
            Editor, Place,
            dialogs::{self, Doomed},
        },
        pickers::{self, Driver, continuing, joined, moved, name_of},
        steps::{kind, overlap_label, settings, step_icon},
    },
};
use agent_studio_core::workflows::model::{
    AgentStatus, DriverChoice, Node, Overlap, Role, Run, RunStatus, TaskStatus, TriggerKind,
    WorkerChoice, trigger_of,
};
use gpui_kit::{App, Entity, Pixels, SharedString, Window};
use serde_json::Value;

/// Where something runs, and which computers go on with it while that one is off.
pub fn driver(
    now: &DriverChoice,
    cx: &App,
    put: impl Fn(DriverChoice, &mut App) + Clone + 'static,
) -> Vec<El> {
    let drivers = std::rc::Rc::new(pickers::drivers(cx));
    let list = drivers.iter().map(|own| {
        let choice = Choice::new(own.id.clone(), own.name.clone());
        match (own.offline, own.server) {
            (true, _) => choice.note("Offline"),
            (false, true) => choice.note("Server"),
            (false, false) => choice,
        }
    });
    let (own, known, puts) = (now.clone(), drivers.clone(), put.clone());
    let on = pick(
        "Runs on",
        SharedString::from(now.preferred.clone()),
        list.collect(),
        move |id: SharedString, _, cx| puts(moved(&own, &id, &known), cx),
    );
    let on = on.unknown(name_of(&now.preferred, &drivers)).draw();
    let mut all = vec![opt("Runs on", None, vec![on.into()]).key("runs-on")];
    let others: Vec<&Driver> = drivers
        .iter()
        .filter(|own| own.id != now.preferred)
        .collect();
    if others.is_empty() {
        return all;
    }
    let next = continuing(now, &drivers);
    let (own, puts) = (now.clone(), put.clone());
    all.push(
        switch(
            "Elsewhere while that is off",
            None,
            !next.is_empty(),
            true,
            move |on, _, cx| {
                let choice = DriverChoice {
                    preferred: own.preferred.clone(),
                    elsewhere: on,
                    continue_on: None,
                };
                puts(choice, cx);
            },
        )
        .key("elsewhere"),
    );
    if !next.is_empty() && others.len() > 1 {
        let buttons = others.into_iter().map(|other| {
            let on = next.contains(&other.id);
            let (own, known, puts) = (now.clone(), drivers.clone(), put.clone());
            let id = other.id.clone();
            el("button")
                .key(id.clone())
                .pressed(on)
                .child(other.name.clone())
                .press(move |_, _, cx| puts(joined(&own, &id, !on, &known), cx))
        });
        let buttons: Vec<El> = buttons.collect();
        all.push(
            el("div.w-hands")
                .key("others")
                .role("group")
                .says("Goes on at")
                .children(buttons),
        );
    }
    all
}

fn start_row(node: &Node, editor: &Entity<Editor>, cx: &App) -> El {
    let kind = trigger_of(node);
    let says = match kind {
        TriggerKind::Manual => "By hand".to_owned(),
        _ => starts(node, &Live(cx)),
    };
    let config = settings("start", &node.config);
    let schedules = times::schedules_of(&config);
    let is_clock = kind == TriggerKind::Schedule;
    let on = !is_clock || schedules.iter().any(|schedule| schedule.enabled);
    let at = cx.now();
    let next = (is_clock && on).then(|| {
        let next = times::next_times(&schedules, times::hours_of(&config).as_ref(), at, 1);
        match next.first() {
            Some(next) => {
                let says = times::time_says(*next, at);
                let says = says
                    .replacen("Today", "today", 1)
                    .replacen("Tomorrow", "tomorrow", 1);
                format!("Next {says}")
            }
            None => "Next never".into(),
        }
    });
    let id = SharedString::from(node.id.clone());
    let (opens, chosen) = (editor.clone(), id.clone());
    let face = el("button")
        .key("open")
        .child(el("span.w-ic").child(icon(step_icon(node), 14.)))
        .child(
            el("span.name")
                .child(el("span").child(says.clone()))
                .children(next.map(|next| el("small").child(next))),
        )
        .press(move |_, _, cx| {
            opens.update(cx, |editor, cx| editor.select(Some(chosen.clone()), cx));
        });
    let sets = editor.clone();
    let own = id.clone();
    let turns = is_clock.then(|| {
        el("input")
            .key("on")
            .attr("type", "checkbox")
            .role("checkbox")
            .checked(on)
            .aria(on)
            .says(format!("Starts: {says}"))
            .press(move |_, _, cx| {
                let now = times::now(cx);
                sets.update(cx, |editor, cx| {
                    editor.change_step(&own, |node| turn(node, !on, &now), cx);
                });
            })
    });
    el("div.w-start.f-start")
        .key(id)
        .class_if(!on, "is-off")
        .child(face)
        .children(turns)
}

/// Has the schedules of a start be on, from `at` so that none starts late, or off.
fn turn(node: &mut Node, on: bool, at: &str) {
    let all = node
        .config
        .get_mut("schedules")
        .and_then(Value::as_array_mut);
    for schedule in all.into_iter().flatten() {
        schedule["enabled"] = on.into();
        if on {
            schedule["since"] = at.into();
        }
    }
}

pub fn whole(
    side: &Entity<Side>,
    editor: &Entity<Editor>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<El> {
    let Some(draft) = editor.read(cx).draft().cloned() else {
        return Vec::new();
    };
    let id = side.read(cx).id().clone();
    let writes = editor.clone();
    let typed = move |typed: &SharedString, _: &mut Window, cx: &mut App| {
        let typed = typed.to_string();
        writes.update(cx, |editor, cx| {
            editor.write(
                "description",
                |definition| definition.description = typed,
                cx,
            );
        });
    };
    let about = lines(
        "flow/about",
        "What it is for",
        &draft.description,
        "",
        2,
        typed,
        window,
        cx,
    );
    let mut all = vec![plain("about").child(super::parts::named("What it is for", about))];
    all.extend(to_fix(editor, cx));

    let nodes = draft.graph.nodes.iter().filter(|node| node.kind == "start");
    let nodes: Vec<&Node> = nodes.collect();
    let rows: Vec<El> = nodes
        .iter()
        .map(|node| start_row(node, editor, cx))
        .collect();
    let by_itself = nodes
        .iter()
        .any(|node| trigger_of(node) != TriggerKind::Manual);
    let more = editor.clone();
    let another = adds("Another start", move |_, cx| {
        let Some(start) = kind("start") else { return };
        more.update(cx, |editor, cx| {
            editor.add_step(start, &Place::default(), cx)
        });
    });
    let paused = editor.read(cx).is_paused();
    let turns = by_itself.then(|| {
        let editor = editor.clone();
        switch("Starts by itself", None, !paused, true, move |on, _, cx| {
            editor.update(cx, |editor, cx| editor.set_automatic(on, cx));
        })
        .key("automatic")
    });
    all.push(sect("Starts").children(rows).child(another).children(turns));
    if by_itself {
        let puts = editor.clone();
        let list = [Overlap::Parallel, Overlap::Queue, Overlap::Skip];
        let list = list.map(|own| (Some(own), overlap_label(own)));
        let name = "If the last run still goes on";
        let still = seg(name, &editor.read(cx).overlap(), list, move |to, _, cx| {
            if let Some(to) = to {
                puts.update(cx, |editor, cx| editor.set_overlap(to, cx));
            }
        });
        all.push(sect(name).child(still));
    }
    let puts = editor.clone();
    let place = driver(&editor.read(cx).driver(cx), cx, move |to, cx| {
        puts.update(cx, |editor, cx| editor.set_driver(to, cx));
    });
    all.push(sect("Where").children(place));
    all.extend(so_far(&id, cx));
    let chat = draft
        .assistant
        .as_ref()
        .map(|own| own.conversation_id.clone().into());
    let chat = chat.filter(|chat: &SharedString| cx.model().workspace.read(cx).row(chat).is_some());
    let name = SharedString::from(draft.name.clone());
    let gone = el("button.soft.danger.w-gone")
        .key("delete")
        .child(icon("trash", 14.))
        .child("Delete the workflow")
        .press(move |_, window, cx| {
            let doomed = Doomed::Workflow { chat: chat.clone() };
            dialogs::ask(id.clone(), name.clone(), doomed, None, window, cx);
        });
    all.push(plain("gone").child(gone));
    all
}

/// What is wrong with its graph, each leading to the step it is about.
fn to_fix(editor: &Entity<Editor>, cx: &App) -> Option<El> {
    let own = editor.read(cx);
    let issues = own.issues().clone();
    if issues.is_empty() {
        return None;
    }
    let rows = issues.iter().enumerate().map(|(at, issue)| {
        let node = issue.node_id.as_ref().and_then(|id| own.node(id));
        let name = node.map(|node| node.name().to_owned());
        let words = el("span.name")
            .child(el("span").child(issue.message.clone()))
            .children(name.map(|name| el("small").child(name)));
        let mark = match issue.blocking {
            true => el("i.light.needs.bad").child("!"),
            false => el("i.light.needs").child("!"),
        };
        let row = el("button.line")
            .key(("issue", at))
            .child(mark)
            .child(words);
        let (editor, id) = (editor.clone(), issue.node_id.clone());
        row.press(move |_, _, cx| {
            let id = id.clone().map(SharedString::from);
            editor.update(cx, |editor, cx| editor.select(id, cx));
        })
    });
    let rows: Vec<El> = rows.collect();
    Some(sect("To fix").child(el("div.w-runs").children(rows)))
}

fn so_far(id: &str, cx: &App) -> Option<El> {
    let runs = cx.model().flows.read(cx).runs_of(id).cloned()?;
    let runs: Vec<_> = runs.iter().filter(|run| !tried(run)).collect();
    let over: Vec<_> = runs.iter().filter(|run| !run.active()).collect();
    if over.is_empty() {
        return None;
    }
    let good = over
        .iter()
        .filter(|run| run.status == Some(RunStatus::Completed))
        .count();
    let long: f64 = over
        .iter()
        .filter_map(|run| {
            let began = format::parse(made(run))?;
            let ended = format::parse(run.ended_at.as_deref()?)?;
            Some((ended - began).max(0) as f64 / 1000.)
        })
        .sum();
    let fact = |name: &'static str, value: String| {
        el("div")
            .key(name)
            .child(el("dt").child(name))
            .child(el("dd").child(value))
    };
    let share = (good as f64 / over.len() as f64 * 100.).round();
    Some(
        sect("So far").child(
            el("dl.w-facts")
                .child(fact("Runs", runs.len().to_string()))
                .child(fact("Completed", format!("{share}%")))
                .child(fact("Takes", time(long / over.len() as f64))),
        ),
    )
}

// ---------- one that pursues a goal ----------
/// Who helps, as far as that is said: what is not is the lead's to choose.
fn workers(choice: &WorkerChoice, cx: &App) -> Option<El> {
    let provider = crate::model::Provider::of(choice.provider.as_deref()?)?;
    let model = choice.model.as_deref().unwrap_or_default();
    let name = crate::workflows::words::Names::model(&Live(cx), provider, model);
    let mark = ModelMark::of(provider, &name);
    Some(
        el("span.w-who")
            .child(print(&mark, 15., None))
            .child(el("span").child(name)),
    )
}

fn task_mark(status: TaskStatus, ended: bool) -> El {
    match status {
        TaskStatus::Done => icon("check", 14.).class("w-ok"),
        TaskStatus::Running if !ended => el("i.light.work"),
        TaskStatus::Failed => el("i.light.needs.bad").child("!"),
        TaskStatus::Skipped | TaskStatus::Cancelled => el("small").child("Skipped"),
        _ if ended => el("small").child("Not done"),
        _ => el("small").child("Waits"),
    }
}

fn tasks(side: &Entity<Side>, run: &Run, cx: &App) -> Option<El> {
    if run.tasks.is_empty() {
        return None;
    }
    let ended = !run.status.active();
    let done = run
        .tasks
        .iter()
        .filter(|task| task.status == TaskStatus::Done)
        .count();
    let selected = side.read(cx).selected().cloned();
    let live = Live(cx);
    let rows = run.tasks.iter().map(|task| {
        let card = SharedString::from(format!("task:{}", task.id));
        let works = run
            .agents
            .iter()
            .rfind(|own| own.task_id.as_ref() == Some(&task.id));
        let mark = works.map(|agent| {
            let who = who_of(agent, &live);
            print(&ModelMark::of(who.provider, &who.model), 15., None)
        });
        let says = match task.result.trim() {
            "" => task.description.trim(),
            result => result,
        };
        let says = agent_studio_core::workflows::js::first_line(says).to_owned();
        let words = el("span.name")
            .child(el("span").child(task.title.clone()))
            .children((!says.is_empty()).then(|| el("small").child(says)));
        let (opens, own) = (side.clone(), card.clone());
        el("button.w-task")
            .key(card.clone())
            .class_if(selected.as_ref() == Some(&card), "on")
            .child(mark.unwrap_or_else(|| icon("circle-dashed", 15.)))
            .child(words)
            .child(task_mark(task.status, ended))
            .press(move |_, _, cx| {
                opens.update(cx, |side, cx| side.choose(Some(own.clone()), cx));
            })
    });
    let rows: Vec<El> = rows.collect();
    let count = el("small").child(format!("{done} of {}", run.tasks.len()));
    Some(sect_with("Tasks", Some(count.into())).child(el("div.w-tasks").children(rows)))
}

/// The panel of the dynamic workflow `id`.
pub fn goal(
    side: &Entity<Side>,
    id: &SharedString,
    width: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> Vec<Child> {
    let Some((run, entries)) = side.update(cx, |side, cx| side.read_log(id, cx)) else {
        return vec![el("p.none").child("Opening…").into()];
    };
    let mut all: Vec<Child> = Vec::new();
    all.extend(waiting(side, id, &run, window, cx).map(Into::into));
    if run.status == RunStatus::Failed {
        let why = match run.detail.trim() {
            "" => "It has failed.",
            detail => detail,
        };
        let why = el("div.ask.bad").child(el("p").child(why.to_owned()));
        all.push(plain("failed").child(why).into());
    }
    if let Some(mission) = &run.mission {
        let text = long(side, "goal", mission.text.trim(), false, cx);
        all.push(
            sect("Goal")
                .child(el("div.w-goal-text").children(text))
                .into(),
        );
        let who = choice_of(&mission.orchestrator, &Live(cx));
        all.push(sect("Leads").child(graph::who(&who)).into());
        let workers = mission.workers.as_ref().and_then(|own| workers(own, cx));
        all.extend(workers.map(|own| sect("Works with").child(own).into()));
    }
    all.extend(tasks(side, &run, cx).map(Into::into));
    all.extend(helpers(side, &run, cx).map(Into::into));
    all.extend(runs::result(side, &run, cx).map(Into::into));
    let at = runs::now(run.status.active(), cx);
    let began = format::parse(&run.started_at).unwrap_or(at);
    let ended = run
        .ended_at
        .as_deref()
        .and_then(format::parse)
        .unwrap_or(at);
    let took = el("small").child(time((ended - began).max(0) as f64 / 1000.));
    let log = runs::log(side, id, &run, &entries, width, window, cx);
    all.push(
        sect_with("What it did", Some(took.into()))
            .child(log)
            .into(),
    );
    all.extend(super::notes::notes(side, id, &run, cx).map(Into::into));
    all.push(runs::facts(side, id, &run, cx).into());
    all
}

/// The agents and the workflows it started beside the tasks of its plan.
fn helpers(side: &Entity<Side>, run: &Run, cx: &App) -> Option<El> {
    let live = Live(cx);
    let mark = |status: Status| match status {
        Status::Done => icon("check", 14.).class("w-ok"),
        Status::Failed => el("i.light.needs.bad").child("!"),
        Status::Attention => el("i.light.needs").child("?"),
        status if status.goes_on() => el("i.light.work"),
        status => el("small").child(status.text()),
    };
    let row = |card: String, before: El, name: String, status: Status| {
        let card = SharedString::from(card);
        let (opens, own) = (side.clone(), card.clone());
        el("button.w-task")
            .key(card)
            .child(before)
            .child(el("span.name").child(el("span").child(name)))
            .child(mark(status))
            .press(move |_, _, cx| {
                opens.update(cx, |side, cx| side.choose(Some(own.clone()), cx));
            })
    };
    let own = |agent: &&agent_studio_core::workflows::model::Agent| {
        let known = agent.task_id.as_ref();
        agent.role != Role::Orchestrator
            && !known.is_some_and(|id| run.tasks.iter().any(|task| task.id == *id))
    };
    let agents = run.agents.iter().filter(own).map(|agent| {
        let who = who_of(agent, &live);
        let before = print(&ModelMark::of(who.provider, &who.model), 15., None);
        let status = match agent.status {
            AgentStatus::Lost => Status::Failed,
            _ => agent_status(agent, &live),
        };
        row(
            format!("agent:{}", agent.conversation_id),
            before,
            agent.title.clone(),
            status,
        )
    });
    let children = run.children.iter().map(|child| {
        let status = child_status(child.status);
        row(
            format!("workflow:{}", child.run_id),
            icon("workflow", 15.),
            child.title.clone(),
            status,
        )
    });
    let rows: Vec<El> = agents.chain(children).collect();
    (!rows.is_empty()).then(|| sect("Beside the tasks").child(el("div.w-tasks").children(rows)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::fixtures::{definition, node};
    use serde_json::json;

    #[test]
    fn a_clock_that_is_turned_on_again_starts_nothing_late() {
        let mut own = node("start", "start", 0., 0.);
        own["config"] =
            json!({ "trigger": "schedule", "schedules": [{ "id": "a" }, { "id": "b" }] });
        let made = definition(json!({ "graph": { "nodes": [own], "edges": [] } }));
        let mut own = made.graph.nodes[0].clone();
        turn(&mut own, false, "never");
        let on = |own: &Node| -> Vec<bool> {
            let config = settings("start", &own.config);
            times::schedules_of(&config)
                .iter()
                .map(|own| own.enabled)
                .collect()
        };
        assert_eq!(on(&own), [false, false]);
        assert!(own.config["schedules"][0].get("since").is_none());
        turn(&mut own, true, "2026-12-25T10:00:00.000Z");
        assert_eq!(on(&own), [true, true]);
        assert_eq!(
            own.config["schedules"][1]["since"],
            "2026-12-25T10:00:00.000Z"
        );
    }
}
