//! The scrollbars of the whole window under the pointer: a thumb is there to be taken as that comes onto it, one
//! that shows only with the pointer as well, and no edge that is dragged lies over it.
use super::{go, keyboard::PAGES, open, scene, workspace};
use crate::{
    frame,
    model::Place,
    testing::{click, place, places, settle, thumbs},
    workflows,
};
use gpui_kit::{Modifiers, Pixels, TestAppContext, VisualTestContext, point, px};

/// Chats of the design's sample world, by their names there: one with a side panel for all it has, one whose
/// reply changed a file, and others.
const CHATS: [&str; 6] = ["tide", "export", "week", "map", "forecast", "readings"];

/// Goes straight onto each thumb there is now, in its middle and at both of its ends, and there from nowhere again.
/// Answers how many there are, of those that go sideways and of the others. Of several of one name it goes onto
/// one.
#[track_caller]
fn are_taken(at: &str, cx: &mut VisualTestContext) -> [usize; 2] {
    let mut count = [0; 2];
    for (name, thumb) in places("thumb/", cx) {
        count[usize::from(name.starts_with("thumb/down/"))] += 1;
        let (begins, ends) = (thumb.origin, thumb.bottom_right());
        let hair = point(px(1.), px(1.));
        for on in [begins + hair, thumb.center(), ends - hair] {
            for to in [point(px(1.), px(1.)), on] {
                cx.simulate_mouse_move(to, None, Modifiers::default());
                cx.run_until_parked();
            }
            let mut all = thumbs(cx).into_iter();
            let has_it = all.any(|(own, has_pointer)| has_pointer && own.contains(&on));
            assert!(
                has_it,
                "{at}: the pointer at {on:?} is not on {name} at {thumb:?}"
            );
        }
    }
    count
}

/// An edge takes the last pixel of what lies at its left, where the bar of that has ended, and five of what lies at
/// its right, where the first arrow of a bar has its middle at the sixth.
#[track_caller]
fn leaves_the_bars_free(edge: &str, begins: Pixels, cx: &mut VisualTestContext) {
    let edge = place(edge, cx).expect("the edge");
    let own = [edge.left(), edge.right()].map(|side| (side - begins).as_f32());
    assert_eq!(own, [-1., 5.]);
}

/// Those of its chats, such as of the lines a file was changed in and of tabs that have too little room, of its
/// pages and of a workflow.
#[gpui_kit::test]
fn the_scrollbars_of_the_sample_world_are_there_to_be_taken(cx: &mut TestAppContext) {
    let world = workspace("world");
    let named = |own: &serde_json::Value| own.as_str().expect("its id").to_owned();
    let chats = CHATS.map(|name| named(&world["names"][name]));
    let flow = named(&world["names"]["flows"]["issues"]);
    let (_, cx) = open(world, Place::Now, cx);
    let mut count = [0; 2];
    let mut at = |name: &str, cx: &mut VisualTestContext| {
        settle(cx);
        let own = are_taken(name, cx);
        count = [count[0] + own[0], count[1] + own[1]];
    };
    for (name, id) in CHATS.into_iter().zip(chats) {
        cx.update(|_, cx| go(Place::Chat(id.into()), cx));
        at(name, cx);
        if name == "tide" {
            let [list, panel] = ["side-box", "panel-box"].map(|name| place(name, cx).unwrap());
            leaves_the_bars_free("grip/sidebar", list.right(), cx);
            leaves_the_bars_free("grip/side panel", panel.left(), cx);
            click("tab/Changes", cx);
            at("what it changed", cx);
        }
    }
    for page in PAGES {
        cx.update(|_, cx| match page.split_once('/') {
            Some(("settings", own)) => frame::go_setting(own.to_owned(), cx),
            Some((_, own)) => frame::go_usage(own.to_owned(), cx),
            None => go(Place::Now, cx),
        });
        at(page, cx);
    }
    cx.update(|_, cx| workflows::open(&flow, cx));
    at("a workflow", cx);
    assert!(
        count.iter().all(|count| *count > 3),
        "it has only {count:?}"
    );
}

/// That of tabs in the head of a panel with too little room for them.
#[gpui_kit::test]
fn the_scrollbar_of_tabs_with_too_little_room_is_there_to_be_taken(cx: &mut TestAppContext) {
    let (_, cx) = scene("work", Some("00000000-0000-4000-8000-000000000502"), cx);
    let bar = place("thumb/across/panel/tabs", cx);
    assert!(bar.is_some(), "they have room enough");
    are_taken("work", cx);
}
