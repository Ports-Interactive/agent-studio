//! The dialogs of a chat's history, over the workspaces of ../workspaces/history.json that the page's
//! scenes show.
use super::{NOW, over};
use agent_studio_native::{
    history,
    model::{HasModel, Model, Place},
};
use gpui_kit::{AnyElement, App, SharedString, Window};
use serde_json::Value;

pub fn open(name: &str, cx: &mut App) {
    let scenes = include_str!("../../workspaces/history.json");
    let scenes: Value = serde_json::from_str(scenes).expect("it is JSON");
    let scene = scenes[name].clone();
    let listings = scene["listings"].clone();
    let chat = scene["conversations"][0]["id"].as_str().unwrap_or_default();
    let chat = SharedString::from(chat.to_owned());
    let staged = Model::stage(scene, NOW, cx);
    staged.answers("list_importable_chats", move |asked| {
        let source = asked["source"].as_str().unwrap_or_default();
        match &listings[source] {
            Value::String(why) => Err(why.clone()),
            listed => Ok(listed.clone()),
        }
    });
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.go(Place::Chat(chat.clone()), cx));
    match name {
        "rewind" => history::rewind(&chat, None, cx),
        name if name.starts_with("import") => history::import(cx),
        _ => history::undo_files(&chat, None, cx),
    }
}

pub fn draw(_: &mut Window, cx: &mut App) -> AnyElement {
    over(cx)
}
