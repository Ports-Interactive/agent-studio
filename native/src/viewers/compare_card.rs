//! A comparison as the window shows it (CompareView.svelte, ComparePane.svelte): its panes side by
//! side, each with its name, over a bar of the controls they share.
use super::{
    card::{Act, Figures, action, note, retry, worked_with},
    compare::{Comparison, Pane, Where, acts},
    corners::corners,
    file::comparison_key,
    lighting::lighting_picker,
    model::Model,
    model_card::{clips, play_button, stage},
    room::{filling, panes},
    shown::{chat_columns, pane_aspect, pane_label, viewer_columns},
    surface::{Stands, radius, surface},
    zoomable::Zoomable,
};
use crate::{
    look::{HasLook, Tokens},
    motion::fading,
    ui::{
        Held, Hinted, TextStyles, Touchable, aloud, icon, measured, name_of, part, ringed, touch,
    },
};
use gpui_kit::{
    AnyElement, App, Axis, Corners, Div, ElementId, Entity, IntoElement, ParentElement, Pixels,
    Role, SharedString, Styled, Window, base, div, prelude::*, px,
};

/// A step of a comparison's zoom buttons.
const LARGER: f64 = 1.25;
const SMALLER: f64 = 0.8;
/// A comparison this narrow, as beside a wide panel, holds two panes to a row.
const NARROW: f32 = 520.;
/// Between the panes, and between a pane's stage and its caption.
const GAP: f32 = 4.;
const UNDER: f32 = 2.;

/// The id of the `part` of what shows a comparison.
fn element(comparison: &Comparison, part: &str) -> ElementId {
    let key = comparison_key(&comparison.group);
    ElementId::from(SharedString::from(format!("{part}/{key}")))
}

/// How high the line under a pane is.
fn caption_height(look: &Tokens) -> Pixels {
    look.line(look.text_xs).max(px(22.))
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
    let shown: Vec<(SharedString, SharedString, SharedString, Shows)> = state
        .panes
        .iter()
        .zip(&state.group.files)
        .map(|(pane, file)| {
            let (detail, shows) = match pane {
                Pane::Image { image, views } => {
                    (image.label(), Shows::Image(views[place as usize].clone()))
                }
                Pane::Model(model) => (model.read(cx).detail(), Shows::Model(model.clone())),
            };
            (pane_label(file).clone(), file.name.clone(), detail, shows)
        })
        .collect();
    shown
        .into_iter()
        .enumerate()
        .map(|(at, (label, name, detail, shows))| {
            let id = part(&key, format!("{place:?} {at}"));
            let look = cx.look();
            let corners = match place {
                Where::Chat => Corners::all(look.radius_xs),
                Where::Viewer => Corners::default(),
            };
            let (view, extra) = match shows {
                Shows::Image(view) => (image(&view, cx), Vec::new()),
                Shows::Model(model) => {
                    let extra = clips(&model, &id, Some(&label), cx);
                    let shown = match empty {
                        // The viewer has it: its place stays, so that nothing moves.
                        true => super::ground::ground(corners).into_any_element(),
                        false => stage(&model, corners, window, cx),
                    };
                    (shown, extra)
                }
            };
            let title = format!("{name} · {detail}");
            let name = name_of(&id);
            let caption = caption(
                part(&id, "caption"),
                label,
                detail,
                title,
                extra,
                place,
                &look,
            );
            let pane = div()
                .size_full()
                .flex()
                .flex_col()
                .gap(px(UNDER))
                .min_w(px(0.))
                .when(place == Where::Viewer, |this| {
                    this.pb(px(4.)).bg(look.surface_overlay)
                })
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_1()
                        .flex_col()
                        .min_h(px(0.))
                        .w_full()
                        .overflow_hidden()
                        .rounded(corners.top_left)
                        .bg(look.code_bg)
                        .child(view),
                )
                .child(caption);
            measured(name, pane).into_any_element()
        })
        .collect()
}

/// An image of a comparison, or why it is not there.
fn image(view: &Entity<Zoomable>, cx: &App) -> AnyElement {
    let state = view.read(cx).kept();
    let kept = state.read(cx);
    match kept.error().filter(|_| kept.picture().is_none()) {
        Some(error) => {
            let again = state.clone();
            let again = retry(("retry-image", view.entity_id()), move |_, cx| {
                again.update(cx, |kept, cx| kept.retry(cx));
            });
            note(("note", view.entity_id()), error.clone())
                .icon(icon("image-off", 14.))
                .failed(again)
                .padding(8.)
                .into_any_element()
        }
        None => {
            let reads = kept.picture().is_none();
            div()
                .size_full()
                .relative()
                .child(view.clone())
                .when(reads, |this| {
                    this.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .child(note(("note", view.entity_id()), "Loading image…").padding(8.)),
                    )
                })
                .into_any_element()
        }
    }
}

/// The line under a pane: its name, what it is, and which of a model's animations plays.
fn caption(
    id: ElementId,
    label: SharedString,
    detail: SharedString,
    title: String,
    extra: Vec<AnyElement>,
    place: Where,
    look: &Tokens,
) -> impl IntoElement {
    let extra = (!extra.is_empty()).then(|| div().flex_none().ml_auto().flex().children(extra));
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(caption_height(look))
        .min_w(px(0.))
        .px(px(match place {
            Where::Chat => 2.,
            Where::Viewer => 10.,
        }))
        .hint(title)
        .child(
            div()
                .one_line()
                .text_color(look.text_secondary)
                .sized(look.text_xs, look)
                .child(aloud(label)),
        )
        // The details give way first where a pane is narrow.
        .child(
            div()
                .one_line()
                .flex_shrink(100.)
                .figures(look)
                .child(aloud(detail)),
        )
        .children(extra)
}

/// The card of a comparison in the chat. The wheel zooms its panes while the reader works with it.
pub fn card(
    comparison: &Entity<Comparison>,
    expand: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let state = comparison.read(cx);
    let id = element(state, "comparison");
    let (focus, name) = (state.focus.clone(), state.name());
    let (count, aspect) = (state.panes.len(), pane_aspect(&state.group.files) as f32);
    let touched = touch(&id, window, cx);
    let hovered = touched.read(cx).hovered;
    let works = focus.contains_focused(window, cx);
    comparison.update(cx, |comparison, cx| comparison.engage(works, cx));
    let border = match (works, hovered) {
        (true, _) => look.focus_ring,
        (_, true) => look.border_hover,
        _ => look.border,
    };
    let columns = chat_columns(count);
    // Its rows share what the chat's toolbar, its composer and the comparison's own bar leave of the
    // window, so that a grid of four fits on screen whole.
    let view = window.viewport_size().height;
    let most = ((view - px(380.)) / columns.rows as f32)
        .min((view * 0.65).min(px(520.)))
        .max(px(140.));
    let under = caption_height(&look) + px(UNDER);
    let shown = drawn(comparison, Where::Chat, window, cx);
    let grid = panes(
        shown,
        px(GAP),
        move |width| match width <= px(NARROW) {
            true => columns.narrow,
            false => columns.wide,
        },
        move |width| (width / aspect).min(most) + under,
    );
    worked_with(div().id(id), &focus)
        .role(Role::Group)
        .aria_label(format!("Comparison of {name}"))
        .flex()
        .flex_col()
        .gap(px(4.))
        .w_full()
        .min_w(px(0.))
        .p(px(4.))
        .border_1()
        .border_color(border)
        .rounded(look.radius_sm)
        .bg(look.surface_1)
        .text_color(look.text_muted)
        .sized(look.text_2xs, &look)
        .child(grid)
        .child(bar(
            comparison,
            Where::Chat,
            Some(std::rc::Rc::new(expand)),
            window,
            cx,
        ))
        // Over the models' pages, which hide the pointer from what lies behind them.
        .touches(&touched)
        .into_any_element()
}

/// Every pane at full size: side by side, or one over another where there is more height than width.
pub fn large(
    comparison: &Entity<Comparison>,
    stands: Stands,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let count = comparison.read(cx).panes.len();
    let shown = drawn(comparison, Where::Viewer, window, cx);
    let grid = filling(shown, look.border, move |room| {
        viewer_columns(count, room.height >= room.width)
    });
    let (round, around) = (radius(stands, &look), look.viewer_scrim);
    surface(stands, look.surface_overlay, &look)
        .text_color(look.text_muted)
        .sized(look.text_2xs, &look)
        .child(div().flex_1().min_h(px(0.)).child(grid))
        .child(
            bar(comparison, Where::Viewer, None, window, cx)
                .px(px(10.))
                .py(px(6.))
                .border_t_1()
                .border_color(look.border),
        )
        .when(round > px(0.), |this| this.child(corners(round, around)))
        .into_any_element()
}

/// The controls every pane shares.
fn bar(
    comparison: &Entity<Comparison>,
    place: Where,
    expand: Option<Act>,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let look = cx.look();
    let state = comparison.read(cx);
    let id = part(&element(state, "compare-bar"), format!("{place:?}"));
    let (can_sync, plays) = (state.can_sync(), state.plays(cx));
    let has_models = state.models().next().is_some();
    let modes = can_sync.then(|| modes(comparison, part(&id, "modes"), window, cx));
    let plays = plays.map(|playing| {
        let toggle = acts(comparison, move |this, cx| this.play(!playing, cx));
        play_button(part(&id, "play"), playing, "animations")
            .on_click(move |window, cx| toggle(window, cx))
    });
    let act = |name: &'static str, glyph: &'static str, act: Act| {
        action(part(&id, name), icon(glyph, 13.), name).on_click(move |window, cx| act(window, cx))
    };
    let expand = expand.map(|expand| act("Expand comparison", "maximize-2", expand));
    div()
        .flex()
        .flex_none()
        .flex_wrap()
        .items_center()
        .gap(px(4.))
        .min_w(px(0.))
        .text_color(look.text_muted)
        .children(modes)
        .children(plays)
        .child(div().flex_1())
        .when(has_models, |this| {
            this.child(lighting_picker(part(&id, "lighting"), cx))
        })
        .child(act(
            "Zoom in",
            "zoom-in",
            acts(comparison, move |this, cx| this.zoom(place, LARGER, cx)),
        ))
        .child(act(
            "Zoom out",
            "zoom-out",
            acts(comparison, move |this, cx| this.zoom(place, SMALLER, cx)),
        ))
        .child(act(
            "Reset views",
            "rotate-ccw",
            acts(comparison, move |this, cx| this.reset(place, cx)),
        ))
        .children(expand)
}

/// Free or Synced, chosen with the arrows as in any group of radio buttons.
fn modes(
    comparison: &Entity<Comparison>,
    id: ElementId,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let synced = comparison.read(cx).is_synced();
    let options = [(false, "Free", "unlink-2"), (true, "Synced", "link-2")];
    let shown: Vec<AnyElement> = options
        .into_iter()
        .enumerate()
        .map(|(at, (mode, name, glyph))| {
            let held = Held::new(part(&id, name), None, true, window, cx);
            let chosen = mode == synced;
            let color = match chosen || held.hovered() {
                true => look.text,
                false => look.text_muted,
            };
            let color = fading(&held.id, "color", color, window, cx);
            let background = match chosen {
                true => look.accent_soft,
                false => look.accent_soft.opacity(0.),
            };
            let background = fading(&held.id, "background", background, window, cx);
            let choose = acts(comparison, move |this, cx| this.sync(mode, cx));
            let option = base::Radio::new(held.id.clone())
                .checked(chosen)
                .set_position(at + 1, options.len())
                .track_focus(&held.focus)
                .accessibility_label(name)
                .on_change(move |_, _, window, cx| choose(window, cx))
                .touches(&held.touch)
                .flex()
                .items_center()
                .gap(px(4.))
                .h(look.control_px(20.))
                .px(px(7.))
                .rounded(look.radius_xs)
                .bg(background)
                .text_color(color)
                .sized(look.text_xs, &look)
                .cursor_pointer()
                .child(icon(glyph, 13.).color(color))
                .child(name);
            ringed(option, &held, look.radius_xs).into_any_element()
        })
        .collect();
    base::RadioGroup::new(id)
        .axis(Axis::Horizontal)
        .aria_label("Views")
        .flex()
        .p(px(1.))
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_sm)
        .children(shown)
        .into_any_element()
}
