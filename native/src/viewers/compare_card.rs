//! A comparison as the window shows it: its files side by side in the box a visual
//! has, with what is done with all of them at once in its head, and each with its name below it.
use super::{
    card::{Act, fails, round, waits, worked_with, works},
    compare::{Comparison, Pane, Where, acts},
    file::comparison_key,
    lighting,
    model::Model,
    model_card::{clips, play_button, stage},
    room::{filling, panes},
    shown::{chat_columns, pane_aspect, pane_label, viewer_columns},
    zoomable::Zoomable,
};
use crate::{
    kit::{El, Press, el, ib_of, icon, menu, tabs},
    ui::part,
};
use gpui_kit::{
    AnyElement, App, Corners, ElementId, Entity, InteractiveElement as _, IntoElement as _,
    SharedString, Window, px,
};

/// A step of a comparison's zoom buttons.
const LARGER: f64 = 1.25;
const SMALLER: f64 = 0.8;
/// A comparison this narrow, as beside a wide panel, holds two panes to a row.
const NARROW: f32 = 520.;
/// Between the panes, and how much the line under each takes.
const GAP: f32 = 8.;
const UNDER: f32 = 28.;

/// The id of the `part` of what shows a comparison.
fn element(comparison: &Comparison, part: &str) -> ElementId {
    let key = comparison_key(&comparison.group);
    ElementId::from(SharedString::from(format!("{part}/{key}")))
}

/// The panes as they stand in `place`.
fn drawn(
    comparison: &Entity<Comparison>,
    place: Where,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    enum Shows {
        Image(Entity<Zoomable>),
        Model(Entity<Model>),
    }
    let state = comparison.read(cx);
    let key = element(state, "pane");
    let empty = place == Where::Chat && state.is_large();
    let panes = state.panes.iter().zip(&state.group.files);
    let shown = panes.map(|(pane, file)| {
        let (detail, shows) = match pane {
            Pane::Image { image, views } => {
                (image.label(), Shows::Image(views[place as usize].clone()))
            }
            Pane::Model(model) => (model.read(cx).detail(), Shows::Model(model.clone())),
        };
        (pane_label(file).clone(), file.name.clone(), detail, shows)
    });
    let shown: Vec<_> = shown.collect();
    let shown = shown.into_iter().enumerate();
    let corners = Corners::all(round(cx));
    let panes = shown.map(|(at, (label, name, detail, shows))| {
        let id = part(&key, format!("{place:?} {at}"));
        let view = el("div.cmp-stage");
        let (view, plays) = match shows {
            Shows::Image(shown) => (image(view, &shown, cx), None),
            // The viewer has a model while it is large: its place stays, so that nothing moves.
            Shows::Model(model) => {
                let shown = (!empty).then(|| stage(&model, corners, window, cx));
                (view.children(shown), chooses(&model, &id, &label, cx))
            }
        };
        let says = el("div.cmp-says")
            .title(format!("{name}, {detail}"))
            .child(el("span").child(label))
            // The details give way first where a pane is narrow.
            .child(el("small").child(detail))
            .children(plays);
        let pane = el("div.cmp-pane").key(id).child(view).child(says);
        pane.into_any_element()
    });
    panes.collect()
}

/// Which of a model's animations plays, where it has several.
fn chooses(model: &Entity<Model>, id: &ElementId, label: &str, cx: &App) -> Option<El> {
    let state = model.read(cx);
    let name = state
        .clips()
        .get(state.clip())
        .filter(|_| state.clips().len() > 1)?;
    let model = model.clone();
    let button = el("button.soft")
        .key(part(id, "clip"))
        .says(format!("Animation of {label}: {name}"))
        .child(name.clone())
        .child(icon("chevron-down", 12.));
    Some(button.press(move |press, window, cx| {
        let model = model.clone();
        let menu = menu("pick", press).ends().label("Animation");
        menu.open(move |_, cx| clips(&model, cx), window, cx);
    }))
}

/// `stage` with an image of a comparison, or why it is not there.
fn image(stage: El, view: &Entity<Zoomable>, cx: &App) -> El {
    let state = view.read(cx).kept();
    let kept = state.read(cx);
    match (kept.picture().is_some(), kept.error()) {
        (false, Some(error)) => {
            let again = state.clone();
            let id = ("retry-image", view.entity_id());
            stage.child(fails(error.clone(), id, move |_, cx| {
                again.update(cx, |kept, cx| kept.retry(cx));
            }))
        }
        (read, _) => stage
            .child(el("div.cmp-in").put(view.clone()))
            .children((!read).then(|| waits("Loading"))),
    }
}

/// The card of a comparison in the chat. The wheel zooms its panes while the reader works with it.
pub fn card(comparison: &Entity<Comparison>, expand: Act, window: &mut Window, cx: &mut App) -> El {
    let state = comparison.read(cx);
    let id = element(state, "comparison");
    let (focus, name) = (state.focus.clone(), state.name());
    let (count, aspect) = (state.panes.len(), pane_aspect(&state.group.files) as f32);
    let works = works(&id, &focus, window, cx);
    comparison.update(cx, |comparison, cx| comparison.engage(works, cx));
    let columns = chat_columns(count);
    // Its rows share what the chat's head, its message box and the comparison's own head leave of the
    // window, so that a grid of four fits on screen whole.
    let view = window.viewport_size().height;
    let most = ((view - px(380.)) / columns.rows as f32)
        .min((view * 0.65).min(px(520.)))
        .max(px(140.));
    let shown = drawn(comparison, Where::Chat, window, cx);
    let grid = panes(
        shown,
        px(GAP),
        move |width| match width <= px(NARROW) {
            true => columns.narrow,
            false => columns.wide,
        },
        move |width| (width / aspect).min(most) + px(UNDER),
    );
    let head = el("header")
        .child(el("h4").title(name.clone()).child(name.clone()))
        .children(modes(comparison, cx))
        .child(controls(comparison, Where::Chat, Some(expand), cx).class("v-acts"));
    worked_with(el("figure.visual.compared").key(id), &focus)
        .class_if(works, "works")
        .role("group")
        .says(format!("Comparison of {name}"))
        .child(head)
        .put(grid)
}

/// Every pane at full size: side by side, or one over another where there is more height than width.
pub fn large(comparison: &Entity<Comparison>, window: &mut Window, cx: &mut App) -> El {
    let count = comparison.read(cx).panes.len();
    let shown = drawn(comparison, Where::Viewer, window, cx);
    let grid = filling(shown, px(GAP), move |room| {
        viewer_columns(count, room.height >= room.width)
    });
    let bar = el("div.cmp-bar")
        .children(modes(comparison, cx))
        .child(controls(comparison, Where::Viewer, None, cx));
    el("div.cmp-large")
        .occlude()
        .child(el("div.cmp-all").put(grid))
        .child(bar)
}

/// Whether the panes move together, where several show the same kind of file.
fn modes(comparison: &Entity<Comparison>, cx: &App) -> Option<El> {
    let state = comparison.read(cx);
    let (can, synced) = (state.can_sync(), state.is_synced());
    let own = comparison.clone();
    let modes = vec![(false, "Free".into(), None), (true, "Synced".into(), None)];
    can.then(|| {
        let choose = move |synced, _: &mut Window, cx: &mut App| {
            own.update(cx, |this, cx| this.sync(synced, cx));
        };
        tabs("Views", &synced, modes, choose).class("small")
    })
}

/// What is done with every pane at once.
fn controls(comparison: &Entity<Comparison>, place: Where, expand: Option<Act>, cx: &App) -> El {
    let state = comparison.read(cx);
    let id = part(&element(state, "compare-bar"), format!("{place:?}"));
    let (whole, smallest) = (state.is_whole(place), state.is_smallest(place));
    let act = |name: &'static str, glyph: &'static str, act: Act| {
        ib_of(glyph, 14., name)
            .key(part(&id, name))
            .press(move |_: &Press, window, cx| act(window, cx))
    };
    let plays = state.plays(cx).map(|playing| {
        let toggle = acts(comparison, move |this, cx| this.play(!playing, cx));
        play_button(playing, "animations")
            .key(part(&id, "play"))
            .press(move |_, window, cx| toggle(window, cx))
    });
    let lights = state.models().next().map(|_| {
        ib_of("sun", 14., "Light")
            .key(part(&id, "light"))
            .press(|press, window, cx| {
                let menu = menu("pick", press).ends().label("Light");
                menu.open(|_, cx| lighting::entries(cx), window, cx);
            })
    });
    el("span")
        .style("display:flex")
        .children(plays)
        .children(lights)
        .child(
            act(
                "Smaller",
                "minus",
                acts(comparison, move |this, cx| this.zoom(place, SMALLER, cx)),
            )
            .disabled(smallest),
        )
        .child(act(
            "Larger",
            "plus",
            acts(comparison, move |this, cx| this.zoom(place, LARGER, cx)),
        ))
        .child(
            act(
                "Reset views",
                "rotate-ccw",
                acts(comparison, move |this, cx| this.reset(place, cx)),
            )
            .disabled(whole),
        )
        .children(expand.map(|expand| act("As large as the window", "maximize-2", expand)))
}
