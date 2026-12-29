//! What has the pointer: an element as long as that is on anything in it, the bar of a box, which may show with
//! the pointer alone, and an edge that is dragged.
use super::*;
use crate::testing::thumbs;
use gpui_kit::{MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Point, ScrollHandle};
use std::cell::Cell;

const NONE: Modifiers = Modifiers {
    control: false,
    alt: false,
    shift: false,
    platform: false,
    function: false,
};

/// Where there is nothing.
fn away() -> Point<Pixels> {
    point(px(800.), px(600.))
}

fn moves(at: Point<Pixels>, held: bool) -> PlatformInput {
    PlatformInput::MouseMove(MouseMoveEvent {
        position: at,
        modifiers: NONE,
        pressed_button: held.then_some(MouseButton::Left),
    })
}

/// The left button goes down, for the `count`th time within that of a double click.
fn presses(at: Point<Pixels>, count: usize) -> PlatformInput {
    PlatformInput::MouseDown(MouseDownEvent {
        position: at,
        modifiers: NONE,
        button: MouseButton::Left,
        click_count: count,
        first_mouse: false,
    })
}

fn lets_go(at: Point<Pixels>, count: usize) -> PlatformInput {
    PlatformInput::MouseUp(MouseUpEvent {
        position: at,
        modifiers: NONE,
        button: MouseButton::Left,
        click_count: count,
    })
}

/// The pointer does all of it before the window is drawn again.
fn does<const COUNT: usize>(all: [PlatformInput; COUNT], cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        for event in all {
            window.dispatch_event(event, cx);
        }
    });
    settle(cx);
}

/// A box of 300 by 60 over a line as long as `line` says, whose bar comes with the pointer, in what `around`
/// makes of it.
fn wide(
    line: Rc<Cell<f32>>,
    around: fn(El) -> El,
    cx: &mut TestAppContext,
) -> (ScrollHandle, &mut VisualTestContext) {
    let handle = ScrollHandle::new();
    let own = handle.clone();
    let (_, cx) = window(
        move |_, window, cx| {
            let line = el("div").style(format!("width:{}px;height:60px", line.get()));
            let lines = el("div").style("width:300px;overflow:auto hidden");
            let lines = sideways_by("wide", &own, lines.key("wide").child(line), window, cx);
            vec![around(lines).into()]
        },
        cx,
    );
    (handle, cx)
}

fn past(handle: &ScrollHandle) -> f32 {
    (-handle.offset().x.as_f32()).round()
}

/// A bar that comes with the pointer is there for the pointer: until 2026-12-27 it went as the pointer came
/// onto it, since what is under a scrollbar has the pointer no more, its own box among that.
#[gpui_kit::test]
fn a_bar_that_comes_with_the_pointer_is_there_to_be_taken(cx: &mut TestAppContext) {
    let (handle, cx) = wide(Rc::new(Cell::new(900.)), |own| own, cx);
    let own = place("wide", cx).unwrap();
    // Nothing else has the window drawn again.
    for (to, count) in [(away(), 0), (own.center(), 1), (away(), 0)] {
        cx.simulate_mouse_move(to, None, NONE);
        cx.run_until_parked();
        assert_eq!(thumbs(cx).len(), count, "with the pointer at {to:?}");
    }
    does([moves(own.center(), false)], cx);
    let [(rests, false)] = thumbs(cx)[..] else {
        panic!("it has no bar: {:?}", thumbs(cx));
    };
    let shows = own.bottom() - px(12.)..own.bottom();
    assert!(shows.contains(&rests.center().y), "{rests:?} in {own:?}");
    // The pointer comes onto it from its box, or from beside that.
    for from in [own.center(), away()] {
        does([moves(from, false)], cx);
        does([moves(rests.center(), false)], cx);
        let [(on, true)] = thumbs(cx)[..] else {
            panic!("the pointer is not on it from {from:?}: {:?}", thumbs(cx));
        };
        assert!(on.size.height > rests.size.height);
    }
    // It goes along with the pointer, wherever that is by then.
    does([presses(rests.center(), 1)], cx);
    let half = (own.size.width - px(4.) - rests.size.width) * 0.5;
    for down in [px(0.), px(200.)] {
        does([moves(rests.center() + point(half, down), true)], cx);
        assert_eq!(past(&handle), 300., "{down} below");
        assert!(matches!(thumbs(cx)[..], [(_, true)]), "{down} below");
    }
    let below = rests.center() + point(half, px(200.));
    does([lets_go(below, 1)], cx);
    assert_eq!(thumbs(cx), []);
    does([moves(rests.center(), false)], cx);
    assert_eq!(past(&handle), 300., "let go, it stays");
    // Let go of in its box, it is as it is whenever the pointer is there, without another move of that.
    let on = rests.center() + point(half, px(0.));
    does([moves(on, false)], cx);
    does([presses(on, 1)], cx);
    let within = point(on.x, own.top() + px(10.));
    does([moves(within, true)], cx);
    assert!(matches!(thumbs(cx)[..], [(_, true)]));
    does([lets_go(within, 1)], cx);
    assert!(matches!(thumbs(cx)[..], [(_, false)]), "{:?}", thumbs(cx));
}

/// Beside a thumb that lies alone over its box there is no bar to press: what comes near it takes it, and the box
/// goes nowhere by itself.
#[gpui_kit::test]
fn a_press_right_beside_a_thumb_takes_it(cx: &mut TestAppContext) {
    let (handle, cx) = wide(Rc::new(Cell::new(900.)), |own| own, cx);
    let own = place("wide", cx).unwrap();
    does([moves(own.center(), false)], cx);
    let [(rests, _)] = thumbs(cx)[..] else {
        panic!("it has no bar");
    };
    let beside = point(rests.right() + px(1.), rests.center().y);
    does([moves(beside, false), presses(beside, 1)], cx);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(3));
    settle(cx);
    assert_eq!(past(&handle), 0.);
    // Another button that comes up meanwhile is none of its own.
    let by = point(px(50.), px(0.));
    let other = MouseUpEvent {
        position: beside,
        modifiers: NONE,
        button: MouseButton::Right,
        click_count: 1,
    };
    does(
        [PlatformInput::MouseUp(other), moves(beside + by, true)],
        cx,
    );
    assert!(past(&handle) > 100., "{}", past(&handle));
    assert!(matches!(thumbs(cx)[..], [(_, true)]));
    // However far it went before the next frame, it is under the pointer then, and says so.
    does([lets_go(beside + by, 1)], cx);
    let on = beside + by - point(px(20.), px(0.));
    let far = on + point(px(110.), px(0.));
    does([moves(on, false)], cx);
    does([presses(on, 1), moves(far, true), lets_go(far, 1)], cx);
    assert!(matches!(thumbs(cx)[..], [(_, true)]), "{:?}", thumbs(cx));
}

/// Once a key was pressed nothing shows with the pointer until that moves, and a press where it stands is of what
/// lies there.
#[gpui_kit::test]
fn a_press_where_no_bar_shows_is_none_of_a_bar(cx: &mut TestAppContext) {
    let (handle, cx) = wide(Rc::new(Cell::new(900.)), |own| own, cx);
    let own = place("wide", cx).unwrap();
    let on = point(own.left() + px(20.), own.bottom() - px(4.));
    does([moves(on, false)], cx);
    assert!(matches!(thumbs(cx)[..], [(_, true)]));
    keys("escape", cx);
    assert_eq!(thumbs(cx), []);
    let to = on + point(px(80.), px(0.));
    does([presses(on, 1), moves(to, true), lets_go(to, 1)], cx);
    assert_eq!(past(&handle), 0.);
    does([moves(on, false)], cx);
    does([presses(on, 1), moves(to, true), lets_go(to, 1)], cx);
    assert!(past(&handle) > 100., "{}", past(&handle));
}

/// What is wider than its box may fit while its bar is held, as the lines of a command that runs do once shorter
/// ones have their place.
#[gpui_kit::test]
fn a_bar_that_is_gone_is_held_no_longer(cx: &mut TestAppContext) {
    let line = Rc::new(Cell::new(900.));
    let (handle, cx) = wide(line.clone(), |own| own, cx);
    let own = place("wide", cx).unwrap();
    let on = point(own.left() + px(20.), own.bottom() - px(4.));
    does([moves(on, false)], cx);
    does([presses(on, 1)], cx);
    assert!(matches!(thumbs(cx)[..], [(_, true)]));
    line.set(200.);
    settle(cx);
    assert_eq!(thumbs(cx), []);
    does([lets_go(on, 1)], cx);
    line.set(900.);
    settle(cx);
    // It is there again, and shows with the pointer alone.
    does([presses(away(), 1)], cx);
    assert_eq!(thumbs(cx), []);
    does([moves(away() + point(px(80.), px(0.)), true)], cx);
    assert_eq!((past(&handle), thumbs(cx).len()), (0., 0));
}

/// As in a page: the pointer is on an element as long as it is on anything in that, be it a scrollbar or
/// another that keeps the pointer from all that lies beneath it.
#[gpui_kit::test]
fn the_pointer_on_what_is_in_an_element_is_on_that_too(cx: &mut TestAppContext) {
    let signs = |cx: &mut VisualTestContext| {
        cx.update(|window, _| window.rendered_scene().monochrome_sprites.len())
    };
    let with_copy = |lines: El| {
        let copy = ib("copy", "Copy").class("in-copy").key("copy");
        let whole = el("div.printed-box").key("whole").style("width:300px");
        whole.child(lines).child(copy)
    };
    let (_, cx) = wide(Rc::new(Cell::new(900.)), with_copy, cx);
    let whole = place("whole", cx).unwrap();
    does([moves(away(), false)], cx);
    assert_eq!(signs(cx), 0, "Copy shows without the pointer");
    does([moves(whole.center(), false)], cx);
    assert_eq!(signs(cx), 1, "Copy does not come with the pointer");
    let [(bar, _)] = thumbs(cx)[..] else {
        panic!("it has no bar");
    };
    does([moves(bar.center(), false)], cx);
    assert_eq!(signs(cx), 1, "Copy goes as the pointer is on the bar");
}

/// As in a page: what answers no pointer leaves it to what lies beneath, for as long as it does, and is on it no more. The
/// keyboard reaches it all the same.
#[gpui_kit::test]
fn what_answers_no_pointer_leaves_it_to_what_lies_beneath(cx: &mut TestAppContext) {
    let (pressed, passed) = (Rc::new(Cell::new("")), Rc::new(Cell::new(false)));
    let (own, is_passed) = (pressed.clone(), passed.clone());
    let (_, cx) = window(
        move |_, _, _| {
            let both = ["beneath", "over"].map(|name| {
                let pressed = own.clone();
                let events = if name == "over" && is_passed.get() {
                    "none"
                } else {
                    "auto"
                };
                let lies = "position:absolute;left:10px;top:10px;width:90px;height:30px";
                let line = el("button.line").key(name).child(name);
                let line = line.style(format!("{lies};pointer-events:{events}"));
                line.press(move |_, _, _| pressed.set(name))
            });
            both.map(Child::from).into()
        },
        cx,
    );
    let on = place("over", cx).unwrap().center();
    let lit =
        |cx: &mut VisualTestContext| cx.update(|window, _| window.rendered_scene().quads.len());
    does([moves(away(), false)], cx);
    let none = lit(cx);
    for (is_passed, wants) in [(false, "over"), (true, "beneath"), (false, "over")] {
        // The pointer rests on both as that changes.
        does([moves(on, false)], cx);
        passed.set(is_passed);
        settle(cx);
        does([presses(on, 1), lets_go(on, 1)], cx);
        assert_eq!(pressed.take(), wants);
        does([moves(away(), false)], cx);
        assert_eq!(lit(cx), none, "{is_passed}");
    }
    passed.set(true);
    settle(cx);
    let mut by_keys = [0, 1].map(|_| {
        crate::testing::keys("tab enter", cx);
        pressed.take()
    });
    by_keys.sort_unstable();
    assert_eq!(by_keys, ["beneath", "over"]);
}

/// The same of what lies in an element and stops every press, or all but the wheel.
#[gpui_kit::test]
fn what_stops_the_pointer_leaves_it_to_what_it_stands_in(cx: &mut TestAppContext) {
    let (_, cx) = window(
        |_, _, _| {
            let small = |key: &'static str| el("i").key(key).style("width:20px;height:20px");
            let line = |own: El| el("button.line").style("width:200px").child(own);
            [
                line(small("lets")).key("one"),
                line(small("stops").occlude()).key("two"),
                line(small("lets scroll").block_mouse_except_scroll()).key("three"),
            ]
            .map(Child::from)
            .into()
        },
        cx,
    );
    for (line, within) in [("one", "lets"), ("two", "stops"), ("three", "lets scroll")] {
        does([moves(away(), false)], cx);
        let without = drawn(cx);
        let own = place(line, cx).unwrap();
        let beside = point(own.right() - px(4.), own.center().y);
        does([moves(beside, false)], cx);
        let beside = drawn(cx);
        assert_ne!(beside, without, "nothing shows that it is on {line}");
        let at = place(within, cx).unwrap().center();
        does([moves(at, false)], cx);
        assert_eq!(drawn(cx), beside, "{within}");
    }
}

/// A box as wide as the side panel is made, which begins 400 wide, with the edge at its right.
fn edged(cx: &mut TestAppContext) -> &mut VisualTestContext {
    let (_, cx) = window(
        |_, window, cx| {
            let own = grip("side panel", width(cx), [260., 700.], 400., |to, cx| {
                look::drift(cx, |own: &mut Arranged| own.panel.width = to);
            });
            let holds = format!("position:relative;height:300px;width:{}px", width(cx));
            vec![el("div").style(holds).child(own.draw(window, cx)).into()]
        },
        cx,
    );
    cx
}

fn width(cx: &App) -> f32 {
    crate::look::HasLook::own(cx).panel.width
}

/// Has it `wide`, and answers where its edge is then.
fn made(wide: f32, cx: &mut VisualTestContext) -> Point<Pixels> {
    cx.update(|_, cx| look::change(cx, |own| own.panel.width = wide));
    settle(cx);
    place("grip/side panel", cx).unwrap().center()
}

#[gpui_kit::test]
fn an_edge_shows_that_the_pointer_is_on_it(cx: &mut TestAppContext) {
    let cx = edged(cx);
    let edge = made(520., cx);
    does([moves(away(), false)], cx);
    let without = drawn(cx);
    does([moves(edge, false)], cx);
    assert_ne!(drawn(cx), without);
}

/// Pressed twice it goes back to where it was at first, as one step of Undo. The second press may drag it, and
/// one beside it is none of the two.
#[gpui_kit::test]
fn an_edge_that_is_pressed_twice_goes_back(cx: &mut TestAppContext) {
    let cx = edged(cx);
    let edge = made(520., cx);
    for count in [1, 2] {
        does([presses(edge, count)], cx);
        does([lets_go(edge, count)], cx);
    }
    assert_eq!(cx.update(|_, cx| width(cx)), 400.);
    cx.update(|_, cx| look::undo(cx));
    assert_eq!(cx.update(|_, cx| width(cx)), 520.);
    let edge = made(520., cx);
    let beside = edge - point(px(12.), px(0.));
    for (at, count) in [(edge, 1), (beside, 1), (edge, 2)] {
        does([presses(at, count), lets_go(at, count)], cx);
    }
    assert_eq!(cx.update(|_, cx| width(cx)), 520.);
    // Nor is one that is let go of elsewhere.
    does([moves(away(), false)], cx);
    let off = edge + point(px(0.), px(250.));
    does([presses(edge, 1), lets_go(edge, 1)], cx);
    does([presses(edge, 2), moves(off, true), lets_go(off, 2)], cx);
    assert_eq!(cx.update(|_, cx| width(cx)), 520.);
    does([moves(away(), false)], cx);
    does([presses(edge, 1), lets_go(edge, 1)], cx);
    let to = edge + point(px(50.), px(0.));
    does([presses(edge, 2)], cx);
    does([moves(to, true)], cx);
    does([lets_go(to, 2)], cx);
    assert_eq!(cx.update(|_, cx| width(cx)), 570.);
}

/// However short the press was, and where nobody told of its end as well.
#[gpui_kit::test]
fn an_edge_is_held_as_long_as_its_button_is_down(cx: &mut TestAppContext) {
    let cx = edged(cx);
    let edge = made(520., cx);
    let to = edge + point(px(50.), px(0.));
    does([presses(edge, 1), lets_go(edge, 1)], cx);
    // Something else is dragged, by which nothing tells of a button that is up.
    does([presses(away(), 1), moves(to, true), lets_go(to, 1)], cx);
    assert_eq!(cx.update(|_, cx| width(cx)), 520.);
    // Its end was told to nobody.
    does([presses(edge, 1)], cx);
    does([moves(to, false)], cx);
    does([moves(to + point(px(9.), px(0.)), true)], cx);
    assert_eq!(cx.update(|_, cx| width(cx)), 520.);
    // It is dragged before the next frame as well.
    does([presses(edge, 1), moves(to, true), lets_go(to, 1)], cx);
    assert_eq!(cx.update(|_, cx| width(cx)), 570.);
}
