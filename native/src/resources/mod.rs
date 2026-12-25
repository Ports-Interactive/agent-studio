//! What the computer has left (docs/MIGRATION-2.0.md, ticket 16): the CPU, memory and GPU meters, and what
//! uses them.
//!
//! The model reads the computer (`cx.model().resources`), only while something here shows it.
mod page;
#[cfg(test)]
mod tests;
mod words;

pub use page::{Programs, figures};

use crate::{
    kit::{El, el},
    model::{HasModel, Resources},
    reservations,
};
use gpui_kit::{App, SharedString};

/// The computer's three meters as the sidebar's foot has them: how busy its processor, its memory and
/// its graphics are, and how many builds wait. Nothing where the computer cannot be read, or one that
/// hosts for others.
pub fn small_meters(cx: &mut App) -> Option<El> {
    let model = cx.model().clone();
    let workspace = model.workspace.read(cx);
    let here = workspace.installation().filter(|_| workspace.is_ready());
    if here.is_none_or(|here| here.server == Some(true)) {
        return None;
    }
    let usage = Resources::read(&model.resources, cx)?;
    let meters = words::meters(&usage);
    let says: Vec<&str> = meters.iter().map(|meter| meter.says.as_str()).collect();
    let title = SharedString::from(format!("This computer: {}", says.join("; ")));
    let bars = meters.iter().map(|meter| {
        let high = (meter.total * 100.).round();
        el("i").child(el("b").style(format!("height:{high}%")))
    });
    let waits = reservations::waiting(cx);
    let waits = (waits > 0).then(|| {
        let words = if waits == 1 {
            "1 waits".into()
        } else {
            format!("{waits} wait")
        };
        el("small").child(words)
    });
    let meters = el("button.meters")
        .key("resources-meters")
        .title(title)
        .says("This computer");
    let meters = meters.children(bars).children(waits);
    Some(meters.press(|_, _, cx| crate::frame::go_usage("computer", cx)))
}
