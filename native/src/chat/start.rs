//! A chat that has no message yet: the projects it can work in over the message box, and where it makes
//! a workflow, of which kind.
use super::folders;
use crate::{
    composer::Composer,
    frame,
    kit::{El, el, icon, scrolled_by, standing, tabs},
    model::HasModel,
    workflows::{self, Preset},
};
use gpui_kit::{
    App, Entity, ExternalImages, ExternalPaths, ExternalText, InteractiveElement as _,
    ScrollHandle, SharedString, Window, div, px,
};

/// The page of a new chat, whose column is `wide` wide. `scroll` is where it was scrolled to.
pub fn start(
    composer: &Entity<Composer>,
    wide: f32,
    scroll: &ScrollHandle,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let view = el("div.view")
        .key("chat")
        .role("region")
        .says("New chat")
        .child(frame::page_head("New chat", None, Vec::new(), window, cx))
        .child(begin(composer, wide, scroll, window, cx));
    taking(view, composer, cx)
}

/// `view`, which shows a chat that has no message yet, with what is dropped on it taken into its message.
pub fn taking(view: El, composer: &Entity<Composer>, cx: &mut App) -> El {
    let takes_drops = composer.read(cx).takes_drops(cx);
    let text = composer.clone();
    let drops = (takes_drops && cx.has_active_drag()).then(|| drops(composer, cx));
    // A field under the pointer takes the text before the chat does.
    view.can_drop(move |_, _, _| takes_drops)
        .on_drop(move |own: &ExternalText, window, cx| {
            text.update(cx, |composer, cx| composer.drop_text(own, window, cx));
        })
        .children(drops)
}

/// What a new chat shows in a column `wide` wide: its projects over the message box.
pub fn begin(
    composer: &Entity<Composer>,
    wide: f32,
    scroll: &ScrollHandle,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let flow = cx
        .model()
        .next
        .read(cx)
        .scratch()
        .and_then(|scratch| scratch.flow.clone());
    // One that changes a workflow works where that does.
    let places = flow
        .as_ref()
        .is_none_or(|flow| flow.id.is_none())
        .then(|| folders::places(cx));
    let kind = flow
        .filter(|flow| flow.id.is_none())
        .map(|flow| flow.mission);
    let kinds = kind.map(|dynamic| {
        let list = vec![
            (
                false,
                "Static".into(),
                Some("The same steps each time".into()),
            ),
            (true, "Dynamic".into(), Some("A goal".into())),
        ];
        tabs("Kind", &dynamic, list, |dynamic, _, cx| {
            workflows::choose_kind(dynamic, cx)
        })
        .class("evenly")
        .key("welcome/kind")
    });
    let presets = kind.is_some_and(|dynamic| !dynamic).then(|| {
        let presets = Preset::ALL.map(|preset| {
            el("button.soft.small")
                .key(SharedString::from(format!("welcome/{}", preset.name())))
                .child(icon(preset.icon(), 14.))
                .child(preset.name())
                .press(move |_, _, cx| workflows::start_preset(preset, cx).detach())
        });
        el("div.acts")
            .role("group")
            .says("Start from")
            .children(presets)
    });
    let of = standing(cx);
    let column = el("div.col")
        .children(places)
        .children(kinds)
        .children(presets)
        .put(composer.clone().kept(px(wide), of));
    scrolled_by(
        "welcome",
        scroll,
        el("div.start").key("welcome").child(column),
        window,
        cx,
    )
}

/// Takes the files and the pictures dragged over a chat's page, its message box as well, and says so.
pub(super) fn drops(composer: &Entity<Composer>, cx: &mut App) -> El {
    use gpui_kit::prelude::*;
    let says = composer.read(cx).takes_files(cx);
    let (files, images) = (composer.clone(), composer.clone());
    let overlay = div()
        .absolute()
        .inset_0()
        .invisible()
        // By itself, not as one of a group: GPUI asks after the pointer only for what has such a style of its own.
        .drag_over::<ExternalPaths>(|style, _, _, _| style.visible())
        .drag_over::<ExternalImages>(|style, _, _, _| style.visible())
        // Down to the end of the message box, which takes them as well.
        .child(el("div.dropping").style("bottom:16px").child(says));
    let own = div()
        .id("chat/drops")
        .size_full()
        .on_drop(move |own: &ExternalPaths, window, cx| {
            let own = own.paths().to_vec();
            files.update(cx, |composer, cx| composer.drop_files(own, window, cx));
        })
        .on_drop(move |own: &ExternalImages, window, cx| {
            images.update(cx, |composer, cx| composer.drop_images(own, window, cx));
        })
        .child(overlay);
    // One the sheet places, so that it is drawn over all the others it places.
    el("div.drops").put(own)
}
