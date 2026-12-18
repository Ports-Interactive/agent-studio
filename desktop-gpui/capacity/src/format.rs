use regex::Regex;
use std::sync::LazyLock;

pub(crate) fn plural<N: std::fmt::Display + PartialEq + From<u8>>(
    count: N,
    one: &str,
    many: &str,
) -> String {
    format!("{count} {}", if count == N::from(1) { one } else { many })
}

pub fn elapsed(ms: u64) -> String {
    let seconds = ms / 1000;
    let minutes = seconds / 60;
    if seconds < 60 {
        format!("{seconds}s")
    } else if minutes < 60 {
        format!("{minutes}m {}s", seconds % 60)
    } else {
        format!("{}h {}m", minutes / 60, minutes % 60)
    }
}

pub fn bytes(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let (base, unit) = if n < (1 << 20) {
        (1 << 10, "KB")
    } else if n < (1 << 30) {
        (1 << 20, "MB")
    } else {
        (1 << 30, "GB")
    };
    if n < base * 10 {
        let t = (n * 10 + base / 2) / base;
        format!("{}.{} {unit}", t / 10, t % 10)
    } else {
        format!("{} {unit}", (n as f64 / base as f64).round() as u64)
    }
}

/// Preserve raw labels in data. Omit only a leading directory hop in the compact presentation.
pub fn short_label(label: &str) -> std::borrow::Cow<'_, str> {
    static PREFIX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)\x60(?:cd|pushd|set-location)\s+(?:"[^"]*"|'[^']*'|[^\s;&]+)\s*(?:&&|;)\s*([^\s\x60])"#).unwrap()
    });
    PREFIX.replace(label, "\x60$1")
}
