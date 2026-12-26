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
    look::arranged::Meters,
    model::{HasModel, Resources},
    reservations,
};
use gpui_kit::{App, SharedString};
use words::Meter;

/// The computer's three meters as the sidebar's foot has them: how busy its processor, its memory and
/// its graphics are, and how many builds wait. Nothing where the computer cannot be read, or one that
/// hosts for others.
pub fn meters(how: Meters, cx: &mut App) -> Option<El> {
    let model = cx.model().clone();
    let workspace = model.workspace.read(cx);
    let here = workspace.installation().filter(|_| workspace.is_ready());
    if here.is_some_and(|here| here.server == Some(true)) {
        return None;
    }
    let platform = here.map(|here| here.platform.clone());
    let usage = platform.as_ref();
    let usage = usage.and_then(|_| Resources::read(&model.resources, cx));
    let meters = match usage {
        Some(usage) => words::meters(&usage),
        // They have their room from the window's first frame, and nothing moves as they are read.
        None => words::unread(platform.as_deref().unwrap_or(std::env::consts::OS)),
    };
    if meters.is_empty() {
        return None;
    }
    let says: Vec<&str> = meters.iter().map(|meter| meter.says.as_str()).collect();
    let title = SharedString::from(format!("This computer: {}", says.join("; ")));
    let waits = reservations::waiting(cx);
    let waits = (waits > 0).then(|| {
        let words = if waits == 1 {
            "1 waits".into()
        } else {
            format!("{waits} wait")
        };
        el("small").child(words)
    });
    let whole = match how {
        Meters::Compact => el("button.meters").children(meters.iter().map(small)),
        Meters::Row | Meters::Full => {
            let all = el("span.loads-in").children(meters.iter().map(full));
            el("button.loads").child(all)
        }
    };
    let whole = whole
        .key("resources-meters")
        .title(title)
        .says("This computer")
        .children(waits);
    Some(whole.press(|_, _, cx| crate::frame::go_usage("computer", cx)))
}

/// A bar that fills upwards, among the buttons.
fn small(own: &Meter) -> El {
    let high = (own.total * 100.).round();
    el("i").child(el("b").style(format!("height:{high}%")))
}

/// A bar with its name and how much is used, of which Agent Studio's part stands out.
fn full(own: &Meter) -> El {
    let part = |of, share: f32| el(of).own("--v", format!("{:.1}%", share * 100.));
    let names = el("span.names").child(el("small").child(own.name));
    let bar = el("span.meter").attr("data-tone", "plain");
    let bar = bar.child(part("i", own.total));
    el("span")
        .child(names.child(el("b").child(own.value.clone())))
        .child(bar.child(part("i.own", own.studio)))
}
