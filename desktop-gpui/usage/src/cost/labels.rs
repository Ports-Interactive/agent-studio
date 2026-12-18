use super::{CostCalendar, CostMeasure, CostUnit};
use regex::{Captures, Regex};
use std::sync::LazyLock;
use studio_domain::Provider;

fn capitalize(name: &str) -> String {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    first.to_uppercase().collect::<String>() + chars.as_str()
}
pub fn format_model_name(id: &str) -> String {
    if id.is_empty() {
        return "CLI default".into();
    }
    let base = id.split(['[', '@', ':']).next().unwrap_or(id);
    if let Some((_, name)) = base.split_once("claude-") {
        let mut pieces = name.split('-');
        let family = pieces.next().unwrap_or_default();
        let mut version = pieces.collect::<Vec<_>>();
        if version
            .last()
            .is_some_and(|v| v.len() == 8 && v.bytes().all(|b| b.is_ascii_digit()))
        {
            version.pop();
        }
        if !family.is_empty()
            && family.bytes().all(|b| b.is_ascii_lowercase())
            && !version.is_empty()
            && version
                .iter()
                .all(|v| (1..=2).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_digit()))
        {
            return format!("{} {}", capitalize(family), version.join("."));
        }
    }
    if id
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("gemini-"))
    {
        return id.split('-').map(capitalize).collect::<Vec<_>>().join(" ");
    }
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(^|[- ])([a-z]+)").unwrap());
    WORD.replace_all(id, |captures: &Captures<'_>| {
        let word = &captures[2];
        let name = if word == "gpt" {
            "GPT".to_owned()
        } else {
            capitalize(word)
        };
        format!("{}{name}", &captures[1])
    })
    .into_owned()
}
pub fn cost_model_name(provider: Provider, model: &str) -> String {
    let model = model.trim();
    let id = model.strip_suffix(" (latest)").unwrap_or(model);
    if id.is_empty() || id == "cli default" {
        return "CLI default".into();
    }
    let name = format_model_name(id);
    if provider == Provider::Codex {
        name.replace(' ', "-")
    } else {
        name
    }
}

fn grouped(whole: &str) -> String {
    let mut result = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            result.push(',');
        }
        result.push(c);
    }
    result
}

// Intl.NumberFormat rounds the shortest decimal representation, with ties
// away from zero. Use its decimal digits instead of rounding a binary product.
pub(crate) fn decimal(n: f64, digits: usize, fixed: bool) -> String {
    if !n.is_finite() {
        return "—".into();
    }
    let value = n.abs().to_string();
    let (whole, frac) = value.split_once('.').unwrap_or((&value, ""));
    let places = digits.min(frac.len());
    let mut bytes = whole.as_bytes().to_vec();
    bytes.extend_from_slice(&frac.as_bytes()[..places]);
    bytes.resize(whole.len() + digits, b'0');
    if frac.as_bytes().get(digits).is_some_and(|d| *d >= b'5') {
        let mut carry = true;
        for digit in bytes.iter_mut().rev() {
            if *digit == b'9' {
                *digit = b'0';
            } else {
                *digit += 1;
                carry = false;
                break;
            }
        }
        if carry {
            bytes.insert(0, b'1');
        }
    }
    let raw = String::from_utf8(bytes).unwrap();
    let (whole, frac) = raw.split_at(raw.len() - digits);
    let mut text = if n < 0. { "-".into() } else { String::new() };
    text.push_str(&grouped(whole));
    let frac = if fixed {
        frac
    } else {
        frac.trim_end_matches('0')
    };
    if !frac.is_empty() {
        text.push('.');
        text.push_str(frac);
    }
    text
}

pub fn cost_text(value: Option<f64>, measure: CostMeasure) -> String {
    let Some(v) = value else { return "—".into() };
    if measure == CostMeasure::Cost {
        if v <= 0. {
            return "$0".into();
        }
        if v < 0.005 {
            return "<$0.01".into();
        }
        return format!("${}", decimal(v, if v >= 99.995 { 0 } else { 2 }, true));
    }
    if v <= 0. {
        return "0%".into();
    }
    if v < 0.05 {
        return "<0.1%".into();
    }
    format!("{}%", decimal(v, usize::from(v < 9.95), false))
}

pub fn cost_mark(value: Option<f64>, measure: CostMeasure) -> String {
    let Some(v) = value else { return String::new() };
    if v > 0. && v < 1000. {
        let text = cost_text(value, measure);
        return text.strip_suffix(".00").unwrap_or(&text).to_owned();
    }
    let mut number = v;
    let mut unit = "";
    for suffix in ["K", "M", "B", "T"] {
        if number.abs() < 999.95 {
            break;
        }
        number /= 1000.;
        unit = suffix;
    }
    let short = decimal(number, 1, false);
    if measure == CostMeasure::Cost {
        format!("${short}{unit}")
    } else {
        format!("{short}{unit}%")
    }
}
fn signed(n: f64) -> String {
    let value = (n + 0.5).floor();
    if value > 0. {
        format!("+{value}%")
    } else if value < 0. {
        format!("−{}%", -value)
    } else {
        "0%".into()
    }
}
pub fn cost_change(now: Option<f64>, before: Option<f64>) -> String {
    if let Some((now, was)) = now.zip(before).filter(|(n, b)| *b != 0. && *b >= *n / 10.) {
        signed((now / was - 1.) * 100.)
    } else {
        String::new()
    }
}
pub fn normal_text(percent: Option<f64>) -> String {
    let Some(n) = percent else {
        return "—".into();
    };
    let value = (n + 0.5).floor();
    if value > 0. {
        format!("{value}% more")
    } else if value < 0. {
        format!("{}% less", -value)
    } else {
        "Normal".into()
    }
}
pub fn normal_mark(percent: Option<f64>) -> String {
    percent.map(signed).unwrap_or_default()
}
pub fn hours_text(hours: f64) -> String {
    if hours > 0. && hours < 0.05 {
        return "<0.1 h".into();
    }
    format!("{} h", decimal(hours, usize::from(hours < 99.95), false))
}

pub fn axis_ticks(max: f64, count: usize) -> Vec<f64> {
    let mut ticks = vec![0.];
    if max <= 0. || !max.is_finite() {
        return ticks;
    }
    let rough = max / count.max(1) as f64;
    let unit = 10_f64.powf(rough.log10().floor());
    let Some(step) = [1., 2., 2.5, 5., 10.]
        .map(|k| k * unit)
        .into_iter()
        .find(|n| *n > 0. && *n >= rough * 0.999)
    else {
        return vec![0., max];
    };
    while ticks.last().is_some_and(|n| *n < max * 0.999) {
        let next = ticks.len() as f64 * step;
        ticks.push(format!("{next:.11e}").parse().unwrap_or(next));
    }
    ticks
}
pub fn normal_ticks(values: &[Option<f64>]) -> Vec<f64> {
    let max = values.iter().flatten().fold(20_f64, |n, v| n.max(v.abs()));
    let up = axis_ticks(max, 2);
    up.iter()
        .skip(1)
        .rev()
        .map(|n| -n)
        .chain(up.iter().copied())
        .collect()
}

impl CostCalendar {
    pub fn bucket_names(
        &self,
        start: i64,
        end: i64,
        unit: CostUnit,
        count: usize,
    ) -> (String, String) {
        use crate::DateStyle::*;
        let labels = crate::DateLabels::default();
        let at = self.at(start);
        let fmt = |style| labels.zoned(&at, style);
        match unit {
            CostUnit::Hour => (
                fmt(Hour),
                format!("{} – {}", fmt(Time), labels.zoned(&self.at(end), Time)),
            ),
            CostUnit::Day => (
                fmt(if count <= 7 { ShortWeekday } else { MonthDay }),
                fmt(WeekdayMonthDay),
            ),
            CostUnit::Week => (
                fmt(MonthDay),
                format!(
                    "{} – {}",
                    fmt(MonthDay),
                    labels.zoned(&self.at(end - 1), MonthDay)
                ),
            ),
            CostUnit::Month => (fmt(ShortMonth), fmt(MonthYear)),
        }
    }
}
