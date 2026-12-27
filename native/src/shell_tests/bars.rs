//! The scrollbars of the whole window under the pointer: each is there to be taken as the pointer comes onto
//! it, one that shows only with the pointer as well.
use super::{
    go,
    keyboard::{PAGES, WORKFLOW},
    open, scene, workspace,
};
use crate::{
    frame,
    model::Place,
    testing::{click, places, settle, thumbs},
};
use gpui_kit::{Modifiers, TestAppContext, VisualTestContext, point, px};

/// Chats of the design's sample world, by their names there: one with a side panel for all it has, one whose
/// reply changed a file, and others.
const CHATS: [&str; 6] = ["tide", "export", "week", "map", "forecast", "readings"];

/// Goes straight onto each thumb there is now, and onto the next from nowhere again. Answers how many there
/// are, of those that go sideways and of the others.
#[track_caller]
fn are_taken(at: &str, cx: &mut VisualTestContext) -> [usize; 2] {
    let mut count = [0; 2];
    for (name, thumb) in places("thumb/", cx) {
        count[usize::from(name.starts_with("thumb/down/"))] += 1;
        for to in [point(px(1.), px(1.)), thumb.center()] {
            cx.simulate_mouse_move(to, None, Modifiers::default());
            cx.run_until_parked();
        }
        let is_there = thumbs(cx).iter().any(|own| own.contains(&thumb.center()));
        assert!(
            is_there,
            "{at}: {name} at {thumb:?} is gone under the pointer"
        );
    }
    count
}

/// Those of its chats, such as of the lines a file was changed in and of tabs that have too little room, and
/// those of its pages.
#[gpui_kit::test]
fn every_scrollbar_of_the_sample_world_is_there_to_be_taken(cx: &mut TestAppContext) {
    let world = workspace("world");
    let chats = CHATS.map(|name| world["names"][name].as_str().expect(name).to_owned());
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
    assert!(
        count.iter().all(|count| *count > 3),
        "it has only {count:?}"
    );
}

#[test]
fn every_scrollbar_of_the_other_windows_is_there_to_be_taken() {
    let work = Some("00000000-0000-4000-8000-000000000502");
    for (app, place) in [
        ("work", work),
        ("screens", None),
        ("workflows", Some(WORKFLOW)),
    ] {
        let mut cx = TestAppContext::single();
        let (_, cx) = scene(app, place, &mut cx);
        are_taken(app, cx);
    }
}
