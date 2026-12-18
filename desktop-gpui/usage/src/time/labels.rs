use super::{FamilyTime, TimeReport, TimedAgent, TimedCall, TimedMeasurement};
use crate::display::group;

pub fn format_reply_time(ms: u64) -> String {
    let tenths = ms / 100 + u64::from(ms % 100 >= 50);
    if tenths < 600 {
        return format!("{}.{}s", tenths / 10, tenths % 10);
    }
    let seconds = ms / 1000 + u64::from(ms % 1000 >= 500);
    let hours = seconds / 3600;
    let prefix = if hours > 0 {
        format!("{hours}h ")
    } else {
        String::new()
    };
    format!("{prefix}{}m {}s", seconds / 60 % 60, seconds % 60)
}

pub fn time_mark(ms: u64) -> String {
    let seconds = ms / 1000 + u64::from(ms % 1000 >= 500);
    let minutes = seconds / 60;
    let hours = minutes / 60;
    match (hours, minutes % 60, seconds % 60) {
        (0, 0, s) => format!("{s}s"),
        (0, m, 0) => format!("{m}m"),
        (0, m, s) => format!("{m}m {s}s"),
        (h, 0, _) => format!("{h}h"),
        (h, m, _) => format!("{h}h {m}m"),
    }
}

pub fn time_ticks(total: u64, most: usize) -> Vec<u64> {
    const STEPS: [u64; 17] = [
        1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200, 14400, 43200, 86400,
    ];
    if total == 0 {
        return vec![];
    }
    let minimum = total.div_ceil(most.max(1) as u64);
    let step = STEPS
        .into_iter()
        .map(|s| s * 1000)
        .find(|ms| *ms >= minimum)
        .unwrap_or_else(|| minimum.div_ceil(86_400_000).saturating_mul(86_400_000));
    let end = (u128::from(total) * 93 / 100) as u64;
    (0..=end / step).map(|i| i * step).collect()
}
pub fn time_share(share: f64) -> String {
    let percent = share * 100.;
    if percent > 0. && percent < 1. {
        "<1%".into()
    } else {
        format!("{:.0}%", percent.round())
    }
}
pub fn makeup_text(makeup: &[FamilyTime]) -> String {
    makeup
        .iter()
        .map(|f| format!("{} {}", f.name, time_share(f.share)))
        .collect::<Vec<_>>()
        .join(", ")
}
pub fn measurements_text(readings: &[TimedMeasurement]) -> String {
    let beside = readings.iter().filter(|m| !m.clean).count();
    let count = readings.len();
    let noun = if count == 1 {
        "measurement"
    } else {
        "measurements"
    };
    if beside == 0 {
        format!("{count} {noun}, all clean")
    } else {
        format!("{count} {noun}, {beside} beside other heavy work")
    }
}
pub fn requests_text(report: &TimeReport) -> String {
    let noun = if report.requests == 1 {
        "request"
    } else {
        "requests"
    };
    let mut label = format!("{} model {noun}", group(&report.requests.to_string()));
    if report.retries > 0 {
        label.push_str(&format!(", {} retried", group(&report.retries.to_string())));
    }
    label
}
pub fn timed_call_count(call: &TimedCall) -> String {
    let mut labels = Vec::new();
    if call.count > 1 {
        labels.push(format!("{} times", call.count));
    }
    if call.failed > 0 {
        labels.push(format!("{} failed", call.failed));
    }
    labels.join(", ")
}
pub fn agent_outcome(agent: &TimedAgent) -> &'static str {
    match agent.status.as_str() {
        "running" if agent.background => "In background",
        "running" => "Running",
        "error" => "Failed",
        "blocked" => "Blocked",
        "cancelled" => "Stopped",
        "unknown" => "Unconfirmed",
        _ => "",
    }
}
