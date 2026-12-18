use super::*;
use jiff::{Timestamp, Zoned, tz::TimeZone};
use studio_usage::{DateLabels, DateStyle};

/// Keep locale and zone lookup off the virtual row path. The same message can
/// be painted hundreds of times a second during a scroll.
pub(super) struct Calendar {
    zone: TimeZone,
    dates: DateLabels,
}
impl Default for Calendar {
    fn default() -> Self {
        Self {
            zone: studio_usage::device_zone(),
            dates: DateLabels::default(),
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
    pub(super) fn time(&self, iso: &str) -> String {
        domain::timestamp(iso)
            .and_then(|ms| self.local(ms))
            .map(|date| self.dates.zoned(&date, DateStyle::Time))
            .unwrap_or_default()
    }
    pub(super) fn within(&self, start: &str, iso: Option<&str>) -> String {
        let Some(when) = iso
            .and_then(domain::timestamp)
            .and_then(|ms| self.local(ms))
        else {
            return String::new();
        };
        let time = self.dates.zoned(&when, DateStyle::Time);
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
            _ if date.year() == now.year() => self.dates.zoned(date, DateStyle::WeekdayMonthDay),
            _ => self.dates.zoned(date, DateStyle::YearMonthDay),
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
            self.dates.zoned(&current, DateStyle::YearMonthDay),
        ))
    }
    pub(super) fn divider(&self, chat: &Conversation, index: usize) -> Option<Div> {
        let (day, title) = self.new_day(chat, index, millis())?;
        let p = palette();
        let rule = || div().flex_1().h(px(1.)).bg(rgb(p.line));
        Some(
            row()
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
        };
        let today = timestamp("2026-12-18T04:00:00Z").unwrap();
        let prior = timestamp("2026-12-18T02:45:00Z").unwrap();
        let mut chat = Chat::new(Settings::default(), None, prior);
        for point in [prior, prior + 1, prior + 2, today] {
            chat.messages
                .push(Arc::new(Message::user("msg".into(), point)));
        }
        Arc::make_mut(&mut chat.messages[2]).created_at.clear();
        assert_eq!(calendar.new_day(&chat, 0, today).unwrap().0, "Yesterday");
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
    }
}
