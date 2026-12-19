//! Exercise real GPUI frames without a pointer move after opening a modal.
//! Count paint callbacks to distinguish a visible tooltip from a pending one.
use gpui::{
    AppContext, Context, InputEvent, IntoElement, Render, TestAppContext, TouchEvent, TouchId,
    TouchPhase, Window, canvas, div, point, prelude::*, px,
};
use std::{cell::Cell, rc::Rc, time::Duration};

const DELAY: Duration = Duration::from_millis(500);

#[derive(Clone, Copy)]
enum Cover {
    None,
    Modal,
    ScrollThrough,
    Transparent,
    Clipped,
    Keyboard,
}

struct WindowBody {
    overlay: Cover,
    text: bool,
    painted: Rc<Cell<u32>>,
}

struct Tip(Rc<Cell<u32>>);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let paints = self.0.clone();
        canvas(|_, _, _| (), move |_, _, _, _| paints.set(paints.get() + 1)).size(px(20.))
    }
}

impl Render for WindowBody {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let paints = self.painted.clone();
        let source = if self.text {
            gpui::InteractiveText::new("link", gpui::StyledText::new("Hover text"))
                .tooltip(move |_, _, cx| Some(cx.new(|_| Tip(paints.clone())).into()))
                .into_any_element()
        } else {
            div()
                .id("composer-send")
                .size(px(50.))
                .tooltip(move |_, cx| cx.new(|_| Tip(paints.clone())).into())
                .tooltip_show_delay(DELAY)
                .into_any_element()
        };
        let blocker = div().absolute().inset_0();
        let body = div().size_full().relative().child(source);
        match self.overlay {
            Cover::None | Cover::Keyboard => body,
            Cover::Modal => body.child(blocker.occlude()),
            Cover::ScrollThrough => body.child(blocker.block_mouse_except_scroll()),
            Cover::Transparent => body.child(blocker.id("decoration").on_click(|_, _, _| {})),
            Cover::Clipped => body.h(px(5.)).overflow_hidden(),
        }
    }
}

fn exercise(cover: Cover, before_delay: bool) -> (u32, u32) {
    exercise_source(cover, before_delay, false)
}

fn exercise_source(cover: Cover, before_delay: bool, text: bool) -> (u32, u32) {
    let mut app = TestAppContext::single();
    let painted = Rc::new(Cell::new(0));
    let count = painted.clone();
    let window = app.add_window(move |_, _| WindowBody {
        overlay: Cover::None,
        text,
        painted: count,
    });
    app.update_window(window.into(), |_, window, cx| {
        window.draw(cx).clear(cx);
        window.simulate_mouse_move(point(px(10.), px(10.)), cx);
        window.draw(cx).clear(cx);
    })
    .unwrap();
    app.run_until_parked();
    if !before_delay {
        app.dispatcher.advance_clock(DELAY);
        app.run_until_parked();
        app.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();
        assert!(painted.get() > 0, "the tooltip must first be visible");
    }
    let before = painted.replace(0);
    app.update_window(window.into(), |owner, window, cx| {
        if matches!(cover, Cover::Keyboard) {
            window.dispatch_event(
                gpui::KeyDownEvent {
                    keystroke: gpui::Keystroke::parse("tab").unwrap(),
                    is_held: false,
                    prefer_character_input: false,
                }
                .to_platform_input(),
                cx,
            );
        }
        owner.downcast::<WindowBody>().unwrap().update(cx, |o, cx| {
            o.overlay = cover;
            cx.notify();
        });
        window.draw(cx).clear(cx);
    })
    .unwrap();
    app.dispatcher.advance_clock(DELAY);
    app.run_until_parked();
    app.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
        .unwrap();
    (before, painted.get())
}

#[test]
fn keyboard_navigation_clears_pointer_tips() {
    for pending in [false, true] {
        assert_eq!(exercise(Cover::Keyboard, pending).1, 0);
    }
}

#[test]
fn long_press_tracks_the_original_touch_until_release() {
    let mut app = TestAppContext::single();
    let painted = Rc::new(Cell::new(0));
    let count = painted.clone();
    let window = app.add_window(move |_, _| WindowBody {
        overlay: Cover::None,
        painted: count,
        text: false,
    });
    let touch = |app: &mut TestAppContext, phase, x: f32| {
        app.update_window(window.into(), |_, window, cx| {
            window.draw(cx).clear(cx);
            painted.set(0);
            window.dispatch_event(
                TouchEvent {
                    id: TouchId(7),
                    phase,
                    position: point(px(x), px(10.)),
                    predicted_position: None,
                    force: None,
                }
                .to_platform_input(),
                cx,
            );
            window.draw(cx).clear(cx);
        })
        .unwrap();
    };
    touch(&mut app, TouchPhase::Started, 47.);
    app.dispatcher.advance_clock(
        gpui::GestureTuning::default().long_press_duration + Duration::from_millis(1),
    );
    app.run_until_parked();
    touch(&mut app, TouchPhase::Moved, 54.);
    assert!(painted.get() > 0);
    touch(&mut app, TouchPhase::Ended, 54.);
    assert_eq!(painted.get(), 0);
}

#[test]
fn a_modal_hides_an_already_visible_tooltip_under_a_stationary_pointer() {
    assert_eq!(exercise(Cover::Modal, false).1, 0);
}

#[test]
fn a_new_modal_cancels_a_pending_tooltip_under_a_stationary_pointer() {
    assert_eq!(exercise(Cover::Modal, true), (0, 0));
}

#[test]
fn scroll_through_is_still_opaque_to_hover() {
    assert_eq!(exercise(Cover::ScrollThrough, false).1, 0);
}

#[test]
fn clip_rect_still_excludes_a_stationary_pointer() {
    assert_eq!(exercise(Cover::Clipped, false).1, 0);
}

#[test]
fn interactive_text_tracks_the_same_overlay_while_stationary() {
    for pending in [true, false] {
        assert_eq!(exercise_source(Cover::Modal, pending, true).1, 0);
        assert!(exercise_source(Cover::None, pending, true).1 > 0);
    }
}

#[test]
fn overlapping_decoration_and_empty_space_keep_the_tooltip() {
    for cover in [Cover::Transparent, Cover::None] {
        assert!(exercise(cover, false).1 > 0);
        assert!(exercise(cover, true).1 > 0);
    }
}
