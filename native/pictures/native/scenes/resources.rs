//! What this computer has left: the meters at the sidebar's foot and the window of who uses it, over the
//! readings the page's side has (workspaces/resources.json).
use super::{Draw, NOW, at, over};
use agent_studio_native::{
    look::{self, HasLook},
    model::Model,
    resources::{self, Meters},
};
use gpui_kit::{App, IntoElement, ParentElement, Styled, Window, div, px};
use serde_json::Value;

const READINGS: &str = include_str!("../../workspaces/resources.json");

/// An app that reads this computer so.
fn stage(cx: &mut App) {
    let data: Value = serde_json::from_str(READINGS).unwrap();
    let usage = data["usage"].clone();
    let mut workspace = data;
    workspace["installation"] = serde_json::json!({
        "id": "win", "computerId": "pc", "name": "Desktop", "platform": "windows",
    });
    let staged = Model::stage(workspace, NOW, cx);
    staged.answers("resource_usage", move |_| Ok(usage.clone()));
}

/// The foot of a sidebar with the meters in each of their styles.
pub fn meters(cx: &mut App) -> Draw {
    stage(cx);
    Box::new(|_: &mut Window, cx: &mut App| {
        let look = cx.look();
        let settings = look::settings(cx).resource_meters.clone();
        let foot = |top: f32| {
            at(24., top)
                .w(px(232.))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(2.))
                .pt(px(8.))
                .pb(px(10.))
                .border_t_1()
                .border_color(look.border)
        };
        let drawn = match (settings.as_str(), resources::meters(cx)) {
            (_, Some(Meters::Bars(row))) => Some(foot(24.).child(row)),
            (_, Some(Meters::Button(button))) => Some(foot(24.).child(button)),
            _ => None,
        };
        div().children(drawn).into_any_element()
    })
}

/// The window of who uses the computer.
pub fn window(cx: &mut App) -> Draw {
    stage(cx);
    resources::open(cx);
    Box::new(|_, cx| over(cx))
}
