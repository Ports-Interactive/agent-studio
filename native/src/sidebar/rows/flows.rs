//! The rows of workflows and their runs, and of drafts that were never sent.
use super::{
    Drawing, Says, Stands, Tail, fold_button, presses, question, running_time, surface, title,
};
use crate::{
    composer,
    look::{HasLook, Tokens},
    model::{HasModel, Place},
    sidebar::{actions, menus::Of},
    ui::{Held, icon, part, ringed, shows_focus},
    workflows,
};
use gpui_kit::{
    AnyElement, App, ElementId, Hsla, IntoElement, ParentElement, SharedString, Styled, Window,
    div, prelude::*, px,
};

/// A draft that was never sent, quieter than the chats and marked by a pen.
pub(in crate::sidebar) fn draft(
    id: &SharedString,
    held: Held,
    of: &Drawing,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let model = cx.model().clone();
    let next = model.next.read(cx);
    let mut drafts = next.scratches().iter();
    let Some(name) = drafts
        .find(|draft| draft.id == *id)
        .map(|draft| draft.title.clone())
    else {
        return div().into_any_element();
    };
    let open = next.scratch().is_some_and(|open| open.id == *id);
    let current = open && *model.nav.read(cx).place() == Place::NewChat;
    let look = cx.look();
    let away = part(&held.id, "archive");
    let (over_away, on_away) = Tail::touched(&away, window, cx);
    let shows = held.hovered() || over_away || on_away || shows_focus(&held.focus, window);
    let right = if shows {
        px(8.) + look.control_px(24.)
    } else {
        px(10.)
    };
    let stands = Stands {
        current,
        quiet: true,
        under: false,
    };
    let says = Says {
        hint: format!("Unsent draft · {name}"),
        name: Some(format!("Unsent draft: {name}")),
        about: None,
    };
    let left = px(15.) + look.control_px(14.);
    let ink = if current {
        look.text_secondary
    } else {
        look.text_faint
    };
    let face = surface(&held, stands, says, (left, right), window, cx)
        .child(gutter_icon("pen-line", ink, &look))
        .child(title(name.clone()));
    let face = presses(face, &held.focus, Of::Draft(id.clone()), of);
    let opened = id.clone();
    let face = face.on_click(move |_, _, cx| actions::open_draft(&opened, cx));
    let tail = Tail {
        id: away,
        icon: "archive",
        icon_size: 14.,
        turned: 0.,
        name: format!("Discard draft: {name}"),
        hint: "Discard draft".into(),
        right: px(3.),
        shows,
        expanded: None,
    };
    let (list, id) = (of.list.clone(), id.clone());
    let tail = tail.draw(
        move |_, cx| {
            list.update(cx, |list, cx| {
                list.leave(&id, cx, |id, cx| composer::discard(id, cx));
            });
        },
        window,
        cx,
    );
    div()
        .relative()
        .size_full()
        .child(ringed(face, &held, look.radius_sm))
        .child(tail)
        .into_any_element()
}

/// An icon in the gutter where a chat's row has its mark.
fn gutter_icon(name: &'static str, ink: Hsla, look: &Tokens) -> impl IntoElement + use<> {
    div()
        .absolute()
        .left(px(10.))
        .top(gpui_kit::relative(0.5))
        .mt(-look.control_px(6.5))
        .child(icon(name, 13.).color(ink))
}

/// What a run in progress tells at the end of its row.
pub(super) fn run_end(id: &ElementId, run: &workflows::Listed, cx: &mut App) -> AnyElement {
    if run.asks {
        return question(id, cx);
    }
    if run.status == "paused" {
        let ink = cx.look().warning;
        return icon("circle-pause", 14.).color(ink).into_any_element();
    }
    running_time(run.began, false, cx)
}

/// What a run does now, in words.
pub(super) fn run_state(run: &workflows::Listed) -> SharedString {
    if run.asks {
        "Waiting for you".into()
    } else if run.status == "paused" {
        "Paused".into()
    } else if run.detail.is_empty() {
        "Running".into()
    } else {
        run.detail.clone()
    }
}

pub(super) fn open_run(id: &SharedString, cx: &mut App) {
    workflows::open(id, cx);
}

/// A workflow in progress atop Active, or one of the Workflow mode with the run it is in.
pub(in crate::sidebar) fn workflow(
    listed: &workflows::Listed,
    run: Option<&workflows::Listed>,
    atop: bool,
    held: Held,
    of: &Drawing,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let id = listed.id.clone();
    let current = workflows::shows(&id, cx);
    let key = if atop { "run" } else { "workflow" };
    let nested = if atop {
        of.shown.under_run(&id)
    } else {
        of.shown.under_workflow(&id)
    };
    let folded = nested == Some(true);
    let fold = part(&held.id, "fold");
    let (over_fold, on_fold) = Tail::touched(&fold, window, cx);
    let hovered = held.hovered() || (over_fold && nested.is_some());
    let keyed = shows_focus(&held.focus, window);
    let shows = hovered || keyed || on_fold || folded;
    let right = if nested.is_some() && shows {
        px(8.) + look.control_px(24.)
    } else {
        px(10.)
    };
    let says = match run {
        Some(run) if atop => {
            let state = run_state(run);
            Says {
                hint: format!("{} · {state}", listed.title),
                name: Some(format!("{}, {}", listed.title, state.to_lowercase())),
                about: None,
            }
        }
        _ => Says {
            hint: listed.title.to_string(),
            name: Some(listed.title.to_string()),
            about: None,
        },
    };
    let stands = Stands {
        current,
        ..Stands::default()
    };
    let ink = match (atop, current) {
        (true, _) => look.accent_text,
        (_, true) => look.accent_strong,
        _ => look.text_faint,
    };
    let left = px(15.) + look.control_px(14.);
    let glyph = if listed.dynamic { "target" } else { "workflow" };
    let element = held.id.clone();
    let end = run.map(|run| run_end(&element, run, cx));
    let opened = id.clone();
    let face = surface(&held, stands, says, (left, right), window, cx)
        .child(gutter_icon(glyph, ink, &look))
        .child(title(listed.title.clone()))
        .children(end)
        .on_click(move |_, _, cx| open_run(&opened, cx));
    let whole = div()
        .relative()
        .size_full()
        .child(ringed(face, &held, look.radius_sm));
    let whole = whole.children(nested.is_some().then(|| {
        let key = format!("{key}:{id}");
        fold_button(fold, key, &listed.title, folded, shows, window, cx)
    }));
    whole.into_any_element()
}
