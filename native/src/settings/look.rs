//! How the window looks and what it does, all of which Customize changes: the ways into it, and the looks
//! there are.
use super::parts::section;
use crate::{
    frame,
    kit::{el, go, icon, soft},
    look::{
        self, HasLook,
        arranged::{Arranged, Look},
    },
};
use gpui_kit::{App, AppContext as _, Context, Entity, IntoElement, Render, SharedString, Window};
use serde_json::Value;

pub(super) struct Looks;

/// Whether the window looks as `look` has it, whatever it does.
fn wears(now: &Arranged, look: &Value) -> bool {
    let mut worn = Arranged::of(look);
    (worn.acts, worn.keys) = (now.acts.clone(), now.keys.clone());
    worn == *now
}

impl Looks {
    pub(super) fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|_| Self)
    }
}

impl Render for Looks {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let customize = el("button.go")
            .key("customize")
            .child(icon("paintbrush", 16.))
            .child("Customize")
            .press(|_, _, cx| frame::customize("", cx));
        let behavior = el("button.soft")
            .key("behavior")
            .child(icon("mouse-pointer-2", 16.))
            .child("Behavior")
            .press(|_, _, cx| frame::customize("do", cx));
        let now = cx.own();
        let looks = look::arranged::LOOKS.iter().map(|own: &'static Look| {
            let chosen = wears(&now, &(own.own)());
            soft(own.name)
                .key(SharedString::from(format!("look/{}", own.id)))
                .pressed(chosen)
                .class_if(chosen, "on")
                .press(move |_, _, cx| look::wear(&(own.own)(), cx))
        });
        section("look")
            .child(el("div.acts").child(customize).child(behavior))
            .child(el("h4").child("Looks"))
            .child(el("div.acts").children(looks))
    }
}
