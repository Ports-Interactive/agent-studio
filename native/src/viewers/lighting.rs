//! The light every 3D model in the window is drawn with, remembered on this device
//! (src/lib/model-lighting.svelte.ts). Studio is the default, and what the pictures drawn for other
//! devices keep, whatever is chosen here.
use super::{model::Model, shelf};
use crate::{
    model::HasModel,
    ui::{Choice, Picker, icon, picker},
};
use gpui_kit::{App, ElementId, SharedString};
use std::rc::Rc;

/// What the device keeps it under.
const KEPT: &str = "agent-studio.model-lighting";
/// `lightings` in src/lib/model-scene.ts.
const LIGHTINGS: [(&str, &str); 3] = [
    ("studio", "Studio"),
    ("flat", "Flat"),
    ("realistic", "Realistic"),
];

pub fn chosen(cx: &App) -> &'static str {
    let kept = cx.model().device.read(cx).get(KEPT);
    let known = LIGHTINGS.iter().find(|(id, _)| Some(*id) == kept);
    known.map_or(LIGHTINGS[0].0, |(id, _)| id)
}

/// Every model in the window takes the light chosen last, from any of them.
fn choose(lighting: &str, cx: &mut App) {
    let device = cx.model().device.clone();
    let kept = Some(lighting.to_owned());
    device.update(cx, |device, cx| device.set(KEPT, kept, cx));
    for model in shelf::all::<Model>(cx) {
        model.update(cx, |model, cx| model.light(lighting, cx));
    }
}

pub fn lighting_picker(id: impl Into<ElementId>, cx: &App) -> Picker {
    let options = LIGHTINGS.map(|(id, name)| Choice::new(id, name));
    picker(
        id,
        "Lighting",
        Rc::new(options.to_vec()),
        SharedString::from(chosen(cx)),
    )
    .icon(icon("sun", 13.))
    .small()
    .on_change(|lighting, _, cx| choose(lighting, cx))
}
