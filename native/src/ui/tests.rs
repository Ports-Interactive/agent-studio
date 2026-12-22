//! What the controls do with the keyboard and the pointer, in a window that is never shown.
use super::*;
use crate::{
    look::colors::Rgb,
    testing::{Stage, choose_all, click, focused, keys, place, settle, stage},
};
use gpui_kit::{
    AppContext, Entity, InteractiveElement, Modifiers, ParentElement, ScrollHandle, TestAppContext,
    point,
};
use std::{cell::RefCell, rc::Rc, time::Duration};

type Said = Rc<RefCell<Vec<String>>>;

#[gpui_kit::test]
fn a_picker_opens_steps_and_chooses_from_the_keyboard(cx: &mut TestAppContext) {
    let said = Said::default();
    let tell = said.clone();
    let value = Rc::new(RefCell::new(SharedString::from("graphite")));
    let shown = value.clone();
    let options = Rc::new(vec![
        Choice::new("graphite", "Graphite"),
        Choice::new("midnight", "Midnight"),
        Choice::new("forest", "Forest"),
    ]);
    let (_, cx) = stage(cx, move |_, cx| {
        let (tell, value, view) = (tell.clone(), value.clone(), cx.entity());
        picker("theme", "Theme", options.clone(), shown.borrow().clone())
            .on_change(move |id, _, cx| {
                tell.borrow_mut().push(id.to_string());
                *value.borrow_mut() = id.clone();
                view.update(cx, |_, cx| cx.notify());
            })
            .into_any_element()
    });
    keys("tab down", cx);
    assert!(
        place("theme/popover", cx).is_some(),
        "an arrow opens the list"
    );
    keys("down down down enter", cx);
    assert_eq!(*said.borrow(), ["forest"], "it stops at the last option");
    assert!(place("theme/popover", cx).is_none());
    // Letters go to the name they begin.
    keys("enter m enter", cx);
    assert_eq!(*said.borrow(), ["forest", "midnight"]);
    keys("enter escape", cx);
    assert!(place("theme/popover", cx).is_none());
    // The pointer opens it, chooses, and closes it from the trigger or beside it.
    click("theme", cx);
    click("theme/options/graphite", cx);
    assert_eq!(said.borrow().last().unwrap(), "graphite");
    click("theme", cx);
    assert!(place("theme/popover", cx).is_some());
    click("theme", cx);
    assert!(
        place("theme/popover", cx).is_none(),
        "its trigger closes it"
    );
    click("theme", cx);
    cx.simulate_click(point(px(880.), px(680.)), Modifiers::default());
    settle(cx);
    assert!(
        place("theme/popover", cx).is_none(),
        "a press beside it closes it"
    );
}

#[gpui_kit::test]
fn an_icon_says_its_name_once_the_pointer_rests_on_it(cx: &mut TestAppContext) {
    let (_, cx) = stage(cx, |_, _| {
        let gear = Button::icon("gear", icon("settings", 17.), "Settings");
        div()
            .child(gear)
            .child(Button::new("save", "Save"))
            .into_any_element()
    });
    let rest = |name: &str, for_ms: u64, cx: &mut gpui_kit::VisualTestContext| {
        let at = place(name, cx).unwrap().center();
        cx.simulate_mouse_move(at, None, Modifiers::default());
        cx.executor().advance_clock(Duration::from_millis(for_ms));
        cx.run_until_parked();
        place("hint", cx)
    };
    assert!(rest("gear", 300, cx).is_none(), "not as it passes by");
    let hint = rest("gear", 300, cx).expect("its name");
    let gear = place("gear", cx).unwrap();
    assert!(hint.top() > gear.center().y + px(16.), "below the pointer");
    assert!(rest("save", 900, cx).is_none(), "a label is not said twice");
}

#[gpui_kit::test]
fn a_searchable_picker_filters_as_one_types(cx: &mut TestAppContext) {
    let said = Said::default();
    let tell = said.clone();
    let names = ["Geist", "Inter", "Fira Code", "Cascadia Code"];
    let options = Rc::new(names.map(|name| Choice::new(name, name)).to_vec());
    let (_, cx) = stage(cx, move |_, _| {
        let tell = tell.clone();
        picker("font", "Font", options.clone(), "Geist")
            .searchable()
            .typed(|text| Some(Choice::new(text.to_string(), text.to_string())))
            .on_change(move |id, _, _| tell.borrow_mut().push(id.to_string()))
            .into_any_element()
    });
    click("font", cx);
    cx.simulate_input("code");
    settle(cx);
    assert!(place("font/options/Fira Code", cx).is_some());
    assert!(place("font/options/Geist", cx).is_none());
    keys("down enter", cx);
    assert_eq!(*said.borrow(), ["Cascadia Code"]);
    // What no option is named stands for itself.
    click("font", cx);
    cx.simulate_input("Iosevka");
    settle(cx);
    keys("enter", cx);
    assert_eq!(said.borrow().last().unwrap(), "Iosevka");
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
fn a_stepper_steps_types_and_keeps_within_its_ends(cx: &mut TestAppContext) {
    let value = Shared::new(13.);
    let shown = value.clone();
    let (_, cx) = stage(cx, move |_, cx| {
        let (value, view) = (shown.clone(), cx.entity());
        stepper("size", "Size", shown.get(), [11., 20.])
            .precision(0.5)
            .unit("px")
            .on_change(move |next, _, cx| value.set(&view, next, cx))
            .into_any_element()
    });
    // Tab goes to the button, then into the field, whose text is chosen whole.
    keys("tab tab up up", cx);
    assert_eq!(value.get(), 15.);
    keys("down", cx);
    assert_eq!(value.get(), 14.);
    choose_all(cx);
    cx.simulate_input("17,3");
    keys("enter", cx);
    assert_eq!(
        value.get(),
        17.5,
        "a typed number is rounded to the precision"
    );
    choose_all(cx);
    cx.simulate_input("99");
    keys("tab", cx);
    assert_eq!(value.get(), 20., "leaving the field applies what it holds");
    click("size/plus", cx);
    assert_eq!(value.get(), 20.);
    click("size/minus", cx);
    assert_eq!(value.get(), 19.);
}

#[gpui_kit::test]
fn segments_and_tabs_move_with_the_arrows(cx: &mut TestAppContext) {
    let (width, scope) = (
        Shared::new("normal".to_string()),
        Shared::new("week".to_string()),
    );
    let shown = (width.clone(), scope.clone());
    let (_, cx) = stage(cx, move |_, cx| {
        let view = cx.entity();
        let (width, scope) = (shown.0.clone(), shown.1.clone());
        let (one, other) = (view.clone(), view);
        div()
            .child(
                segmented(
                    "width",
                    "Width",
                    vec![
                        Segment::new("narrow", "Narrow"),
                        Segment::new("normal", "Normal"),
                        Segment::new("wide", "Wide"),
                    ],
                    width.get(),
                )
                .on_change(move |id, _, cx| width.set(&one, id.to_string(), cx)),
            )
            .child(
                tabs(
                    "scope",
                    "Scope",
                    vec![("day".into(), "Day".into()), ("week".into(), "Week".into())],
                    scope.get(),
                )
                .on_change(move |id, _, cx| scope.set(&other, id.to_string(), cx)),
            )
            .into_any_element()
    });
    keys("tab right", cx);
    assert_eq!(width.get(), "wide");
    keys("right", cx);
    assert_eq!(width.get(), "narrow", "they go around");
    // The whole group is one stop of the keyboard's.
    keys("tab left", cx);
    assert_eq!(scope.get(), "day");
    click("scope/week", cx);
    assert_eq!(scope.get(), "week");
}

#[gpui_kit::test]
fn a_dialog_keeps_the_keyboard_and_closes_as_asked(cx: &mut TestAppContext) {
    let open = Shared::new(true);
    let saved = Shared::new(0);
    let shown = (open.clone(), saved.clone());
    let (_, cx) = stage(cx, move |_, cx| {
        let view = cx.entity();
        let (open, saved) = shown.clone();
        let is_open = open.get();
        let reopen = (open.clone(), view.clone());
        div()
            .child(
                Button::new("open", "Open")
                    .on_click(move |_, _, cx| reopen.0.set(&reopen.1, true, cx)),
            )
            .children(is_open.then(|| {
                let closed = view.clone();
                dialog("rename", "Rename")
                    .on_close(move |_, cx| open.set(&closed, false, cx))
                    .child(Button::new("save", "Save").on_click(move |_, _, cx| {
                        let count = saved.get() + 1;
                        saved.set(&view, count, cx);
                    }))
            }))
            .into_any_element()
    });
    assert!(place("rename", cx).is_some());
    // Tab goes to its close button, to Save, and around again: never to what lies under it.
    keys("tab", cx);
    assert_eq!(focused(cx).as_deref(), Some("rename/close"));
    keys("tab", cx);
    assert_eq!(focused(cx).as_deref(), Some("save"));
    keys("enter", cx);
    assert_eq!((saved.get(), open.get()), (1, true));
    keys("tab tab enter", cx);
    assert_eq!((saved.get(), open.get()), (2, true));
    // A press beside it changes nothing; Escape and its button close it.
    cx.simulate_click(point(px(5.), px(690.)), Modifiers::default());
    settle(cx);
    assert!(open.get());
    keys("escape", cx);
    assert!(!open.get());
    click("open", cx);
    assert!(open.get());
    click("rename/close", cx);
    assert!(!open.get());
    // Focus is back on what opened it.
    keys("enter", cx);
    assert!(open.get());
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
        let covered = shown.get().then(|| dialog("over", "Over"));
        div().child(under).children(covered).into_any_element()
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
            Item::new("remove", "Delete", "trash", act("delete")).danger(),
        ];
        div()
            .child(Button::new("more", "More").on_click(move |_, window, cx| {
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
fn a_reasoning_slider_steps_and_waits_before_what_lies_apart(cx: &mut TestAppContext) {
    let level = Shared::new("low".to_string());
    let shown = level.clone();
    let options = Rc::new(vec![
        Choice::new("low", "Low"),
        Choice::new("high", "High"),
        Choice::new("max", "Max"),
        Choice::new("persistent", "Persistent").apart(),
    ]);
    let (_, cx) = stage(cx, move |_, cx| {
        let (level, view) = (shown.clone(), cx.entity());
        picker("reasoning", "Reasoning", options.clone(), shown.get())
            .slider()
            .on_change(move |id, _, cx| level.set(&view, id.to_string(), cx))
            .into_any_element()
    });
    click("reasoning", cx);
    keys("right", cx);
    assert_eq!(level.get(), "high");
    // End goes to the scale's own end first, and it stays open as each step is a choice.
    keys("end", cx);
    assert_eq!(level.get(), "max");
    let track = place("reasoning/options/slider/track", cx).unwrap();
    let at = |stop: f32| {
        point(
            track.left() + px(10.) + (track.size.width - px(20.)) * (stop / 3.),
            track.center().y,
        )
    };
    let left = gpui_kit::MouseButton::Left;
    cx.simulate_mouse_down(at(0.), left, Modifiers::default());
    settle(cx);
    assert_eq!(level.get(), "low", "a press chooses where it lands");
    // A drag past the end stays at the scale's last choice until it rests there.
    cx.simulate_mouse_move(at(1.), left, Modifiers::default());
    cx.simulate_mouse_move(at(3.), left, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(level.get(), "max");
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    assert_eq!(level.get(), "max");
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    assert_eq!(level.get(), "persistent");
    cx.simulate_mouse_up(at(3.), left, Modifiers::default());
    settle(cx);
    keys("enter", cx);
    assert!(place("reasoning/popover", cx).is_none());
}

#[gpui_kit::test]
fn a_color_is_picked_typed_and_kept(cx: &mut TestAppContext) {
    let color = Shared::new("#c4e88c".to_string());
    let shown = color.clone();
    let (_, cx) = stage(cx, move |_, cx| {
        let (color, view) = (shown.clone(), cx.entity());
        color_picker("accent", "Accent", Rgb::parse(&shown.get()).unwrap())
            .suggestions(vec![("Blue".into(), Rgb::parse("#8ab4f8").unwrap())])
            .on_change(move |hex, _, cx| color.set(&view, hex.to_string(), cx))
            .into_any_element()
    });
    click("accent", cx);
    // Focus is in the square, whose arrows change the saturation.
    let before = color.get();
    keys("right", cx);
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
    assert!(place("accent/popover", cx).is_none());
    click("accent", cx);
    click("accent/Blue", cx);
    assert_eq!(color.get(), "#8ab4f8");
    keys("escape", cx);
    assert!(place("accent/popover", cx).is_none());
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
        let (off, on, check) = (tells("off"), tells("on"), tells("check"));
        div()
            .child(
                Button::new("off", "Off")
                    .disabled(true)
                    .on_click(move |_, _, _| off()),
            )
            .child(Button::new("on", "On").on_click(move |_, _, _| on()))
            .child(
                checkbox("check", "Check", false)
                    .disabled(true)
                    .on_change(move |_, _, _| check()),
            )
            .into_any_element()
    });
    click("off", cx);
    click("check/box", cx);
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
