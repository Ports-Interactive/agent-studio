//! Numbers and times as the window writes them.
use crate::format;

/// How long something took or takes, in seconds: 45s, 3m 04s, 2h 5m.
pub fn time(seconds: f64) -> String {
    let whole = seconds.max(0.).floor() as u64;
    match whole {
        0..60 => format!("{whole}s"),
        60..3600 => format!("{}m {:02}s", whole / 60, whole % 60),
        _ => format!("{}h {}m", whole / 3600, whole / 60 % 60),
    }
}

/// `count` of something, as `1 file` and `2 files`.
pub fn many(count: usize, one: &str, more: &str) -> String {
    let word = if count == 1 { one } else { more };
    format!("{} {word}", format::count(count as i64))
}

/// Dollars to the cent below a hundred, and whole from there on.
pub fn dollars(value: f64) -> String {
    match value < 100. {
        true => format!("${}", format::english(value, 2)),
        false => format!("${}", format::count(value.round() as i64)),
    }
}

/// So many tokens: 850, 12.5K, 140K, 1.2M.
pub fn tokens(count: f64) -> String {
    let thousands = count / 1000.;
    match thousands {
        t if t >= 1000. => format!("{:.1}M", t / 1000.),
        t if t >= 100. => format!("{}K", t.round()),
        t if t >= 1. => format!("{}K", (t * 10.).round() / 10.),
        _ => format!("{}", count.round()),
    }
}

/// A number with the sign that takes away before it, as wide as the one that adds.
pub fn minus(value: impl std::fmt::Display) -> String {
    format!("\u{2212}{value}")
}
