//! Everything a workflow's page writes is told to whoever does not see it, whatever shows beside its graph.
use super::*;
use crate::testing::{dead, silent_from};

/// Everything in sight is read aloud, and what can be pressed says that it can.
#[track_caller]
fn all_is_told(when: &str, shown: &mut Shown) {
    let page = shown
        .place("workflow-page")
        .expect("a workflow shows")
        .left();
    // A day's first letter and a model's mark are told by their names, and the room for an answer by its own.
    let mut silent = silent_from(page, shown.cx);
    silent.retain(|text| text.trim().chars().count() > 1 && text != "Or in your own words");
    assert_eq!(silent, Vec::<String>::new(), "{when}");
    let dead = dead(shown.cx);
    assert_eq!(dead, Vec::<String>::new(), "{when}");
}

#[gpui_kit::test]
fn a_workflow_and_each_of_its_steps_is_read_aloud(cx: &mut TestAppContext) {
    let mut shown = show("Every step", cx);
    shown.stretch();
    all_is_told("the workflow", &mut shown);
    let nodes = shown.definition("Every step").graph.nodes.clone();
    for node in nodes {
        let id = SharedString::from(node.id.clone());
        shown.cx.update(|_, cx| {
            let page = cx.model().flows.clone();
            page.update(cx, |_, cx| cx.notify());
        });
        shown.cx.update(|window, cx| {
            super::super::page::choose(&id, window, cx);
        });
        settle(shown.cx);
        if !shown.beside("Notes") {
            shown.presses("More");
        }
        all_is_told(&format!("a step of the kind {}", node.kind), &mut shown);
    }
}

#[gpui_kit::test]
fn each_kind_of_start_is_read_aloud(cx: &mut TestAppContext) {
    let mut shown = show("Every trigger", cx);
    shown.stretch();
    let nodes = shown.definition("Every trigger").graph.nodes.clone();
    for node in nodes {
        let id = SharedString::from(node.id.clone());
        shown
            .cx
            .update(|window, cx| super::super::page::choose(&id, window, cx));
        settle(shown.cx);
        if !shown.beside("Notes") {
            shown.presses("More");
        }
        all_is_told(&node.title, &mut shown);
    }
}

/// The page of the run `name` is read aloud. A window for each: what is asked is written in one at a time.
#[track_caller]
fn is_told(name: &str, cx: &mut TestAppContext) {
    let mut shown = show(name, cx);
    shown.stretch();
    all_is_told(name, &mut shown);
}

#[gpui_kit::test]
fn a_run_that_came_to_its_end_is_read_aloud(cx: &mut TestAppContext) {
    is_told("Ship a change, completed", cx);
}

#[gpui_kit::test]
fn a_run_that_failed_is_read_aloud(cx: &mut TestAppContext) {
    is_told("Ship a change, failed", cx);
}

#[gpui_kit::test]
fn a_run_that_waits_for_its_user_is_read_aloud(cx: &mut TestAppContext) {
    is_told("Check a change, running", cx);
}

#[gpui_kit::test]
fn a_run_with_a_goal_is_read_aloud(cx: &mut TestAppContext) {
    is_told("Make the sound effects, running", cx);
}

#[gpui_kit::test]
fn the_list_of_runs_is_read_aloud(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.presses("Runs");
    all_is_told("the list of runs", &mut shown);
}
