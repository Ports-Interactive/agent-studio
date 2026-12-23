//! What an agent is given, over the workspaces of ../workspaces/context.json that the page's scenes show.
use super::{NOW, over};
use agent_studio_native::{
    context,
    model::{HasModel, Model, Place, sources::Selection},
};
use gpui_kit::{AnyElement, App, Window};
use serde_json::Value;

/// Opens Model context over the scene's chat.
pub fn open(name: &str, cx: &mut App) {
    let scenes = include_str!("../../workspaces/context.json");
    let scenes: Value = serde_json::from_str(scenes).expect("it is JSON");
    let scene = scenes[name].clone();
    let chat = scene["conversations"][0]["id"].as_str().unwrap_or_default();
    let chat = Place::Chat(chat.to_owned().into());
    let fails = scene["fails"].as_str().map(str::to_owned);
    let staged = Model::stage(scene, NOW, cx);
    let model = cx.model().clone();
    model.nav.update(cx, |nav, cx| nav.go(chat, cx));
    let Some(error) = fails else {
        return context::open(cx);
    };
    // Read once and no more, after the workspace is told of: what is known of its accounts goes then.
    cx.spawn(async move |cx| {
        let read = cx.update(|cx| {
            let workspace = model.workspace.read(cx);
            let next = model.next.read(cx);
            let selection = Selection::next(workspace, next, cx).expect("a chat shows");
            let sources = &model.sources;
            sources.update(cx, |sources, cx| sources.read(&selection, cx))
        });
        let _ = read.await;
        staged.answers("read_context", move |_| Err(error.clone()));
        cx.update(context::open);
    })
    .detach();
}

pub fn draw(_: &mut Window, cx: &mut App) -> AnyElement {
    over(cx)
}
