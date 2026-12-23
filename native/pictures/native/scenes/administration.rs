//! The settings' card of a relay's private workspaces, over the relay of
//! ../workspaces/administration.json.
use super::{NOW, at, over};
use agent_studio_native::{
    administration,
    model::{HasModel, Model, Place},
};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, px};
use serde_json::{Value, json};
use std::sync::Mutex;

pub fn open(cx: &mut App) {
    let scenes = include_str!("../../workspaces/administration.json");
    let scenes: Value = serde_json::from_str(scenes).expect("it is JSON");
    let scene = scenes["administration"].clone();
    let (access, made) = (Mutex::new(scene["access"].clone()), scene["made"].clone());
    let staged = Model::stage(scene, NOW, cx);
    staged.answers("relay_request", move |asked| {
        let mut access = access.lock().expect("nothing failed");
        if asked["method"] == "GET" {
            return Ok(json!({ "status": 200, "body": *access }));
        }
        let workspaces = access["workspaces"].as_array_mut().expect("a list");
        workspaces.push(made["workspace"].clone());
        Ok(json!({ "status": 201, "body": made }))
    });
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.go(Place::Settings, cx));
}

pub fn draw(window: &mut Window, cx: &mut App) -> AnyElement {
    let card = administration::card(window, cx);
    div()
        .size_full()
        .child(at(24., 24.).w(px(800.)).children(card))
        .child(over(cx))
        .into_any_element()
}
