//! The kit's controls under the pointer and the keyboard, laid out by the window's own sheets.
use super::*;
use crate::{
    look::{self, arranged::Arranged},
    model::{HasModel, Model, staged::Staged},
    testing::{click, drawn, focused, keys, place, reads, settle, stage, thumbs},
};
use gpui_kit::{
    AppContext as _, InteractiveElement as _, IntoElement as _, Modifiers, MouseButton, Point,
    ScrollHandle, TestAppContext, VisualTestContext, base::input::InputState, point, px,
};
use serde_json::json;
use std::{cell::RefCell, rc::Rc};

type Told = Rc<RefCell<Vec<String>>>;

/// A window of the kit's page that holds what `holds` answers, with what is opened over it.
fn window(
    holds: impl Fn(&Told, &mut gpui_kit::Window, &mut App) -> Vec<Child> + 'static,
    cx: &mut TestAppContext,
) -> (Told, &mut VisualTestContext) {
    let told = Told::default();
    let staged: Staged = cx.update(|cx| {
        let workspace = json!({ "version": 3, "conversations": [] });
        Model::stage(workspace, 1_797_951_600_000, cx)
    });
    let own = told.clone();
    let (_, cx) = stage(cx, move |window, cx| {
        let _ = &staged;
        let children = holds(&own, window, cx);
        let nav = cx.model().nav.read(cx);
        let over: Vec<_> = nav.over().map(|(_, view)| view.clone()).collect();
        let page = page(cx).children(children);
        let page = over.into_iter().fold(page, |page, view| page.put(view));
        page.put(super::over(cx)).into_any_element()
    });
    (told, cx)
}

fn tells(told: &Told, what: &str) -> impl Fn(&mut gpui_kit::Window, &mut App) + 'static {
    let (told, what) = (told.clone(), what.to_owned());
    move |_, _| told.borrow_mut().push(what.clone())
}

#[gpui_kit::test]
fn a_menu_goes_by_the_keyboard_and_gives_it_back(cx: &mut TestAppContext) {
    let (told, cx) = window(
        |told, _, _| {
            let told = told.clone();
            let opens = move |press: &Press, window: &mut gpui_kit::Window, cx: &mut App| {
                let told = told.clone();
                menu("chat", press).label("Chat").open(
                    move |_, _| {
                        vec![
                            item("Rename")
                                .icon("pencil")
                                .press(tells(&told, "rename"))
                                .into(),
                            item("Pin")
                                .icon("pin")
                                .off(true)
                                .press(tells(&told, "pin"))
                                .into(),
                            item("Delete")
                                .icon("trash")
                                .danger()
                                .press(tells(&told, "delete"))
                                .into(),
                        ]
                    },
                    window,
                    cx,
                );
            };
            vec![
                el("div")
                    .child(soft("More").key("more").press(opens))
                    .into(),
            ]
        },
        cx,
    );
    click("more", cx);
    let read = reads(cx);
    assert!(read.iter().any(|line| line == "Menu Chat"), "{read:#?}");
    // Under its button, as wide as the sheet has it at least.
    let (button, menu) = (place("more", cx).unwrap(), place("menu", cx).unwrap());
    assert_eq!(menu.top(), button.bottom() + px(6.));
    assert!(menu.size.width >= px(214.), "{menu:?}");
    // The first has the keyboard. Down goes past what cannot be used, and around.
    keys("down enter", cx);
    assert_eq!(told.take(), ["delete"]);
    assert_eq!(place("menu", cx), None);
    // The keyboard is back on the button, which opens it again.
    assert_eq!(focused(cx).as_deref(), Some("more"));
    keys("enter r enter", cx);
    assert_eq!(told.take(), ["rename"]);
    // A second press of the button closes it, and so do Escape and a press beside it.
    for closes in 0..3 {
        click("more", cx);
        let menu = place("menu", cx).unwrap();
        match closes {
            0 => click("more", cx),
            1 => keys("escape", cx),
            _ => {
                let beside = menu.bottom_right() + point(px(40.), px(40.));
                cx.simulate_mouse_down(beside, MouseButton::Left, Modifiers::default());
                settle(cx);
            }
        }
        assert_eq!(place("menu", cx), None, "{closes}");
    }
}

/// Text is read as it stands, once: that of a button as its name, that of a line as one, and what is in a
/// box of others by itself. Nothing lies elsewhere for being listened to.
#[gpui_kit::test]
fn what_is_written_is_read_as_it_stands(cx: &mut TestAppContext) {
    let (_, cx) = window(
        |_, _, _| {
            let line = el("p")
                .child("It has ")
                .child(el("b").child("two"))
                .child(" steps");
            let pair = el("div")
                .child(el("dt").child("Runs"))
                .child(el("dd").child("9"));
            let button = el("button.soft")
                .child(el("span").child("Run"))
                .press(|_, _, _| {});
            let words = el("div")
                .child(el("b").child("Bold"))
                .child(el("small").child("and small"));
            vec![
                el("div")
                    .key("all")
                    .child(line)
                    .child(pair)
                    .child(button)
                    .child(words)
                    .into(),
            ]
        },
        cx,
    );
    let before = place("all", cx);
    let told = reads(cx);
    let own: Vec<&String> = told
        .iter()
        .filter(|line| {
            ["Label", "Button"]
                .iter()
                .any(|role| line.starts_with(role))
        })
        .collect();
    assert_eq!(
        own,
        [
            "Label It has two steps",
            "Label Runs",
            "Label 9",
            "Button Run",
            "Label Bold and small"
        ]
    );
    assert_eq!(place("all", cx), before);
}

/// What would be cut in a row of a grid has that row be as high as it is.
#[gpui_kit::test]
fn a_row_of_a_grid_is_as_high_as_what_is_in_it(cx: &mut TestAppContext) {
    let (_, cx) = window(
        |_, _, _| {
            let code = el("pre.w-code").key("code").child("one\ntwo\nthree");
            let text = el("p.w-text").key("text").child("A line of its own.");
            vec![
                el("div.w-in")
                    .style("width:300px")
                    .child(text)
                    .child(code)
                    .into(),
            ]
        },
        cx,
    );
    let (text, code) = (place("text", cx).unwrap(), place("code", cx).unwrap());
    assert!(text.size.height > px(14.), "{text:?}");
    assert!(
        code.size.height > px(50.) && code.top() > text.bottom(),
        "{code:?}"
    );
}

#[gpui_kit::test]
fn a_question_has_the_keyboard_until_it_is_answered(cx: &mut TestAppContext) {
    let (told, cx) = window(
        |told, _, _| {
            let told = told.clone();
            vec![
                el("div")
                    .child(soft("Delete").key("delete").press(move |_, window, cx| {
                        sure("Delete this chat?", "Delete")
                            .danger()
                            .text("It is gone from every device.")
                            .ask(tells(&told, "deleted"), window, cx);
                    }))
                    .into(),
            ]
        },
        cx,
    );
    click("delete", cx);
    let read = reads(cx);
    assert!(
        read.iter().any(|line| line == "Dialog Delete this chat?"),
        "{read:#?}"
    );
    assert!(
        read.iter()
            .any(|line| line.contains("It is gone from every device.")),
        "{read:#?}"
    );
    // Tab stays in it: past its last place for the keyboard comes the first.
    keys("tab", cx);
    assert_eq!(focused(cx).as_deref(), Some("sure/close"));
    keys("shift-tab enter", cx);
    assert_eq!(told.take(), ["deleted"]);
    assert_eq!(place("sure", cx), None);
    assert_eq!(focused(cx).as_deref(), Some("delete"));
    // In the middle of the window, over all of it.
    click("delete", cx);
    let panel = place("sure", cx).unwrap();
    assert_eq!(panel.center().x, px(450.));
    keys("escape", cx);
    assert_eq!(place("sure", cx), None);
    assert!(told.take().is_empty());
}

/// A press beside a dialog closes it alone, and one on a menu that reaches out of it does not.
#[gpui_kit::test]
fn a_press_beside_a_dialog_closes_the_one_on_top(cx: &mut TestAppContext) {
    struct Asks(Told);
    impl gpui_kit::Render for Asks {
        fn render(
            &mut self,
            window: &mut gpui_kit::Window,
            cx: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            let told = self.0.clone();
            let list = (0..12)
                .map(|at| Choice::new(at, format!("Branch {at}")))
                .collect();
            let picks = pick("Branch", 0, list, move |to: i32, _, _| {
                told.borrow_mut().push(to.to_string());
            });
            dialog("asks", "Which branch?")
                .size("small")
                .on_close(|_, cx| shut_dialog("asks", cx))
                .child(picks.draw().key("branch"))
                .child(soft("Drop it").key("drop").press(|_, window, cx| {
                    sure("Drop the branch?", "Drop").ask(|_, _| {}, window, cx);
                }))
                .draw(window, cx)
        }
    }
    let (told, cx) = window(
        |told, _, _| {
            let told = told.clone();
            let opens = soft("Ask").key("ask").press(move |_, window, cx| {
                let asks = cx.new(|_| Asks(told.clone()));
                open_dialog("asks", asks, window, cx);
            });
            vec![el("div").child(opens).into()]
        },
        cx,
    );
    click("ask", cx);
    click("branch", cx);
    let (dialog, entry) = (
        place("asks", cx).unwrap(),
        place("menu/Branch 9", cx).unwrap(),
    );
    assert!(
        entry.top() > dialog.bottom(),
        "{entry:?} is within {dialog:?}"
    );
    click("menu/Branch 9", cx);
    assert_eq!(told.take(), ["9"]);
    assert!(place("asks", cx).is_some());
    click("drop", cx);
    let beside = |cx: &mut VisualTestContext| {
        cx.simulate_mouse_down(
            point(px(4.), px(690.)),
            MouseButton::Left,
            Modifiers::default(),
        );
        settle(cx);
    };
    beside(cx);
    assert!(place("sure", cx).is_none() && place("asks", cx).is_some());
    beside(cx);
    assert!(place("asks", cx).is_none());
}

#[gpui_kit::test]
fn a_switch_answers_on_its_words_and_by_the_keyboard(cx: &mut TestAppContext) {
    let (told, cx) = window(
        |told, _, _| {
            let told = told.clone();
            let own = switch(
                "Chime",
                Some("Once a chat is done".into()),
                false,
                true,
                move |on, _, _| {
                    told.borrow_mut().push(on.to_string());
                },
            );
            vec![el("div").child(own.key("chime")).into()]
        },
        cx,
    );
    click("chime", cx);
    assert_eq!(told.take(), ["true"]);
    keys("tab space", cx);
    assert_eq!(told.take(), ["true"]);
    let read = reads(cx);
    assert!(
        read.iter().any(|line| line.starts_with("CheckBox Chime")),
        "{read:#?}"
    );
}

/// By Tab, as any control does: one in a box that clips what is in it, none of which shows, and one far
/// down in a box that scrolls by itself, which is out of sight too.
#[gpui_kit::test]
fn what_takes_the_keyboard_comes_into_view_with_the_boxes_around_it(cx: &mut TestAppContext) {
    let (_, cx) = window(
        |_, window, cx| {
            let button = |name: String| soft(name.clone()).key(name).press(|_, _, _| {});
            let far = || el("div").style("height:900px");
            let cut = el("div").style("overflow:hidden;height:60px");
            let list = el("div").key("list").style("overflow:auto;height:120px");
            let list = list.children((0..20).map(|at| button(format!("row {at}"))));
            let page = el("div")
                .key("page")
                .style("overflow:auto;width:300px;height:300px")
                .child(button("first".into()))
                .child(far())
                .child(cut.child(button("cut".into())))
                .child(far())
                .child(scrolled("list", list, window, cx));
            vec![scrolled("page", page, window, cx).into()]
        },
        cx,
    );
    let shows = |name: &str, within: &str, cx: &mut VisualTestContext| {
        let (own, within) = (place(name, cx).unwrap(), place(within, cx).unwrap());
        own.top() >= within.top() - px(1.) && own.bottom() <= within.bottom() + px(1.)
    };
    keys("tab", cx);
    assert_eq!(focused(cx).as_deref(), Some("first"));
    assert!(!shows("cut", "page", cx));
    keys("tab", cx);
    assert_eq!(focused(cx).as_deref(), Some("cut"));
    assert!(shows("cut", "page", cx), "it is out of sight");
    keys("shift-tab", cx);
    assert!(shows("first", "page", cx) && !shows("list", "page", cx));
    assert!(!shows("row 19", "list", cx));
    keys("shift-tab", cx);
    assert_eq!(focused(cx).as_deref(), Some("row 19"));
    assert!(shows("row 19", "list", cx), "the list stands where it was");
    assert!(shows("row 19", "page", cx), "the page stands where it was");
}

#[gpui_kit::test]
fn an_edge_that_is_dragged_is_one_step_of_undo(cx: &mut TestAppContext) {
    let (_, cx) = window(
        |_, window, cx| {
            let width = crate::look::HasLook::own(cx).panel.width;
            let own = grip("side panel", width, [260., 900.], 400., |to, cx| {
                look::drift(cx, |own: &mut Arranged| own.panel.width = to);
            });
            let holds = el("div").style(format!("position:relative;height:300px;width:{width}px"));
            vec![holds.child(own.draw(window, cx)).into()]
        },
        cx,
    );
    let width =
        |cx: &mut VisualTestContext| cx.update(|_, cx| crate::look::HasLook::own(cx).panel.width);
    let edge = place("grip/side panel", cx).unwrap().center();
    cx.simulate_mouse_down(edge, MouseButton::Left, Modifiers::default());
    settle(cx);
    for by in [2., 20., 50.] {
        cx.simulate_mouse_move(
            edge + point(px(by), px(0.)),
            MouseButton::Left,
            Modifiers::default(),
        );
        settle(cx);
    }
    cx.simulate_mouse_up(edge, MouseButton::Left, Modifiers::default());
    settle(cx);
    assert_eq!(width(cx), 450.);
    cx.update(|_, cx| look::undo(cx));
    assert_eq!(width(cx), 400.);
    assert_eq!(cx.update(|_, cx| look::steps(cx)), (false, true));
}

#[gpui_kit::test]
fn a_field_is_typed_in_and_a_long_list_found_in(cx: &mut TestAppContext) {
    let state: Rc<RefCell<Option<gpui_kit::Entity<InputState>>>> = Rc::default();
    let own = state.clone();
    let (told, cx) = window(
        move |told, window, cx| {
            let state = own
                .borrow_mut()
                .get_or_insert_with(|| cx.new(|cx| InputState::new(window, cx)))
                .clone();
            let told = told.clone();
            let list = (0..20)
                .map(|at| Choice::new(at, format!("Branch {at}")))
                .collect();
            let picks = pick("Branch", 3, list, move |to, _, _| {
                told.borrow_mut().push(to.to_string());
            });
            vec![
                el("div")
                    .child(field(&state, "Name").key("name"))
                    .child(picks.draw().key("branch"))
                    .into(),
            ]
        },
        cx,
    );
    click("name", cx);
    cx.simulate_input("Tide");
    settle(cx);
    let value = state.borrow().clone().unwrap();
    assert_eq!(
        cx.update(|_, cx| value.read(cx).value().to_string()),
        "Tide"
    );
    click("branch", cx);
    keys("escape", cx);
    click("branch", cx);
    // The field has the keyboard, and what is found in it is what the arrows go to.
    let find = place("menu", cx).unwrap();
    cx.simulate_click(find.origin + point(px(40.), px(20.)), Modifiers::default());
    cx.simulate_input("17");
    settle(cx);
    keys("down enter", cx);
    assert_eq!(told.take(), ["17"]);
}

/// As in a browser: a press is of what lies topmost and of what that stands in, and what it only lies over
/// hears nothing of it.
#[gpui_kit::test]
fn what_keeps_the_pointer_from_what_lies_beneath_it_looks_pointed_at_itself(
    cx: &mut TestAppContext,
) {
    let own = |key: &'static str| el("button.ib").key(key);
    let (_, cx) = window(
        move |_, _, _| {
            let stops = own("stops").occlude();
            let lets_scroll = own("lets scroll").block_mouse_except_scroll();
            [own("lets"), stops, lets_scroll].map(Child::from).into()
        },
        cx,
    );
    let points = |at, cx: &mut VisualTestContext| {
        cx.simulate_mouse_move(at, None, Modifiers::default());
        settle(cx);
        drawn(cx)
    };
    let away = points(point(px(800.), px(600.)), cx);
    for name in ["lets", "stops", "lets scroll"] {
        let at = place(name, cx).unwrap().center();
        assert_ne!(points(at, cx), away, "{name}");
        assert_eq!(points(point(px(800.), px(600.)), cx), away, "{name}");
    }
}

#[gpui_kit::test]
fn a_press_is_of_what_lies_topmost(cx: &mut TestAppContext) {
    let (told, cx) = window(
        |told, _, _| {
            let at = |place: &str| format!("position:absolute;{place}");
            let named = |name: &'static str| {
                let told = told.clone();
                el("button")
                    .key(name)
                    .press(move |_, _, _| told.borrow_mut().push(name.into()))
            };
            let [under, over, holds] = ["under", "over", "holds"].map(named);
            let holds = holds.style(at("left:60px;top:20px;width:80px;height:60px"));
            let whole = el("div").style("position:relative;width:200px;height:100px");
            let under = under.style(at("left:0;top:0;width:200px;height:100px"));
            let over = over.style(at("left:20px;top:20px;width:20px;height:20px"));
            vec![whole.child(under).child(holds.child(over)).into()]
        },
        cx,
    );
    click("over", cx);
    assert_eq!(told.take(), ["over", "holds"]);
    let under = place("under", cx).unwrap();
    cx.simulate_click(under.origin + point(px(10.), px(10.)), Modifiers::default());
    settle(cx);
    assert_eq!(told.take(), ["under"]);
}

#[test]
fn text_is_marked_and_written_as_an_answer_writes_it() {
    let tags = |parts: Vec<Child>| -> Vec<String> {
        let tag = |part: Child| match part {
            Child::El(own) => own.to_string(),
            Child::Text(text) => text.to_string(),
            Child::Any(_) => unreachable!("there is none"),
        };
        parts.into_iter().map(tag).collect()
    };
    assert_eq!(
        tags(rich("Run `npm test` **now**, then")),
        ["Run ", "code: npm test", " ", "b: now", ", then"]
    );
    assert_eq!(tags(rich("One being `writ")), ["One being ", "code: writ"]);
    assert_eq!(
        (time(59.9), time(184.), time(7500.)),
        ("59s".into(), "3m 04s".into(), "2h 5m".into())
    );
    assert_eq!(
        (tokens(850.), tokens(12_480.), tokens(1_240_000.)),
        ("850".into(), "12.5K".into(), "1.2M".into())
    );
}

/// The sign in a light has the light's own color wherever it stands, though cards, menus and steps color the
/// icons in them: in the card of a chat that finished the check was as green as the card's icons.
#[gpui_kit::test]
fn the_sign_in_a_light_is_the_same_wherever_it_stands(cx: &mut TestAppContext) {
    let (_, cx) = window(
        |_, _, _| {
            let within = ["div.row", "button.card", "button.item", "div.step"];
            let light = |of: &'static str| el(of).child(crate::sidebar::finished()).into();
            within.map(light).into()
        },
        cx,
    );
    let signs: Vec<_> = cx.update(|window, _| {
        let signs = window.rendered_scene().monochrome_sprites.iter();
        signs.map(|sign| sign.color).collect()
    });
    assert_eq!(signs.len(), 4);
    assert!(signs.iter().all(|color| *color == signs[0]), "{signs:?}");
}

/// A box of 300 by 60 whose bar comes with the pointer, over a line of 900 and beneath a button that comes
/// with it too, as what a command printed is in a chat.
fn wide(cx: &mut TestAppContext) -> (ScrollHandle, &mut VisualTestContext) {
    let handle = ScrollHandle::new();
    let own = handle.clone();
    let (_, cx) = window(
        move |_, window, cx| {
            let line = el("div").style("width:900px;height:60px");
            let lines = el("div.printed").style("width:300px;margin:0;padding:0");
            let lines = sideways_by("wide", &own, lines.key("wide").child(line), window, cx);
            let copy = ib("copy", "Copy").class("in-copy").key("copy");
            let whole = el("div.printed-box").key("whole").style("width:300px");
            vec![whole.child(lines).child(copy).into()]
        },
        cx,
    );
    (handle, cx)
}

/// The pointer goes there, with the button of the mouse down or not.
fn points(at: Point<Pixels>, held: bool, cx: &mut VisualTestContext) {
    let button = held.then_some(MouseButton::Left);
    cx.simulate_mouse_move(at, button, Modifiers::default());
    settle(cx);
}

/// A bar that comes with the pointer is there for the pointer: until 2026-12-27 it went as the pointer came
/// onto it, since what is under a scrollbar has the pointer no more, its own box among that.
#[gpui_kit::test]
fn a_bar_that_comes_with_the_pointer_is_there_to_be_taken(cx: &mut TestAppContext) {
    let (handle, cx) = wide(cx);
    let past = || (-handle.offset().x.as_f32()).round();
    let own = place("wide", cx).unwrap();
    let away = point(px(800.), px(600.));
    points(away, false, cx);
    assert_eq!(thumbs(cx), [], "it shows without the pointer");
    points(own.center(), false, cx);
    let [rests] = thumbs(cx)[..] else {
        panic!("it has no bar: {:?}", thumbs(cx));
    };
    let shows = own.bottom() - px(12.)..own.bottom();
    assert!(shows.contains(&rests.center().y), "{rests:?} in {own:?}");
    // The pointer comes onto it from its box, or from beside that.
    for from in [own.center(), away] {
        points(from, false, cx);
        points(rests.center(), false, cx);
        let [on] = thumbs(cx)[..] else {
            panic!("it goes as the pointer comes from {from:?}");
        };
        assert!(on.size.height > rests.size.height, "it does not answer");
    }
    // It goes along with the pointer, wherever that is by then.
    let left = Modifiers::default();
    cx.simulate_mouse_down(rests.center(), MouseButton::Left, left);
    let (track, length) = (own.size.width - px(4.), rests.size.width);
    let half = (track - length) * 0.5;
    for down in [px(0.), px(200.)] {
        let to = rests.center() + point(half, down);
        points(to, true, cx);
        assert_eq!(past(), 300., "{down} below");
        assert_eq!(thumbs(cx).len(), 1, "{down} below");
    }
    let below = rests.center() + point(half, px(200.));
    cx.simulate_mouse_up(below, MouseButton::Left, left);
    points(below, false, cx);
    assert_eq!((past(), thumbs(cx).len()), (300., 0));
    points(rests.center(), false, cx);
    assert_eq!(past(), 300., "let go, it stays");
}

/// As in a page: the pointer is on an element as long as it is on anything in that, be it a scrollbar or
/// another that keeps the pointer from all that lies beneath it.
#[gpui_kit::test]
fn the_pointer_on_what_is_in_an_element_is_on_that_too(cx: &mut TestAppContext) {
    let signs = |cx: &mut VisualTestContext| {
        cx.update(|window, _| window.rendered_scene().monochrome_sprites.len())
    };
    let (_, own) = wide(cx);
    let (whole, away) = (place("whole", own).unwrap(), point(px(800.), px(600.)));
    points(away, false, own);
    assert_eq!(signs(own), 0, "Copy shows without the pointer");
    points(whole.center(), false, own);
    assert_eq!(signs(own), 1, "Copy does not come with the pointer");
    let [bar] = thumbs(own)[..] else {
        panic!("it has no bar");
    };
    points(bar.center(), false, own);
    assert_eq!(signs(own), 1, "Copy goes as the pointer is on the bar");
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
        points(point(px(800.), px(600.)), false, cx);
        let away = drawn(cx);
        let own = place(line, cx).unwrap();
        points(point(own.right() - px(4.), own.center().y), false, cx);
        let beside = drawn(cx);
        assert_ne!(
            beside, away,
            "{line} does not show that the pointer is on it"
        );
        let at = place(within, cx).unwrap().center();
        points(at, false, cx);
        assert_eq!(drawn(cx), beside, "{within}");
    }
}

/// An edge that is dragged shows its line as the pointer is on it, and goes back with a double click.
#[gpui_kit::test]
fn an_edge_that_is_dragged_shows_and_goes_back(cx: &mut TestAppContext) {
    let (_, cx) = window(
        |_, window, cx| {
            let width = crate::look::HasLook::own(cx).panel.width;
            let own = grip("side panel", width, [260., 900.], 400., |to, cx| {
                look::drift(cx, |own: &mut Arranged| own.panel.width = to);
            });
            let holds = el("div").style(format!("position:relative;height:300px;width:{width}px"));
            vec![holds.child(own.draw(window, cx)).into()]
        },
        cx,
    );
    points(point(px(800.), px(600.)), false, cx);
    let away = drawn(cx);
    let edge = place("grip/side panel", cx).unwrap().center();
    points(edge, false, cx);
    assert_ne!(drawn(cx), away, "nothing shows that it can be dragged");
    cx.update(|_, cx| look::change(cx, |own| own.panel.width = 520.));
    settle(cx);
    let edge = place("grip/side panel", cx).unwrap().center();
    for count in [1, 2] {
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        cx.simulate_event(gpui_kit::MouseDownEvent {
            position: edge,
            modifiers,
            button,
            click_count: count,
            first_mouse: false,
        });
        cx.simulate_event(gpui_kit::MouseUpEvent {
            position: edge,
            modifiers,
            button,
            click_count: count,
        });
    }
    settle(cx);
    let width = cx.update(|_, cx| crate::look::HasLook::own(cx).panel.width);
    assert_eq!(width, 400.);
    // As one step of Undo.
    cx.update(|_, cx| look::undo(cx));
    let width = cx.update(|_, cx| crate::look::HasLook::own(cx).panel.width);
    assert_eq!(width, 520.);
}
