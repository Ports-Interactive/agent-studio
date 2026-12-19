//! Shared, device-local date labels. Jiff selects the instant and civil time.
//! The platform then formats those fields on a UTC calendar so reader and
//! execution-host time zones are never inadvertently applied twice.
use crate::windows::device_zone;
use jiff::{Timestamp, Zoned, tz::TimeZone};
use std::{cell::RefCell, collections::HashMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DateStyle {
    Hour,
    Time,
    /// Two-digit hour in the device's preferred hour cycle.
    PaddedTime,
    /// Two-digit 00..23 hour even where a 12-hour clock is preferred.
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
    /// The full local date, including the weekday, for day-divider details.
    FullDate,
    NumericDate,
}

#[derive(Debug, Clone)]
pub struct DateLabels {
    locale: String,
}

impl Default for DateLabels {
    fn default() -> Self {
        Self {
            locale: platform::locale().unwrap_or_else(|| "en-US".into()),
        }
    }
}

thread_local! {
    static FORMATS:RefCell<(String,HashMap<DateStyle,platform::Formatter>)>=RefCell::new((String::new(),HashMap::new()));
}

impl DateLabels {
    pub fn new(locale: &str) -> Self {
        Self {
            locale: locale.to_owned(),
        }
    }
    pub fn locale(&self) -> &str {
        &self.locale
    }
    pub fn local(&self, ms: i64, style: DateStyle) -> Option<String> {
        Some(
            self.zoned(
                &Timestamp::from_millisecond(ms)
                    .ok()?
                    .to_zoned(device_zone()),
                style,
            ),
        )
    }
    pub fn zoned(&self, at: &Zoned, style: DateStyle) -> String {
        if let Ok(civil) = at.datetime().to_zoned(TimeZone::UTC) {
            let label = FORMATS.with(|cache| {
                let (locale, formats) = &mut *cache.borrow_mut();
                if locale != &self.locale {
                    formats.clear();
                    locale.clone_from(&self.locale);
                }
                if let std::collections::hash_map::Entry::Vacant(slot) = formats.entry(style) {
                    slot.insert(platform::Formatter::new(&self.locale, style)?);
                }
                formats
                    .get(&style)?
                    .format(civil.timestamp().as_millisecond())
            });
            if let Some(label) = label {
                // Windows can ship older punctuation. British and Australian
                // weekday headings match the browser's day-first spelling.
                #[cfg(windows)]
                let label = if matches!(
                    (style, self.locale.as_str()),
                    (DateStyle::WeekdayMonthDay, "en-GB" | "en-AU")
                        | (DateStyle::ShortWeekdayMonthDay, "en-GB")
                ) {
                    label.replacen(", ", " ", 1)
                } else {
                    label
                };
                return label.replace(['\u{202f}', '\u{a0}'], " ");
            }
        }
        fallback(&self.locale, at, style)
    }
    pub fn hour_label(&self, hour: u8) -> String {
        self.clock(hour, DateStyle::Hour)
    }
    pub fn hour_span(&self, hour: u8) -> String {
        format!(
            "{} – {}",
            self.clock(hour, DateStyle::Time),
            self.clock((hour % 24 + 1) % 24, DateStyle::Time)
        )
    }
    fn clock(&self, hour: u8, style: DateStyle) -> String {
        let when = Timestamp::from_second(i64::from(hour % 24) * 3600)
            .unwrap()
            .to_zoned(TimeZone::UTC);
        self.zoned(&when, style)
    }
    pub fn weekday_label(&self, monday_based: u8, long: bool) -> String {
        let when = Timestamp::from_second(i64::from(monday_based % 7 + 4) * 86_400)
            .unwrap()
            .to_zoned(TimeZone::UTC);
        self.zoned(
            &when,
            if long {
                DateStyle::Weekday
            } else {
                DateStyle::ShortWeekday
            },
        )
    }
}

fn fallback(locale: &str, at: &Zoned, style: DateStyle) -> String {
    use DateStyle::*;
    let day = at.day();
    if locale.to_ascii_lowercase().starts_with("pt") {
        let month = [
            "janeiro",
            "fevereiro",
            "março",
            "abril",
            "maio",
            "junho",
            "julho",
            "agosto",
            "setembro",
            "outubro",
            "novembro",
            "dezembro",
        ][at.month() as usize - 1];
        let short = month.chars().take(3).collect::<String>();
        let weekday = [
            "segunda-feira",
            "terça-feira",
            "quarta-feira",
            "quinta-feira",
            "sexta-feira",
            "sábado",
            "domingo",
        ][at.weekday().to_monday_zero_offset() as usize];
        match style {
            Hour => at.strftime("%H").to_string(),
            Time => at.strftime("%-H:%M").to_string(),
            PaddedTime | Time24 => at.strftime("%H:%M").to_string(),
            TimeWithSeconds => at.strftime("%-H:%M:%S").to_string(),
            ShortWeekday => format!("{}.", weekday.chars().take(3).collect::<String>()),
            Weekday => weekday.into(),
            MonthDay => format!("{day} de {short}."),
            WeekdayMonthDay => format!("{weekday}, {day} de {short}."),
            ShortWeekdayMonthDay | ShortWeekdayYearMonthDay => {
                let weekday = weekday.chars().take(3).collect::<String>();
                let day = format!("{weekday}., {day} de {short}.");
                if style == ShortWeekdayYearMonthDay {
                    format!("{day} de {}", at.year())
                } else {
                    day
                }
            }
            ShortMonth => format!("{short}."),
            MonthYear => format!("{month} de {}", at.year()),
            YearMonthDay => format!("{day} de {short}. de {}", at.year()),
            FullDate => format!("{weekday}, {day} de {month} de {}", at.year()),
            NumericDate => at.strftime("%d/%m/%Y").to_string(),
        }
    } else {
        at.strftime(match style {
            Hour => "%-I %p",
            Time => "%-I:%M %p",
            PaddedTime => "%I:%M %p",
            Time24 => "%H:%M",
            TimeWithSeconds => "%-I:%M:%S %p",
            ShortWeekday => "%a",
            Weekday => "%A",
            MonthDay => "%b %-d",
            WeekdayMonthDay => "%A, %b %-d",
            ShortWeekdayMonthDay => "%a, %b %-d",
            ShortWeekdayYearMonthDay => "%a, %b %-d, %Y",
            ShortMonth => "%b",
            MonthYear => "%B %Y",
            YearMonthDay => "%b %-d, %Y",
            FullDate => "%A, %B %-d, %Y",
            NumericDate => "%-m/%-d/%Y",
        })
        .to_string()
    }
}

#[cfg(windows)]
mod platform {
    use super::DateStyle;
    use std::{
        ffi::{CString, c_void},
        ptr,
    };
    use windows_sys::Win32::Globalization::*;

    pub fn locale() -> Option<String> {
        let mut data = [0u16; 85]; // LOCALE_NAME_MAX_LENGTH
        // SAFETY: Windows receives exactly the available UTF-16 code units.
        let n = unsafe { GetUserDefaultLocaleName(data.as_mut_ptr(), data.len() as i32) };
        (n > 1).then(|| String::from_utf16_lossy(&data[..n as usize - 1]))
    }

    // Both ICU functions return the required length, excluding a trailing NUL.
    fn field(write: impl Fn(*mut u16, i32, *mut UErrorCode) -> i32) -> Option<Vec<u16>> {
        let mut data = vec![0u16; 64];
        loop {
            let mut status = U_ZERO_ERROR;
            let size = write(data.as_mut_ptr(), data.len().try_into().ok()?, &mut status);
            if status == U_BUFFER_OVERFLOW_ERROR && size > 0 && size as usize >= data.len() {
                data.resize(size as usize + 1, 0);
                continue;
            }
            if status > 0 || size <= 0 || size as usize > data.len() {
                return None;
            }
            data.truncate(size as usize);
            return Some(data);
        }
    }

    /// A formatter never leaves the thread where it was created.
    pub struct Formatter(*mut *mut c_void);
    impl Drop for Formatter {
        fn drop(&mut self) {
            // SAFETY: Each successful udat_open has a single owning Formatter.
            unsafe {
                udat_close(self.0);
            }
        }
    }
    impl Formatter {
        pub fn new(locale: &str, style: DateStyle) -> Option<Self> {
            use DateStyle::*;
            let skeleton = match style {
                Hour => "j",
                Time => "jm",
                PaddedTime => "jjmm",
                Time24 => "HHmm",
                TimeWithSeconds => "jms",
                ShortWeekday => "EEE",
                Weekday => "EEEE",
                MonthDay => "MMMd",
                WeekdayMonthDay => "EEEEMMMd",
                ShortWeekdayMonthDay => "EEEMMMd",
                ShortWeekdayYearMonthDay => "yEEEMMMd",
                ShortMonth => "MMM",
                MonthYear => "yMMMM",
                YearMonthDay => "yMMMd",
                FullDate => "yMMMMEEEEd",
                NumericDate => "yMd",
            }
            .encode_utf16()
            .collect::<Vec<_>>();
            let zone = "UTC".encode_utf16().collect::<Vec<_>>();
            let locale = CString::new(locale).ok()?;
            let mut status = U_ZERO_ERROR;
            // SAFETY: The locale is a live, NUL-terminated C string. Skeleton,
            // pattern and zone are UTF-16 with explicit code-unit lengths. Both
            // owning handles are closed exactly once, including on ICU errors.
            unsafe {
                let dtpg = udatpg_open(locale.as_ptr().cast(), &mut status);
                if dtpg.is_null() {
                    return None;
                }
                let pattern = field(|out, len, err| {
                    udatpg_getBestPatternWithOptions(
                        dtpg,
                        skeleton.as_ptr(),
                        skeleton.len() as i32,
                        if matches!(style, Time | TimeWithSeconds | PaddedTime | Time24) {
                            UDATPG_MATCH_HOUR_FIELD_LENGTH
                        } else {
                            UDATPG_MATCH_NO_OPTIONS
                        },
                        out,
                        len,
                        err,
                    )
                });
                udatpg_close(dtpg);
                let mut pattern = pattern?;
                // Intl honours a numeric hour in compound times. On older system ICU
                // the locale skeleton can still expand j to HH despite MATCH_HOUR.
                if matches!(style, Time | TimeWithSeconds)
                    && let Some(at) = pattern.windows(2).position(|pair| {
                        pair[0] == pair[1]
                            && matches!(char::from_u32(pair[0].into()), Some('h' | 'H' | 'K' | 'k'))
                    })
                {
                    pattern.remove(at);
                }
                let raw = udat_open(
                    UDAT_PATTERN,
                    UDAT_PATTERN,
                    locale.as_ptr().cast(),
                    zone.as_ptr(),
                    zone.len() as i32,
                    pattern.as_ptr(),
                    pattern.len() as i32,
                    &mut status,
                );
                if raw.is_null() {
                    return None;
                }
                let formatter = Self(raw);
                (status <= 0).then_some(formatter)
            }
        }
        pub fn format(&self, time: i64) -> Option<String> {
            // SAFETY: self owns a live, local formatter. field supplies the
            // exact output buffer length and a valid status word.
            let data = field(|out, len, err| unsafe {
                udat_format(self.0.cast(), time as f64, out, len, ptr::null_mut(), err)
            })?;
            String::from_utf16(&data).ok()
        }
    }
}

#[cfg(target_family = "wasm")]
mod platform {
    use super::DateStyle;
    use js_sys::{Array, Function, Intl::DateTimeFormat, Object, Reflect};
    pub fn locale() -> Option<String> {
        let options = DateTimeFormat::new(&Array::new(), &Object::new()).resolved_options();
        Reflect::get(&options, &"locale".into()).ok()?.as_string()
    }
    pub struct Formatter(Function);
    impl Formatter {
        pub fn new(locale: &str, style: DateStyle) -> Option<Self> {
            use DateStyle::*;
            let fields: &[(&str, &str)] = match style {
                Hour => &[("hour", "numeric")],
                Time => &[("hour", "numeric"), ("minute", "2-digit")],
                PaddedTime => &[("hour", "2-digit"), ("minute", "2-digit")],
                Time24 => &[
                    ("hour", "2-digit"),
                    ("minute", "2-digit"),
                    ("hourCycle", "h23"),
                ],
                TimeWithSeconds => &[
                    ("hour", "numeric"),
                    ("minute", "2-digit"),
                    ("second", "2-digit"),
                ],
                ShortWeekday => &[("weekday", "short")],
                Weekday => &[("weekday", "long")],
                MonthDay => &[("month", "short"), ("day", "numeric")],
                WeekdayMonthDay => &[("weekday", "long"), ("month", "short"), ("day", "numeric")],
                ShortWeekdayMonthDay => {
                    &[("weekday", "short"), ("month", "short"), ("day", "numeric")]
                }
                ShortWeekdayYearMonthDay => &[
                    ("weekday", "short"),
                    ("month", "short"),
                    ("day", "numeric"),
                    ("year", "numeric"),
                ],
                ShortMonth => &[("month", "short")],
                MonthYear => &[("month", "long"), ("year", "numeric")],
                YearMonthDay => &[("month", "short"), ("day", "numeric"), ("year", "numeric")],
                FullDate => &[("dateStyle", "full")],
                NumericDate => &[
                    ("month", "numeric"),
                    ("day", "numeric"),
                    ("year", "numeric"),
                ],
            };
            let options = Object::new();
            for &(key, value) in fields.iter().chain([("timeZone", "UTC")].iter()) {
                Reflect::set(&options, &key.into(), &value.into()).ok()?;
            }
            let locales = Array::new();
            locales.push(&locale.into());
            Some(Self(DateTimeFormat::new(&locales, &options).format()))
        }
        pub fn format(&self, time: i64) -> Option<String> {
            self.0
                .call1(&Object::new(), &(time as f64).into())
                .ok()?
                .as_string()
        }
    }
}

#[cfg(not(any(windows, target_family = "wasm")))]
mod platform {
    use super::DateStyle;
    pub fn locale() -> Option<String> {
        sys_locale::get_locale()
    }
    pub struct Formatter;
    impl Formatter {
        pub fn new(_: &str, _: DateStyle) -> Option<Self> {
            None
        }
        pub fn format(&self, _: i64) -> Option<String> {
            None
        }
    }
}
