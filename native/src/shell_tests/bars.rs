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

/// The chats of the design's sample world that are unlike one another.
const CHATS: usize = 18;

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
    let chats = world["conversations"].as_array().expect("its chats").iter();
    let chats = chats.take(CHATS).map(|chat| chat["id"].as_str().unwrap());
    let chats: Vec<String> = chats.map(ToOwned::to_owned).collect();
    let changed = world["names"]["tide"].as_str().unwrap().to_owned();
    let (_, cx) = open(world, Place::Now, cx);
    let mut count = [0; 2];
    let mut at = |name: &str, cx: &mut VisualTestContext| {
        settle(cx);
        let own = are_taken(name, cx);
        count = [count[0] + own[0], count[1] + own[1]];
    };
    for id in chats {
        cx.update(|_, cx| go(Place::Chat(id.clone().into()), cx));
        at(&id, cx);
    }
    cx.update(|_, cx| go(Place::Chat(changed.into()), cx));
    settle(cx);
    click("tab/Changes", cx);
    at("what was changed", cx);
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
