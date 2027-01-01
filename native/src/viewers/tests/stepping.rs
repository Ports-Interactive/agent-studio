//! The viewer over the window as the reader opens it, steps through what the chat shows and closes it.
use super::*;
use crate::chat::ChatPage;
use gpui_kit::{AppContext as _, Entity};
use std::{cell::RefCell, rc::Rc};

/// What each of the viewer's own controls is, in a window with it open.
const OPEN: &str = "run/call-b/0/0/open";

#[gpui_kit::test]
fn it_steps_through_everything_the_chat_shows_in_its_order(cx: &mut TestAppContext) {
    let (staged, _, cx) = show(everything(), cx);
    answer_files(&staged);
    click("first/", OPEN, cx);
    // Where the answer places them, before those it does not; one this version cannot open is none.
    assert_eq!(shown(cx), ("before.png".into(), Some(0), 5));
    crate::testing::click("v-prev", cx);
    assert_eq!(name(cx), "before.png", "there is none before the first");
    let mut stepped = Vec::new();
    for key in ["right", "right", "right", "right", "right"] {
        keys(key, cx);
        stepped.push(name(cx));
    }
    let after = ["table.csv", "after.png", "notes.md", "one.png vs two.png"];
    assert_eq!(stepped[..4], after);
    assert_eq!(stepped[4], after[3], "there is none after the last");
    crate::testing::click("v-prev", cx);
    assert_eq!(shown(cx), ("notes.md".into(), Some(3), 5));
    // With a key held the arrows are something else's.
    keys("ctrl-left shift-left", cx);
    assert_eq!(name(cx), "notes.md");
}

/// Whose window has its own buttons over the upper left, whatever fills it.
#[gpui_kit::test]
fn its_heading_keeps_clear_of_a_macs_buttons(cx: &mut TestAppContext) {
    crate::frame::AS_ON_A_MAC.set(true);
    let (staged, _, cx) = show(everything(), cx);
    answer_files(&staged);
    click("first/", OPEN, cx);
    let at = cx.update(|window, cx| crate::frame::mac_buttons::place(window, cx));
    let at = at.expect("they are there");
    let name = place("viewer/name", cx).expect("the name");
    let beside = (name.left() - at.x).as_f32() - 62.;
    assert!((0. ..=20.).contains(&beside), "{beside} beside them");
    let off = (name.center().y - at.y).as_f32() - 8.;
    assert!(off.abs() <= 1.5, "{off} off their middle");
}

#[gpui_kit::test]
fn escape_close_and_a_press_beside_the_file_close_it(cx: &mut TestAppContext) {
    let (staged, _, cx) = show(everything(), cx);
    answer_files(&staged);
    let open = |cx: &mut VisualTestContext| {
        click("first/", OPEN, cx);
        assert!(is_open(cx));
    };
    open(cx);
    keys("escape", cx);
    assert!(!is_open(cx));
    // The keyboard is back where the file was opened from.
    assert!(focused(cx).is_some_and(|name| name.ends_with(OPEN)));
    open(cx);
    crate::testing::click("viewer/close", cx);
    assert!(!is_open(cx));
    // The picture is 400 by 200 in the middle of what its heading leaves of 900 by 700.
    let (on, beside) = (point(px(450.), px(340.)), point(px(450.), px(120.)));
    open(cx);
    press_at(on, cx);
    assert!(is_open(cx));
    press_at(beside, cx);
    assert!(!is_open(cx));
    // Around a table is the scrim too, but not where a press began on the table.
    open(cx);
    keys("right", cx);
    let table = point(px(450.), px(300.));
    let scrim = point(px(40.), px(300.));
    cx.simulate_mouse_down(table, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(scrim, MouseButton::Left, Modifiers::default());
    cx.simulate_event(MouseUpEvent {
        button: MouseButton::Left,
        position: scrim,
        modifiers: Modifiers::default(),
        click_count: 1,
    });
    settle(cx);
    assert!(is_open(cx));
    press_at(scrim, cx);
    assert!(!is_open(cx));
}

#[gpui_kit::test]
fn a_picture_zoomed_in_pans_with_the_arrows_and_fits_again(cx: &mut TestAppContext) {
    let (_, _, cx) = show(everything(), cx);
    click("first/", OPEN, cx);
    // The buttons are named by what they do.
    keys("+ + + + + +", cx);
    keys("right", cx);
    assert_eq!(name(cx), "before.png", "it panned");
    keys("0 right", cx);
    assert_eq!(name(cx), "table.csv", "whole, it steps");
}

#[gpui_kit::test]
fn another_chat_closes_it(cx: &mut TestAppContext) {
    let (_, _, cx) = show(everything(), cx);
    click("first/", OPEN, cx);
    cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| {
            nav.go(crate::model::Place::Chat(OTHER.into()), cx);
        });
    });
    settle(cx);
    assert!(!is_open(cx));
}

/// Takes the files of a reply away, as when it is rewound.
fn forget(message: usize, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        let chat = workspace.update(cx, |workspace, cx| workspace.hold(CHAT, cx).unwrap());
        chat.update(cx, |chat, cx| {
            chat.messages[message].later_sent_files.clear();
            chat.messages[message].changes += 1;
            cx.notify();
        });
    });
    settle(cx);
}

#[gpui_kit::test]
fn a_picture_stays_on_show_when_its_place_goes_and_another_file_goes_with_it(
    cx: &mut TestAppContext,
) {
    let (staged, _, cx) = show(everything(), cx);
    answer_files(&staged);
    click("first/", OPEN, cx);
    forget(0, cx);
    assert_eq!(shown(cx), ("before.png".into(), None, 2));
    keys("right", cx);
    assert_eq!(name(cx), "before.png", "it stands nowhere to step from");
    keys("escape", cx);
    click("document/", "", cx);
    assert_eq!(name(cx), "notes.md");
    forget(1, cx);
    assert!(!is_open(cx));
}

#[gpui_kit::test]
fn a_comparison_opens_from_one_of_its_pictures_and_moves_them_together(cx: &mut TestAppContext) {
    let mut compared = group("c", vec![image(0, "one.png"), image(1, "two.png")]);
    compared["compare"] = true.into();
    let (_, _, cx) = show(vec![reply("only", "", vec![compared])], cx);
    let views = |cx: &mut VisualTestContext, place: usize| -> Vec<f64> {
        cx.update(|_, cx| {
            let comparison = shelf::all::<compare::Comparison>(cx).pop().unwrap();
            let panes = comparison.read(cx).panes.iter();
            let views = panes.map(|pane| match pane {
                compare::Pane::Image { views, .. } => views[place].read(cx).scale(),
                compare::Pane::Model(_) => panic!("it holds images"),
            });
            views.collect()
        })
    };
    let whole = views(cx, 0);
    click("compare-bar", "Larger", cx);
    let larger = views(cx, 0);
    assert!(larger[0] > whole[0] && larger[0] == larger[1], "{larger:?}");
    // Each on its own from now on, which a zoom of all still moves.
    crate::testing::click("tab/Free", cx);
    click("compare-bar", "Reset views", cx);
    assert_eq!(views(cx, 0), whole);
    click("compare-bar", "As large as the window", cx);
    assert_eq!(name(cx), "one.png vs two.png");
    keys("escape", cx);
    let pane = named("pane/", "Chat 1", cx);
    crate::testing::click(&pane, cx);
    assert_eq!(
        name(cx),
        "one.png vs two.png",
        "a picture of it opens them all"
    );
}

/// What is larger than it is to begin with can still get smaller.
#[gpui_kit::test]
fn small_pictures_side_by_side_get_smaller(cx: &mut TestAppContext) {
    let small = |index: u64, name: &str| {
        let mut own = image(index, name);
        (own["width"], own["height"]) = (64.into(), 32.into());
        own
    };
    let mut compared = group("c", vec![small(0, "one.png"), small(1, "two.png")]);
    compared["compare"] = true.into();
    let answers = |staged: &Staged| {
        staged.answers("read_tool_output_image", |_| Ok(picture(64, 32)));
    };
    let (_, _, cx) = show_with(vec![reply("only", "", vec![compared])], answers, cx);
    let scale = |cx: &mut VisualTestContext| -> f64 {
        cx.update(|_, cx| {
            let comparison = shelf::all::<compare::Comparison>(cx).pop().unwrap();
            match &comparison.read(cx).panes[0] {
                compare::Pane::Image { views, .. } => views[0].read(cx).scale(),
                compare::Pane::Model(_) => panic!("it holds images"),
            }
        })
    };
    let fits = scale(cx);
    assert!(fits > 1., "{fits}");
    click("compare-bar", "Smaller", cx);
    assert!(scale(cx) < fits, "{} is {fits} still", scale(cx));
}

/// Beside one that shows as small as it gets, the other still can.
#[gpui_kit::test]
fn a_small_picture_beside_a_large_one_gets_smaller(cx: &mut TestAppContext) {
    let sized = |index: u64, name: &str, (width, height): (u32, u32)| {
        let mut own = image(index, name);
        (own["width"], own["height"]) = (width.into(), height.into());
        own
    };
    const LARGE: (u32, u32) = (1600, 800);
    const SMALL: (u32, u32) = (64, 32);
    let files = vec![sized(0, "large.png", LARGE), sized(1, "small.png", SMALL)];
    let mut compared = group("c", files);
    compared["compare"] = true.into();
    let answers = |staged: &Staged| {
        staged.answers("read_tool_output_image", |asked| {
            let (width, height) = if asked["index"] == 0 { LARGE } else { SMALL };
            Ok(picture(width, height))
        });
    };
    let (_, _, cx) = show_with(vec![reply("only", "", vec![compared])], answers, cx);
    let scales = |cx: &mut VisualTestContext| -> Vec<f64> {
        cx.update(|_, cx| {
            let comparison = shelf::all::<compare::Comparison>(cx).pop().unwrap();
            let panes = comparison.read(cx).panes.iter();
            panes
                .map(|pane| match pane {
                    compare::Pane::Image { views, .. } => views[0].read(cx).scale(),
                    compare::Pane::Model(_) => panic!("it holds images"),
                })
                .collect()
        })
    };
    let before = scales(cx);
    assert!(before[0] < 1. && before[1] > 1., "{before:?}");
    click("compare-bar", "Smaller", cx);
    let after = scales(cx);
    assert!(after[1] < before[1], "{after:?} after {before:?}");
    assert_eq!(after[0], before[0], "it shows whole as it is");
}

/// A file being saved holds the button of that file alone.
#[gpui_kit::test]
fn a_save_holds_the_button_of_its_own_file(cx: &mut TestAppContext) {
    let document = |index: u64, name: &str| file(index, name, "text/markdown");
    let files = group("a", vec![document(0, "one.md"), document(1, "two.md")]);
    let messages = vec![reply("only", "<!-- files:a -->", vec![files])];
    let (staged, _, cx) = show_with(messages, answer_files, cx);
    click("document/", "/0", cx);
    let is_held = |cx: &mut VisualTestContext| {
        let off = crate::testing::disabled(cx);
        off.iter().any(|line| line == "Button Save")
    };
    staged.holds("read_tool_output_file");
    crate::testing::click("viewer/save", cx);
    assert_eq!(name(cx), "one.md");
    assert!(is_held(cx));
    keys("right", cx);
    assert_eq!(name(cx), "two.md");
    assert!(!is_held(cx));
    keys("left", cx);
    assert!(is_held(cx), "it is not saved yet");
}

#[gpui_kit::test]
fn images_sent_one_call_at_a_time_stand_in_one_gallery(cx: &mut TestAppContext) {
    let groups = ["a", "b", "c"].map(|id| {
        let mut group = group(id, vec![image(0, &format!("{id}.png"))]);
        group["caption"] = format!("Of {id}").into();
        group
    });
    let text = "<!-- files:a -->\n<!-- files:b -->\n\nBetween\n\n<!-- files:c -->";
    let (_, _, cx) = show(vec![reply("one", text, groups.to_vec())], cx);
    let counted = cx.update(|_, cx| {
        let of = of(&CHAT.into(), &"one".into(), cx).unwrap();
        ["a", "b", "c"].map(|id| files(&of, id, cx).len())
    });
    // The first two in one row, each called by its caption, and the last with its own below it.
    assert_eq!(counted, [1, 0, 1]);
    click("one/", "run/call-b/0/0/open", cx);
    assert_eq!(shown(cx), ("b.png".into(), Some(1), 3));
}

#[gpui_kit::test]
fn a_call_s_images_are_stepped_through_alone(cx: &mut TestAppContext) {
    let (_, _, cx) = show(everything(), cx);
    let images: Vec<ResultImage> = (0..3)
        .map(|index| ResultImage {
            id: format!("shot-{index}").into(),
            run: "run".into(),
            tool: "shot".into(),
            name: format!("Shot {index}").into(),
            index,
            bytes: 10,
            size: Some((40, 20)),
            ..ResultImage::default()
        })
        .collect();
    let (_, cx) = stage(cx, move |_, cx| {
        let shown = whole_images(images.clone(), cx);
        crate::kit::page(cx).put(shown).into_any_element()
    });
    crate::testing::click("shot-1/open", cx);
    assert_eq!(shown(cx), ("Shot 1".into(), Some(1), 3));
}

#[gpui_kit::test]
fn an_image_nobody_told_the_size_of_is_read_as_it_opens(cx: &mut TestAppContext) {
    let (staged, _, cx) = show(vec![reply("only", "", Vec::new())], cx);
    let image = ResultImage {
        run: "run".into(),
        tool: "shot".into(),
        ..ResultImage::default()
    };
    cx.update(|_, cx| viewer::open_these(vec![image.pictured()], 0, cx));
    settle(cx);
    assert_eq!(staged.asked("read_tool_output_image").len(), 1);
    // Its controls come with it.
    crate::testing::click("viewer/larger", cx);
    assert!(is_open(cx));
}

#[gpui_kit::test]
fn what_the_chat_s_own_page_shows_opens_large(cx: &mut TestAppContext) {
    let notes = group("a", vec![file(0, "notes.md", "text/markdown")]);
    let own = json!({
        "id": "own", "name": "own.png", "mediaType": "image/png", "data": picture(40, 20)["data"],
    });
    let messages = vec![
        reply("first", "<!-- files:a -->", vec![notes]),
        json!({
            "id": "second", "role": "user", "status": "complete", "images": [own],
            "createdAt": "2026-12-22T10:00:00.000Z",
            "blocks": [{ "type": "markdown", "text": "Look at this" }],
        }),
    ];
    begin(messages, answer_files, cx);
    let made: Rc<RefCell<Option<Entity<ChatPage>>>> = Rc::default();
    let (_, cx) = stage(cx, move |window, cx| {
        let page = made
            .borrow_mut()
            .get_or_insert_with(|| cx.new(|cx| ChatPage::new(window, cx)))
            .clone();
        let page = div().flex().flex_col().size_full().child(page);
        over(crate::kit::page(cx).put(page), cx).into_any_element()
    });
    settle(cx);
    click("document/", "", cx);
    assert_eq!(shown(cx), ("notes.md".into(), Some(0), 1));
    keys("escape", cx);
    // The user's own images are stepped through apart from what replies show.
    click("attached", "/open", cx);
    assert_eq!(shown(cx), ("own.png".into(), Some(0), 1));
    keys("escape", cx);
    assert!(!is_open(cx));
}

#[gpui_kit::test]
fn a_file_opens_by_its_place_and_shows_beside_the_chat(cx: &mut TestAppContext) {
    let (staged, _, cx) = show(everything(), cx);
    answer_files(&staged);
    let open = |message: &str, group: &str, place: usize, cx: &mut VisualTestContext| {
        let (message, group) = (message.to_owned().into(), group.to_owned().into());
        cx.update(|_, cx| open_file(&CHAT.into(), &message, &group, place, cx));
        settle(cx);
    };
    open("first", "b", 1, cx);
    assert_eq!(name(cx), "table.csv");
    keys("escape", cx);
    open("second", "c", 1, cx);
    assert_eq!(name(cx), "one.png vs two.png", "its comparison");
    keys("escape", cx);
    open("first", "none", 0, cx);
    assert!(!is_open(cx));
    let is_beside = |group: &str, place: usize, cx: &mut VisualTestContext| {
        let group = group.to_owned().into();
        cx.update(|_, cx| beside(&CHAT.into(), &"first".into(), &group, place, cx).is_some())
    };
    assert!(is_beside("a", 0, cx) && is_beside("b", 1, cx));
    assert!(!is_beside("a", 1, cx) && !is_beside("none", 0, cx));
}
