//! The small instruments of the side panel that sum up the context and the limits.
use super::Shown;
use crate::{
    kit::{Child, el, tokens},
    usage::{shown::Limit, stand::filled},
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
        filled(percent.unwrap_or(0.), shown.context_tone()).into(),
        small(of).into(),
    ]
}

/// All of them in words, for whoever points at the instrument.
pub fn limits_told(shown: &Shown) -> String {
    let limits = shown.limits.iter();
    let says = limits.map(|limit| format!("{}: {}", limit.name(), limit.says(shown.now)));
    says.collect::<Vec<_>>().join("\n")
}

/// How each limit stands.
pub fn limits(shown: &Shown) -> Vec<Child> {
    let bar = |limit: &Limit| limit.stand().tile(limit.short());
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
