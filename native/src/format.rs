//! Times, dates and numbers as 1.x writes them: `Intl` in the system's language, from the same
//! Unicode data (ICU4X, whose words for seven locales were set beside the browser's on 2026-12-22),
//! and in the user's time zone.
mod names;

pub use names::{by_name, by_name_and_number, name_order};

use chrono::{DateTime, Datelike, Local, TimeZone, Timelike, Utc};
use icu_datetime::{
    DateTimeFormatter, NoCalendarFormatter,
    fieldsets::{self, E, M, MD, MDE, T, YM, YMD, YMDE},
    input,
    options::{Alignment, TimePrecision, YearStyle},
};
use icu_decimal::{DecimalFormatter, input::Decimal};
use icu_locale_core::{Locale, extensions};
use std::{cell::RefCell, collections::HashMap};

/// A moment, in milliseconds since 1970.
pub type Millis = i64;

pub fn now() -> Millis {
    Utc::now().timestamp_millis()
}

/// A saved time, as `Date.parse` reads one.
pub fn parse(text: &str) -> Option<Millis> {
    let time = DateTime::parse_from_rfc3339(text).ok()?;
    Some(time.timestamp_millis())
}

/// A time as the app saves one, as `toISOString` writes it.
pub fn iso(at: Millis) -> String {
    let time = Utc.timestamp_millis_opt(at).single().unwrap_or_default();
    time.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// When the day of `at` began here.
pub fn start_of_day(at: Millis) -> Millis {
    let day = local(at).date_naive();
    let start = day.and_hms_opt(0, 0, 0).and_then(|midnight| {
        // A day that skips midnight begins when its clocks do.
        (0..4).find_map(|hours| {
            let time = midnight + chrono::Duration::hours(hours);
            Local.from_local_datetime(&time).earliest()
        })
    });
    start.map_or(at, |start| start.timestamp_millis())
}

fn local(at: Millis) -> DateTime<Local> {
    Local.timestamp_millis_opt(at).single().unwrap_or_default()
}

/// How a time or a date reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Look {
    /// 2:05 PM, `{ hour: 'numeric', minute: '2-digit' }`.
    Time,
    /// 02:05 PM, `{ hour: '2-digit', minute: '2-digit' }`.
    Time2,
    /// 2 PM.
    Hour,
    /// 14:05 in every language, `hourCycle: 'h23'`.
    Time24,
    /// Saturday.
    Weekday,
    /// Sat.
    ShortWeekday,
    /// Dec 5.
    MonthDay,
    /// Sat, Dec 5.
    WeekdayMonthDay,
    /// Saturday, Dec 5.
    LongWeekdayMonthDay,
    /// Dec.
    Month,
    /// December 2026.
    MonthYear,
    /// Sat, Dec 5, 2026.
    WeekdayDate,
    /// Dec 5, 2026, `{ dateStyle: 'medium' }`.
    Date,
    /// Saturday, December 5, 2026, `{ dateStyle: 'full' }`.
    FullDate,
    /// 12/5/2026, 2:05:09 PM, `toLocaleString()`.
    Moment,
    /// Saturday, December 5, 2026 at 2:05 PM, `{ dateStyle: 'full', timeStyle: 'short' }`.
    FullDateTime,
}

type Write = Box<dyn Fn(&DateTime<Local>) -> Option<String>>;

struct Formats {
    locale: Locale,
    times: HashMap<Look, Write>,
    decimal: Option<DecimalFormatter>,
}

thread_local! {
    static FORMATS: RefCell<Formats> = RefCell::new(Formats::new(&system()));
}

/// The language the system shows itself in, which a browser's `Intl` takes too.
fn system() -> String {
    sys_locale::get_locale().unwrap_or_else(|| "en-US".into())
}

/// Writes in another language from now on, on this thread: a picture's is the page's beside it.
pub fn set_locale(name: &str) {
    FORMATS.with(|formats| *formats.borrow_mut() = Formats::new(name));
}

fn date(time: &DateTime<Local>) -> Option<input::Date<icu_calendar::Iso>> {
    input::Date::try_new_iso(time.year(), time.month() as u8, time.day() as u8).ok()
}

fn clock(time: &DateTime<Local>) -> Option<input::Time> {
    let [hour, minute, second] = [time.hour(), time.minute(), time.second()].map(|part| part as u8);
    input::Time::try_new(hour, minute, second, 0).ok()
}

impl Formats {
    fn new(name: &str) -> Self {
        let locale: Locale = name.parse().unwrap_or(icu_locale_core::locale!("en-US"));
        let decimal = DecimalFormatter::try_new((&locale).into(), Default::default()).ok();
        Self {
            locale,
            times: HashMap::new(),
            decimal,
        }
    }

    fn write(&mut self, look: Look, time: &DateTime<Local>) -> String {
        let locale = &self.locale;
        let write = self
            .times
            .entry(look)
            .or_insert_with(|| writer(locale, look).unwrap_or_else(|| Box::new(|_| None)));
        // Browsers write a plain space where ICU has a narrow one, as before PM.
        let written = write(time).map(|text| text.replace('\u{202f}', " "));
        // A language without a format of its own still reads.
        written.unwrap_or_else(|| time.format("%Y-%m-%d %H:%M").to_string())
    }
}

fn writer(locale: &Locale, look: Look) -> Option<Write> {
    fn clocks(locale: &Locale, set: T) -> Option<Write> {
        let formatter = NoCalendarFormatter::try_new(locale.into(), set).ok()?;
        Some(Box::new(move |time| {
            Some(formatter.format(&clock(time)?).to_string())
        }))
    }
    macro_rules! dates {
        ($set:expr) => {{
            let formatter = DateTimeFormatter::try_new(locale.into(), $set).ok()?;
            Box::new(move |time: &DateTime<Local>| Some(formatter.format(&date(time)?).to_string()))
                as Write
        }};
    }
    macro_rules! moments {
        ($set:expr) => {{
            let formatter = DateTimeFormatter::try_new(locale.into(), $set).ok()?;
            Box::new(move |time: &DateTime<Local>| {
                let both = input::DateTime {
                    date: date(time)?,
                    time: clock(time)?,
                };
                Some(formatter.format(&both).to_string())
            }) as Write
        }};
    }
    let minutes = fieldsets::T::medium().with_time_precision(TimePrecision::Minute);
    let whole_day = || {
        let mut locale = locale.clone();
        let cycle = extensions::unicode::value!("h23");
        let keywords = &mut locale.extensions.unicode.keywords;
        keywords.set(extensions::unicode::key!("hc"), cycle);
        locale
    };
    Some(match look {
        Look::Time => clocks(locale, minutes)?,
        Look::Time2 => clocks(locale, minutes.with_alignment(Alignment::Column))?,
        Look::Hour => clocks(
            locale,
            fieldsets::T::medium().with_time_precision(TimePrecision::Hour),
        )?,
        Look::Time24 => clocks(&whole_day(), minutes.with_alignment(Alignment::Column))?,
        Look::Weekday => dates!(E::long()),
        Look::ShortWeekday => dates!(E::medium()),
        Look::MonthDay => dates!(MD::medium()),
        Look::WeekdayMonthDay => dates!(MDE::medium()),
        // One no language has a pattern of its own for: its short weekday written out.
        Look::LongWeekdayMonthDay => {
            let [short, long, whole] = [Look::ShortWeekday, Look::Weekday, Look::WeekdayMonthDay]
                .map(|look| writer(locale, look));
            let (short, long, whole) = (short?, long?, whole?);
            Box::new(move |time| Some(whole(time)?.replacen(&short(time)?, &long(time)?, 1)))
        }
        Look::Month => dates!(M::medium()),
        Look::MonthYear => dates!(YM::long()),
        Look::WeekdayDate => dates!(YMDE::medium()),
        Look::Date => dates!(YMD::medium()),
        Look::FullDate => dates!(YMDE::long()),
        Look::Moment => moments!(
            YMD::short()
                .with_year_style(YearStyle::Full)
                .with_time(TimePrecision::Second)
        ),
        Look::FullDateTime => moments!(YMDE::long().with_time_hm()),
    })
}

/// The moment `at`, here, as `look` has it: with a plain space before AM and PM, as browsers write
/// it, where ICU puts a narrow one that few fonts have.
pub fn time(at: Millis, look: Look) -> String {
    let time = FORMATS.with(|formats| formats.borrow_mut().write(look, &local(at)));
    time.replace('\u{202f}', " ")
}

/// A day named from `now`: Today, Yesterday, a weekday within the last week, else its date
/// (`dayLabel` in src/lib/app-sessions.ts).
pub fn day(at: Millis, now: Millis) -> String {
    let days = (start_of_day(now) - start_of_day(at)) as f64 / 86_400_000.;
    match days.round() as i64 {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=6 => time(at, Look::Weekday),
        _ if local(at).year() == local(now).year() => time(at, Look::WeekdayMonthDay),
        _ => time(at, Look::WeekdayDate),
    }
}

/// How long something runs or ran: 9s, 4m 5s, 2h 3m (`toolElapsed` in src/lib/activity.ts).
pub fn elapsed(ms: Millis) -> String {
    let seconds = ms.max(0) / 1000;
    let minutes = seconds / 60;
    match (minutes / 60, minutes) {
        (0, 0) => format!("{seconds}s"),
        (0, minutes) => format!("{minutes}m {}s", seconds % 60),
        (hours, minutes) => format!("{hours}h {}m", minutes % 60),
    }
}

/// A number in the system's language: grouped, with `places` decimals at most
/// (`toLocaleString`, whose own is three).
pub fn number(value: f64, places: i16) -> String {
    FORMATS.with(|formats| {
        let formats = formats.borrow();
        match &formats.decimal {
            Some(formatter) if value.is_finite() => {
                formatter.format(&rounded(value, places)).to_string()
            }
            _ => value.to_string(),
        }
    })
}

/// A whole number in the system's language.
pub fn count(value: impl TryInto<i64>) -> String {
    let value = value.try_into().unwrap_or(i64::MAX);
    FORMATS.with(|formats| match &formats.borrow().decimal {
        Some(formatter) => formatter.format(&Decimal::from(value)).to_string(),
        None => value.to_string(),
    })
}

/// A number in English whatever the system's language, as what is written for all of them is:
/// 1,234.5.
pub fn english(value: f64, places: i16) -> String {
    let number = rounded(value, places).to_string();
    let (sign, number) = match number.strip_prefix('-') {
        Some(rest) => ("-", rest.to_owned()),
        None => ("", number),
    };
    let (whole, rest) = match number.split_once('.') {
        Some((whole, rest)) => (whole, format!(".{rest}")),
        None => (number.as_str(), String::new()),
    };
    let mut grouped = String::new();
    for (at, digit) in whole.chars().enumerate() {
        if at > 0 && (whole.len() - at).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    format!("{sign}{grouped}{rest}")
}

/// A large number in short English: 950, 1.2K, 370K, 4M (`notation: 'compact'` with one decimal
/// at most).
pub fn compact(value: f64) -> String {
    let steps = [(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "K")];
    let size = value.abs();
    for (at, (step, letter)) in steps.iter().enumerate() {
        if size >= *step {
            let short = tenths(value / step);
            // What rounds up to a thousand is one of the next.
            if short.abs() >= 1000. && at > 0 {
                let (step, letter) = steps[at - 1];
                return format!("{}{letter}", english(tenths(value / step), 1));
            }
            return format!("{}{letter}", english(short, 1));
        }
    }
    let short = tenths(value);
    if short.abs() >= 1000. {
        return "1K".into();
    }
    english(short, 1)
}

/// `Math.round`: halves go up.
pub fn round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// `value` with exactly `places` decimals, as `toFixed` writes it: halves go away from zero.
pub fn fixed(value: f64, places: usize) -> String {
    let halves = value.abs() * 2f64.powi(places as i32 + 1);
    // Only a value that ends in a half to the last bit is one; Rust would round it to the even side.
    let is_half = halves.fract() == 0. && halves % 2. == 1.;
    let nudge = if is_half {
        value.signum() * 10f64.powi(-(places as i32) - 2)
    } else {
        0.
    };
    format!("{:.places$}", value + nudge)
}

/// A size: 900 B, 8.8 KB, 392 KB, 5.2 GB (`formatBytes` in src/lib/tool-output.ts).
pub fn bytes(count: u64) -> String {
    if count < 1024 {
        return format!("{count} B");
    }
    let mut size = count as f64;
    for unit in ["KB", "MB", "GB"] {
        size /= 1024.;
        if size < 1024. || unit == "GB" {
            let number = match size < 10. {
                true => fixed(size, 1),
                false => round(size).to_string(),
            };
            return format!("{number} {unit}");
        }
    }
    unreachable!("the last unit takes any size")
}

/// Words as they stand within a sentence. A name they begin with that has a capital further on, as
/// PowerShell has, stays as it is.
pub fn within(words: &str) -> String {
    let first = words.split(' ').next().unwrap_or_default();
    if first.chars().skip(1).any(char::is_uppercase) {
        return words.to_owned();
    }
    let mut letters = words.chars();
    let first = letters.next().into_iter().flat_map(char::to_lowercase);
    first.chain(letters).collect()
}

/// How long a reply took (`formatReplyTime` in src/lib/replies.ts): tenths of a second only matter
/// under a minute.
pub fn reply_time(ms: f64) -> String {
    let tenths = round(ms / 100.);
    if tenths < 600. {
        return format!("{}s", fixed(tenths / 10., 1));
    }
    let seconds = round(ms / 1000.) as i64;
    let (hours, minutes) = (seconds / 3600, seconds % 3600 / 60);
    let hours = match hours {
        0 => String::new(),
        hours => format!("{hours}h "),
    };
    format!("{hours}{minutes}m {}s", seconds % 60)
}

/// Rounded to a tenth, halves away from zero, as ICU rounds for display.
fn tenths(value: f64) -> f64 {
    let decimal = rounded(value, 1).to_string();
    decimal.parse().unwrap_or(value)
}

fn rounded(value: f64, places: i16) -> Decimal {
    use fixed_decimal::{FloatPrecision, SignedRoundingMode, UnsignedRoundingMode};
    let mut decimal =
        Decimal::try_from_f64(value, FloatPrecision::RoundTrip).unwrap_or(Decimal::from(0));
    // Halves away from zero, `halfExpand`.
    decimal.round_with_mode(
        -places,
        SignedRoundingMode::Unsigned(UnsignedRoundingMode::HalfExpand),
    );
    decimal.absolute.trim_end();
    decimal
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> Millis {
        let time = Local.with_ymd_and_hms(year, month, day, hour, minute, 9);
        time.earliest().unwrap().timestamp_millis()
    }

    #[test]
    fn what_begins_a_sentence_goes_small_within_one_but_for_a_name() {
        assert_eq!(within("Cut off"), "cut off");
        assert_eq!(
            within("Running tests of PowerShell"),
            "running tests of PowerShell"
        );
        assert_eq!(
            within("PowerShell does not start"),
            "PowerShell does not start"
        );
        assert_eq!(within("MCP server"), "MCP server");
        assert_eq!(within(""), "");
    }

    #[test]
    fn times_and_dates_read_as_the_browser_writes_them() {
        let moment = at(2026, 12, 5, 14, 5);
        let all = [
            Look::Time,
            Look::Time2,
            Look::Hour,
            Look::Weekday,
            Look::MonthDay,
            Look::WeekdayMonthDay,
            Look::WeekdayDate,
            Look::Date,
            Look::FullDate,
            Look::Moment,
            Look::FullDateTime,
        ];
        let read = |locale: &str| {
            set_locale(locale);
            all.map(|look| time(moment, look))
        };
        assert_eq!(
            read("en-US"),
            [
                "2:05 PM",
                "02:05 PM",
                "2 PM",
                "Saturday",
                "Dec 5",
                "Sat, Dec 5",
                "Sat, Dec 5, 2026",
                "Dec 5, 2026",
                "Saturday, December 5, 2026",
                "12/5/2026, 2:05:09 PM",
                "Saturday, December 5, 2026 at 2:05 PM",
            ]
        );
        assert_eq!(
            read("pt-BR")[..10],
            [
                "14:05",
                "14:05",
                "14",
                "sábado",
                "5 de dez.",
                "sáb., 5 de dez.",
                "sáb., 5 de dez. de 2026",
                "5 de dez. de 2026",
                "sábado, 5 de dezembro de 2026",
                "05/12/2026, 14:05:09",
            ]
        );
    }

    #[test]
    fn shorter_and_longer_dates_read_as_the_browser_writes_them() {
        let moment = at(2026, 12, 5, 9, 5);
        let looks = [
            Look::Time24,
            Look::ShortWeekday,
            Look::LongWeekdayMonthDay,
            Look::Month,
            Look::MonthYear,
        ];
        let read = |locale: &str| {
            set_locale(locale);
            looks.map(|look| time(moment, look))
        };
        assert_eq!(
            read("en-US"),
            ["09:05", "Sat", "Saturday, Dec 5", "Dec", "December 2026"]
        );
        assert_eq!(
            read("pt-BR"),
            [
                "09:05",
                "sáb.",
                "sábado, 5 de dez.",
                "dez.",
                "dezembro de 2026",
            ]
        );
        set_locale("en-US");
    }

    #[test]
    fn a_day_is_named_from_today() {
        set_locale("en-US");
        let now = at(2026, 12, 22, 9, 0);
        let named = |month, date| day(at(2026, month, date, 23, 0), now);
        assert_eq!(named(12, 22), "Today");
        assert_eq!(named(12, 21), "Yesterday");
        assert_eq!(named(12, 17), "Thursday");
        assert_eq!(named(12, 15), "Tue, Dec 15");
        assert_eq!(day(at(2025, 12, 15, 1, 0), now), "Mon, Dec 15, 2025");
        assert_eq!(start_of_day(now), at(2026, 12, 22, 0, 0) - 9000);
    }

    #[test]
    fn numbers_read_as_the_browser_writes_them() {
        set_locale("en-US");
        assert_eq!(count(1_234_567), "1,234,567");
        assert_eq!(number(1234.5678, 3), "1,234.568");
        set_locale("de-DE");
        assert_eq!(count(1_234_567_u64), "1.234.567");
        let short = [
            (0., "0"),
            (999., "999"),
            (999.96, "1K"),
            (1234., "1.2K"),
            (12_345., "12.3K"),
            (370_000., "370K"),
            (999_950., "1M"),
            (1_250_000., "1.3M"),
        ];
        for (value, text) in short {
            assert_eq!(compact(value), text, "{value}");
        }
        assert_eq!(english(-1234.25, 1), "-1,234.3");
        assert_eq!(english(12., 2), "12");
    }

    #[test]
    fn numbers_are_rounded_as_javascript_rounds_them() {
        let fixes = [
            (2.25, 1, "2.3"),
            (0.15, 1, "0.1"),
            (1.005, 2, "1.00"),
            (0.5, 0, "1"),
            (2.5, 0, "3"),
            (12.34, 1, "12.3"),
            (-2.25, 1, "-2.3"),
        ];
        for (value, places, text) in fixes {
            assert_eq!(fixed(value, places), text, "{value}");
        }
        assert_eq!((round(2.5), round(-2.5), round(-2.6)), (3., -2., -3.));
    }

    #[test]
    fn a_size_has_a_decimal_where_it_tells_something() {
        let sizes = [
            (0, "0 B"),
            (1023, "1023 B"),
            (1024, "1.0 KB"),
            (1280, "1.3 KB"),
            (3277, "3.2 KB"),
            // Halves go up.
            (9472, "9.3 KB"),
            (79 * 1024 + 300, "79 KB"),
            (5 * 1024 * 1024 + 200_000, "5.2 MB"),
            (14_680_064, "14 MB"),
            (5_368_709_120, "5.0 GB"),
            (3 << 40, "3072 GB"),
        ];
        for (count, text) in sizes {
            assert_eq!(bytes(count), text);
        }
    }

    #[test]
    fn a_reply_tells_tenths_of_a_second_under_a_minute() {
        let times = [
            (0., "0.0s"),
            (1250., "1.3s"),
            (59_949., "59.9s"),
            (59_950., "1m 0s"),
            (62_500., "1m 3s"),
            (1_710_800., "28m 31s"),
            (3_599_499., "59m 59s"),
            (3_599_500., "1h 0m 0s"),
            (4_052_000., "1h 7m 32s"),
        ];
        for (ms, text) in times {
            assert_eq!(reply_time(ms), text);
        }
    }

    #[test]
    fn saved_times_come_back_as_they_were() {
        let text = "2026-12-22T10:01:02.345Z";
        assert_eq!(iso(parse(text).unwrap()), text);
        assert_eq!(parse("no time"), None);
        assert_eq!(elapsed(59_999), "59s");
        assert_eq!(elapsed(61_000), "1m 1s");
        assert_eq!(elapsed(7_260_000), "2h 1m");
    }
}
