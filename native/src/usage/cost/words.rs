//! The words and marks of the report's amounts, days and hours (src/lib/cost-report.ts).
use super::{
    clock::{self, HOUR},
    period::{Bucket, Unit},
    rows::Measure,
};
use crate::{
    format::{self, Look, Millis},
    usage::words::{dollars, round},
};
use gpui_kit::SharedString;

const DAY: Millis = 24 * HOUR;

/// `$12,345`, `$38.20`, `<$0.01`; `2.4%`, `1,420%` (`costText`).
pub fn amount(value: Option<f64>, measure: Measure) -> String {
    let Some(value) = value else {
        return "—".into();
    };
    match measure {
        Measure::Cost if value <= 0. => "$0".into(),
        Measure::Cost if value < 0.005 => "<$0.01".into(),
        Measure::Cost => dollars(value, if value >= 99.995 { 0 } else { 2 }),
        Measure::Limit(_) if value <= 0. => "0%".into(),
        Measure::Limit(_) if value < 0.05 => "<0.1%".into(),
        Measure::Limit(_) => {
            let places = if value < 9.95 { 1 } else { 0 };
            format!("{}%", format::english(value, places))
        }
    }
}

/// The same where there is little room, as on an axis: `$1.2K`, `1.4K%` (`costMark`).
pub fn mark(value: Option<f64>, measure: Measure) -> String {
    let Some(known) = value else {
        return String::new();
    };
    if known > 0. && known < 1000. {
        let text = amount(value, measure);
        return text.strip_suffix(".00").unwrap_or(&text).into();
    }
    let short = format::compact(known.abs());
    let minus = if known < 0. { "-" } else { "" };
    match measure {
        Measure::Cost => format!("{minus}${short}"),
        Measure::Limit(_) => format!("{minus}{short}%"),
    }
}

fn signed(percent: f64) -> String {
    let whole = round(percent);
    match () {
        () if whole > 0. => format!("+{whole}%"),
        () if whole < 0. => format!("−{}%", -whole),
        () => "0%".into(),
    }
}

/// How far an amount moved from the period before, as `+18%`: nothing when there is none to compare
/// with, or so little that the share says only that (`costChange`).
pub fn change(now: Option<f64>, before: Option<f64>) -> String {
    match now.zip(before) {
        Some((now, before)) if before != 0. && before >= now / 10. => {
            signed((now / before - 1.) * 100.)
        }
        _ => String::new(),
    }
}

/// How far an hour is from normal: `15% more`, `4% less`, `Normal` (`normalText`).
pub fn normal(percent: Option<f64>) -> String {
    let Some(percent) = percent else {
        return "—".into();
    };
    let whole = round(percent);
    match () {
        () if whole > 0. => format!("{whole}% more"),
        () if whole < 0. => format!("{}% less", -whole),
        () => "Normal".into(),
    }
}

/// The same where there is little room, as on an axis: `+15%`, `−4%`.
pub fn normal_mark(percent: Option<f64>) -> String {
    percent.map(signed).unwrap_or_default()
}

/// Round values up an axis, from 0 to the first that covers `most` (`axisTicks`).
pub fn ticks(most: f64, count: f64) -> Vec<f64> {
    if most.is_nan() || most <= 0. {
        return vec![0.];
    }
    let rough = most / count;
    let unit = 10f64.powf(rough.log10().floor());
    let steps = [1., 2., 2.5, 5., 10.].map(|step| step * unit);
    let step = steps.into_iter().find(|step| *step >= rough * 0.999);
    let step = step.unwrap_or(10. * unit);
    let mut ticks = vec![0.];
    while ticks[ticks.len() - 1] < most * 0.999 {
        // Without a tail of floating point.
        let tick = ticks.len() as f64 * step;
        ticks.push(format!("{tick:.11e}").parse().unwrap_or(tick));
    }
    ticks
}

/// Round values both ways from normal, to the first that covers the furthest of these: at least
/// 20%, so that small differences look small (`normalTicks`).
pub fn normal_ticks(values: impl Iterator<Item = Option<f64>>) -> Vec<f64> {
    let furthest = values.flatten().map(f64::abs).fold(20., f64::max);
    let up = ticks(furthest, 2.);
    let down = up[1..].iter().rev().map(|tick| -tick);
    down.chain(up.iter().copied()).collect()
}

/// `4.2 h`, `<0.1 h` (`hoursText`).
pub fn hours(hours: f64) -> String {
    if hours > 0. && hours < 0.05 {
        return "<0.1 h".into();
    }
    let places = if hours < 99.95 { 1 } else { 0 };
    format!("{} h", format::english(hours, places))
}

/// An hour of the day on the reader's clock: `10 AM`, or `10`.
pub fn hour_label(hour: usize) -> String {
    format::time(clock::some_monday() + hour as Millis * HOUR, Look::Hour)
}

fn between(from: Millis, to: Millis) -> String {
    let [from, to] = [from, to].map(|at| format::time(at, Look::Time));
    format!("{from} – {to}")
}

/// The same whole: `10:00 AM – 11:00 AM`, or `10:00 – 11:00`.
pub fn hour_span(hour: usize) -> String {
    let from = clock::some_monday() + hour as Millis * HOUR;
    between(from, from + HOUR)
}

/// A day of the week, Monday first.
pub fn weekday(weekday: usize, look: Look) -> String {
    format::time(clock::some_monday() + weekday as Millis * DAY, look)
}

/// A column's name: under it, where there is room, and whole (`bucketNames`).
pub fn named(bucket: &Bucket, unit: Unit, count: usize) -> (SharedString, SharedString) {
    let (from, to) = (bucket.span.from, bucket.span.to);
    let on = |at: Millis, look: Look| format::time(at, look);
    let (mark, title) = match unit {
        Unit::Hour => (on(from, Look::Hour), between(from, to)),
        Unit::Day => {
            let look = if count <= 7 {
                Look::ShortWeekday
            } else {
                Look::MonthDay
            };
            (on(from, look), on(from, Look::LongWeekdayMonthDay))
        }
        Unit::Week => {
            let first = on(from, Look::MonthDay);
            let title = format!("{first} – {}", on(to - 1, Look::MonthDay));
            (first, title)
        }
        Unit::Month => (on(from, Look::Month), on(from, Look::MonthYear)),
    };
    (mark.into(), title.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Measure = Measure::Limit(0);

    #[test]
    fn amounts_are_written_whole_and_short() {
        let dollars = [
            (12_345.4, "$12,345", "$12.3K"),
            (99.996, "$100", "$100"),
            (38.2, "$38.20", "$38.20"),
            (5., "$5.00", "$5"),
            (0.004, "<$0.01", "<$0.01"),
            (0., "$0", "$0"),
            (1000., "$1,000", "$1K"),
        ];
        for (value, whole, short) in dollars {
            assert_eq!(amount(Some(value), Measure::Cost), whole);
            assert_eq!(mark(Some(value), Measure::Cost), short);
        }
        let points = [
            (2.44, "2.4%", "2.4%"),
            (3., "3%", "3%"),
            (9.96, "10%", "10%"),
            (1420.2, "1,420%", "1.4K%"),
            (0.01, "<0.1%", "<0.1%"),
            (0., "0%", "0%"),
        ];
        for (value, whole, short) in points {
            assert_eq!(amount(Some(value), LIMIT), whole);
            assert_eq!(mark(Some(value), LIMIT), short);
        }
        assert_eq!(
            (amount(None, LIMIT), mark(None, LIMIT)),
            ("—".into(), "".into())
        );
        assert_eq!(hours(0.02), "<0.1 h");
        assert_eq!(hours(4.24), "4.2 h");
        assert_eq!(hours(1234.5), "1,235 h");
    }

    #[test]
    fn a_change_is_told_where_there_was_enough_before() {
        assert_eq!(change(Some(118.), Some(100.)), "+18%");
        assert_eq!(change(Some(50.), Some(100.)), "−50%");
        assert_eq!(change(Some(100.), Some(100.)), "0%");
        assert_eq!(change(Some(100.), Some(9.)), "");
        assert_eq!(change(Some(100.), None), "");
        assert_eq!(normal(Some(15.2)), "15% more");
        assert_eq!(normal(Some(-4.)), "4% less");
        assert_eq!(normal(Some(0.2)), "Normal");
        assert_eq!(
            (normal_mark(Some(-4.)), normal_mark(None)),
            ("−4%".into(), "".into())
        );
    }

    #[test]
    fn an_axis_has_round_values() {
        assert_eq!(ticks(0., 4.), [0.]);
        assert_eq!(ticks(100., 4.), [0., 25., 50., 75., 100.]);
        assert_eq!(ticks(3.1, 4.), [0., 1., 2., 3., 4.]);
        assert_eq!(ticks(0.7, 4.), [0., 0.2, 0.4, 0.6, 0.8]);
        let normal = |values: &[f64]| normal_ticks(values.iter().copied().map(Some));
        assert_eq!(normal(&[3., -4.]), [-20., -10., 0., 10., 20.]);
        assert_eq!(normal(&[-45.]), [-50., -25., 0., 25., 50.]);
    }

    #[test]
    fn hours_and_days_are_named_by_the_readers_clock() {
        format::set_locale("en-US");
        let plain = |text: String| text.replace('\u{202f}', " ");
        assert_eq!(plain(hour_label(22)), "10 PM");
        assert_eq!(plain(hour_span(9)), "9:00 AM – 10:00 AM");
        assert_eq!(weekday(6, Look::ShortWeekday), "Sun");
        assert_eq!(weekday(0, Look::Weekday), "Monday");
    }
}
