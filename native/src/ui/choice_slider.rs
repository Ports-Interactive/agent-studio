//! ChoiceSlider.svelte: choices in an order as the stops of a line, for a model's reasoning.
use super::{Choice, Held, Touchable, measure, name_of, part, shows_focus};
use crate::{
    look::{HasLook, Tokens},
    motion::{EASE, fading_over, moving},
};
use gpui_kit::{
    App, Bounds, BoxShadow, Corners, DispatchPhase, ElementId, FocusHandle, FontWeight, Hsla,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, RenderOnce, Role, ShapedLine, SharedString,
    StatefulInteractiveElement, Styled, Task, TextAlign, TextRun, Window, canvas, div, point, px,
    size,
};
use std::{cell::RefCell, rc::Rc, time::Duration};

/// The thumb's width: a stop lies where its middle rests on it.
const THUMB: f32 = 20.;
/// How far the first and last names reach past the middle of their stops.
const REACH: f32 = 34.;
/// The room of each stop, for its name.
const SPACING: f32 = 48.;
/// What the popover's padding and border, the slider's own sides and the thumb take.
const FRAME: f32 = 54. + THUMB;
const TRACK: f32 = 28.;
/// How far below it the names begin.
const NAMES: f32 = 2.;
/// How long a drag rests on a choice apart before it is chosen.
const REST: Duration = Duration::from_millis(500);

/// How wide a popover gives `count` stops room for their names.
pub fn slider_width(count: usize, cx: &App) -> Pixels {
    let gaps = count.saturating_sub(1) as f32 * SPACING * cx.look().text_scale;
    px((FRAME + gaps).max(288.))
}

type OnChange = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type OnClose = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct ChoiceSlider {
    id: ElementId,
    label: SharedString,
    options: Rc<Vec<Choice>>,
    value: SharedString,
    focus: FocusHandle,
    on_change: Option<OnChange>,
    on_close: Option<OnClose>,
}

pub fn choice_slider(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    options: Rc<Vec<Choice>>,
    value: impl Into<SharedString>,
    focus: FocusHandle,
) -> ChoiceSlider {
    ChoiceSlider {
        id: id.into(),
        label: label.into(),
        options,
        value: value.into(),
        focus,
        on_change: None,
        on_close: None,
    }
}

impl ChoiceSlider {
    pub fn on_change(
        mut self,
        on_change: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(on_change));
        self
    }

    /// Escape or Enter asks to close it.
    pub fn on_close(mut self, on_close: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(on_close));
        self
    }
}

/// While a pointer drags the thumb, it follows the pointer between stops.
#[derive(Default)]
struct Drag {
    pressed: Option<Pixels>,
    along: Option<f32>,
    /// The choice apart the drag rests on, until it has for long enough.
    nearing: Option<usize>,
    resting: Option<Task<()>>,
}

/// Where along the stops a point `x` of a track `wide` lies, from 0 at the first to 1 at the last.
fn along(x: f32, wide: f32) -> f32 {
    let travel = wide - THUMB;
    if travel <= 0. {
        return 0.;
    }
    ((x - THUMB / 2.) / travel).clamp(0., 1.)
}

/// Where each name stands: how far its left edge is from the track's, and on which line, once the
/// names that would touch take turns on more lines.
fn name_places(widths: &[f32], track: f32, scale: f32) -> (Vec<(f32, usize)>, usize) {
    let count = widths.len();
    let step = (track - THUMB) / count.saturating_sub(1).max(1) as f32;
    let lefts: Vec<f32> = widths
        .iter()
        .enumerate()
        .map(|(at, width)| {
            let middle = THUMB / 2. + at as f32 * step;
            // The first and last names stay within the popover.
            let left = match at {
                0 => -(width / 2.).min(REACH),
                at if at + 1 == count => (-width / 2.).min(REACH - width),
                _ => -width / 2.,
            };
            middle + left
        })
        .collect();
    let gap = 3. * scale;
    let touch = |lines: usize| {
        (lines..count).any(|at| lefts[at] - (lefts[at - lines] + widths[at - lines]) < gap)
    };
    let lines = (1..=count.max(1)).find(|lines| !touch(*lines)).unwrap_or(1);
    let places = lefts
        .into_iter()
        .enumerate()
        .map(|(at, left)| (left, at % lines))
        .collect();
    (places, lines)
}

/// The name at `x` and `y` of the names' lines, each `high`, which stand as `name_places` has it.
fn name_at(widths: &[f32], (x, y): (f32, f32), track: f32, high: f32, scale: f32) -> Option<usize> {
    let (places, _) = name_places(widths, track, scale);
    let stand = widths.iter().zip(places);
    let mut stand = stand.map(|(width, (left, line))| {
        let top = line as f32 * high;
        (left..left + width).contains(&x) && (top..top + high).contains(&y)
    });
    stand.position(|is_there| is_there)
}

fn named(name: &SharedString, color: Hsla, look: &Tokens, window: &Window) -> ShapedLine {
    let run = TextRun {
        len: name.len(),
        font: look.interface.font(FontWeight(500.)),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let text = window.text_system();
    text.shape_line(name.clone(), look.text_xs, &[run], None)
}

impl RenderOnce for ChoiceSlider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held::new(self.id.clone(), Some(&self.focus), true, window, cx);
        let drag = window.use_keyed_state((held.id.clone(), "drag"), cx, |_, _| Drag::default());
        let options = self.options;
        let stops = options.len().saturating_sub(1).max(1);
        let chosen = options.iter().position(|option| option.id == self.value);
        let chosen = chosen.unwrap_or(0);
        // The last choice of the scale itself.
        let last = options
            .iter()
            .rposition(|option| !option.apart)
            .unwrap_or(0);

        let (dragged, nearing) = {
            let drag = drag.read(cx);
            (drag.along, drag.nearing)
        };
        let target = dragged.unwrap_or(if options.len() > 1 {
            chosen as f32 / stops as f32
        } else {
            0.
        });
        let slow = look.duration_slow;
        // Glides to the chosen stop, and follows a drag at once.
        let gliding = if dragged.is_some() {
            Duration::ZERO
        } else {
            slow
        };
        let progress = moving(
            &held.id,
            "progress",
            target,
            gliding,
            look.ease_out,
            window,
            cx,
        );
        let grown = match (dragged.is_some(), held.hovered()) {
            (true, _) => 1.2,
            (_, true) => 1.1,
            _ => 1.,
        };
        let grown = moving(
            &held.id,
            "thumb",
            grown,
            look.duration_fast,
            look.ease_out,
            window,
            cx,
        );
        let ring = match (shows_focus(&self.focus, window), dragged.is_some()) {
            (true, _) => (5., look.focus_ring),
            (_, true) => (7., look.focus_glow),
            _ => (3., look.focus_glow.opacity(0.)),
        };
        let spread = moving(
            &held.id,
            "ring",
            ring.0,
            look.duration_fast,
            EASE,
            window,
            cx,
        );

        let dots: Vec<Hsla> = (0..options.len())
            .map(|at| {
                let color = if at <= chosen {
                    look.accent_strong
                } else {
                    look.text_faint
                };
                let id = part(&held.id, format!("stop-{at}"));
                fading_over(&id, "background", color, slow, window, cx)
            })
            .collect();
        let names: Vec<ShapedLine> = options
            .iter()
            .enumerate()
            .map(|(at, option)| {
                let lit = at == chosen || nearing == Some(at);
                let color = if lit { look.text } else { look.text_muted };
                let took = if nearing == Some(at) { REST } else { slow };
                let id = part(&held.id, format!("name-{at}"));
                let color = fading_over(&id, "color", color, took, window, cx);
                named(&option.name, color, &look, window)
            })
            .collect();
        let widths: Vec<f32> = names.iter().map(|name| name.width.as_f32()).collect();
        let name_height = look.text_px(18.);
        let scale = look.text_scale;
        // How wide the track is, which the names' lines follow, is known from the frame before.
        let track = window.use_keyed_state((held.id.clone(), "track"), cx, |_, _| None::<f32>);
        let least = slider_width(options.len(), cx).as_f32() - FRAME + THUMB;
        let wide = track.read(cx).unwrap_or(least);
        let (_, lines) = name_places(&widths, wide, scale);

        let choose = {
            let (options, value, on_change) =
                (options.clone(), self.value.clone(), self.on_change.clone());
            Rc::new(move |at: usize, window: &mut Window, cx: &mut App| {
                if let Some(option) = options.get(at)
                    && option.id != value
                    && let Some(on_change) = &on_change
                {
                    on_change(&option.id, window, cx);
                }
            })
        };
        let area = Rc::new(RefCell::new(Bounds::<Pixels>::default()));
        let line = {
            let (area, look) = (area.clone(), look.clone());
            let (track, id) = (track.clone(), held.id.clone());
            canvas(
                move |bounds, window, cx| {
                    *area.borrow_mut() = bounds;
                    measure(|| name_of(&part(&id, "track")), bounds, cx);
                    let wide = bounds.size.width.as_f32();
                    if *track.read(cx) != Some(wide) {
                        track.update(cx, |track, _| *track = Some(wide));
                        window.request_animation_frame();
                    }
                },
                move |bounds, _, window, _| {
                    let from = bounds.left() + px(THUMB / 2.);
                    let travel = bounds.size.width - px(THUMB);
                    let middle = bounds.center().y;
                    let bar = |to: Pixels| {
                        Bounds::from_corners(
                            point(from, middle - px(3.)),
                            point(to, middle + px(3.)),
                        )
                    };
                    let whole = gpui_kit::fill(bar(from + travel), look.border_strong);
                    window.paint_quad(whole.corner_radii(px(3.)));
                    let filled = Corners {
                        top_left: px(3.),
                        bottom_left: px(3.),
                        top_right: px(0.),
                        bottom_right: px(0.),
                    };
                    let fill = gpui_kit::fill(bar(from + travel * progress), look.accent_strong);
                    window.paint_quad(fill.corner_radii(filled));
                    for (at, color) in dots.iter().enumerate() {
                        let x = from + travel * (at as f32 / stops as f32);
                        let dot =
                            Bounds::new(point(x - px(5.), middle - px(5.)), size(px(10.), px(10.)));
                        window.paint_quad(gpui_kit::fill(dot, *color).corner_radii(px(5.)));
                    }
                    let at = point(from + travel * progress, middle);
                    let half = px(THUMB / 2. * grown);
                    let thumb =
                        Bounds::from_corners(at - point(half, half), at + point(half, half));
                    let shadow = |spread: f32, color: Hsla| BoxShadow {
                        color,
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(0.),
                        spread_radius: px(spread * grown),
                        inset: false,
                    };
                    let radii = Corners::all(half);
                    let rings = [shadow(spread, ring.1), shadow(3., look.surface_overlay)];
                    window.paint_drop_shadows(thumb, radii, &rings);
                    window
                        .paint_quad(gpui_kit::fill(thumb, look.accent_strong).corner_radii(radii));
                },
            )
            .w_full()
            .h(px(TRACK))
        };
        let standing = widths.clone();
        let labels = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                let (places, _) = name_places(&widths, bounds.size.width.as_f32(), scale);
                for (name, (left, line)) in names.iter().zip(places) {
                    let origin = bounds.origin + point(px(left), name_height * line as f32);
                    let _ = name.paint(origin, name_height, TextAlign::Left, None, window, cx);
                }
            },
        )
        .w_full()
        .mt(px(NAMES))
        .h(name_height * lines as f32);

        let follows = {
            let (area, drag, choose) = (area.clone(), drag.clone(), choose.clone());
            let options = options.clone();
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    let moved = drag.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        let Some(pressed) = moved.read(cx).pressed else {
                            return;
                        };
                        if phase != DispatchPhase::Capture {
                            return;
                        }
                        let started = moved.read(cx).along.is_some();
                        if !started && (event.position.x - pressed).abs() < px(3.) {
                            return;
                        }
                        let area = *area.borrow();
                        let x = (event.position.x - area.left()).as_f32();
                        let along = along(x, area.size.width.as_f32());
                        let at = (along * stops as f32).round() as usize;
                        let waits = options.get(at).is_some_and(|it| it.apart) && at != chosen;
                        let nearing = waits.then_some(at);
                        if moved.read(cx).nearing != nearing {
                            let rests = nearing.map(|at| {
                                let (drag, choose) = (moved.clone(), choose.clone());
                                window.spawn(cx, async move |cx| {
                                    cx.background_executor().timer(REST).await;
                                    let _ = cx.update(|window, cx| {
                                        drag.update(cx, |drag, _| drag.nearing = None);
                                        choose(at, window, cx);
                                    });
                                })
                            });
                            moved.update(cx, |drag, _| {
                                drag.nearing = nearing;
                                drag.resting = rests;
                            });
                        }
                        moved.update(cx, |drag, cx| {
                            drag.along = Some(along);
                            cx.notify();
                        });
                        choose(if waits { last } else { at }, window, cx);
                        cx.stop_propagation();
                    });
                    let released = drag.clone();
                    // The thumb settles on the stop nearest to where it was let go.
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture && released.read(cx).pressed.is_some() {
                            released.update(cx, |drag, cx| {
                                *drag = Drag::default();
                                cx.notify();
                            });
                        }
                    });
                },
            )
            .absolute()
            .size_full()
        };
        let pressed = {
            let (area, drag, choose) = (area.clone(), drag.clone(), choose.clone());
            let focus = self.focus.clone();
            move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                window.prevent_default();
                focus.focus(window, cx);
                drag.update(cx, |drag, _| drag.pressed = Some(event.position.x));
                let area = *area.borrow();
                let (x, wide) = (event.position.x - area.left(), area.size.width.as_f32());
                let below = event.position.y - area.bottom() - px(NAMES);
                let at = (x.as_f32(), below.as_f32());
                // The outer names reach further than halfway to the next stop.
                let named = name_at(&standing, at, wide, name_height.as_f32(), scale);
                let nearest = || (along(at.0, wide) * stops as f32).round() as usize;
                choose(named.unwrap_or_else(nearest), window, cx);
            }
        };
        let keys = {
            let (choose, close, count) = (choose.clone(), self.on_close, options.len());
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let most = count.saturating_sub(1);
                let to = match event.keystroke.key.as_str() {
                    "left" | "down" => chosen.saturating_sub(1),
                    "right" | "up" => (chosen + 1).min(most),
                    "home" => 0,
                    // The scale's own end first, and what lies apart after it.
                    "end" if chosen < last => last,
                    "end" => most,
                    "enter" | "escape" => {
                        if let Some(close) = &close {
                            close(window, cx);
                        }
                        cx.stop_propagation();
                        return;
                    }
                    _ => return,
                };
                choose(to, window, cx);
                cx.stop_propagation();
            }
        };
        let name = options.get(chosen).map(|option| option.name.clone());
        div()
            .id(held.id.clone())
            .touches(&held.touch)
            .track_focus(&self.focus.clone().tab_stop(true))
            .role(Role::Slider)
            .aria_label(self.label)
            .aria_value(name.unwrap_or_default())
            .aria_numeric_value(chosen as f64)
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(options.len().saturating_sub(1) as f64)
            .relative()
            .flex_none()
            .px(px(20.))
            .pt(px(6.))
            .pb(px(10.))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, pressed)
            .on_key_down(keys)
            .child(line)
            .child(labels)
            .child(follows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_take_turns_on_lines_once_they_would_touch() {
        // Four short names over 220px stand on one line, the outer ones kept within reach.
        let (places, lines) = name_places(&[20., 40., 30., 72.], 240., 1.);
        assert_eq!(lines, 1);
        assert_eq!(places[0], (0., 0));
        assert_eq!(places[3].0, 230. + REACH - 72.);
        let (places, lines) = name_places(&[60., 80., 80., 60.], 220., 1.);
        assert_eq!(lines, 2);
        assert_eq!([places[1].1, places[2].1], [1, 0]);
    }

    #[test]
    fn a_point_lies_along_the_stops() {
        assert_eq!(along(10., 220.), 0.);
        assert_eq!(along(110., 220.), 0.5);
        assert_eq!(along(999., 220.), 1.);
        assert_eq!(along(5., 10.), 0.);
    }
}
