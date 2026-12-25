//! What a sub-agent was asked, did and found, inside the panel (`panels/subagent.rs`).
use super::{Inside, Of};
use crate::{
    frame::At,
    kit::el,
    panels::{SidePanels, Viewer, subagent},
};
use gpui_kit::{App, IntoElement as _, ParentElement as _, Styled as _, Window, div, px};

pub fn inside(of: &Of, at: &At, window: &mut Window, cx: &mut App) -> Option<Inside> {
    let sides = SidePanels::of(cx);
    let viewer = sides.update(cx, |sides, cx| sides.viewer(&of.id, at, cx));
    let Some(Viewer::Agent(own)) = viewer else {
        return Some(Inside {
            name: "Agent".into(),
            bare: false,
            children: vec![el("p.none").child("This agent is gone.").into()],
        });
    };
    let name = own.read(cx).name(cx);
    let column = subagent::draw(&own, of.wide, window, cx)?;
    let whole = div()
        .flex_1()
        .min_h(px(0.))
        .child(column)
        .into_any_element();
    Some(Inside {
        name,
        bare: true,
        children: vec![whole.into()],
    })
}
