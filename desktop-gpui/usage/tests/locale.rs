#![cfg(windows)]
pub mod common;
use jiff::{Timestamp, tz::TimeZone};
use serde_json::json;
use studio_usage::*;

#[test]
fn device_usage_clock_and_dates_match_v1() {
    let system = TimeZone::system();
    let zone = system.iana_name().unwrap();
    let now = 1_736_887_200_000u64;
    let mut cases = Vec::new();
    for days in [-9i64, -6, -5, -2, -1, 0, 1, 2, 5, 6, 12] {
        for hours in [0i64, 3, 9, 16] {
            let ms = (now as i64 + days * 86400000 + hours * 3600000) as u64;
            cases.push((
                json!({"kind":"usageDate","zone":zone,"ms":ms,"now":now}),
                json!([
                    checked_label(ms / 1000, now),
                    reset_label(&json!(ms / 1000), now),
                    continue_label(&studio_domain::iso(ms), now)
                ]),
            ));
        }
    }
    common::compare(cases)
}
#[test]
fn windows_icu_and_intl_agree_on_dates_and_hour_cycles() {
    use DateStyle::*;
    let mut cases = Vec::new();
    for locale in ["en-US", "pt-BR", "de-DE", "es-ES", "en-GB"] {
        let labels = DateLabels::new(locale);
        for ms in [
            0,
            1_736_887_200_000,
            1_736_893_324_000,
            1_754_388_454_000,
            1_754_471_254_000,
        ] {
            let when = Timestamp::from_millisecond(ms)
                .unwrap()
                .to_zoned(TimeZone::UTC);
            let styles = [
                Hour,
                Time,
                PaddedTime,
                Time24,
                TimeWithSeconds,
                ShortWeekday,
                Weekday,
                MonthDay,
                WeekdayMonthDay,
                ShortWeekdayMonthDay,
                ShortWeekdayYearMonthDay,
                ShortMonth,
                MonthYear,
                YearMonthDay,
                NumericDate,
            ];
            cases.push((
                json!({"kind":"locale","locale":locale,"ms":ms}),
                json!(styles.map(|style| labels.zoned(&when, style))),
            ));
        }
    }
    common::compare(cases)
}
