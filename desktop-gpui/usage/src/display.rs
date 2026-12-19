//! Presentation values separate estimates from provider-reported costs.
use crate::{DateLabels, DateStyle, UsageSnapshot, pace::DAY, reset_time, windows::device_zone};
use jiff::{Timestamp, Zoned};
use serde::Serialize;
use serde_json::Value;
use studio_domain::Provider;

pub const CODEX_CREDIT_USD_RATE: f64 = 0.04;
const UNREPORTED: &str = "Not reported";

pub(crate) fn local(time: u64) -> Option<Zoned> {
    Some(
        Timestamp::from_millisecond(time.try_into().ok()?)
            .ok()?
            .to_zoned(device_zone()),
    )
}

pub(crate) fn clock(time: u64, now: u64) -> Option<String> {
    let at = local(time)?;
    let today = local(now)?;
    let labels = DateLabels::default();
    let clock = labels.zoned(&at, DateStyle::Time24);
    Some(if at.date() == today.date() {
        clock
    } else {
        format!("{}, {clock}", labels.zoned(&at, DateStyle::Weekday))
    })
}

pub fn reset_label(value: &Value, now: u64) -> String {
    let Some(time) = reset_time(value) else {
        return "Reset time not reported".into();
    };
    if time <= now {
        "Reset due · awaiting update".into()
    } else {
        clock(time, now)
            .map(|s| format!("Resets {s}"))
            .unwrap_or_else(|| "Reset time not reported".into())
    }
}

pub fn checked_label(checked_at: u64, now: u64) -> String {
    let time = checked_at.saturating_mul(1000);
    let (Some(at), Some(today)) = (local(time), local(now)) else {
        return "Not checked".into();
    };
    let labels = DateLabels::default();
    let clock = labels.zoned(&at, DateStyle::PaddedTime);
    if at.date() == today.date() {
        return format!("Checked {clock}");
    }
    let style = if now.saturating_sub(time) < 6 * DAY {
        DateStyle::Weekday
    } else {
        DateStyle::MonthDay
    };
    format!("Checked {}, {clock}", labels.zoned(&at, style))
}

pub(crate) fn group(n: &str) -> String {
    let mut output = String::with_capacity(n.len() + n.len() / 3);
    for (index, digit) in n.chars().enumerate() {
        if index > 0 && (n.len() - index).is_multiple_of(3) {
            output.push(',');
        }
        output.push(digit);
    }
    output
}

/// Start with the shortest round-tripping decimal. Truncating f64 * 100
/// directly would lose a cent for balances such as 1.15.
fn number(value: f64, min: usize, max: usize, truncate: bool) -> String {
    let sign = if value.is_sign_negative() { "-" } else { "" };
    let mut digits = value.abs().to_string();
    let mut fraction = if let Some(dot) = digits.find('.') {
        let s = digits.split_off(dot + 1);
        digits.pop();
        s
    } else {
        String::new()
    };
    if !truncate && fraction.as_bytes().get(max).is_some_and(|d| *d >= b'5') {
        let mut combined = digits.clone() + &fraction[..max];
        let mut ticks = 0;
        while combined.ends_with('9') {
            combined.pop();
            ticks += 1;
        }
        let last = combined.pop().map_or('1', |c| (c as u8 + 1) as char);
        combined.push(last);
        combined.extend(std::iter::repeat_n('0', ticks));
        fraction = combined.split_off(combined.len() - max);
        digits = combined;
    }
    fraction.truncate(max);
    while fraction.len() > min && fraction.ends_with('0') {
        fraction.pop();
    }
    if fraction.len() < min {
        fraction.extend(std::iter::repeat_n('0', min - fraction.len()));
    }
    let integer = group(&digits);
    if fraction.is_empty() {
        format!("{sign}{integer}")
    } else {
        format!("{sign}{integer}.{fraction}")
    }
}

pub fn token_count(n: u64) -> String {
    group(&n.to_string())
}
pub fn reply_amount(value: f64) -> String {
    number(value, 0, 6, false)
}
pub fn reply_cost(usd: f64) -> String {
    if usd > 0. && usd < 0.000001 {
        return "<$0.000001".into();
    }
    let sign = if usd < 0. { "-" } else { "" };
    format!("{sign}${}", number(usd.abs(), 2, 6, false))
}

pub fn percentage(n: f64) -> String {
    format!("{}%", number(n, 0, 1, false))
}
pub fn compact_tokens(n: u64) -> String {
    let units = ["", "K", "M", "B", "T"];
    let mut total = n as f64;
    let mut unit = 0;
    while total >= 999.95 && unit < units.len() - 1 {
        total /= 1000.0;
        unit += 1;
    }
    format!("{}{}", number(total, 0, 1, false), units[unit])
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct CreditRow {
    pub label: &'static str,
    pub value: String,
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct CreditReading {
    pub value: String,
    pub rows: Vec<CreditRow>,
}
impl CreditReading {
    fn row(&mut self, label: &'static str, value: String) {
        self.rows.push(CreditRow { label, value });
    }
}

fn currency_digits(code: &str) -> usize {
    match code {
        "BIF" | "CLP" | "DJF" | "GNF" | "ISK" | "JPY" | "KMF" | "KRW" | "PYG" | "RWF" | "UGX"
        | "UYI" | "VND" | "VUV" | "XAF" | "XOF" | "XPF" => 0,
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        "CLF" | "UYW" => 4,
        _ => 2,
    }
}
// The reply footer uses en-US currency symbols, unlike the account picker
// which labels a reading with its three-letter code. Mirror spend.ts's
// Intl.NumberFormat defaults, including currencies with no minor units.
fn observed_money(value: f64, code: &str) -> String {
    let sign = if value < 0. { "−" } else { "+" };
    let tiny = value != 0. && value.abs() < 0.000001;
    let amount = if tiny { 0.000001 } else { value.abs() };
    let min = match code {
        "ADP" | "AFN" | "ALL" | "BYR" | "COP" | "ESP" | "HUF" | "IDR" | "IQD" | "IRR" | "ITL"
        | "KPW" | "LAK" | "LBP" | "LUF" | "MGA" | "MGF" | "MMK" | "MRO" | "PKR" | "SLL" | "SOS"
        | "STD" | "SYP" | "TMM" | "TRL" | "YER" | "ZMK" | "ZWD" => 0,
        _ => currency_digits(code),
    };
    let symbol = match code {
        "AUD" => "A$",
        "BRL" => "R$",
        "CAD" => "CA$",
        "CNY" => "CN¥",
        "EUR" => "€",
        "GBP" => "£",
        "HKD" => "HK$",
        "ILS" => "₪",
        "INR" => "₹",
        "JPY" => "¥",
        "KRW" => "₩",
        "MXN" => "MX$",
        "NZD" => "NZ$",
        "PHP" => "₱",
        "TWD" => "NT$",
        "USD" => "$",
        "VND" => "₫",
        "XAF" => "FCFA",
        "XCD" => "EC$",
        "XCG" => "Cg.",
        "XOF" => "F\u{202f}CFA",
        "XPF" => "CFPF",
        "XXX" => "¤",
        _ => code,
    };
    let separator = if symbol == code || matches!(code, "XAF" | "XCG" | "XOF" | "XPF") {
        "\u{a0}"
    } else {
        ""
    };
    let less = if tiny { "<" } else { "" };
    format!(
        "{sign}{less}{symbol}{separator}{}",
        number(amount, min, 6, false)
    )
}

impl crate::AccountChanges {
    /// These are observed account changes, never per-reply charges.
    pub fn rows(&self) -> Vec<CreditRow> {
        let mut rows = Vec::new();
        if let Some(amount) = self.credits {
            let amount = if amount == 0. { 0. } else { amount };
            rows.push(CreditRow {
                label: "Account credit balance",
                value: format!("{amount:+} credits"),
            });
        }
        if let Some((code, change)) = &self.extra {
            rows.push(CreditRow {
                label: "Account extra usage",
                value: observed_money(*change, code),
            });
        }
        rows
    }
}

pub fn credit_reading(
    provider: Provider,
    snapshot: Option<&UsageSnapshot>,
) -> Option<CreditReading> {
    if provider == Provider::Gemini {
        return None;
    }
    let mut output = CreditReading {
        value: UNREPORTED.into(),
        rows: vec![],
    };
    let Some(credits) = snapshot
        .filter(|s| s.provider == provider)
        .and_then(|s| s.credits.as_ref())
        .filter(|c| c["kind"] == provider.id())
    else {
        return Some(output);
    };
    let amount = |key: &str| credits[key].as_f64().filter(|n| n.is_finite() && *n >= 0.0);
    if provider == Provider::Codex {
        if credits["unlimited"] == true {
            output.value = "Unlimited".into();
        } else if let Some(balance) = amount("balance") {
            output.value = format!("{} credits", number(balance, 2, 2, true));
            let usd = balance * CODEX_CREDIT_USD_RATE;
            output.row(
                "Estimated value (US$0.04 per credit)",
                if balance > 0.0 && usd < 0.01 {
                    "<$0.01".into()
                } else {
                    format!("{}{}", '$', number(usd, 2, 2, false))
                },
            );
        } else if let Some(has) = credits["hasCredits"].as_bool() {
            output.value = if has { "Available" } else { "No credits" }.into();
        }
        if let Some(resets) = amount("resetCredits") {
            output.row("Usage resets available", resets.to_string());
        }
    } else {
        let money = |n: Option<f64>| {
            if let Some(n) = n
                && let Some(code) = credits["currency"]
                    .as_str()
                    .filter(|v| v.len() == 3 && v.bytes().all(|c| c.is_ascii_uppercase()))
            {
                format!("{code}\u{a0}{}", number(n, currency_digits(code), 6, false))
            } else {
                UNREPORTED.into()
            }
        };
        let enabled = match credits["enabled"].as_bool() {
            Some(true) => "Enabled",
            Some(false) => "Disabled",
            None => UNREPORTED,
        };
        let spent = money(amount("used"));
        output.value = if credits["enabled"] != false && spent != UNREPORTED {
            format!("{spent} spent")
        } else {
            enabled.into()
        };
        output.row("Extra usage", enabled.into());
        output.row("Spent this month", spent);
        output.row("Monthly spending cap", money(amount("limit")));
        if let (Some(used), Some(limit)) = (amount("used"), amount("limit")) {
            output.row("Remaining under cap", money(Some((limit - used).max(0.0))));
        }
        if let Some(used) = amount("usedPercent") {
            output.row("Spending cap used", percentage(used));
        }
    }
    Some(output)
}
