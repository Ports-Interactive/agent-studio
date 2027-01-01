//! What the controls do with the keyboard and the pointer, in a window that is never shown.
use super::*;
use crate::{
    kit,
    look::colors::Rgb,
    testing::{
        Stage, button, choose_all, click, focused, keys, place, places, reads, settle, stage, told,
        wheel,
    },
};
use gpui_kit::{
    AnyView, AppContext, Bounds, Context, Entity, InteractiveElement, Modifiers, MouseButton,
    ParentElement, Pixels, Render, Role, ScrollHandle, TestAppContext, VisualTestContext,
    accesskit, base::input::InputState, div, point,
};
use std::{cell::RefCell, rc::Rc, time::Duration};

type Said = Rc<RefCell<Vec<String>>>;

/// What the hint that shows says, and where.
fn hint(cx: &mut VisualTestContext) -> Option<(String, Bounds<Pixels>)> {
    let (name, at) = places("hint/", cx).pop()?;
    Some((name.trim_start_matches("hint/").to_owned(), at))
}

/// Rests the pointer on `name` for so many milliseconds.
fn rests_on(name: &str, for_ms: u64, cx: &mut VisualTestContext) {
    let at = place(name, cx).unwrap().center();
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.executor().advance_clock(Duration::from_millis(for_ms));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_hint_comes_once_the_pointer_rests(cx: &mut TestAppContext) {
    let (_, cx) = stage(cx, |_, _| {
        let gear = div().id("gear").size(px(30.)).hint("Settings");
        measured("gear", gear).into_any_element()
    });
    rests_on("gear", 300, cx);
    assert!(hint(cx).is_none(), "not as it passes by");
    rests_on("gear", 300, cx);
    let (says, at) = hint(cx).expect("its name");
    let gear = place("gear", cx).unwrap();
    assert_eq!(says, "Settings");
    assert!(at.top() > gear.center().y + px(16.), "below the pointer");
}

/// The button that sends becomes the one that stops under a pointer that rests on it: with the old word
/// beside it, a press would do what nobody asked for.
#[gpui_kit::test]
fn a_hint_says_what_its_button_does_by_now(cx: &mut TestAppContext) {
    let title = Shared::new(Some("Send"));
    let shown = title.clone();
    let (view, cx) = stage(cx, move |_, cx| {
        let button = |name: &'static str| kit::el("button.ib").key(name).press(|_, _, _| {});
        let sends = shown.get().into_iter().fold(button("send"), kit::El::title);
        let other = button("other").title("Images");
        let row = kit::el("div").child(sends).child(other);
        kit::page(cx).child(row).into_any_element()
    });
    let now = |words, cx: &mut VisualTestContext| {
        cx.update(|_, cx| title.set(&view, words, cx));
        cx.run_until_parked();
    };
    let says = |cx: &mut VisualTestContext| hint(cx).map(|(says, _)| says);
    // It changes between the pointer's coming and the hint.
    rests_on("send", 300, cx);
    now(Some("Stop"), cx);
    cx.executor().advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    assert_eq!(says(cx).as_deref(), Some("Stop"));
    // It changes while the hint shows.
    now(Some("Steers the reply"), cx);
    assert_eq!(says(cx).as_deref(), Some("Steers the reply"));
    // What another button says stays its own.
    rests_on("other", 600, cx);
    now(Some("Send"), cx);
    assert_eq!(says(cx).as_deref(), Some("Images"));
    // One that says nothing anymore has none.
    rests_on("send", 600, cx);
    assert_eq!(says(cx).as_deref(), Some("Send"));
    now(None, cx);
    assert_eq!(says(cx), None);
}

/// Its words stand on one line while they have room, and break only once they are wider than a hint gets.
#[gpui_kit::test]
fn a_hint_is_as_wide_as_its_words(cx: &mut TestAppContext) {
    const SHORT: &str = "Resets Sunday, 02:00. Ahead of pace.";
    let (_, cx) = stage(cx, |_, _| {
        let hints = [("short", SHORT.to_owned()), ("long", SHORT.repeat(6))];
        let boxes = hints.map(|(name, says)| {
            let there = div().id(name).size(px(80.)).hint(says);
            measured(name, there)
        });
        div().flex().children(boxes).into_any_element()
    });
    let mut hints = Vec::new();
    for name in ["short", "long"] {
        rests_on(name, 700, cx);
        hints.push(hint(cx).expect(name).1.size);
        cx.simulate_mouse_move(point(px(880.), px(680.)), None, Modifiers::default());
        cx.run_until_parked();
    }
    let [short, long] = hints[..] else {
        unreachable!()
    };
    let line = short.height;
    assert!(line < px(40.), "it is one line: {short:?}");
    assert!(short.width > px(150.), "{short:?}");
    assert_eq!(long.width, px(360.));
    assert!(long.height > line * 2., "{long:?}");
}

/// A value a control changes, which the view shows.
struct Shared<T>(Rc<RefCell<T>>);

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Clone + 'static> Shared<T> {
    fn new(value: T) -> Self {
        Self(Rc::new(RefCell::new(value)))
    }

    fn get(&self) -> T {
        self.0.borrow().clone()
    }

    /// Takes the next value and has `view` draw it.
    fn set(&self, view: &Entity<Stage>, next: T, cx: &mut App) {
        *self.0.borrow_mut() = next;
        view.update(cx, |_, cx| cx.notify());
    }
}

#[gpui_kit::test]
fn what_a_dialog_covers_lets_go_of_the_pointer(cx: &mut TestAppContext) {
    let open = Shared::new(false);
    let shown = open.clone();
    let hovered = Shared::new(false);
    let seen = hovered.clone();
    let (_, cx) = stage(cx, move |window, cx| {
        let held = Held::new("under", None, true, window, cx);
        *seen.0.borrow_mut() = held.hovered();
        let under = div().id("under").touches(&held.touch).size(px(80.));
        let covered = shown
            .get()
            .then(|| kit::dialog("over", "Over").draw(window, cx));
        let page = kit::page(cx).put(under).children(covered);
        page.into_any_element()
    });
    cx.simulate_mouse_move(point(px(20.), px(20.)), None, Modifiers::default());
    settle(cx);
    assert!(hovered.get());
    // The pointer stays where it is while the dialog opens.
    open.0.replace(true);
    settle(cx);
    assert!(!hovered.get());
}

#[gpui_kit::test]
fn a_menu_acts_and_gives_focus_back(cx: &mut TestAppContext) {
    let said = Said::default();
    let tell = said.clone();
    let shown: Shared<Option<Entity<Menu>>> = Shared::new(None);
    let state = shown.clone();
    let (_, cx) = stage(cx, move |_, cx| {
        let view = cx.entity();
        let (opens, closes) = ((state.clone(), view.clone()), (state.clone(), view));
        let act = |name: &'static str| {
            let tell = tell.clone();
            move |_: &mut Window, _: &mut App| tell.borrow_mut().push(name.into())
        };
        let items = vec![
            Item::new("fork", "Fork", "git-fork", act("fork")).disabled(true),
            Item::new("pin", "Pin", "pin", act("pin")),
            Item::new("remove", "Delete", "trash", act("delete")),
        ];
        div()
            .child(button("more", "More").press(move |_, window, cx| {
                let menu = Menu::open(point(px(40.), px(60.)), window, cx);
                let menu = cx.new(|_| menu);
                opens.0.set(&opens.1, Some(menu), cx);
            }))
            .children(state.get().map(|open| {
                menu("menu", "Actions", &open, items, move |_, cx| {
                    closes.0.set(&closes.1, None, cx)
                })
            }))
            .into_any_element()
    });
    // The first item that can be used has the keyboard, and Escape closes the menu.
    keys("tab enter", cx);
    assert!(shown.get().is_some());
    keys("enter", cx);
    assert_eq!(*said.borrow(), ["pin"]);
    assert!(shown.get().is_none());
    // Focus is back on the button, which opens the menu again.
    keys("enter up enter", cx);
    assert_eq!(*said.borrow(), ["pin", "delete"]);
    keys("enter escape", cx);
    assert!(shown.get().is_none());
    click("more", cx);
    click("menu/pin", cx);
    assert_eq!(said.borrow().len(), 3);
    click("more", cx);
    cx.simulate_click(point(px(800.), px(600.)), Modifiers::default());
    settle(cx);
    assert!(shown.get().is_none(), "a press beside it closes it");
}

#[gpui_kit::test]
fn a_color_is_picked_typed_and_kept(cx: &mut TestAppContext) {
    let color = Shared::new("#c4e88c".to_string());
    let shown = color.clone();
    let (_, cx) = stage(cx, move |_, cx| {
        let (color, view) = (shown.clone(), cx.entity());
        let now = Rgb::parse(&shown.get()).unwrap();
        let picks = color_body("accent", "Accent", now, move |hex, _, cx| {
            color.set(&view, hex.to_string(), cx)
        });
        div().w(px(240.)).child(picks).into_any_element()
    });
    // The arrows change the saturation in the square.
    let before = color.get();
    keys("tab right", cx);
    assert_ne!(color.get(), before);
    click("accent/text", cx);
    choose_all(cx);
    cx.simulate_input("#fff");
    settle(cx);
    assert_ne!(
        color.get(),
        "#ffffff",
        "three digits may be the start of six"
    );
    keys("enter", cx);
    assert_eq!(color.get(), "#ffffff");
}

#[gpui_kit::test]
fn a_disabled_control_does_nothing(cx: &mut TestAppContext) {
    let said = Said::default();
    let tell = said.clone();
    let (_, cx) = stage(cx, move |_, _| {
        let tells = |name: &'static str| {
            let tell = tell.clone();
            move || tell.borrow_mut().push(name.into())
        };
        let (off, on) = (tells("off"), tells("on"));
        div()
            .child(
                button("off", "Off")
                    .disabled(true)
                    .press(move |_, _, _| off()),
            )
            .child(button("on", "On").press(move |_, _, _| on()))
            .into_any_element()
    });
    click("off", cx);
    assert!(said.borrow().is_empty());
    // The keyboard goes past it.
    keys("tab enter tab enter", cx);
    assert_eq!(*said.borrow(), ["on", "on"]);
}

/// A box 200 pixels high over 1,000 of content, with another of 100 over 300 at its top.
fn boxes(
    cx: &mut TestAppContext,
) -> (ScrollHandle, ScrollHandle, &mut gpui_kit::VisualTestContext) {
    crate::wheel::forget_movement();
    let (outer, inner) = (ScrollHandle::new(), ScrollHandle::new());
    let (whole, part) = (outer.clone(), inner.clone());
    let (_, cx) = stage(cx, move |_, _| {
        let within = scroll_box("inner")
            .track(&part)
            .h(px(100.))
            .child(div().h(px(300.)));
        let content = div().h(px(1000.)).child(within);
        scroll_box("outer")
            .track(&whole)
            .w(px(300.))
            .h(px(200.))
            .child(measured("content", content))
            .into_any_element()
    });
    (outer, inner, cx)
}

fn turn(notches: f32, y: f32, cx: &mut gpui_kit::VisualTestContext) {
    cx.simulate_event(gpui_kit::ScrollEvent {
        position: point(px(50.), px(y)),
        // Windows tells of three lines a notch, up for more than none.
        delta: gpui_kit::ScrollDelta::Lines(point(0., -3. * notches)),
        ..Default::default()
    });
}

#[gpui_kit::test]
fn the_wheel_glides_a_box_as_a_browser_does(cx: &mut TestAppContext) {
    let (outer, _, cx) = boxes(cx);
    let past = |handle: &ScrollHandle| -handle.offset().y.as_f32();
    // Beside more than fits stands a scrollbar, which takes its room from the content.
    let content = place("content", cx).unwrap();
    assert_eq!(content.size.width, px(290.));
    turn(1., 150., cx);
    assert_eq!(past(&outer), 0., "it moves with the next frames");
    settle(cx);
    assert!((past(&outer) - 100.).abs() < 0.1, "{}", past(&outer));
    // Two at once go on together, and no further than the end.
    turn(1., 150., cx);
    turn(1., 150., cx);
    settle(cx);
    assert!((past(&outer) - 300.).abs() < 0.1, "{}", past(&outer));
    turn(9., 150., cx);
    settle(cx);
    assert!((past(&outer) - 800.).abs() < 0.1, "{}", past(&outer));
}

/// Of what glides the display shows each frame, and of all else the newest at once (`Window::moves_on`).
#[gpui_kit::test]
fn a_box_is_in_motion_for_as_long_as_it_glides(cx: &mut TestAppContext) {
    let (outer, _, cx) = boxes(cx);
    let moves = |cx: &mut gpui_kit::VisualTestContext| {
        let frames = (0..40).map(|_| {
            cx.executor().advance_clock(Duration::from_millis(10));
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                (-outer.offset().y.as_f32(), window.is_in_motion())
            })
        });
        frames.collect::<Vec<_>>()
    };
    assert!(moves(cx).iter().all(|(past, moves)| *past == 0. && !moves));
    turn(1., 150., cx);
    let frames = moves(cx);
    let there = frames
        .iter()
        .position(|(past, _)| (past - 100.).abs() < 0.1);
    let there = there.expect("it gets there");
    assert!(
        frames[..there].iter().all(|(_, moves)| *moves),
        "{frames:?}"
    );
    assert!(!frames.last().unwrap().1, "{frames:?}");
}

#[gpui_kit::test]
fn a_box_within_another_keeps_a_movement_to_its_end(cx: &mut TestAppContext) {
    let (outer, inner, cx) = boxes(cx);
    let past = |handle: &ScrollHandle| (-handle.offset().y.as_f32()).round();
    turn(3., 50., cx);
    cx.executor().advance_clock(Duration::from_millis(100));
    turn(3., 50., cx);
    settle(cx);
    assert_eq!((past(&inner), past(&outer)), (200., 0.));
    // The next movement, which it can do nothing with, is the outer one's.
    turn(1., 50., cx);
    settle(cx);
    assert_eq!((past(&inner), past(&outer)), (200., 100.));
}

/// Half a second, a frame every ten milliseconds.
fn half_a_second(cx: &mut gpui_kit::VisualTestContext) {
    for _ in 0..50 {
        cx.executor().advance_clock(Duration::from_millis(10));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
fn the_middle_button_scrolls_by_how_far_the_pointer_goes(cx: &mut TestAppContext) {
    let (outer, _, cx) = boxes(cx);
    let past = |handle: &ScrollHandle| -handle.offset().y.as_f32();
    let (at, none) = (|y: f32| point(px(50.), px(y)), Modifiers::default());
    let middle = gpui_kit::MouseButton::Middle;
    cx.simulate_mouse_down(at(150.), middle, none);
    cx.simulate_mouse_up(at(150.), middle, none);
    let mark = place("panning", cx).expect("the mark").center();
    assert_eq!(mark, at(150.));
    // Close to the mark it rests,
    cx.simulate_mouse_move(at(165.), None, none);
    half_a_second(cx);
    assert_eq!(past(&outer), 0.);
    // and a hundred pixels from it goes a thousand in a second.
    cx.simulate_mouse_move(at(250.), None, none);
    half_a_second(cx);
    let down = past(&outer);
    assert!((down - 502.4).abs() < 1., "{down}");
    cx.simulate_mouse_move(at(100.), None, none);
    half_a_second(cx);
    let back = down - past(&outer);
    assert!((back - 109.3).abs() < 1., "{back}");
    // A key ends it.
    keys("escape", cx);
    assert!(place("panning", cx).is_none());
    let rests = past(&outer);
    half_a_second(cx);
    assert_eq!(past(&outer), rests);
}

#[gpui_kit::test]
fn the_middle_button_held_on_the_way_stops_as_it_is_let_go(cx: &mut TestAppContext) {
    let (outer, inner, cx) = boxes(cx);
    let past = |handle: &ScrollHandle| -handle.offset().y.as_f32();
    let (at, none) = (|y: f32| point(px(50.), px(y)), Modifiers::default());
    let middle = gpui_kit::MouseButton::Middle;
    // Over a box within another, it is the inner one's.
    cx.simulate_mouse_down(at(50.), middle, none);
    cx.simulate_mouse_move(at(90.), middle, none);
    half_a_second(cx);
    assert!(past(&inner) > 50. && past(&outer) == 0.);
    cx.simulate_mouse_up(at(90.), middle, none);
    assert!(place("panning", cx).is_none());
}

#[gpui_kit::test]
fn a_press_or_the_wheel_ends_the_middle_buttons_scrolling(cx: &mut TestAppContext) {
    let said = Said::default();
    let tell = said.clone();
    let (_, cx) = stage(cx, move |_, _| {
        let tell = tell.clone();
        let button =
            button("on", "On").press(move |_, _, _| tell.borrow_mut().push("pressed".into()));
        let code = div().flex_none().w(px(900.)).h(px(20.));
        let content = div()
            .h(px(1000.))
            .child(button)
            .child(scroll_box("code").sideways().child(measured("code", code)));
        scroll_box("outer")
            .w(px(300.))
            .h(px(200.))
            .child(content)
            .into_any_element()
    });
    let none = Modifiers::default();
    let begin = |cx: &mut gpui_kit::VisualTestContext| {
        let at = place("outer", cx).map_or(point(px(50.), px(150.)), |own| own.center());
        cx.simulate_mouse_down(at, gpui_kit::MouseButton::Middle, none);
        cx.simulate_mouse_up(at, gpui_kit::MouseButton::Middle, none);
        assert!(place("panning", cx).is_some());
    };
    begin(cx);
    // What is pressed is not.
    let on = place("on", cx).unwrap().center();
    cx.simulate_click(on, none);
    assert!(place("panning", cx).is_none() && said.borrow().is_empty());
    cx.simulate_click(on, none);
    assert_eq!(*said.borrow(), ["pressed"]);
    begin(cx);
    turn(1., 150., cx);
    assert!(place("panning", cx).is_none());
    // Over code that scrolls sideways it goes both ways: that one across, and what holds it down.
    let code = place("code", cx).unwrap().origin + point(px(20.), px(10.));
    cx.simulate_mouse_down(code, gpui_kit::MouseButton::Middle, none);
    cx.simulate_mouse_move(
        code + point(px(60.), px(60.)),
        gpui_kit::MouseButton::Middle,
        none,
    );
    half_a_second(cx);
    let moved = place("code", cx).unwrap().origin + point(px(20.), px(10.)) - code;
    assert!(moved.x < px(-100.) && moved.y < px(-100.), "{moved:?}");
}

#[gpui_kit::test]
fn a_scrollbar_is_dragged_paged_and_stepped(cx: &mut TestAppContext) {
    let (outer, _, cx) = boxes(cx);
    let past = |handle: &ScrollHandle| (-handle.offset().y.as_f32()).round();
    let on_bar = |y: f32| point(px(295.), px(y));
    // The arrow at its end, then beside the thumb: a page less an eighth.
    cx.simulate_click(on_bar(195.), Modifiers::default());
    settle(cx);
    assert_eq!(past(&outer), 40.);
    cx.simulate_click(on_bar(150.), Modifiers::default());
    settle(cx);
    assert_eq!(past(&outer), 40. + 175.);
    // The thumb, a fifth of the 176 pixels between the arrows, follows the pointer.
    let grip = 12. + (176. - 35.2) * 215. / 800. + 10.;
    cx.simulate_mouse_down(
        on_bar(grip),
        gpui_kit::MouseButton::Left,
        Modifiers::default(),
    );
    let down = point(px(600.), px(grip + 70.4));
    cx.simulate_mouse_move(down, gpui_kit::MouseButton::Left, Modifiers::default());
    settle(cx);
    assert_eq!(past(&outer), 215. + 400.);
    cx.simulate_mouse_up(down, gpui_kit::MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(on_bar(30.), None, Modifiers::default());
    settle(cx);
    assert_eq!(past(&outer), 615., "let go, it stays");
}

/// Beside the thumb it goes on by a page for as long as the button is down, until the thumb is under the pointer.
#[gpui_kit::test]
fn a_press_that_is_held_pages_to_the_pointer(cx: &mut TestAppContext) {
    let (outer, _, cx) = boxes(cx);
    let past = |handle: &ScrollHandle| (-handle.offset().y.as_f32()).round();
    let at = point(px(295.), px(110.));
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_mouse_down(at, gpui_kit::MouseButton::Left, Modifiers::default());
    for _ in 0..4 {
        half_a_second(cx);
    }
    // Between the arrows the thumb takes 35 of 176 pixels, and goes 141 as the content goes 800.
    let begins = 12. + past(&outer) * 140.8 / 800.;
    assert!((begins..begins + 35.2).contains(&110.), "it is at {begins}");
    assert_eq!(past(&outer), 525., "three pages");
    cx.simulate_mouse_up(at, gpui_kit::MouseButton::Left, Modifiers::default());
}

/// Its bar may go on meanwhile, as that of a box in a chat that still glides does.
#[gpui_kit::test]
fn a_press_that_is_held_pages_to_the_pointer_wherever_its_bar_goes(cx: &mut TestAppContext) {
    let (handle, above) = (ScrollHandle::new(), Shared::new(100.));
    let (own, top) = (handle.clone(), above.clone());
    let (view, cx) = stage(cx, move |_, _| {
        let own = scroll_box("goes on").track(&own).w(px(300.)).h(px(200.));
        let own = own.child(div().h(px(1000.)));
        div().pt(px(top.get())).child(own).into_any_element()
    });
    let at = point(px(295.), px(210.));
    let left = gpui_kit::MouseButton::Left;
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_mouse_down(at, left, Modifiers::default());
    cx.update(|_, cx| above.set(&view, 45., cx));
    for _ in 0..4 {
        half_a_second(cx);
    }
    let past = -handle.offset().y.as_f32();
    let begins = 45. + 12. + past * 140.8 / 800.;
    assert!((begins..begins + 35.2).contains(&210.), "it is at {begins}");
    cx.simulate_mouse_up(at, left, Modifiers::default());
}

#[gpui_kit::test]
fn keys_scroll_the_box_the_reader_pressed_in(cx: &mut TestAppContext) {
    let (outer, _, cx) = boxes(cx);
    let past = |handle: &ScrollHandle| (-handle.offset().y.as_f32()).round();
    cx.simulate_click(point(px(50.), px(150.)), Modifiers::default());
    settle(cx);
    keys("pagedown", cx);
    assert_eq!(past(&outer), 175.);
    keys("down", cx);
    assert_eq!(past(&outer), 215.);
    keys("end", cx);
    assert_eq!(past(&outer), 800.);
    keys("home", cx);
    assert_eq!(past(&outer), 0.);
}

/// Somebody who hears the window goes through its controls by what they are, wherever they lie.
#[gpui_kit::test]
fn assistive_technology_presses_a_control_out_of_sight(cx: &mut TestAppContext) {
    let said = Said::default();
    let tell = said.clone();
    let (_, cx) = stage(cx, move |_, _| {
        let tells = |name: &'static str| {
            let tell = tell.clone();
            let press = move || tell.borrow_mut().push(name.into());
            button(name, name).press(move |_, _, _| press())
        };
        let content = div()
            .h(px(1000.))
            .child(tells("Near"))
            .child(div().h(px(600.)))
            .child(tells("Far"));
        let beneath = tells("Beneath");
        div()
            .child(scroll_box("box").w(px(300.)).h(px(200.)).child(content))
            .child(beneath)
            .into_any_element()
    });
    cx.simulate_accessibility_activation();
    settle(cx);
    for name in ["Far", "Near"] {
        let tree = cx
            .update(|window, _| window.debug_a11y_tree_json())
            .unwrap();
        let tree: serde_json::Value = serde_json::from_str(&tree).unwrap();
        let mut nodes = tree["nodes"].as_object().unwrap().values();
        let node = nodes.find(|node| node["aria"]["label"] == name).unwrap();
        let id = node["accesskit_id"].as_str().unwrap().parse().unwrap();
        cx.simulate_accessibility_action(accesskit::NodeId(id), accesskit::Action::Click);
        settle(cx);
    }
    assert_eq!(*said.borrow(), ["Far", "Near"]);
}

#[gpui_kit::test]
fn tab_comes_to_a_box_so_that_its_keys_scroll_it(cx: &mut TestAppContext) {
    let handle = ScrollHandle::new();
    let whole = handle.clone();
    let said = Said::default();
    let tell = said.clone();
    let (_, cx) = stage(cx, move |_, _| {
        let tell = tell.clone();
        let within = button("within", "Within")
            .press(move |_, _, _| tell.borrow_mut().push("within".into()));
        let output = scroll_box("output")
            .track(&whole)
            .stop(Role::Region, "Output text", Some("All of it".into()))
            .w(px(300.))
            .h(px(200.))
            .child(div().h(px(1000.)).child(within));
        div()
            .child(button("before", "Before"))
            .child(output)
            .into_any_element()
    });
    let past = || (-handle.offset().y.as_f32()).round();
    keys("tab tab", cx);
    assert_eq!(focused(cx).as_deref(), Some("output"));
    let read = reads(cx);
    let says = "Region Output text All of it";
    assert!(read.iter().any(|line| line == says), "{read:?}");
    // Space goes on by a page there, and presses the button within it.
    keys("space", cx);
    assert_eq!(past(), 175.);
    keys("shift-space", cx);
    assert_eq!(past(), 0.);
    keys("tab space", cx);
    assert_eq!(*said.borrow(), ["within"]);
    assert_eq!(past(), 0.);
}

#[gpui_kit::test]
fn what_has_the_keyboard_within_a_box_keeps_its_keys(cx: &mut TestAppContext) {
    let said = Said::default();
    let tell = said.clone();
    let handle = ScrollHandle::new();
    let whole = handle.clone();
    let mut state = None;
    let (_, cx) = stage(cx, move |window, cx| {
        let tell = tell.clone();
        let state = state.get_or_insert_with(|| cx.new(|cx| InputState::new(window, cx)));
        let go = button("go", "Go").press(move |_, _, _| {
            tell.borrow_mut().push("go".into());
        });
        let content = div()
            .h(px(1000.))
            .child(field("name", "Name", state))
            .child(go);
        scroll_box("box")
            .track(&whole)
            .w(px(300.))
            .h(px(200.))
            .child(content)
            .into_any_element()
    });
    let past = || (-handle.offset().y.as_f32()).round();
    click("name", cx);
    keys("space end", cx);
    assert_eq!(past(), 0., "they are the field's");
    // Space presses the button that has the keyboard, and the others scroll.
    keys("tab space", cx);
    assert_eq!(*said.borrow(), ["go"]);
    assert_eq!(past(), 0.);
    keys("pagedown", cx);
    assert_eq!(past(), 175.);
}

/// A view kept as it was drawn while others beside it change goes on being told to assistive
/// technology, in its place, and still answers it.
#[gpui_kit::test]
fn a_kept_view_is_still_told(cx: &mut TestAppContext) {
    struct Kept(Rc<std::cell::Cell<usize>>);
    impl Render for Kept {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.0.set(self.0.get() + 1);
            button("kept", "Kept")
        }
    }
    let (drawn, count) = (
        Rc::new(std::cell::Cell::new(0)),
        Rc::new(std::cell::Cell::new(0)),
    );
    let (draws, counts) = (drawn.clone(), count.clone());
    let mut kept = None;
    let (view, cx) = stage(cx, move |_, cx| {
        let kept: &mut Entity<Kept> = kept.get_or_insert_with(|| cx.new(|_| Kept(draws.clone())));
        let size = gpui_kit::StyleRefinement::default().w(px(100.)).h(px(40.));
        div()
            .flex()
            .child(button("before", format!("Before {}", counts.get())))
            .child(AnyView::from(kept.clone()).cached(size))
            .child(button("after", "After"))
            .into_any_element()
    });
    let names = |lines: Vec<String>| -> Vec<String> {
        let lines = lines.iter().filter_map(|line| line.split_once(' '));
        lines.map(|(_, name)| name.to_owned()).collect()
    };
    assert_eq!(names(reads(cx)), ["Before 0", "Kept", "After"]);
    let before = drawn.get();
    for step in 1..4 {
        count.set(step);
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert_eq!(
            names(told(cx)),
            [&format!("Before {step}"), "Kept", "After"]
        );
    }
    assert_eq!(drawn.get(), before, "it was not drawn again");
}

/// Layout keeps lengths in fractions of a pixel, so the box of some words can come back a hair
/// narrower than they are.
#[gpui_kit::test]
fn words_with_room_keep_to_one_line_at_any_size(cx: &mut TestAppContext) {
    let size = Rc::new(std::cell::Cell::new(10.));
    let shown = size.clone();
    let (_, cx) = stage(cx, move |_, _| {
        let size = px(shown.get());
        let words = div().child("Its reply ended: kept for its next reply, 5 min left");
        let row = div().flex().w(px(2000.)).text_size(size).leading(2.);
        row.child(measured("words", words)).into_any_element()
    });
    for zoom in [1.1, 1.25] {
        cx.update(|window, cx| window.set_content_zoom(zoom, cx));
        for step in 0..60 {
            size.set(10. + step as f32 * 0.13);
            let high = place("words", cx).unwrap().size.height;
            let lines = high.as_f32() / (size.get() * 2.);
            assert!(lines < 1.1, "{lines} lines at {} times {zoom}", size.get());
        }
    }
}

/// A part that is kept stays as it was drawn while others change, and is drawn again as something
/// does that it reads, that it is told of, or that has it lie otherwise.
#[gpui_kit::test]
fn a_kept_part_is_drawn_again_only_as_what_it_shows_changes(cx: &mut TestAppContext) {
    let (drawn, told, wide) = (count(), count(), Rc::new(std::cell::Cell::new(100.)));
    let (draws, tells, lies) = (drawn.clone(), told.clone(), wide.clone());
    let read = Rc::new(RefCell::new(None));
    let reads = read.clone();
    let (view, cx) = stage(cx, move |window, cx| {
        let known: Entity<usize> = reads
            .borrow_mut()
            .get_or_insert_with(|| cx.new(|_| 0))
            .clone();
        let draws = draws.clone();
        let part = kept(
            "part",
            "part",
            px(lies.get()),
            tells.get(),
            move |_, cx| {
                draws.set(draws.get() + 1);
                // As high as what it reads has it.
                let high = 10. + *known.read(cx) as f32;
                measured("part", div().h(px(high))).into_any_element()
            },
            window,
            cx,
        );
        let below = measured("below", div().h(px(10.)));
        div()
            .flex()
            .flex_col()
            .child(part)
            .child(below)
            .into_any_element()
    });
    let is_drawn = |change: &dyn Fn(&mut VisualTestContext), cx: &mut VisualTestContext| {
        cx.run_until_parked();
        let before = drawn.get();
        change(cx);
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        drawn.get() > before
    };
    let below =
        |cx: &mut VisualTestContext| cx.update(|_, cx| cx.global::<Measures>().0["below"].top());
    for _ in 0..3 {
        assert!(!is_drawn(&|_| (), cx), "something else changed");
    }
    assert_eq!(below(cx), px(10.));
    let known = read.borrow().clone().unwrap();
    let grows = |cx: &mut VisualTestContext| {
        known.update(cx, |known, cx| {
            *known += 5;
            cx.notify();
        });
    };
    assert!(is_drawn(&grows, cx), "what it reads changed");
    assert_eq!(below(cx), px(15.), "what stands below it goes by it");
    assert!(is_drawn(&|_| told.set(1), cx), "it was told of a change");
    assert!(is_drawn(&|_| wide.set(90.), cx), "it has less room");
    assert!(!is_drawn(&|_| (), cx));
}

/// What stands in a kept part goes on where it was: what it remembers, one kept within it, and what
/// the pointer does there after many frames that drew neither.
#[gpui_kit::test]
fn what_is_in_a_kept_part_goes_on_where_it_was(cx: &mut TestAppContext) {
    let (outer, inner, above) = (count(), count(), count());
    let (outers, inners, puts) = (outer.clone(), inner.clone(), above.clone());
    let told = Rc::new(RefCell::new(None));
    let known = told.clone();
    let (view, cx) = stage(cx, move |window, cx| {
        let (outers, inners) = (outers.clone(), inners.clone());
        let told: Entity<usize> = known
            .borrow_mut()
            .get_or_insert_with(|| cx.new(|_| 0))
            .clone();
        let part = kept(
            "outer",
            "outer",
            px(200.),
            (),
            move |window, cx| {
                outers.set(outers.get() + 1);
                let _ = told.read(cx);
                let presses = window.use_keyed_state("presses", cx, |_, _| 0);
                let (known, inners) = (*presses.read(cx), inners.clone());
                let within = kept(
                    "inner",
                    "inner",
                    px(200.),
                    (),
                    move |_, _| {
                        inners.set(inners.get() + 1);
                        button("within", "Within").into_any_element()
                    },
                    window,
                    cx,
                );
                let press = button("press", format!("Pressed {known}"));
                let press = press.press(move |_, _, cx| {
                    presses.update(cx, |presses, cx| {
                        *presses += 1;
                        cx.notify();
                    });
                });
                let press = measured("press", press);
                div().child(press).child(within).into_any_element()
            },
            window,
            cx,
        );
        let above = div().h(px(puts.get() as f32));
        div().child(above).child(part).into_any_element()
    });
    let frames = |cx: &mut VisualTestContext| {
        for _ in 0..4 {
            view.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
        }
    };
    for times in 1..4 {
        click("press", cx);
        frames(cx);
        assert!(reads(cx).contains(&format!("Button Pressed {times}")));
    }
    // The one within is not drawn for what changes around it, not even after frames in which both
    // stayed as they were.
    frames(cx);
    let (outers, inners) = (outer.get(), inner.get());
    let told = told.borrow().clone().unwrap();
    for _ in 0..5 {
        told.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }
    assert_eq!((outer.get() - outers, inner.get() - inners), (5, 0));
    // Everything moves down, and is still found where it is.
    above.set(30);
    frames(cx);
    click("press", cx);
    assert!(reads(cx).contains(&"Button Pressed 4".to_owned()));
}

fn count() -> Rc<std::cell::Cell<usize>> {
    Rc::default()
}

/// By Tab, or as assistive technology gives it the keyboard: what is out of sight comes into view, by
/// no more than it takes, and stays where its reader scrolls it then.
#[gpui_kit::test]
fn what_takes_the_keyboard_comes_into_view(cx: &mut TestAppContext) {
    let focuses: Vec<_> = cx.update(|cx| (0..20).map(|_| cx.focus_handle()).collect());
    let drawn = focuses.clone();
    let (_, cx) = stage(cx, move |window, cx| {
        let rows = drawn.iter().enumerate().map(|(at, focus)| {
            let held = Held::new(("row", at), Some(focus), true, window, cx);
            let row = div().id(held.id.clone()).track_focus(&held.focus);
            let row = measured(format!("row {at}"), row.w_full().h(px(40.)));
            ringed(row, &held, px(0.))
        });
        let rows: Vec<_> = rows.collect();
        let shown = scroll_box("rows").w(px(200.)).h(px(100.)).children(rows);
        measured("box", shown).into_any_element()
    });
    let lies = |at: usize, cx: &mut VisualTestContext| {
        let (row, shown) = (place(&format!("row {at}"), cx), place("box", cx));
        let (row, shown) = (row.unwrap(), shown.unwrap());
        (row.top() - shown.top(), shown.bottom() - row.bottom())
    };
    let gives = |at: usize, cx: &mut VisualTestContext| {
        cx.update(|window, cx| focuses[at].focus(window, cx));
        settle(cx);
    };
    // The pointer finds what it presses where it is.
    gives(12, cx);
    assert!(lies(12, cx).1 < px(0.));
    keys("tab", cx);
    gives(12, cx);
    assert_eq!(lies(12, cx).1, px(0.), "at the end of the box");
    gives(4, cx);
    assert_eq!(lies(4, cx).0, px(0.), "at its beginning");
    wheel("box", 200., cx);
    assert!(lies(4, cx).0 < px(0.), "its reader scrolled past it");
}

/// As in a browser, a press of the other button on a field opens its menu, which works on what is
/// chosen in it and gives it the keyboard back.
#[gpui_kit::test]
fn a_field_has_the_menu_a_browser_gives_it(cx: &mut TestAppContext) {
    let state = Rc::new(RefCell::new(None));
    let kept = state.clone();
    let (_, cx) = stage(cx, move |window, cx| {
        let state = kept.borrow_mut().take();
        let state = state.unwrap_or_else(|| {
            cx.new(|cx| InputState::new(window, cx).default_value("Look at it."))
        });
        *kept.borrow_mut() = Some(state.clone());
        field("name", "Name", &state).into_any_element()
    });
    let reads_of = |cx: &mut VisualTestContext| {
        let state = state.borrow().clone().unwrap();
        cx.read(|cx| state.read(cx).value().to_string())
    };
    let asks = |cx: &mut VisualTestContext| {
        let field = place("name", cx).unwrap();
        let at = point(field.left() + px(16.), field.center().y);
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        settle(cx);
        let mut lines = reads(cx);
        lines.retain(|line| line.starts_with("MenuItem"));
        lines
    };
    let all = [
        "MenuItem Cut",
        "MenuItem Copy",
        "MenuItem Paste",
        "MenuItem Select all",
    ];
    assert_eq!(asks(cx), all);
    // Nothing is chosen yet, so that the keyboard begins past Cut and Copy.
    keys("down enter", cx);
    assert!(place("field-menu", cx).is_none());
    asks(cx);
    keys("enter", cx);
    assert_eq!(reads_of(cx), "", "it was cut whole");
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("Look at it."));
    asks(cx);
    keys("enter", cx);
    assert_eq!(reads_of(cx), "Look at it.");
    keys("x", cx);
    assert_eq!(reads_of(cx), "Look at it.x", "the keyboard is in the field");
}
