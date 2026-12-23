//! A window's zoom, as a browser's: everything it shows is laid out in as much less room and drawn
//! as much larger, on top of its display's scale factor. The window itself keeps its size, and so do
//! the coordinates the platform is asked in: only what crosses between the two is converted.

use crate::{
    App, BackGestureEvent, Bounds, FileDropEvent, LongPressEvent, MouseDownEvent, MouseExitEvent,
    MouseMoveEvent, MousePressureEvent, MouseUpEvent, PinchEvent, Pixels, PlatformInput, Point,
    ScrollDelta, ScrollEvent, TouchDragEvent, TouchEvent, Window,
};

impl Window {
    /// How much larger than usual the window shows what it holds: 1 unless `set_content_zoom` said
    /// so.
    pub fn content_zoom(&self) -> f32 {
        self.content_zoom
    }

    /// Shows everything in the window `zoom` times its usual size, as a browser's zoom does: what
    /// it holds is laid out in a viewport as much smaller, with text drawn at the size it is shown
    /// at. The window's own size, and the units of its options and bounds, stay as they are.
    pub fn set_content_zoom(&mut self, zoom: f32, cx: &mut App) {
        if !(zoom.is_finite() && zoom > 0.0) || zoom == self.content_zoom {
            return;
        }
        self.content_zoom = zoom;
        self.bounds_changed(cx);
    }
}

/// A place the platform names, in the window's own coordinates.
pub(crate) fn position(place: Point<Pixels>, zoom: f32) -> Point<Pixels> {
    place.map(|value| value / zoom)
}

/// Bounds in the window's own coordinates, as the platform names them.
pub(crate) fn platform_bounds(bounds: Bounds<Pixels>, zoom: f32) -> Bounds<Pixels> {
    Bounds {
        origin: bounds.origin.map(|value| value * zoom),
        size: bounds.size.map(|value| value * zoom),
    }
}

/// An event of the platform's, with its places in the window's own coordinates.
pub(crate) fn input(event: PlatformInput, zoom: f32) -> PlatformInput {
    if zoom == 1.0 {
        return event;
    }
    let at = |place: Point<Pixels>| position(place, zoom);
    match event {
        PlatformInput::KeyDown(_)
        | PlatformInput::KeyUp(_)
        | PlatformInput::ModifiersChanged(_) => event,
        PlatformInput::MouseDown(event) => PlatformInput::MouseDown(MouseDownEvent {
            position: at(event.position),
            ..event
        }),
        PlatformInput::MouseUp(event) => PlatformInput::MouseUp(MouseUpEvent {
            position: at(event.position),
            ..event
        }),
        PlatformInput::MousePressure(event) => PlatformInput::MousePressure(MousePressureEvent {
            position: at(event.position),
            ..event
        }),
        PlatformInput::MouseMove(event) => PlatformInput::MouseMove(MouseMoveEvent {
            position: at(event.position),
            ..event
        }),
        PlatformInput::MouseExited(event) => PlatformInput::MouseExited(MouseExitEvent {
            position: at(event.position),
            ..event
        }),
        // A turn of the wheel moves what is shown as far on the display as it does unzoomed.
        PlatformInput::Scroll(event) => PlatformInput::Scroll(ScrollEvent {
            position: at(event.position),
            delta: match event.delta {
                ScrollDelta::Pixels(delta) => ScrollDelta::Pixels(at(delta)),
                ScrollDelta::Lines(delta) => ScrollDelta::Lines(delta.map(|lines| lines / zoom)),
            },
            ..event
        }),
        PlatformInput::Pinch(event) => PlatformInput::Pinch(PinchEvent {
            position: at(event.position),
            ..event
        }),
        PlatformInput::LongPress(event) => PlatformInput::LongPress(LongPressEvent {
            start_position: at(event.start_position),
            position: at(event.position),
            ..event
        }),
        PlatformInput::TouchDrag(event) => PlatformInput::TouchDrag(TouchDragEvent {
            start_position: at(event.start_position),
            position: at(event.position),
            ..event
        }),
        PlatformInput::BackGesture(event) => PlatformInput::BackGesture(BackGestureEvent {
            start_position: at(event.start_position),
            ..event
        }),
        PlatformInput::FileDrop(event) => PlatformInput::FileDrop(match event {
            FileDropEvent::Entered {
                position: place,
                paths,
            } => FileDropEvent::Entered {
                position: at(place),
                paths,
            },
            FileDropEvent::Offered {
                position: place,
                offer,
            } => FileDropEvent::Offered {
                position: at(place),
                offer,
            },
            FileDropEvent::Pending { position: place } => FileDropEvent::Pending {
                position: at(place),
            },
            FileDropEvent::Submit { position: place } => FileDropEvent::Submit {
                position: at(place),
            },
            FileDropEvent::Exited => FileDropEvent::Exited,
            FileDropEvent::Ended => FileDropEvent::Ended,
        }),
        PlatformInput::Touch(event) => PlatformInput::Touch(TouchEvent {
            position: at(event.position),
            predicted_position: event.predicted_position.map(at),
            ..event
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TestAppContext, div, point, prelude::*, px, size};
    use std::{cell::RefCell, rc::Rc};

    struct Pressed {
        at: Rc<RefCell<Vec<Point<Pixels>>>>,
    }

    impl Render for Pressed {
        fn render(&mut self, _: &mut Window, _: &mut crate::Context<Self>) -> impl IntoElement {
            let at = self.at.clone();
            div()
                .size_full()
                .on_mouse_down(crate::MouseButton::Left, move |event, _, _| {
                    at.borrow_mut().push(event.position)
                })
        }
    }

    #[crate::test]
    fn a_zoomed_window_lays_out_in_less_room_and_is_pressed_where_it_shows(
        cx: &mut TestAppContext,
    ) {
        let pressed = Rc::new(RefCell::new(Vec::new()));
        let at = pressed.clone();
        let window = cx.add_window(move |_, _| Pressed { at });
        let whole = window
            .update(cx, |_, window, _| {
                (window.viewport_size(), window.scale_factor())
            })
            .unwrap();
        window
            .update(cx, |_, window, cx| window.set_content_zoom(1.25, cx))
            .unwrap();
        cx.run_until_parked();
        window
            .update(cx, |_, window, _| {
                assert_eq!(window.content_zoom(), 1.25);
                assert_eq!(window.scale_factor(), whole.1 * 1.25);
                assert_eq!(
                    window.viewport_size(),
                    size(whole.0.width / 1.25, whole.0.height / 1.25)
                );
            })
            .unwrap();
        // The platform names places as if the window were not zoomed.
        let mut platform = cx.test_window(window.into());
        platform.simulate_input(PlatformInput::MouseDown(MouseDownEvent {
            button: crate::MouseButton::Left,
            position: point(px(100.), px(50.)),
            ..Default::default()
        }));
        assert_eq!(*pressed.borrow(), [point(px(80.), px(40.))]);
        // A zoom that says nothing changes nothing.
        window
            .update(cx, |_, window, cx| {
                window.set_content_zoom(0.0, cx);
                window.set_content_zoom(f32::NAN, cx);
                assert_eq!(window.content_zoom(), 1.25);
            })
            .unwrap();
    }

    #[test]
    fn the_wheel_moves_as_far_on_the_display_whatever_the_zoom() {
        let turned = |delta| {
            let event = PlatformInput::Scroll(ScrollEvent {
                position: point(px(30.), px(60.)),
                delta,
                ..Default::default()
            });
            match input(event, 1.5) {
                PlatformInput::Scroll(event) => (event.position, event.delta),
                _ => unreachable!(),
            }
        };
        let (place, delta) = turned(ScrollDelta::Pixels(point(px(0.), px(-90.))));
        assert_eq!(place, point(px(20.), px(40.)));
        assert!(matches!(delta, ScrollDelta::Pixels(delta) if delta == point(px(0.), px(-60.))));
        let (_, delta) = turned(ScrollDelta::Lines(point(0., 3.)));
        assert!(matches!(delta, ScrollDelta::Lines(delta) if delta == point(0., 2.)));
        assert_eq!(
            platform_bounds(
                Bounds::new(point(px(20.), px(40.)), size(px(2.), px(10.))),
                1.5
            ),
            Bounds::new(point(px(30.), px(60.)), size(px(3.), px(15.)))
        );
    }
}
