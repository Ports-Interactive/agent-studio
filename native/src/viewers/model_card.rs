//! A 3D model as the window shows it (ModelView.svelte, ModelStage.svelte): on its stage over a bar
//! of its controls, in the chat, in the viewer and in a comparison, or the pictures another computer
//! drew of it, which a drag or the arrows turn through.
use super::{
    card::{Act, Action, Figures, action, note, retry, worked_with},
    ground::ground,
    lighting::lighting_picker,
    model::{Model, Status},
    picture::{self, Fit, Need},
    room::shaped,
    surface::{Stands, radius, surface},
};
use crate::{
    look::{HasLook, Tokens},
    ui::{Choice, Hinted, TextStyles, Touchable, icon, part, picker, spoken, touch},
    web::{Phase, web_view},
};
use gpui_kit::{
    AnyElement, App, Bounds, Corners, CursorStyle, DispatchPhase, Div, ElementId, Entity,
    HitboxBehavior, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Role, SharedString, Styled, Window, canvas, div,
    prelude::*, px,
};
use std::rc::Rc;

/// How far a turn of a button brings the camera closer, or away.
const CLOSER: f64 = 0.8;
const AWAY: f64 = 1.25;

/// How high a stage in the chat is for its width, in a window `view` high: 16 by 10, within bounds.
fn stage_height(width: Pixels, view: Pixels) -> Pixels {
    // As CSS has it, the least wins over the most.
    (width / 1.6).min(view * 0.7).min(px(560.)).max(px(220.))
}

/// The card of a model in the chat. The wheel zooms the model while the reader works with it.
pub fn card(
    model: &Entity<Model>,
    expand: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let id = model.read(cx).kept.element("model");
    let touched = touch(&id, window, cx);
    let hovered = touched.read(cx).hovered;
    let focus = model.read(cx).focus.clone();
    let works = focus.contains_focused(window, cx);
    if !model.read(cx).large {
        model.update(cx, |model, cx| model.engage(works, cx));
    }
    let border = match (works, hovered) {
        (true, _) => look.focus_ring,
        (_, true) => look.border_hover,
        _ => look.border,
    };
    let view = window.viewport_size().height;
    let height = move |width: Pixels| stage_height(width, view);
    let shows = match model.read(cx).large {
        // The viewer has it: its place stays, so that nothing moves.
        true => ground(look.radius_xs).into_any_element(),
        false => stage(model, look.radius_xs.into(), window, cx),
    };
    let expand: Act = Rc::new(expand);
    worked_with(div().id(id), &focus)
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
        .child(shaped(height, shows))
        .child(bar(model, Some(expand), cx))
        // Over the page, which hides the pointer from what lies behind it.
        .touches(&touched)
        .into_any_element()
}

/// A model at full size: its stage takes the room its controls leave.
pub fn large(
    model: &Entity<Model>,
    stands: Stands,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    model.update(cx, |model, cx| model.engage(true, cx));
    // Within its border.
    let top = (radius(stands, &look) - px(1.)).max(px(0.));
    let corners = Corners {
        top_left: top,
        top_right: top,
        ..Corners::default()
    };
    surface(stands, look.surface_overlay, &look)
        .text_color(look.text_muted)
        .sized(look.text_2xs, &look)
        .child(
            div()
                .relative()
                .flex_1()
                .min_h(px(0.))
                .child(stage(model, corners, window, cx)),
        )
        .child(
            bar(model, None, cx)
                .px(px(10.))
                .py(px(6.))
                .border_t_1()
                .border_color(look.border),
        )
        .into_any_element()
}

/// The model on its stage, over all of its room, or why it is not there.
pub fn stage(
    model: &Entity<Model>,
    corners: Corners<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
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
    let id = state.kept.element("model-note");
    let words = match (failed, ready || stands) {
        (Some(reason), _) => {
            let model = model.clone();
            Some(
                note(id, reason)
                    .failed(retry(
                        state.kept.element("retry-model"),
                        move |window, cx| {
                            model.update(cx, |model, cx| model.retry(window, cx));
                        },
                    ))
                    .padding(8.),
            )
        }
        (None, false) if turns => Some(note(id, "Loading views…").padding(8.)),
        (None, false) => Some(note(id, "Loading model…").padding(8.)),
        (None, true) => None,
    };
    let shown = match (&page, turns) {
        (_, true) if ready => Some(turned(model, window, cx)),
        (Some(page), false) => Some(
            web_view(page)
                .named(format!("3D model {}", state.name()))
                .rounded(corners)
                .on(look.code_bg)
                .into_any_element(),
        ),
        _ => None,
    };
    let covers = words.is_some();
    div()
        .size_full()
        .relative()
        .overflow_hidden()
        .text_color(look.text_muted)
        .child(ground(corners))
        .children(shown.map(|shown| div().absolute().inset_0().child(shown)))
        // Over the page, which shows nothing yet.
        .when(covers, |this| this.child(ground(corners)))
        .children(words.map(|words| div().absolute().inset_0().flex().child(words)))
        .into_any_element()
}

/// Turns through the pictures while the pointer is held.
struct Drag {
    from: Pixels,
}

/// The pictures another computer drew, one at a time.
fn turned(model: &Entity<Model>, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let id = model.read(cx).kept.element("turntable");
    let dragged = window.use_keyed_state(part(&id, "drag"), cx, |_, _| None::<Drag>);
    let holds = dragged.read(cx).is_some();
    let state = model.read(cx);
    let (name, large) = (state.name().clone(), state.large);
    let Some((views, source)) = state
        .turntable()
        .and_then(|views| Some((views, views.shown()?.clone())))
    else {
        return div().into_any_element();
    };
    let (turn, count) = (views.turn(), views.count());
    let kept = picture::kept(&source, cx);
    let focus = window.use_keyed_state(part(&id, "focus"), cx, |_, cx| cx.focus_handle());
    let focus = focus.read(cx).clone().tab_stop(true);
    // In the chat the card's own border says so.
    let ring = super::card::ring_within(&focus, px(0.), window, cx).filter(|_| large);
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
    div()
        .id(part(&id, "stage"))
        .role(Role::Slider)
        .aria_label(format!("Turn {name}"))
        .aria_numeric_value((turn + 1) as f64)
        .aria_min_numeric_value(1.)
        .aria_max_numeric_value(count as f64)
        .aria_value(format!("View {} of {count}", turn + 1))
        .track_focus(&focus)
        .size_full()
        .relative()
        .bg(look.code_bg.opacity(0.))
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
        .child(picture::shown(part(&id, "picture"), &kept).fit(Fit::Contain))
        .child(track.absolute().inset_0())
        .children(ring)
        .into_any_element()
}

/// The controls of a model, with its name and Expand in the chat, where the viewer's heading does not
/// say them.
fn bar(model: &Entity<Model>, expand: Option<Act>, cx: &App) -> Div {
    let look = cx.look();
    let state = model.read(cx);
    let id = state.kept.element(match expand {
        Some(_) => "model-bar",
        None => "model-bar-large",
    });
    let (name, detail) = (state.name().clone(), state.detail());
    let turns = state.turntable().map(|views| {
        let place = format!("{}/{}", views.turn() + 1, views.count());
        (place, views.is_ready())
    });
    let acts = |id: ElementId, glyph: &'static str, name: &'static str| {
        let model = model.clone();
        move |act: fn(&mut Model, &mut gpui_kit::Context<Model>)| {
            action(id, icon(glyph, 13.), name).on_click(move |_, cx| model.update(cx, act))
        }
    };
    let titled = expand
        .is_some()
        .then(|| title(part(&id, "name"), name.clone(), &look));
    let expands = expand.map(|expand| {
        action(
            part(&id, "expand"),
            icon("maximize-2", 13.),
            format!("Expand {name}"),
        )
        .on_click(move |window, cx| expand(window, cx))
    });
    let (shows_detail, whole) = (expands.is_some() || turns.is_some(), turns.is_none());
    let row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(4.))
        .min_w(px(0.))
        .children(titled);
    let row = match turns {
        Some((place, ready)) => row
            .child(div().flex_1())
            .child(
                acts(part(&id, "left"), "chevron-left", "Turn left")(|model, cx| {
                    model.turn(-1, cx)
                })
                .disabled(!ready),
            )
            .child(
                spoken(part(&id, "place"), place.clone())
                    .min_w(look.text_2xs * 2.5)
                    .text_center()
                    .figures(&look)
                    .child(place),
            )
            .child(
                acts(part(&id, "right"), "chevron-right", "Turn right")(|model, cx| {
                    model.turn(1, cx)
                })
                .disabled(!ready),
            ),
        None => row
            .children(clips(model, &id, None, cx))
            .child(div().flex_1())
            .child(lighting_picker(part(&id, "lighting"), cx))
            .child(acts(part(&id, "in"), "zoom-in", "Zoom in")(|model, cx| {
                model.zoom(CLOSER, cx)
            }))
            .child(acts(part(&id, "out"), "zoom-out", "Zoom out")(
                |model, cx| model.zoom(AWAY, cx),
            ))
            .child(acts(part(&id, "reset"), "rotate-ccw", "Reset view")(
                Model::reset,
            )),
    };
    row.children(expands).when(shows_detail, |this| {
        this.child(
            spoken(part(&id, "detail"), detail.clone())
                .figures(&look)
                .when(!whole, |this| {
                    this.hint("The whole model could not be read here")
                })
                .child(detail),
        )
    })
}

/// A model's name after its icon.
fn title(id: ElementId, name: SharedString, look: &Tokens) -> impl IntoElement {
    spoken(id, name.clone())
        .flex()
        .items_center()
        .gap(px(4.))
        .min_w(px(0.))
        .max_w(look.text_px(160.))
        .hint(name.clone())
        .child(icon("box", 13.).color(look.text_muted))
        .child(div().one_line().child(name))
}

/// The button that plays or pauses a model's animations, and which of them, where it has any.
pub fn clips(
    model: &Entity<Model>,
    id: &ElementId,
    compared: Option<&SharedString>,
    cx: &App,
) -> Vec<AnyElement> {
    let state = model.read(cx);
    if state.clips().is_empty() {
        return Vec::new();
    }
    let mut row = Vec::new();
    // A comparison plays all of its models with one button.
    if compared.is_none() {
        let toggled = model.clone();
        let button: Action = play_button(part(id, "play"), state.playing(), "animation");
        row.push(
            button
                .on_click(move |_, cx| {
                    toggled.update(cx, |model, cx| model.play(!model.playing(), cx));
                })
                .into_any_element(),
        );
    }
    if state.clips().len() > 1 {
        let options = state.clips().iter().enumerate();
        let options: Vec<Choice> = options
            .map(|(at, name)| Choice::new(at.to_string(), name.clone()))
            .collect();
        let label = match compared {
            Some(label) => format!("Animation of {label}"),
            None => "Animation".into(),
        };
        let model = model.clone();
        let choices = picker(
            part(id, "clip"),
            label,
            Rc::new(options),
            state.clip().to_string(),
        )
        .small()
        .on_change(move |clip, _, cx| {
            if let Ok(clip) = clip.parse() {
                model.update(cx, |model, cx| model.choose_clip(clip, cx));
            }
        });
        row.push(choices.into_any_element());
    }
    row
}

/// Plays or pauses `what`.
pub fn play_button(id: ElementId, playing: bool, what: &str) -> Action {
    let (glyph, act) = match playing {
        true => ("pause", "Pause"),
        false => ("play", "Play"),
    };
    action(id, icon(glyph, 13.), format!("{act} {what}"))
}
