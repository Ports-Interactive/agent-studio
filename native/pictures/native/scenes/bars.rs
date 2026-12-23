//! What fills a bar by so little, or by so nearly all, that the bar's own round ends cut it.
use super::{Draw, NOW, at};
use agent_studio_native::{
    model::{
        Model,
        resources::{Memory, Split, Usage},
    },
    resources, usage,
};
use gpui_kit::{App, IntoElement, ParentElement, Styled, div, px};
use serde_json::json;
use std::rc::Rc;

/// How full each row is, in percent (scenes/bars.mjs).
const BARS: [f64; 11] = [0.4, 0.9, 1.4, 2., 3., 50., 97., 98.6, 99.4, 99.9, 100.];

pub fn draw(cx: &mut App) -> Draw {
    Model::stage(json!({ "conversations": [] }), NOW, cx);
    Box::new(|_, cx| {
        let rows = BARS.iter().enumerate().flat_map(|(row, share)| {
            let (share, top) = (*share, 20. + row as f32 * 44.);
            let split = |total: f64, studio: f64| Split { total, studio };
            let reading = Rc::new(Usage::of(
                split((share * 2.).min(100.), share),
                Memory {
                    total: 100.,
                    used: 100.,
                    studio: share,
                },
                split(share, 0.),
            ));
            let [bars, slim] = resources::pictured(reading);
            [
                at(20., top)
                    .w(px(180.))
                    .child(usage::pictured_bar(share, None, 0., cx)),
                at(220., top).w(px(180.)).child(usage::pictured_bar(
                    share,
                    Some(share / 2.),
                    share / 2.,
                    cx,
                )),
                at(420., top).w(px(260.)).child(bars),
                at(700., top).child(slim),
                at(760., top)
                    .w(px(180.))
                    .child(usage::pictured_makeup(share, 1., false)),
                at(960., top).w(px(180.)).child(usage::pictured_makeup(
                    100. - share,
                    share / 100.,
                    true,
                )),
            ]
        });
        div().size_full().children(rows).into_any_element()
    })
}
