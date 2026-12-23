//! Amounts as 1.x writes them: the numbers of `Intl.NumberFormat`, money among them, in English
//! whatever the system's language.
use crate::format;
pub use crate::format::{fixed, reply_time, round};
use fixed_decimal::{Decimal, FloatPrecision, SignedRoundingMode, UnsignedRoundingMode};

/// How a number that has more decimals than it shows is cut to them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Cut {
    /// Halves away from zero, `halfExpand`.
    Rounds,
    /// The rest is left out, `trunc`.
    Truncates,
}

/// `value` in English, grouped, with at least `least` decimals and at most `most`.
pub fn decimals(value: f64, least: i16, most: i16, cut: Cut) -> String {
    let mut decimal =
        Decimal::try_from_f64(value, FloatPrecision::RoundTrip).unwrap_or(Decimal::from(0));
    match cut {
        Cut::Rounds => decimal.round_with_mode(
            -most,
            SignedRoundingMode::Unsigned(UnsignedRoundingMode::HalfExpand),
        ),
        Cut::Truncates => decimal.trunc(-most),
    }
    decimal.absolute.trim_end();
    decimal.absolute.pad_end(-least);
    let number = decimal.to_string();
    let (sign, number) = match number.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", number.as_str()),
    };
    let (whole, rest) = match number.split_once('.') {
        Some((whole, rest)) => (whole, format!(".{rest}")),
        None => (number, String::new()),
    };
    let grouped = format::english(whole.parse().unwrap_or(0.), 0);
    format!("{sign}{grouped}{rest}")
}

/// What American English writes before an amount of a currency, and how many decimals it has.
fn sign(currency: &str) -> (String, i16) {
    let sign = match currency {
        "USD" => "$",
        "EUR" => "€",
        "GBP" => "£",
        "JPY" => "¥",
        "BRL" => "R$",
        "CAD" => "CA$",
        "AUD" => "A$",
        "MXN" => "MX$",
        "NZD" => "NZ$",
        "HKD" => "HK$",
        "TWD" => "NT$",
        "CNY" => "CN¥",
        "INR" => "₹",
        "KRW" => "₩",
        "ILS" => "₪",
        "PHP" => "₱",
        "VND" => "₫",
        "XCD" => "EC$",
        "XCG" => "Cg.",
        "XAF" => "FCFA",
        "XOF" => "F\u{202f}CFA",
        "XPF" => "CFPF",
        _ => "",
    };
    let sign = match sign.chars().last() {
        None => format!("{currency}\u{a0}"),
        Some('$' | '€' | '£' | '¥' | '₹' | '₩' | '₪' | '₱' | '₫') => sign.to_owned(),
        // One that ends in a letter stands apart from the amount.
        Some(_) => format!("{sign}\u{a0}"),
    };
    (sign, places(currency))
}

/// How many decimals amounts of a currency have.
fn places(currency: &str) -> i16 {
    match currency {
        "AFN" | "ALL" | "BIF" | "CLP" | "COP" | "DJF" | "GNF" | "HUF" | "IDR" | "IQD" | "IRR"
        | "ISK" | "JPY" | "KMF" | "KPW" | "KRW" | "LAK" | "LBP" | "MGA" | "MMK" | "PKR" | "PYG"
        | "RWF" | "SLL" | "SOS" | "SYP" | "UGX" | "VND" | "VUV" | "XAF" | "XOF" | "XPF" | "YER" => {
            0
        }
        "BHD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        "CLF" | "UYW" => 4,
        _ => 2,
    }
}

/// An amount of money with at most six decimals (`money` in src/lib/spend.ts).
pub fn money(value: Option<f64>, currency: &str) -> String {
    let Some(value) = value else {
        return "Not reported".into();
    };
    if value > 0. && value < 0.000001 {
        return format!("<{}", money(Some(0.000001), currency));
    }
    let (sign, places) = sign(currency);
    let minus = if value < 0. { "-" } else { "" };
    let amount = decimals(value.abs(), places, places.max(6), Cut::Rounds);
    format!("{minus}{sign}{amount}")
}

/// An amount of money after its currency's code, as `USD 12.50`.
pub fn coded_money(value: f64, currency: &str) -> String {
    let places = places(currency);
    let amount = decimals(value, places, places.max(6), Cut::Rounds);
    format!("{currency}\u{a0}{amount}")
}

/// Dollars with exactly `places` decimals.
pub fn dollars(value: f64, places: i16) -> String {
    let minus = if value < 0. { "-" } else { "" };
    let amount = decimals(value.abs(), places, places, Cut::Rounds);
    format!("{minus}${amount}")
}

/// `one` of something, or several: `1 reply`, `4 replies`.
pub fn counted(count: usize, one: &str, several: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { several })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_is_written_as_the_browser_writes_it() {
        let usd = |value| money(Some(value), "USD");
        assert_eq!(usd(0.), "$0.00");
        assert_eq!(usd(1234.5), "$1,234.50");
        assert_eq!(usd(0.0123456789), "$0.012346");
        assert_eq!(usd(0.0000001), "<$0.000001");
        assert_eq!(money(None, "USD"), "Not reported");
        assert_eq!(money(Some(12.5), "BRL"), "R$12.50");
        assert_eq!(money(Some(12.5), "CHF"), "CHF\u{a0}12.50");
        assert_eq!(money(Some(12.), "JPY"), "¥12");
        assert_eq!(coded_money(12.5, "USD"), "USD\u{a0}12.50");
        assert_eq!(dollars(172.897948, 2), "$172.90");
        assert_eq!(dollars(1000., 2), "$1,000.00");
        assert_eq!(decimals(4322.4487, 2, 2, Cut::Truncates), "4,322.44");
        assert_eq!(decimals(0., 2, 2, Cut::Truncates), "0.00");
    }

    #[test]
    fn one_of_something_is_told_from_several() {
        assert_eq!(counted(1, "reply", "replies"), "1 reply");
        assert_eq!(counted(3, "reply", "replies"), "3 replies");
    }
}
