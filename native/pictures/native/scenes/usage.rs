//! What accounts used, over workspaces/usage.json: the panel under the composer for each state of a
//! chat, chosen by the squares at the foot, and the bars of lists, cards and pools.
use super::at;
use agent_studio_native::{
    look::HasLook,
    model::{HasModel, Model, Place},
    ui::measured,
    usage,
};
use gpui_kit::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use serde_json::Value;

/// The workspace, and its time.
pub fn stage(cx: &mut App) {
    let workspace = include_str!("../../workspaces/usage.json");
    let workspace: Value = serde_json::from_str(workspace).expect("it is JSON");
    Model::stage(workspace, super::NOW, cx);
    usage::start(cx);
    show("301", cx);
}

fn id(number: &str) -> SharedString {
    format!("00000000-0000-4000-8000-{number:0>12}").into()
}

fn show(chat: &str, cx: &mut App) {
    let place = match chat {
        "new" => Place::NewChat,
        chat => Place::Chat(id(chat)),
    };
    let model = cx.model().clone();
    model.nav.update(cx, |nav, cx| nav.go(place, cx));
}

const CHATS: [&str; 6] = ["301", "302", "303", "304", "305", "new"];

pub fn panel(window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let choices = CHATS.iter().enumerate().map(|(place, chat)| {
        let square = div()
            .id(*chat)
            .size(px(14.))
            .bg(look.border)
            .on_click(move |_, _, cx| show(chat, cx));
        at(20. + 20. * place as f32, 690.).child(measured(format!("show/{chat}"), square))
    });
    let choices: Vec<_> = choices.collect();
    // `.composer-area`, with a box where the composer is.
    let composer = div()
        .absolute()
        .left(px(0.))
        .bottom(px(59.))
        .w(px(880.))
        .px(px(40.))
        .pt(px(10.))
        .pb(px(14.))
        .child(
            div()
                .h(px(60.))
                .border_1()
                .border_color(look.border_strong)
                .rounded(look.radius_2xl)
                .bg(look.surface_1),
        )
        .children(usage::panel(window, cx));
    div()
        .size_full()
        .relative()
        .children(choices)
        .child(composer)
        .into_any_element()
}

