use super::*;
use jiff::{Timestamp, Zoned, tz::TimeZone};
use studio_usage::{DateLabels, DateStyle};

/// Keep locale and zone lookup off the virtual row path. The same message can
/// be painted hundreds of times a second during a scroll.
pub(super) struct Calendar {
    zone: TimeZone,
    dates: DateLabels,
    boundary: std::cell::Cell<(u64, u64)>,
}
impl Default for Calendar {
    fn default() -> Self {
        Self {
            zone: studio_usage::device_zone(),
            dates: DateLabels::default(),
            boundary: Default::default(),
        }
    }
}
impl Calendar {
    pub(super) fn local(&self, ms: u64) -> Option<Zoned> {
        Some(
            Timestamp::from_millisecond(ms.try_into().ok()?)
                .ok()?
                .to_zoned(self.zone.clone()),
        )
    }
    pub(super) fn next_day(&self, now: u64) -> Option<u64> {
        let (sample, midnight) = self.boundary.get();
        if (sample..midnight).contains(&now) {
            return Some(midnight);
        }
        let boundary = self
            .local(now)?
            .tomorrow()
            .ok()?
            .start_of_day()
            .ok()?
            .timestamp()
            .as_millisecond()
            .try_into()
            .ok()?;
        self.boundary.set((now, boundary));
        Some(boundary)
    }
    pub(super) fn time(&self, iso: &str) -> String {
        domain::timestamp(iso)
            .and_then(|ms| self.local(ms))
            .map(|date| self.dates.zoned(&date, DateStyle::Time))
            .unwrap_or_default()
    }
    pub(super) fn observation(&self, seconds: u64) -> Option<String> {
        let when = self.local(seconds.checked_mul(1000)?)?;
        Some(format!(
            "{}, {}",
            self.dates.zoned(&when, DateStyle::NumericDate),
            self.dates.zoned(&when, DateStyle::TimeWithSeconds)
        ))
    }

    pub(super) fn message_time(&self, iso: &str) -> String {
        domain::timestamp(iso)
            .and_then(|ms| self.local(ms))
            .map(|date| self.dates.zoned(&date, DateStyle::PaddedTime))
            .unwrap_or_default()
    }
    pub(super) fn within(&self, start: &str, iso: Option<&str>) -> String {
        let Some(when) = iso
            .and_then(domain::timestamp)
            .and_then(|ms| self.local(ms))
        else {
            return String::new();
        };
        let time = self.dates.zoned(&when, DateStyle::PaddedTime);
        if domain::timestamp(start)
            .and_then(|ms| self.local(ms))
            .is_some_and(|d| d.date() != when.date())
        {
            return format!("{}, {time}", self.dates.zoned(&when, DateStyle::MonthDay));
        }
        time
    }
    pub(super) fn day(&self, date: &Zoned, now: &Zoned) -> String {
        let days = now
            .date()
            .since(date.date())
            .map_or(i32::MAX, |span| span.get_days());
        match days {
            0 => "Today".to_owned(),
            1 => "Yesterday".to_owned(),
            2..=6 => self.dates.zoned(date, DateStyle::Weekday),
            _ if date.year() == now.year() => {
                self.dates.zoned(date, DateStyle::ShortWeekdayMonthDay)
            }
            _ => self.dates.zoned(date, DateStyle::ShortWeekdayYearMonthDay),
        }
    }
    pub(super) fn session_title(&self, ms: u64, now: u64, with_time: bool) -> String {
        let Some(date) = self.local(ms) else {
            return "Earlier".into();
        };
        let Some(now) = self.local(now) else {
            return "Earlier".into();
        };
        let day = self.day(&date, &now);
        if with_time {
            format!("{day}, {}", self.dates.zoned(&date, DateStyle::Time))
        } else {
            day
        }
    }
    pub(super) fn session_detail(&self, ms: u64, session: bool, computer: Option<&str>) -> String {
        let Some(date) = self.local(ms).filter(|_| ms != 0) else {
            return "Chats without a recorded time".to_string();
        };
        let full = self.dates.zoned(&date, DateStyle::FullDate);
        if !session {
            return format!("Last used {full}, before app sessions were recorded");
        }
        let time = self.dates.zoned(&date, DateStyle::Time);
        let mut title = format!("App session started {full}, {time}");
        if let Some(computer) = computer {
            title.push_str(" on ");
            title.push_str(computer);
        }
        title
    }
    fn new_day(&self, chat: &Conversation, index: usize, now: u64) -> Option<(String, String)> {
        let current = self.local(domain::timestamp(&chat.messages.get(index)?.created_at)?)?;
        let previous = chat.messages[..index]
            .iter()
            .rev()
            .find_map(|m| domain::timestamp(&m.created_at))
            .unwrap_or(now);
        if self.local(previous)?.date() == current.date() {
            return None;
        }
        Some((
            self.day(&current, &self.local(now)?),
            self.dates.zoned(&current, DateStyle::FullDate),
        ))
    }
    pub(super) fn divider(
        &self,
        chat: &Conversation,
        index: usize,
        probe: Option<&probe::Probe>,
    ) -> Option<Stateful<Div>> {
        let (day, title) = self.new_day(chat, index, millis())?;
        let p = palette();
        let rule = || div().flex_1().h(px(1.)).bg(rgb(p.line));
        Some(
            row()
                .id(("message-divider", index))
                .role(gpui_kit::Role::Splitter)
                .aria_label(day.clone())
                .relative()
                .when_some(probe, |d, probe| {
                    d.child(probe.bounds(format!("day-divider-{index}").into()))
                })
                .w_full()
                .gap(zoom_px(14.))
                .my(zoom_px(12.))
                .mb(zoom_px(19.))
                .child(rule())
                .child(
                    div()
                        .id(("chat-date", index))
                        .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                        .child(label(day, 11.5, p.muted)),
                )
                .child(rule()),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::Calendar;
    use jiff::tz::TimeZone;
    use std::sync::Arc;
    use studio_domain::{Chat, Message, Settings, timestamp};
    use studio_usage::DateLabels;

    #[test]
    fn local_midnight_not_utc_controls_separator_and_invalid_times_are_skipped() {
        let calendar = Calendar {
            zone: TimeZone::get("America/Sao_Paulo").unwrap(),
            dates: DateLabels::new("en-US"),
            boundary: Default::default(),
        };
        let today = timestamp("2026-12-18T04:00:00Z").unwrap();
        let prior = timestamp("2026-12-18T02:45:00Z").unwrap();
        let mut chat = Chat::new(Settings::default(), None, prior);
        for point in [prior, prior + 1, prior + 2, today] {
            chat.messages
                .push(Arc::new(Message::user("msg".into(), point)));
        }
        Arc::make_mut(&mut chat.messages[2]).created_at.clear();
        assert_eq!(
            calendar.new_day(&chat, 0, today).unwrap(),
            ("Yesterday".into(), "Thursday, December 17, 2026".into())
        );
        assert!(calendar.new_day(&chat, 1, today).is_none());
        assert!(calendar.new_day(&chat, 2, today).is_none());
        assert_eq!(calendar.new_day(&chat, 3, today).unwrap().0, "Today");
        assert_eq!(calendar.local(prior).unwrap().hour(), 23);
        assert!(
            calendar
                .time(&chat.messages[0].created_at)
                .contains("11:45")
        );
        assert!(calendar.new_day(&chat, 0, prior).is_none());
        assert!(calendar.time("").is_empty());
        assert_eq!(calendar.next_day(prior), timestamp("2026-12-18T03:00:00Z"));
    }

    #[test]
    fn observation_seconds_follow_the_viewers_local_date() {
        let calendar = Calendar {
            zone: TimeZone::get("America/Sao_Paulo").unwrap(),
            dates: DateLabels::new("en-US"),
            boundary: Default::default(),
        };
        let ms = timestamp("2026-12-18T02:45:19Z").unwrap();
        assert_eq!(
            calendar.observation(ms / 1000).as_deref(),
            Some("12/17/2026, 11:45:19 PM")
        );
        assert!(calendar.observation(u64::MAX).is_none());
    }

    #[test]
    fn chat_hours_and_history_headings_use_their_own_locale_fields() {
        let calendar = Calendar {
            zone: TimeZone::get("America/Sao_Paulo").unwrap(),
            dates: DateLabels::new("pt-BR"),
            boundary: Default::default(),
        };
        let time = "2026-09-20T09:00:00Z";
        let ms = timestamp(time).unwrap();
        let past = timestamp("2026-09-29T09:00:00Z").unwrap();
        let next = timestamp("2027-01-02T09:00:00Z").unwrap();
        assert_eq!(calendar.message_time(time), "06:00");
        assert_eq!(calendar.within(time, Some(time)), "06:00");
        assert_eq!(calendar.session_title(ms, past, false), "dom., 20 de set.");
        assert_eq!(
            calendar.session_title(ms, next, false),
            "dom., 20 de set. de 2026"
        );
        assert_eq!(calendar.session_title(ms, ms, false), "Today");
    }

    #[test]
    fn the_next_division_is_local_midnight_even_through_a_clock_change() {
        let calendar = Calendar {
            zone: TimeZone::get("America/New_York").unwrap(),
            dates: DateLabels::new("en-US"),
            boundary: Default::default(),
        };
        assert_eq!(
            calendar.next_day(timestamp("2026-03-08T05:30:00Z").unwrap()),
            timestamp("2026-03-09T04:00:00Z")
        );
        assert_eq!(
            calendar.next_day(timestamp("2026-11-01T04:30:00Z").unwrap()),
            timestamp("2026-11-02T05:00:00Z")
        );
    }
}
