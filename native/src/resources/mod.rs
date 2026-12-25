//! What the computer has left (docs/MIGRATION-2.0.md, ticket 16): the CPU, memory and GPU meters, and what
//! uses them.
//!
//! The model reads the computer (`cx.model().resources`), only while something here shows it.
mod chart;
#[cfg(test)]
mod tests;
mod tracker;
mod window;
mod words;

use crate::{
    kit::{El, el},
    look,
    model::{HasModel, Resources},
    reservations,
};
use gpui_kit::{AnyElement, App, IntoElement, SharedString};
use tracker::{Style, Tracker};

/// Opens the window of what uses the computer.
pub use window::open;

/// The meters at the sidebar's foot, as Settings has them: bars over the buttons, or a button among
/// them.
pub enum Meters {
    /// A row of its own, as wide as the foot.
    Bars(AnyElement),
    /// It takes its place in the row as the buttons beside it do: at most 34 pixels wide, and less
    /// where that is short.
    Button(AnyElement),
}

/// The meters over `usage` as bars and as slim ones, for pictures of any reading.
#[cfg(any(feature = "pictures", feature = "checks"))]
pub fn pictured(usage: std::rc::Rc<crate::model::resources::Usage>) -> [AnyElement; 2] {
    [Style::Bars, Style::Compact].map(|style| {
        let usage = usage.clone();
        Tracker { usage, style }.into_any_element()
    })
}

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
        let words = if waits == 1 { "1 waits".into() } else { format!("{waits} wait") };
        el("small").child(words)
    });
    let meters = el("button.meters").key("resources-meters").title(title).says("This computer");
    let meters = meters.children(bars).children(waits);
    Some(meters.press(|_, _, cx| crate::frame::go_usage("computer", cx)))
}

/// The meters, unless Settings turned them off, which reads nothing either, or the computer cannot
/// be read. An app that hosts for others has a window nobody sees, and shows none.
pub fn meters(cx: &mut App) -> Option<Meters> {
    let style = match look::settings(cx).resource_meters.as_str() {
        "off" => return None,
        "bars" => Style::Bars,
        "button" => Style::Button,
        _ => Style::Compact,
    };
    let model = cx.model().clone();
    let workspace = model.workspace.read(cx);
    let here = workspace.installation().filter(|_| workspace.is_ready());
    if here.is_none_or(|here| here.server == Some(true)) {
        return None;
    }
    let usage = Resources::read(&model.resources, cx)?;
    let tracker = Tracker { usage, style }.into_any_element();
    Some(match style {
        Style::Bars => Meters::Bars(tracker),
        Style::Compact | Style::Button => Meters::Button(tracker),
    })
}
