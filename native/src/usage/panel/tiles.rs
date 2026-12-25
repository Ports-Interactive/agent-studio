//! The small instruments of the side panel that sum up the context and the limits.
use super::Shown;
use crate::{
    kit::{Child, El, el, meter, tokens},
    usage::{limits::Slot, shown::Limit},
};

/// How full the context is.
pub fn context(shown: &Shown) -> Vec<Child> {
    let own = &shown.context;
    let small = |text: String| el("small").child(text);
    let percent = own.percent();
    let value = match percent {
        Some(percent) => format!("{}%", percent.round()),
        None => own.tokens.map_or("–".into(), tokens),
    };
    let of = match (own.tokens, own.capacity) {
        (Some(used), Some(whole)) => format!("{} of {}", tokens(used), tokens(whole)),
        (Some(_), None) => "tokens".into(),
        (None, _) => "Not measured yet".into(),
    };
    vec![
        el("small").child("Context").into(),
        el("b").child(value).into(),
        meter(percent.unwrap_or(0.), None, shown.context_tone()).into(),
        small(of).into(),
    ]
}

/// What a limit is called where there is little room.
fn short(limit: &Limit) -> &'static str {
    match limit.slot {
        Slot::FiveHour => "5h",
        Slot::Weekly => "Week",
        Slot::FableWeekly => "Fable",
    }
}

/// How much of each limit is used.
pub fn limits(shown: &Shown) -> Vec<Child> {
    let bar = |limit: &Limit| -> El {
        let used = limit.used();
        let value = used.map_or("…".into(), |used| format!("{}%", used.round()));
        el("span.tile-bar")
            .attr("data-tone", limit.tone().word())
            .child(el("small").child(short(limit)))
            .child(meter(used.unwrap_or(0.), None, limit.tone()))
            .child(el("b").child(value))
    };
    let name = el("small").child("Limits");
    let bars = shown.limits.iter().map(bar);
    let mut all: Vec<Child> = vec![name.into()];
    all.extend(bars.map(Into::into));
    if all.len() == 1 {
        all.push(el("b").child("–").into());
        all.push(el("small").child("Not reported").into());
    }
    all
}
