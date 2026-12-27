//! The rows of workflows, and of drafts that were never sent.
use super::{Drawing, act, answers, button, named, stands};
use crate::{
    composer, format,
    kit::{El, el, icon},
    model::{HasModel, Place},
    sidebar::{actions, lights, menus::Of},
    workflows,
};
use gpui_kit::{App, FocusHandle, SharedString, StatefulInteractiveElement as _};

/// A draft that was never sent, quieter than the chats and marked by a pen.
pub(in crate::sidebar) fn draft(
    id: &SharedString,
    held: &FocusHandle,
    of: &Drawing,
    cx: &mut App,
) -> El {
    let model = cx.model().clone();
    let next = model.next.read(cx);
    let mut drafts = next.scratches().iter();
    let Some(name) = drafts
        .find(|draft| draft.id == *id)
        .map(|draft| draft.title.clone())
    else {
        return el("div.row.draft");
    };
    let open = next.scratch().is_some_and(|open| open.id == *id);
    let current = open && *model.nav.read(cx).place() == Place::NewChat;
    let opened = id.clone();
    let face = button(held)
        .key(SharedString::from(format!("draft:{id}")))
        .says(format!("Unsent draft: {name}"))
        .aria_selected(current)
        .child(icon("pencil", 15.))
        .child(named(name.clone(), None))
        .press(move |_, _, cx| actions::open_draft(&opened, cx));
    let (list, own) = (of.list.clone(), id.clone());
    let says = format!("Discard draft: {name}");
    let away = act(
        format!("draft:{id}/archive"),
        "x",
        "Discard draft",
        says,
        move |_, cx| {
            list.update(cx, |list, cx| {
                list.leave(&own, cx, |id, cx| composer::discard(id, cx));
            });
        },
    );
    let whole = el("div.row.draft").class_if(current, "on");
    answers(whole.child(face).child(away), Of::Draft(id.clone()), of)
}

pub(super) fn open_run(id: &SharedString, cx: &mut App) {
    workflows::open(id, cx);
}

/// What a workflow does now, or when it ran last and when it starts next.
fn why(listed: &workflows::Listed, run: Option<&workflows::Listed>, cx: &App) -> SharedString {
    match run {
        Some(run) if run.asks => return "Waits for you".into(),
        Some(run) if run.status == "paused" => return "Paused".into(),
        Some(run) if !run.detail.is_empty() => return run.detail.clone(),
        Some(_) => return "Running".into(),
        None => {}
    }
    let next = workflows::next_start(&listed.id, cx).map(|next| format!(", next {next}"));
    let next = next.unwrap_or_default();
    let runs = workflows::all_runs(cx);
    let own = runs
        .iter()
        .filter(|run| run.definition.as_ref() == Some(&listed.id));
    let Some(last) = own.max_by_key(|run| run.began) else {
        return format!("Never ran{next}").into();
    };
    let now = cx.now();
    let Some(at) = last.began.or(last.ended) else {
        return "Ran".into();
    };
    let clock = format::time(at, format::Look::Time);
    match format::start_of_day(at) == format::start_of_day(now) {
        true => format!("Ran {clock}{next}"),
        false => format!("Ran {} {clock}{next}", format::day(at, now)),
    }
    .into()
}

/// A workflow with the run it is in.
pub(in crate::sidebar) fn workflow(
    listed: &workflows::Listed,
    run: Option<&workflows::Listed>,
    held: &FocusHandle,
    cx: &mut App,
) -> El {
    let id = listed.id.clone();
    let light = lights::of_flow(&id, cx);
    let why = why(listed, run, cx);
    let glyph = if listed.dynamic { "target" } else { "workflow" };
    let end = light.draw().map(|light| el("span.end").child(light));
    let opened = id.clone();
    let face = button(held)
        .key(SharedString::from(format!("workflow:{id}")))
        .says(format!("{}, {}", listed.title, why.to_lowercase()))
        .child(icon(glyph, 16.))
        .child(named(listed.title.clone(), Some(why)))
        .children(end)
        .press(move |_, _, cx| open_run(&opened, cx));
    stands(el("div.row.two"), &light, false)
        .class_if(workflows::shows(&id, cx), "on")
        .child(face)
}

/// What makes another workflow.
pub(in crate::sidebar) fn new_workflow(held: &FocusHandle) -> El {
    el("button.older")
        .focused_by(&held.clone().tab_stop(true))
        .key("new-workflow")
        .style("margin-top:0")
        .child(icon("plus", 14.))
        .child("New workflow")
        .press(|_, window, cx| workflows::new(window, cx))
}
