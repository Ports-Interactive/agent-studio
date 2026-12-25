//! A 3D model as the window shows it (docs/REVAMP.md, Chat): on its ground, over a bar of what can be done
//! with it, in the chat, in the viewer and in a comparison, or the pictures another computer drew of it,
//! which a drag or the arrows turn through.
use super::{
    card::{Act, fails, round, waits, worked_with, works},
    lighting,
    model::{Model, Status},
    picture::{self, Fit, Need},
};
use crate::{
    kit::{Child, El, Press, el, ib_of, item, menu},
    look::HasLook,
    ui::part,
    web::{Phase, web_view},
};
use gpui_kit::{
    App, Bounds, Corners, CursorStyle, DispatchPhase, ElementId, Entity, HitboxBehavior,
    InteractiveElement as _, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    canvas, px,
};

/// How far a turn of a button brings the camera closer, or away.
const CLOSER: f64 = 0.85;
const AWAY: f64 = 1.18;

/// The card of a model in the chat. The wheel zooms the model while the reader works with it.
pub fn card(model: &Entity<Model>, expand: Act, window: &mut Window, cx: &mut App) -> El {
    let state = model.read(cx);
    let (id, focus, large) = (
        state.kept.element("model"),
        state.focus.clone(),
        state.large,
    );
    let works = works(&id, &focus, window, cx);
    if !large {
        model.update(cx, |model, cx| model.engage(works, cx));
    }
    // The viewer has it while it is large: its place stays, so that nothing moves.
    let shows = (!large).then(|| stage(model, over_bar(cx), window, cx));
    let whole = el("div.model3d")
        .class_if(works, "works")
        .children(shows)
        .child(bar(model, Some(expand), cx));
    worked_with(el("div.card-3d").key(id), &focus).child(whole)
}

/// A model at full size, or over the width of the panel.
pub fn large(model: &Entity<Model>, window: &mut Window, cx: &mut App) -> El {
    model.update(cx, |model, cx| model.engage(true, cx));
    el("div.model3d.big")
        .occlude()
        .child(stage(model, over_bar(cx), window, cx))
        .child(bar(model, None, cx))
}

/// The corners of what lies over a bar.
fn over_bar(cx: &App) -> Corners<Pixels> {
    Corners {
        bottom_left: px(0.),
        bottom_right: px(0.),
        ..Corners::all(round(cx))
    }
}

/// The model on its ground, rounded by `corners`, or why it is not there.
pub fn stage(
    model: &Entity<Model>,
    corners: Corners<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    model.update(cx, |model, cx| model.near(cx));
    let look = cx.look();
    let state = model.read(cx);
    let turns = state.turntable().is_some();
    let page = state.page().cloned();
    let failed = page
        .as_ref()
        .and_then(|page| match page.read(cx).phase().clone() {
            Phase::Failed(reason) => Some(reason),
            _ => None,
        })
        .or_else(|| match state.status() {
            Status::Failed(reason) => Some(reason.clone()),
            _ => None,
        })
        .or_else(|| state.turntable()?.error.clone());
    let ready = match state.turntable() {
        Some(views) => views.is_ready(),
        None => *state.status() == Status::Ready,
    };
    // Its last picture stands for one whose page went to rest.
    let stands = page.as_ref().is_some_and(|page| page.read(cx).stands());
    let words = match (failed, ready || stands) {
        (Some(reason), _) => {
            let model = model.clone();
            Some(fails(
                reason,
                state.kept.element("retry-model"),
                move |window, cx| model.update(cx, |model, cx| model.retry(window, cx)),
            ))
        }
        (None, false) => Some(waits("Loading")),
        (None, true) => None,
    };
    let named = format!("3D model {}", state.name());
    let ground = || el("i.m3-ground");
    let stage = el("div.m3-stage").child(ground());
    let stage = match (&page, turns) {
        (_, true) if ready => stage.child(turned(model, window, cx)),
        (Some(page), false) => {
            let shown = web_view(page).named(named).rounded(corners);
            let shown = shown.on(look.surface_1).uncovered();
            stage.child(el("div.m3-in").put(shown))
        }
        _ => stage,
    };
    match words {
        // Over the page, which shows nothing yet.
        Some(words) => stage.child(ground()).child(words),
        None => stage,
    }
}

/// Turns through the pictures while the pointer is held.
struct Drag {
    from: Pixels,
}

/// The pictures another computer drew, one at a time.
fn turned(model: &Entity<Model>, window: &mut Window, cx: &mut App) -> El {
    let id = model.read(cx).kept.element("turntable");
    let dragged = window.use_keyed_state(part(&id, "drag"), cx, |_, _| None::<Drag>);
    let holds = dragged.read(cx).is_some();
    let state = model.read(cx);
    let name = state.name().clone();
    let Some((views, source)) = state
        .turntable()
        .and_then(|views| Some((views, views.shown()?.clone())))
    else {
        return el("div");
    };
    let (turn, count) = (views.turn(), views.count());
    let kept = picture::kept(&source, cx);
    let focus = window.use_keyed_state(part(&id, "focus"), cx, |_, cx| cx.focus_handle());
    let focus = focus.read(cx).clone().tab_stop(true);
    let (keyed, held, needs) = (model.clone(), dragged.clone(), model.clone());
    let follows = model.clone();
    let track = canvas(
        move |bounds, window, cx| {
            let scale = f64::from(window.scale_factor());
            let length = |length: Pixels| f64::from(length.as_f32()) * scale;
            // Square pictures, whole in the stage.
            let side = length(bounds.size.width.min(bounds.size.height));
            let need = Need {
                width: side,
                height: side,
            };
            needs.update(cx, |model, cx| model.need_views(need, cx));
            window.insert_hitbox(bounds, HitboxBehavior::Normal)
        },
        move |bounds: Bounds<Pixels>, hitbox, window, _| {
            let cursor = match holds {
                true => CursorStyle::ClosedHand,
                false => CursorStyle::OpenHand,
            };
            window.set_cursor_style(cursor, &hitbox);
            if !holds {
                return;
            }
            // A drag across the stage turns it once, as it turns a model.
            let span = (bounds.size.width / count as f32).max(px(24.)).min(px(64.));
            let moving = dragged.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let steps = moving.update(cx, |drag, _| {
                    let drag = drag.as_mut()?;
                    let steps = ((event.position.x - drag.from) / span).trunc();
                    drag.from += span * steps;
                    Some(steps as i64)
                });
                if let Some(steps) = steps.filter(|steps| *steps != 0) {
                    follows.update(cx, |model, cx| model.turn(steps, cx));
                }
                cx.stop_propagation();
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    dragged.update(cx, |drag, cx| {
                        *drag = None;
                        cx.notify();
                    });
                }
            });
        },
    );
    el("div.m3-turns")
        .key(part(&id, "stage"))
        .role("slider")
        .says(format!("Turn {name}"))
        .aria_numeric_value((turn + 1) as f64)
        .aria_min_numeric_value(1.)
        .aria_max_numeric_value(count as f64)
        .aria_value(format!("View {} of {count}", turn + 1))
        .focused_by(&focus)
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
            held.update(cx, |drag, cx| {
                *drag = Some(Drag {
                    from: event.position.x,
                });
                cx.notify();
            });
        })
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            let stroke = &event.keystroke;
            let held = stroke.modifiers;
            if held.alt || held.control || held.platform {
                return;
            }
            keyed.update(cx, |model, cx| {
                match stroke.key.as_str() {
                    "left" | "down" => model.turn(-1, cx),
                    "right" | "up" => model.turn(1, cx),
                    "home" => model.turn_to(0, cx),
                    "end" => model.turn_to(count as i64 - 1, cx),
                    _ => return,
                }
                cx.stop_propagation();
            });
        })
        .put(picture::shown(part(&id, "picture"), &kept).fit(Fit::Contain))
        .put(track.absolute().inset_0())
}

/// What can be done with a model: what it is called, larger and smaller, and the rest in a menu. In the
/// chat it leads to the viewer too.
fn bar(model: &Entity<Model>, expand: Option<Act>, cx: &App) -> El {
    let state = model.read(cx);
    let id = state.kept.element(match expand {
        Some(_) => "model-bar",
        None => "model-bar-large",
    });
    let (name, detail) = (state.name().clone(), state.detail());
    let acts = |own: &'static str, glyph: &'static str, name: &'static str| {
        let model = model.clone();
        let button = ib_of(glyph, 14., name).key(part(&id, own));
        move |act: fn(&mut Model, &mut gpui_kit::Context<Model>)| {
            button.press(move |_: &Press, _, cx| model.update(cx, act))
        }
    };
    let row = el("span.m3-bar").child(
        el("small")
            .title(format!("{name}, {detail}"))
            .child(name.clone()),
    );
    let row = match state.turntable() {
        Some(views) => {
            let ready = views.is_ready();
            let place = format!("{}/{}", views.turn() + 1, views.count());
            let whole = "The whole model could not be read here";
            row.child(el("span.gap"))
                .child(
                    acts("left", "chevron-left", "Turn left")(|model, cx| model.turn(-1, cx))
                        .disabled(!ready),
                )
                .child(el("small.m3-turn").title(whole).child(place))
                .child(
                    acts("right", "chevron-right", "Turn right")(|model, cx| model.turn(1, cx))
                        .disabled(!ready),
                )
        }
        None => row
            .child(el("span.gap"))
            .children(plays(model, &id, cx))
            .child(acts("out", "minus", "Smaller")(|model, cx| {
                model.zoom(AWAY, cx);
            }))
            .child(acts("in", "plus", "Larger")(|model, cx| {
                model.zoom(CLOSER, cx);
            }))
            .child(more(model, &id)),
    };
    row.children(expand.map(|expand| {
        ib_of("maximize-2", 14., "As large as the window")
            .key(part(&id, "expand"))
            .press(move |_, window, cx| expand(window, cx))
    }))
}

/// The button that plays or pauses a model's animations, where it has any.
fn plays(model: &Entity<Model>, id: &ElementId, cx: &App) -> Option<El> {
    let state = model.read(cx);
    let playing = state.playing();
    let toggled = model.clone();
    (!state.clips().is_empty()).then(|| {
        play_button(playing, "animation")
            .key(part(id, "play"))
            .press(move |_, _, cx| {
                toggled.update(cx, |model, cx| model.play(!model.playing(), cx));
            })
    })
}

/// Which of its animations plays and its light, and where its camera began.
fn more(model: &Entity<Model>, id: &ElementId) -> El {
    let model = model.clone();
    ib_of("ellipsis", 14., "More")
        .key(part(id, "more"))
        .press(move |press, window, cx| {
            let model = model.clone();
            menu("pick", press).ends().label("This model").open(
                move |_, cx| {
                    let resets = model.clone();
                    let reset = item("Reset view").icon("rotate-ccw");
                    let reset = reset.press(move |_, cx| resets.update(cx, Model::reset));
                    let mut all: Vec<Child> = vec![reset.into()];
                    all.extend(clips(&model, cx));
                    all.extend(lighting::entries(cx));
                    all
                },
                window,
                cx,
            );
        })
}

/// A model's animations as entries of a menu, where there are several.
pub fn clips(model: &Entity<Model>, cx: &App) -> Vec<Child> {
    let state = model.read(cx);
    if state.clips().len() < 2 {
        return Vec::new();
    }
    let chosen = state.clip();
    let clips = state.clips().iter().enumerate().map(|(at, name)| {
        let model = model.clone();
        let own = item(name.clone()).on(at == chosen);
        let own = own.press(move |_, cx| model.update(cx, |model, cx| model.choose_clip(at, cx)));
        Child::from(own)
    });
    let head = Child::from(el("h5").child("Animation"));
    [head].into_iter().chain(clips).collect()
}

/// Plays or pauses `what`.
pub fn play_button(playing: bool, what: &str) -> El {
    let (glyph, act) = match playing {
        true => ("pause", "Pause"),
        false => ("play", "Play"),
    };
    ib_of(glyph, 14., SharedString::from(format!("{act} {what}")))
}
