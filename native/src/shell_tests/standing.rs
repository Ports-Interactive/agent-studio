//! What was there before while the place that is gone to is still read (`shell/shown.rs`): it stays
//! whole, web pages and all, answers no press, and finishes fading in.
use super::{
    chat, chats_of, go, open,
    swaps::{Tour, frame, frames},
    workspace,
};
use crate::{
    model::{HasModel, Place, staged::Staged},
    panels::{self, Beside},
    testing::{place, settle},
    usage,
};
use gpui_kit::{Modifiers, TestAppContext, VisualTestContext, WindowVisibility};
use serde_json::{Value, json};
use std::time::Duration;

/// A chat whose last reply has `more` beside its words.
fn replied(id: &str, more: Value) -> Value {
    let mut chat = chat(id, "09:00", json!({}));
    let more = more.as_object().cloned().unwrap_or_default();
    chat["messages"][1].as_object_mut().unwrap().extend(more);
    chat
}

fn at(id: &str) -> Place {
    Place::Chat(id.to_owned().into())
}

/// Goes to each of the plain chats `names`, so that the window holds none of those before them whole.
fn passes_by(names: &[&str], cx: &mut VisualTestContext) {
    for name in names {
        cx.update(|_, cx| go(at(name), cx));
        settle(cx);
    }
}

const PLAIN: [&str; 6] = ["one", "two", "three", "four", "five", "six"];

fn plain() -> Vec<Value> {
    PLAIN.map(|id| chat(id, "08:00", json!({}))).into()
}

/// Goes from what shows to the chat `id`, which is read only a while later, and stays a moment on the
/// way.
fn waits_for(id: &str, tour: &mut Tour, staged: &Staged) {
    staged.holds("adopt_chats");
    tour.does(&format!("{id} is read"), |cx| {
        cx.update(|_, cx| go(at(id), cx));
        for _ in 0..30 {
            frame(cx);
        }
        staged.goes_on("adopt_chats");
    });
}

#[gpui_kit::test]
fn a_place_that_stands_fades_in_to_its_end(cx: &mut TestAppContext) {
    let (staged, cx) = open(chats_of(plain(), json!({})), at("one"), cx);
    passes_by(&["two", "three", "four", "five", "six"], cx);
    // How much of the card shows: what else fades is smaller.
    let faded = |cx: &mut VisualTestContext| {
        cx.update(|window, _| {
            let half = window.viewport_size().width.as_f32() * window.scale_factor() / 2.;
            let groups = window.rendered_scene().group_opacities.iter();
            let groups = groups.filter(|edge| edge.bounds.size.width.as_f32() > half);
            groups.filter_map(|edge| edge.opacity).fold(1., f32::min)
        })
    };
    // From a page to a chat, and on to another before that has come all the way.
    for from in [Place::Settings, at("six")] {
        cx.update(|_, cx| go(Place::Connections, cx));
        settle(cx);
        cx.update(|_, cx| go(from.clone(), cx));
        for _ in 0..10 {
            frame(cx);
        }
        assert!(faded(cx) < 1., "{from:?} fades in");
        staged.holds("adopt_chats");
        cx.update(|_, cx| go(at("one"), cx));
        for _ in 0..50 {
            frame(cx);
        }
        assert_eq!(faded(cx), 1., "{from:?} stands");
        let shows =
            cx.update(|window, _| window.debug_bounds().keys().cloned().collect::<Vec<_>>());
        assert!(shows.contains(&format!("shown {from:?}")), "{shows:?}");
        staged.goes_on("adopt_chats");
        settle(cx);
        passes_by(&["two", "three", "four", "five", "six"], cx);
    }
}
