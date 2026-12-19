//! Synthetic GPUI dispatch through the same button listeners as the product.
//! Included in qa/tooltip.mjs's isolated test-support manifest.
use gpui::{
    Context, InputEvent as _, IntoElement, MouseButton, MouseDownEvent, MouseExitEvent,
    MouseUpEvent, Render, TestAppContext, Window, canvas, div, point, prelude::*, px,
};
use std::{cell::Cell, rc::Rc};

#[derive(Default, Clone)]
struct Fixture {
    clicks: Rc<Cell<usize>>,
    stop: Rc<Cell<bool>>,
    focus: Option<gpui::FocusHandle>,
}
impl Render for Fixture {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let clicks = self.clicks.clone();
        let stop = self.stop.clone();
        div()
            .size_full()
            .relative()
            .child(
                div()
                    .id("press")
                    .when_some(self.focus.as_ref(), |b, f| b.track_focus(f))
                    .size(px(90.))
                    .active_text_scale(0.97)
                    .child("Confirm")
                    .on_click(move |_, _, _| clicks.set(clicks.get() + 1)),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, w, _| {
                        w.on_mouse_event({
                            let stop = stop.clone();
                            move |_: &MouseUpEvent, phase, _, cx| {
                                if phase.capture() && stop.replace(false) {
                                    cx.stop_propagation()
                                }
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
    }
}

#[test]
fn an_exit_preserves_a_real_grab_but_a_lost_pointer_releases_without_a_click() {
    let mut app = TestAppContext::single();
    let root = Fixture::default();
    let (_, cx) = app.add_window_view(|_, _| root.clone());
    let position = point(px(20.), px(20.));
    cx.update(|w, cx| w.draw(cx).clear(cx));
    cx.simulate_mouse_down(position, MouseButton::Left, Default::default());
    cx.simulate_event(MouseExitEvent {
        position,
        pressed_button: Some(MouseButton::Left),
        ..Default::default()
    });
    cx.simulate_mouse_up(position, MouseButton::Left, Default::default());
    assert_eq!(root.clicks.get(), 1);
    cx.simulate_mouse_down(position, MouseButton::Left, Default::default());
    cx.simulate_event(MouseExitEvent {
        position,
        ..Default::default()
    });
    cx.simulate_mouse_up(position, MouseButton::Left, Default::default());
    assert_eq!(
        root.clicks.get(),
        1,
        "a late up cannot revive the cancelled press"
    );
    cx.simulate_mouse_down(position, MouseButton::Left, Default::default());
    cx.simulate_mouse_move(position, None, Default::default());
    cx.simulate_mouse_up(position, MouseButton::Left, Default::default());
    assert_eq!(
        root.clicks.get(),
        1,
        "re-entry without a button aborts a lost grab"
    );
    cx.simulate_click(position, Default::default());
    assert_eq!(root.clicks.get(), 2, "the next click still works");
}

#[test]
fn interrupted_keyboard_activation_keeps_focus_but_wont_click_after_reactivation() {
    let mut app = TestAppContext::single();
    let focus = app.update(|cx| cx.focus_handle());
    let key =
        app.read(|cx| gpui::Keystroke::parse_with_os("enter", cx.platform_info().os).unwrap());
    let root = Fixture {
        focus: Some(focus.clone()),
        ..Default::default()
    };
    let (_, cx) = app.add_window_view(|_, _| root.clone());
    cx.update(|w, a| {
        w.activate_window();
        w.focus(&focus, a);
    });
    cx.run_until_parked();
    cx.update(|w, a| w.draw(a).clear(a));
    let down = gpui::KeyDownEvent {
        keystroke: key.clone(),
        is_held: false,
        prefer_character_input: false,
    };
    let up = gpui::KeyUpEvent { keystroke: key };
    cx.simulate_event(down.clone());
    cx.deactivate_window();
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    cx.update(|w, a| {
        assert!(focus.is_focused(w));
        w.draw(a).clear(a);
    });
    cx.simulate_event(up.clone());
    assert_eq!(root.clicks.get(), 0);
    cx.simulate_event(down);
    cx.simulate_event(up);
    assert_eq!(root.clicks.get(), 1);
}

#[test]
fn losing_the_window_aborts_a_press_without_an_up() {
    let mut app = TestAppContext::single();
    let root = Fixture::default();
    let (_, cx) = app.add_window_view(|_, _| root.clone());
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    cx.update(|w, cx| {
        assert!(w.is_window_active());
        w.draw(cx).clear(cx);
    });
    let position = point(px(20.), px(20.));
    cx.simulate_mouse_down(position, MouseButton::Left, Default::default());
    cx.deactivate_window();
    cx.update(|w, _| assert!(!w.is_window_active()));
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    cx.simulate_mouse_up(position, MouseButton::Left, Default::default());
    assert_eq!(root.clicks.get(), 0);
    cx.simulate_click(position, Default::default());
    assert_eq!(root.clicks.get(), 1);
}

#[test]
fn a_consumed_release_cannot_replay_an_earlier_click_before_repaint() {
    let mut app = TestAppContext::single();
    let root = Fixture::default();
    let (_, cx) = app.add_window_view(|_, _| root.clone());
    cx.update(|w, cx| {
        w.draw(cx).clear(cx);
        let position = point(px(20.), px(20.));
        let down = MouseDownEvent {
            position,
            button: MouseButton::Left,
            ..Default::default()
        };
        let up = MouseUpEvent {
            position,
            button: MouseButton::Left,
            ..Default::default()
        };
        w.dispatch_event(down.to_platform_input(), cx);
        root.stop.set(true);
        w.dispatch_event(up.clone().to_platform_input(), cx);
        assert_eq!(root.clicks.get(), 0);
        w.dispatch_event(up.to_platform_input(), cx);
        assert_eq!(root.clicks.get(), 0);
    });
}

#[test]
fn external_drop_after_typing_delivers_all_paths_once_and_respects_exit() {
    use gpui::{ExternalPaths, FileDropEvent, KeyDownEvent, Keystroke};
    use std::{cell::RefCell, path::PathBuf};

    #[derive(Clone, Default)]
    struct Target(Rc<RefCell<Vec<PathBuf>>>);

    impl Render for Target {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let received = self.0.clone();
            div()
                .size_full()
                .on_drop(move |files: &ExternalPaths, _, _| {
                    received.borrow_mut().extend(files.paths().iter().cloned());
                })
        }
    }

    let mut app = TestAppContext::single();
    let keystroke = app.read(|cx| Keystroke::parse_with_os("a", cx.platform_info().os).unwrap());
    let target = Target::default();
    let (_, cx) = app.add_window_view(|_, _| target.clone());
    cx.update(|w, a| {
        w.activate_window();
        w.draw(a).clear(a);
    });
    let position = point(px(30.), px(35.));
    let enter = || FileDropEvent::Entered {
        position,
        paths: ExternalPaths(["one.png".into(), "two.png".into()].into_iter().collect()),
    };
    for cancel in [true, false] {
        cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.update(|w, _| assert!(w.last_input_was_keyboard()));
        cx.simulate_event(enter());
        cx.simulate_event(FileDropEvent::Pending { position });
        cx.update(|w, a| w.draw(a).clear(a));
        if cancel {
            cx.simulate_event(FileDropEvent::Exited);
        }
        cx.simulate_event(FileDropEvent::Submit { position });
        cx.run_until_parked();
        if cancel {
            assert!(target.0.borrow().is_empty());
        }
    }
    assert_eq!(
        *target.0.borrow(),
        [PathBuf::from("one.png"), PathBuf::from("two.png")]
    );
}
