//! The words of the page Time.
use super::choices::Figure;
use crate::{
    format::{self, Look, Millis},
    usage::cost::period::{Range, Unit},
};

/// How long something took, as short as it is told beside others: 45s, 42m, 5h 24m, 585h.
pub fn brief(seconds: f64) -> String {
    let whole = seconds.max(0.).floor() as u64;
    match whole {
        0..60 => format!("{whole}s"),
        60..3600 => format!("{}m", whole / 60),
        3600..360_000 => format!("{}h {}m", whole / 3600, whole / 60 % 60),
        _ => format!("{}h", whole / 3600),
    }
}

/// The same for what may not be known.
pub fn known(seconds: Option<f64>) -> String {
    seconds.map_or("–".into(), brief)
}

/// How much longer or shorter something took: `+1h 52m`, `−8m`, `0`.
pub fn signed(seconds: f64) -> String {
    let long = brief(seconds.abs());
    match seconds {
        _ if seconds.abs() < 1. => "0".into(),
        _ if seconds < 0. => format!("−{long}"),
        _ => format!("+{long}"),
    }
}

/// From one hour to another on the reader's clock: `9 AM – 12 PM`, `9:00 – 12:00`.
pub fn hours(from: Millis, to: Millis) -> String {
    let [from, to] = [from, to].map(|at| {
        let short = format::time(at, Look::Hour);
        // A bare number tells no time.
        match short.contains(char::is_alphabetic) {
            true => short,
            false => format::time(at, Look::Time),
        }
    });
    format!("{from} – {to}")
}

/// How much of a whole something is: `38%`, `<1%`, `0%`.
pub fn share(share: f64) -> String {
    match (share * 100.).round() {
        percent if percent < 1. && share > 0. => "<1%".into(),
        percent => format!("{percent}%"),
    }
}

/// What a period is called in its own picture.
pub fn period(range: Range) -> String {
    match range {
        Range::Today | Range::All => range.name().into(),
        _ => format!("These {}", range.name()),
    }
}

/// What the one before it is called, beside which a figure stands: what adds up is beside as much of it as there was by
/// this time.
pub fn beside(range: Range, figure: Figure) -> String {
    let by_now = !figure.is_of_one() && range != Range::Today;
    let by_now = if by_now { ", by this time" } else { "" };
    match range {
        Range::All => String::new(),
        _ => format!("{}{by_now}", range.before()),
    }
}

/// The same at the beginning of a line.
pub fn before(range: Range, figure: Figure) -> String {
    let words = beside(range, figure);
    let (first, rest) = words.split_at(words.len().min(1));
    format!("{}{rest}", first.to_uppercase())
}

/// A piece of the time, as it is told of the one before.
pub fn one(unit: Unit) -> &'static str {
    match unit {
        Unit::Hour => "the hours",
        Unit::Day => "the day",
        Unit::Week => "the week",
        Unit::Month => "the month",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_short_and_never_say_more_than_was() {
        let told = [
            0.4,
            51.9,
            60.,
            2029.,
            3599.,
            3600.,
            19_440.,
            359_999.,
            15_486_360.,
        ]
        .map(brief);
        let short = [
            "0s", "51s", "1m", "33m", "59m", "1h 0m", "5h 24m", "99h 59m", "4301h",
        ];
        assert_eq!(told, short);
        assert_eq!(known(None), "–");
        assert_eq!(
            [6720., -480., 0.5, -0.5].map(signed),
            ["+1h 52m", "−8m", "0", "0"]
        );
        let shares = [0.384, 0.004, 1., 0.].map(share);
        assert_eq!(shares, ["38%", "<1%", "100%", "0%"]);
    }

    #[test]
    fn periods_are_called_by_what_their_reader_chose() {
        assert_eq!(period(Range::Month), "These 4 weeks");
        assert_eq!(before(Range::Month, Figure::Average), "The 4 weeks before");
        assert_eq!(period(Range::Today), "Today");
        assert_eq!(before(Range::All, Figure::All), "");
        // What adds up has no more of it than this one has by now.
        let all = [Range::Month, Range::Today].map(|range| before(range, Figure::All));
        assert_eq!(
            all,
            ["The 4 weeks before, by this time", "Yesterday by this time"]
        );
    }
}
