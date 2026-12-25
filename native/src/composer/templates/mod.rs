//! Input templates (InputTemplates.svelte): texts the user keeps on every device, whose fields they
//! fill in before one goes into a message.
mod dialog;
pub mod fields;

pub use dialog::{fill, open};

use crate::model::{
    HasModel,
    settings::{InputTemplate, list_of},
};
use gpui_kit::App;
use serde_json::json;

/// Saves `template` in place of `previous`, beside the others where there is none, or takes `previous`
/// away. What is no longer as it was when it was opened stays (`updateInputTemplate`).
fn change(
    template: Option<InputTemplate>,
    previous: Option<&InputTemplate>,
    cx: &mut App,
) -> Result<(), &'static str> {
    let workspace = cx.model().workspace.clone();
    let id = previous.or(template.as_ref()).map(|it| it.id.clone());
    let kept = &workspace.read(cx).settings().input_templates;
    if kept.iter().find(|held| Some(&held.id) == id.as_ref()) != previous {
        return Err(
            "This template changed on another device. Reopen it from the library before editing.",
        );
    }
    workspace.update(cx, |workspace, cx| {
        workspace.change_settings(
            |raw| {
                let list = list_of(raw, "inputTemplates");
                let at = previous
                    .and_then(|previous| list.iter().position(|held| held["id"] == *previous.id));
                match (template, at) {
                    (Some(template), Some(at)) => list[at] = json!(template),
                    (Some(template), None) => list.push(json!(template)),
                    (None, Some(at)) => _ = list.remove(at),
                    (None, None) => {}
                }
            },
            cx,
        );
    });
    Ok(())
}
