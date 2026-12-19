//! Actual GPUI Base scrollbar with a known virtual viewport and offsets.
use gpui::{
    Bounds, Context, IntoElement, MouseButton, MouseExitEvent, Pixels, Point, Render, Size,
    TestAppContext, Window, div, point, prelude::*, px, size,
};
use gpui_base::{Scrollbar, ScrollbarHandle, ScrollbarMode};
use std::{cell::Cell, rc::Rc};

#[derive(Default, Clone)]
struct Rail {
    offset: Rc<Cell<Point<Pixels>>>,
    dragging: Rc<Cell<bool>>,
    ends: Rc<Cell<usize>>,
}
impl ScrollbarHandle for Rail {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        Bounds::new(Point::default(), size(px(100.), px(100.)))
    }
    fn content_size(&self) -> Size<Pixels> {
        size(px(100.), px(500.))
    }
    fn offset(&self) -> Point<Pixels> {
        self.offset.get()
    }
    fn set_offset(&self, next: Point<Pixels>) {
        self.offset.set(next)
    }
    fn start_drag(&self) {
        assert!(!self.dragging.replace(true))
    }
    fn end_drag(&self) {
        assert!(self.dragging.replace(false));
        self.ends.set(self.ends.get() + 1);
    }
}
impl Render for Rail {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .size(px(100.))
            .child(Scrollbar::vertical(self).mode(ScrollbarMode::Always))
    }
}

#[test]
fn losing_a_thumb_stops_at_the_latest_position_and_the_next_drag_is_independent() {
    enum Loss {
        Exit,
        Window,
        Reentry,
    }
    for event in [Loss::Exit, Loss::Window, Loss::Reentry] {
        let mut app = TestAppContext::single();
        let rail = Rail::default();
        let (_, cx) = app.add_window_view(|_, _| rail.clone());
        cx.update(|w, _| w.activate_window());
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let left = MouseButton::Left;
        let on = |y| point(px(95.), px(y));
        let off = point(px(15.), px(88.));
        cx.simulate_mouse_down(on(12.), left, Default::default());
        assert!(rail.dragging.get());
        cx.simulate_event(MouseExitEvent {
            position: on(12.),
            pressed_button: Some(left),
            ..Default::default()
        });
        assert!(
            rail.dragging.get(),
            "a genuine grab survives leaving the rail"
        );
        cx.simulate_mouse_move(on(35.), left, Default::default());
        let at = rail.offset();
        assert!(at.y < px(0.));
        match event {
            Loss::Window => {
                cx.deactivate_window();
                cx.update(|w, _| w.activate_window());
                cx.run_until_parked();
            }
            Loss::Exit => cx.simulate_event(MouseExitEvent {
                position: off,
                ..Default::default()
            }),
            Loss::Reentry => cx.simulate_mouse_move(off, None, Default::default()),
        }
        assert!(!rail.dragging.get());
        cx.update(|w, _| assert!(w.captured_hitbox().is_none()));
        assert_eq!(rail.offset(), at);
        cx.simulate_mouse_up(off, left, Default::default());
        cx.simulate_mouse_down(off, left, Default::default());
        cx.simulate_mouse_move(point(px(18.), px(12.)), left, Default::default());
        cx.simulate_mouse_up(off, left, Default::default());
        assert_eq!(
            rail.offset(),
            at,
            "an unrelated selection cannot move the scrollbar"
        );
        assert_eq!(rail.ends.get(), 1);
        rail.set_offset(Point::default());
        cx.update(|w, cx| w.draw(cx).clear(cx));
        cx.simulate_mouse_down(on(12.), left, Default::default());
        cx.simulate_mouse_up(on(76.), left, Default::default());
        assert_eq!(rail.ends.get(), 2);
        assert!(rail.offset().y < at.y);
    }
}
