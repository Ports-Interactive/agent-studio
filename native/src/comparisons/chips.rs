//! The runs a new chat is compared by, over its text: each opens the menu of who answers it.
use super::draft::{Choice, Comparing};
use crate::{
    composer,
    kit::{El, el, icon, switch},
};
use gpui_kit::{App, SharedString};

pub(super) fn chips(cx: &mut App) -> Option<El> {
    let draft = Comparing::draft(cx)?.clone();
    let off = Comparing::is_preparing(cx);
    let runs: Vec<El> = draft
        .choices
        .iter()
        .map(|choice| run(choice, off, cx))
        .collect();
    let adds = el("button.run-chip.add")
        .key("compare-add")
        .disabled(off)
        .child(icon("plus", 14.))
        .child("Add")
        .press(|_, _, cx| Comparing::add(cx));
    let one = switch(
        "One at a time",
        None,
        draft.one_at_a_time,
        !off,
        |on, _, cx| {
            Comparing::sequence(on, cx);
        },
    );
    Some(
        el("div.runs")
            .key("compare-runs")
            .role("group")
            .says("Runs")
            .children(runs)
            .child(adds)
            .child(one.key("one-at-a-time")),
    )
}

fn run(choice: &Choice, off: bool, cx: &mut App) -> El {
    let wrong = composer::wrong(&choice.settings, cx);
    let (faces, says) = composer::faces(&choice.settings, wrong.as_ref(), 16., cx);
    let (opens, removes) = (choice.id.clone(), choice.id.clone());
    let key = |part: &str| SharedString::from(format!("run/{}{part}", choice.id));
    el("span.run-chip")
        .key(key(""))
        .child(
            el("button")
                .key(key("/open"))
                .title(says.clone())
                .says(says.clone())
                .attr("aria-haspopup", "menu")
                .disabled(off)
                .children(faces)
                .press(move |press, window, cx| composer::pick_run(&opens, press, window, cx)),
        )
        .child(
            el("button")
                .key(key("/remove"))
                .title("Take out")
                .says(format!("Take out {says}"))
                .disabled(off)
                .child("×")
                .press(move |_, _, cx| Comparing::remove(&removes, cx)),
        )
}
