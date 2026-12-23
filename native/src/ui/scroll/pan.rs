//! Scrolling by the middle button, as Chromium has it on Windows (autoscroll_controller.cc): a press
//! over something that scrolls leaves a mark there, and from then on the pointer scrolls it, the faster
//! the further it is from the mark. It ends with the next press, key or turn of the wheel, or as the
//! button is let go of where it was held on the way.
use super::{Handle, Scroller, at, overflows};
use crate::look::HasLook;
use gpui_kit::{
    Along, App, Axis, Bounds, Context, CursorStyle, Entity, HitboxBehavior, IntoElement,
    KeystrokeEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement,
    PathBuilder, Pixels, Point, Render, ScrollEvent, Styled, Subscription, WeakEntity, Window,
    base::{Root, RootPlugin},
    canvas, div, fill, point, px, size,
};
use std::time::Instant;

/// This near the mark nothing scrolls along an axis.
const STILL: f32 = 15.;
/// How fast it scrolls: as many pixels a second as the distance to this power, times this.
const POWER: f32 = 2.2;
const TIMES: f32 = 0.000_008 * 5000.;
/// How large the mark is, and how far from its middle its arrows begin and how long they are.
const MARK: f32 = 28.;
const ARROW: [f32; 2] = [5.5, 4.];

const AXES: [Axis; 2] = [Axis::Horizontal, Axis::Vertical];

/// Has windows opened from now on scroll by the middle button.
pub fn init(cx: &mut App) {
    Root::register_plugin(cx, Panning::new);
    // Any key ends it, and does nothing else.
    cx.intercept_keystrokes(|_: &KeystrokeEvent, window, cx| {
        let goes_on = of(window, cx).filter(|panning| panning.read(cx).pan.is_some());
        if let Some(panning) = goes_on {
            panning.update(cx, Panning::end);
            cx.stop_propagation();
        }
    })
    .detach();
}

fn of(window: &Window, cx: &App) -> Option<Entity<Panning>> {
    window.root::<Root>()??.read(cx).plugin()
}

/// The middle button was pressed over the box of `scroller`: it scrolls along those of its `axes` along
/// which no box within it does.
pub(super) fn press(
    scroller: &Entity<Scroller>,
    handle: &Handle,
    axes: [bool; 2],
    event: &MouseDownEvent,
    window: &Window,
    cx: &mut App,
) {
    let can = AXES.map(|axis| axes[at(axis)] && overflows(handle, axis));
    let Some(panning) = of(window, cx).filter(|_| can.contains(&true)) else {
        return;
    };
    panning.update(cx, |panning, cx| {
        let pan = panning.pan.get_or_insert_with(|| Pan {
            mark: event.position,
            pointer: event.position,
            boxes: [None, None],
            held: Held::Pressed,
            last: None,
        });
        for (scrolls, can) in pan.boxes.iter_mut().zip(can) {
            if can && scrolls.is_none() {
                *scrolls = Some((scroller.downgrade(), handle.clone()));
            }
        }
        cx.notify();
    });
}

/// How far a pointer so far from the mark scrolls in a second.
fn speed(away: Pixels) -> Pixels {
    let far = away.as_f32().abs();
    match far > STILL {
        true => px(far.powf(POWER) * TIMES * away.as_f32().signum()),
        false => px(0.),
    }
}

/// How the button is held that began it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    /// It scrolled nothing yet.
    Pressed,
    /// It scrolled meanwhile, and stops as the button is let go of.
    Drags,
    /// It was let go of before that, and the pointer goes on without it.
    Free,
}

struct Pan {
    mark: Point<Pixels>,
    pointer: Point<Pixels>,
    /// What scrolls sideways, and what down.
    boxes: [Option<(WeakEntity<Scroller>, Handle)>; 2],
    held: Held,
    /// When it last scrolled.
    last: Option<Instant>,
}

impl Pan {
    /// How fast it scrolls along an axis.
    fn speed(&self, axis: Axis) -> Pixels {
        let scrolls = self.boxes[at(axis)].is_some();
        let away = (self.pointer - self.mark).along(axis);
        if scrolls { speed(away) } else { px(0.) }
    }

    fn is_still(&self) -> bool {
        AXES.iter().all(|axis| self.speed(*axis) == px(0.))
    }

    fn cursor(&self) -> CursorStyle {
        let along = AXES.map(|axis| self.speed(axis).as_f32());
        let can = [0, 1].map(|axis| self.boxes[axis].is_some());
        match along.map(|speed| speed != 0.) {
            [true, true] if (along[0] > 0.) == (along[1] > 0.) => {
                CursorStyle::ResizeUpLeftDownRight
            }
            [true, true] => CursorStyle::ResizeUpRightDownLeft,
            [true, false] => CursorStyle::ResizeLeftRight,
            [false, true] => CursorStyle::ResizeUpDown,
            [false, false] if can == [true, false] => CursorStyle::ResizeLeftRight,
            [false, false] if can == [false, true] => CursorStyle::ResizeUpDown,
            [false, false] => CursorStyle::Arrow,
        }
    }
}

/// What a window scrolls by the middle button.
pub struct Panning {
    pan: Option<Pan>,
    /// A frame is asked for to go on.
    goes: bool,
    _hears: Subscription,
}

impl Panning {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // A window that is left stops.
        let hears = cx.observe_window_activation(window, |panning, window, cx| {
            if !window.is_window_active() {
                panning.end(cx);
            }
        });
        Self {
            pan: None,
            goes: false,
            _hears: hears,
        }
    }

    fn end(&mut self, cx: &mut Context<Self>) {
        if self.pan.take().is_some() {
            cx.notify();
        }
    }

    fn moved(&mut self, to: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pan) = &mut self.pan else { return };
        let before = pan.cursor();
        pan.pointer = to;
        if pan.held == Held::Pressed && !pan.is_still() {
            pan.held = Held::Drags;
        }
        if pan.cursor() != before {
            cx.notify();
        }
        self.go_on(window, cx);
    }

    fn let_go(&mut self, button: MouseButton, cx: &mut Context<Self>) {
        let Some(pan) = &mut self.pan else { return };
        match pan.held {
            Held::Pressed if button == MouseButton::Middle => pan.held = Held::Free,
            Held::Drags => self.end(cx),
            _ => {}
        }
    }

    /// Scrolls with each frame while the pointer is far enough from the mark.
    fn go_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pan) = &mut self.pan else { return };
        if pan.is_still() {
            pan.last = None;
            return;
        }
        pan.last.get_or_insert(cx.background_executor().now());
        if std::mem::replace(&mut self.goes, true) {
            return;
        }
        let own = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let _ = own.update(cx, |panning, cx| {
                panning.goes = false;
                panning.step(cx);
                panning.go_on(window, cx);
            });
        });
    }

    fn step(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let Some(pan) = &mut self.pan else { return };
        let took = pan.last.replace(now).map(|last| now - last);
        let took = took.unwrap_or_default().as_secs_f32();
        for axis in AXES {
            let by = pan.speed(axis) * took;
            let Some((scroller, handle)) = &pan.boxes[at(axis)] else {
                continue;
            };
            let Some(scroller) = scroller.upgrade() else {
                pan.boxes[at(axis)] = None;
                continue;
            };
            if by != px(0.) {
                scroller.update(cx, |scroller, cx| scroller.pan(axis, by, handle, cx));
            }
        }
        if pan.boxes.iter().all(Option::is_none) {
            self.end(cx);
        }
    }

    /// Hears everything the window does while it goes on.
    fn hears(own: &Entity<Self>, window: &mut Window) {
        let panning = own.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase.capture() {
                panning.update(cx, |panning, cx| panning.moved(event.position, window, cx));
            }
        });
        let panning = own.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase.capture() {
                panning.update(cx, |panning, cx| panning.let_go(event.button, cx));
            }
        });
        // A press ends it, and does nothing to what lies under the pointer.
        let panning = own.clone();
        window.on_mouse_event(move |_: &MouseDownEvent, phase, window, cx| {
            if phase.capture() {
                panning.update(cx, |panning, cx| panning.end(cx));
                window.prevent_default();
                cx.stop_propagation();
            }
        });
        let panning = own.clone();
        window.on_mouse_event(move |_: &ScrollEvent, phase, _, cx| {
            if phase.capture() {
                panning.update(cx, |panning, cx| panning.end(cx));
            }
        });
    }
}

impl Render for Panning {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(pan) = &self.pan else {
            return div().into_any_element();
        };
        let look = cx.look();
        let (own, cursor) = (cx.entity(), pan.cursor());
        let over = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::BlockMouse),
            move |_, _, window, _| {
                window.set_window_cursor_style(cursor);
                Self::hears(&own, window);
            },
        );
        let can = [0, 1].map(|axis| pan.boxes[axis].is_some());
        let color = look.text_secondary;
        let arrows = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| draw(bounds, can, color, window),
        );
        let corner = pan.mark - point(px(MARK / 2.), px(MARK / 2.));
        let mark = div()
            .absolute()
            .left(corner.x)
            .top(corner.y)
            .size(px(MARK))
            .rounded_full()
            .border_1()
            .border_color(look.border_strong)
            .bg(look.surface_overlay)
            .shadow(look.shadow_md.clone())
            .child(arrows.size_full());
        div()
            .size_full()
            .relative()
            .child(over.absolute().inset_0())
            .child(super::super::measured("panning", mark))
            .into_any_element()
    }
}

impl RootPlugin for Panning {
    fn has_open_layers(&self, _: &App) -> bool {
        self.pan.is_some()
    }
}

/// The mark's dot, and an arrow each way it scrolls.
fn draw(bounds: Bounds<Pixels>, can: [bool; 2], color: gpui_kit::Hsla, window: &mut Window) {
    let middle = bounds.center();
    let dot = px(1.75);
    let round = Bounds::new(middle - point(dot, dot), size(dot * 2., dot * 2.));
    window.paint_quad(fill(round, color).corner_radii(dot));
    let [from, long] = ARROW;
    for axis in AXES.into_iter().filter(|axis| can[at(*axis)]) {
        for way in [-1., 1.] {
            let place = |along: f32, across: f32| {
                let (along, across) = (px(along * way), px(across));
                middle
                    + match axis {
                        Axis::Horizontal => point(along, across),
                        Axis::Vertical => point(across, along),
                    }
            };
            let mut path = PathBuilder::fill();
            path.move_to(place(from + long, 0.));
            path.line_to(place(from, long * 0.9));
            path.line_to(place(from, -long * 0.9));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_scrolls_the_faster_the_further_the_pointer_is() {
        // As Chromium's own numbers come out.
        assert_eq!(speed(px(15.)), px(0.));
        let near = |away: f32, expected: f32| {
            let own = speed(px(away)).as_f32();
            assert!(
                (own - expected).abs() < 0.01 * expected.abs(),
                "{away}: {own}"
            );
        };
        near(20., 29.1);
        near(50., 218.7);
        near(100., 1004.8);
        near(-200., -4616.6);
    }
}
