//! How the window looks and what it does, all of which Customize changes: the ways into it, the looks there
//! are, and keeping, copying and pasting one, as Customize has them.
use super::parts::section;
use crate::{
    customize::{self, copy_look, keep_look, paste},
    frame,
    kit::{el, icon, soft},
};
use gpui_kit::{App, AppContext as _, Context, Entity, IntoElement, Render, Window};

pub(super) struct Looks(customize::Looks);

impl Looks {
    pub(super) fn new(cx: &mut App) -> Entity<Self> {
        let looks = customize::Looks::new(cx);
        cx.new(|_| Self(looks))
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
        let keeps = soft("Keep this look").key("look-keep");
        let copies = soft("Copy as text").key("look-copy");
        let pastes = soft("Paste a look").key("look-paste");
        section("look")
            .child(el("div.acts").child(customize).child(behavior))
            .child(el("h4").child("Looks"))
            .child(self.0.gallery(cx).0)
            .child(
                el("div.acts")
                    .child(keeps.press(|_, window, cx| keep_look(window, cx)))
                    .child(copies.press(|_, _, cx| copy_look(cx)))
                    .child(pastes.press(|_, window, cx| paste(false, window, cx))),
            )
    }
}
