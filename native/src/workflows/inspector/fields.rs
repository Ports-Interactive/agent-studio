//! What several kinds of a step's settings are laid out with: the agents, a place and a command, and
//! something named that can be taken away.
use crate::{
    look::HasLook,
    ui::{Button, Choice, TextStyles, icon},
    workflows::{
        form::{self, area, line, named, number, pick, typed_number},
        pickers,
    },
};
use agent_studio_core::sends::places::Place;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, SharedString, Styled, div, px};
use serde_json::Value;
use std::rc::Rc;

/// A setting that is text, or nothing.
pub fn text(value: &Value) -> SharedString {
    value.as_str().unwrap_or_default().to_owned().into()
}

/// The agents a step can use.
pub fn providers() -> Vec<Choice> {
    form::choices([
        ("claude", "Claude"),
        ("codex", "Codex"),
        ("gemini", "Gemini"),
    ])
}

/// Takes something named `name` away.
pub fn remove(
    id: impl Into<SharedString>,
    name: &str,
    act: impl Fn(&mut App) + 'static,
) -> AnyElement {
    Button::icon(id.into(), icon("x", 14.), format!("Remove {name}"))
        .on_click(move |_, _, cx| act(cx))
        .into_any_element()
}

/// Something named, its name and what is done with it on one line, its value below them (`.entry`).
pub fn entry(head: Vec<AnyElement>, value: impl IntoElement, cx: &App) -> AnyElement {
    let look = cx.look();
    let mut head = head.into_iter();
    let first = head.next();
    div()
        .flex()
        .flex_col()
        .flex_none()
        .min_w(px(0.))
        .gap(px(6.))
        .p(px(8.))
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_lg)
        .bg(look.surface_2)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .min_w(px(0.))
                .children(first.map(|first| div().flex_1().min_w(px(0.)).child(first)))
                .children(head.map(|more| div().flex_none().child(more))),
        )
        .child(value)
        .into_any_element()
}

/// Where a command runs: its computer and its folder there. `moves` hears another place, or none for
/// the computer that runs the workflow.
pub fn place_fields(
    id: SharedString,
    place: Option<Place>,
    moves: impl Fn(Option<Place>, &mut App) + 'static,
    cx: &App,
) -> Vec<AnyElement> {
    let here = pickers::here(cx);
    let moves = Rc::new(moves);
    let environment = place.as_ref().map(|place| place.environment_id.clone());
    let (kept, chosen) = (place.clone(), moves.clone());
    let computer = pick(
        format!("{id}/computer"),
        "Computer",
        pickers::computers_or("The computer that runs it", cx),
        environment.clone().unwrap_or_default(),
        move |id, _, cx| {
            let target = pickers::place_on(id, cx).filter(|_| !id.is_empty());
            let path = kept.as_ref().map(|place| place.path.clone());
            let target = target.map(|target| Place {
                path: path.unwrap_or_default(),
                ..target
            });
            chosen(target, cx);
        },
    );
    let on = environment.map_or(here, SharedString::from);
    let kept = place.clone();
    let folder = line(
        format!("{id}/folder"),
        "Folder",
        place.map(|place| place.path).unwrap_or_default(),
    )
    .placeholder("Home folder")
    .offers(pickers::folders(&on, cx))
    .on_type(move |path, _, cx| {
        let standalone = pickers::place_on(&pickers::here(cx), cx);
        if let Some(target) = kept.clone().or(standalone) {
            let path = path.to_string();
            moves(Some(Place { path, ..target }), cx);
        }
    });
    vec![
        named("Computer", computer, cx).into_any_element(),
        named("Folder", folder, cx).into_any_element(),
    ]
}

/// A command: its shell, its script and how long it may take. `sets` hears each part as it changes.
pub fn command_fields(
    id: &str,
    command: &Value,
    sets: impl Fn(&'static str, Value, &mut App) + 'static,
    cx: &App,
) -> Vec<AnyElement> {
    let sets = Rc::new(sets);
    let (shells, scripts, limits) = (sets.clone(), sets.clone(), sets);
    let shell = pick(
        format!("{id}/shell"),
        "Shell",
        form::choices([("bash", "Bash"), ("powershell", "PowerShell")]),
        text(&command["shell"]),
        move |shell, _, cx| shells("shell", shell.to_string().into(), cx),
    );
    let script = area(format!("{id}/script"), "Command", text(&command["script"]))
        .rows(7)
        .code()
        .on_type(move |script, _, cx| scripts("script", script.to_string().into(), cx));
    let limit = command["timeout"].as_u64().filter(|limit| *limit > 0);
    let limit = limit.map(|limit| number(limit as f64)).unwrap_or_default();
    let limit = line(format!("{id}/timeout"), "Time limit in seconds", limit)
        .placeholder("None")
        .counts(0.)
        .on_type(move |typed, _, cx| {
            let seconds = typed_number(typed).unwrap_or(0.).max(0.).floor() as u64;
            limits("timeout", seconds.into(), cx);
        });
    vec![
        named("Shell", shell, cx).into_any_element(),
        named("Command", script, cx).into_any_element(),
        named("Time limit in seconds", limit, cx).into_any_element(),
    ]
}

/// A few words that say what cannot be done here.
pub fn says(id: &'static str, words: impl Into<SharedString>, cx: &App) -> AnyElement {
    let look = cx.look();
    let note = form::note(id, words, &look);
    note.weight(400.).into_any_element()
}
