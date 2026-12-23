//! What a run set out to do and what came of it (`.overview`): a dynamic workflow's goal, a run's inputs
//! and its result, when it ran and where, and its notes.
use super::{
    History, Told,
    long::{heading, long},
    notes::notes,
};
use crate::{
    look::{HasLook, Tokens},
    model::{Clock, HasModel},
    ui::{Button, Kind, TextStyles, selectable, spoken},
    workflows::{
        form::driver_picker, live::computer_name, page::runs::took, pickers, words::run_time,
    },
};
use agent_studio_core::workflows::{
    js,
    model::{CommandKind, Mode, Run, StartConfig, config},
};
use gpui_kit::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Pixels,
    Role, SharedString, StatefulInteractiveElement, Styled, TextRun, Window, div, px,
};

/// How many lines of a goal show until all of it is asked for.
const LINES: usize = 4;
const LETTERS: usize = 240;
/// More letters than those lines can show: of a longer goal, no more is laid out until then.
const SHOWN: usize = 4000;

/// What a run set out to do and what came of it. Either may be long, so they are read as the run
/// changes rather than with each frame.
pub struct Reads {
    goal: Option<Goal>,
    result: SharedString,
}

/// A dynamic workflow's goal.
struct Goal {
    whole: SharedString,
    /// Its beginning, which shows alone while it is long.
    first: SharedString,
    is_long: bool,
}

impl Reads {
    pub fn new(run: &Run) -> Self {
        let goal = run.mission.as_ref().map(|mission| {
            let text = mission.text.as_str();
            Goal {
                whole: text.to_owned().into(),
                first: js::head(text, SHOWN).to_owned().into(),
                is_long: js::length(text) > LETTERS || text.split('\n').count() > LINES,
            }
        });
        let result = run.output.clone().filter(|_| !run.status.active());
        Self {
            goal,
            result: result.unwrap_or_default().into(),
        }
    }
}

fn goal(history: &Entity<History>, goal: &Goal, cx: &App) -> Vec<AnyElement> {
    let look = cx.look();
    let id = SharedString::from("goal");
    let whole = history.read(cx).whole.contains(&id);
    let words = match whole {
        true => div().child(selectable("goal", goal.whole.clone())),
        false => {
            let first = spoken("goal", goal.first.clone()).child(goal.first.clone());
            div().child(first.overflow_hidden().line_clamp(LINES))
        }
    };
    let words = words
        .text_color(look.text)
        .lined(look.text_sm, look.leading_normal, &look);
    let mut parts = vec![words.into_any_element()];
    if goal.is_long {
        let history = history.clone();
        let more = if whole { "Show less" } else { "Show all" };
        let button = Button::new("goal/more", more)
            .kind(Kind::Text)
            .on_click(move |_, _, cx| {
                history.update(cx, |history, cx| history.show_whole(&id, cx));
            });
        parts.push(div().flex().child(button).into_any_element());
    }
    parts
}

/// How wide the longest of `names` is.
fn widest<'a>(names: impl Iterator<Item = &'a String>, look: &Tokens, window: &Window) -> Pixels {
    let run = |len| TextRun {
        len,
        font: look.interface.font(FontWeight(400.)),
        color: look.text_muted,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let widths = names.map(|name| {
        let name = SharedString::from(name.replace('\n', " "));
        let run = run(name.len());
        let system = window.text_system();
        system.shape_line(name, look.text_xs, &[run], None).width()
    });
    look.holding(widths.fold(px(0.), Pixels::max))
}

/// What the run was given, in the order its triggers ask for it.
fn in_order(run: &Run) -> Vec<(&String, &String)> {
    let starts = run.graph.nodes.iter().filter(|node| node.kind == "start");
    let asked = starts.flat_map(|node| config::<StartConfig>(node, "start").inputs);
    let asked: Vec<String> = asked.map(|input| input.name).collect();
    let mut given: Vec<_> = run.inputs.iter().collect();
    given.sort_by_key(|(name, _)| {
        asked
            .iter()
            .position(|asked| asked == *name)
            .unwrap_or(asked.len())
    });
    given
}

/// What the run was given, each value beside its name.
fn inputs(run: &Run, window: &Window, cx: &App) -> Option<AnyElement> {
    if run.inputs.is_empty() {
        return None;
    }
    let look = cx.look();
    let names = widest(run.inputs.keys(), &look, window);
    let rows = in_order(run).into_iter().map(|(name, value)| {
        div()
            .flex()
            .gap(px(12.))
            .child(
                spoken(
                    SharedString::from(format!("input/{name}/name")),
                    name.clone(),
                )
                .flex_none()
                .w(names)
                .text_color(look.text_muted)
                .child(name.clone()),
            )
            .child(div().flex_1().min_w(px(0.)).child(selectable(
                SharedString::from(format!("input/{name}")),
                value.clone(),
            )))
    });
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .sized(look.text_xs, &look)
            .children(rows)
            .into_any_element(),
    )
}

/// When it ran, for how long and on which computer, and what moves it to another.
fn meta(history: &Entity<History>, run: &Run, cx: &mut App) -> Vec<AnyElement> {
    let look = cx.look();
    let clock = cx.model().clock.clone();
    let active = run.status.active();
    let now = match active {
        true => Clock::read(&clock, cx),
        false => clock.read(cx).now(),
    };
    let began = run_time(Some(&run.started_at), now);
    let took = took(Some(&run.started_at), run.ended_at.as_deref(), true, now);
    let when = match took.is_empty() {
        true => began,
        false => format!("{began} · {took}"),
    };
    let preferred = Some(&run.driver.preferred).filter(|id| !id.is_empty());
    let place = preferred.map(|id| {
        let name = computer_name(id, cx);
        format!(
            "· {}",
            name.map_or_else(|| "A computer".into(), String::from)
        )
    });
    let drives = history.read(cx).drives;
    let can_move = active && !pickers::drivers(cx).is_empty();
    let toggles = history.clone();
    let change = can_move.then(|| {
        Button::new("change-driver", "Change")
            .kind(Kind::Text)
            .lines(look.leading_normal)
            .on_click(move |_, _, cx| {
                toggles.update(cx, |history, cx| {
                    history.drives = !history.drives;
                    history.change(cx);
                });
            })
    });
    let said = match &place {
        Some(place) => format!("{when} {place}"),
        None => when.clone(),
    };
    let line = spoken("when", said)
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(4.))
        .lined(look.text_xs, look.leading_normal, &look)
        .text_color(look.text_muted)
        .font_features(look.interface.with(&[("tnum", 1)]))
        .child(when)
        .children(place)
        .children(change);
    let mut parts = vec![line.into_any_element()];
    if drives && can_move {
        let tells = history.clone();
        let moves = driver_picker("run/driver", run.driver.clone(), move |driver, _, cx| {
            let told = Told::Command {
                kind: CommandKind::Driver,
                activation: None,
                driver: Some(driver),
            };
            tells.update(cx, |_, cx| cx.emit(told));
        });
        parts.push(moves.into_any_element());
    }
    parts
}

pub fn draw(
    history: &Entity<History>,
    run: &Run,
    reads: &Reads,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let mut parts: Vec<AnyElement> = Vec::new();
    if let Some(set) = &reads.goal {
        parts.extend(goal(history, set, cx));
    }
    parts.extend(inputs(run, window, cx));
    if let Some(text) = long(history, "output".into(), &reads.result, window, cx) {
        parts.push(heading("Result", &look).into_any_element());
        parts.push(text);
    }
    parts.extend(meta(history, run, cx));
    let has_notes = run.notes.iter().any(|note| note.kept());
    if run.mode == Mode::Dynamic || has_notes {
        parts.push(notes(history, run, window, cx));
    }
    div()
        .id("overview")
        .role(Role::Region)
        .aria_label(if run.mode == Mode::Dynamic {
            "Goal"
        } else {
            "Run"
        })
        .flex()
        .flex_col()
        .gap(px(8.))
        .px(px(14.))
        .py(px(12.))
        .border_b_1()
        .border_color(look.border)
        .children(parts)
        .into_any_element()
}
