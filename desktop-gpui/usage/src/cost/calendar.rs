use super::{CostFact, CostFacts, HOUR_MS};
use crate::windows::device_zone;
use jiff::{Timestamp, ToSpan, Zoned, tz::TimeZone};
use serde::{Deserialize, Serialize};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CostRange {
    Today,
    #[default]
    Week,
    Month,
    Quarter,
    All,
}
impl CostRange {
    pub const ALL: [Self; 5] = [
        Self::Today,
        Self::Week,
        Self::Month,
        Self::Quarter,
        Self::All,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Today => "Today",
            Self::Week => "7 days",
            Self::Month => "4 weeks",
            Self::Quarter => "12 weeks",
            Self::All => "All",
        }
    }
    pub fn previous(self) -> &'static str {
        match self {
            Self::Today => "yesterday by this time",
            Self::Week => "the 7 days before",
            Self::Month => "the 4 weeks before",
            Self::Quarter => "the 12 weeks before",
            Self::All => "",
        }
    }
    fn days(self) -> Option<i64> {
        match self {
            Self::Today => Some(1),
            Self::Week => Some(7),
            Self::Month => Some(28),
            Self::Quarter => Some(84),
            Self::All => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CostSpan {
    pub from: i64,
    pub to: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CostPeriod {
    #[serde(flatten)]
    pub span: CostSpan,
    pub days: i64,
    pub before: Option<CostSpan>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CostUnit {
    Hour,
    Day,
    Week,
    Month,
}

#[derive(Debug, Serialize)]
pub struct CostBucket<'a> {
    pub start: i64,
    pub end: i64,
    pub facts: Vec<&'a CostFact>,
}

#[derive(Clone)]
pub struct CostCalendar(TimeZone);
impl Default for CostCalendar {
    fn default() -> Self {
        Self(device_zone())
    }
}
impl CostCalendar {
    pub fn new(zone: TimeZone) -> Self {
        Self(zone)
    }
    pub fn utc() -> Self {
        Self(TimeZone::UTC)
    }
    pub fn at(&self, time: i64) -> Zoned {
        Timestamp::from_millisecond(time)
            .unwrap_or({
                if time < 0 {
                    Timestamp::MIN
                } else {
                    Timestamp::MAX
                }
            })
            .to_zoned(self.0.clone())
    }
    pub fn hour_start(&self, time: i64) -> i64 {
        let at = self.at(time);
        at.date()
            .at(at.hour(), 0, 0, 0)
            .to_zoned(self.0.clone())
            .map_or(time, |z| z.timestamp().as_millisecond())
    }
    fn day(&self, time: i64, shift: i64) -> i64 {
        let date = self.at(time).date().saturating_add(shift.days());
        date.at(0, 0, 0, 0)
            .to_zoned(self.0.clone())
            .map_or(time, |z| z.timestamp().as_millisecond())
    }
    pub fn period(&self, range: CostRange, facts: &CostFacts, now_ms: u64) -> CostPeriod {
        let now = now_ms as i64;
        let first = facts.facts.first().map_or(now, |f| f.at);
        let days = range.days().unwrap_or_else(|| {
            (((self.day(now, 0) - self.day(first, 0)) as f64 / 86_400_000.).round() as i64 + 1)
                .max(1)
        });
        let from = self.day(now, 1 - days);
        let earlier = self.day(from, -days);
        let before = if range != CostRange::All && self.day(first, 0) <= earlier {
            let then = self
                .at(now)
                .saturating_sub(days.days())
                .timestamp()
                .as_millisecond();
            Some(CostSpan {
                from: earlier,
                to: then,
            })
        } else {
            None
        };
        CostPeriod {
            span: CostSpan { from, to: now },
            days,
            before,
        }
    }
    pub fn buckets<'a>(
        &self,
        facts: &[&'a CostFact],
        period: CostPeriod,
        room: usize,
    ) -> (CostUnit, Vec<CostBucket<'a>>) {
        let CostPeriod {
            span: CostSpan { from, to },
            days,
            ..
        } = period;
        let mut starts = Vec::new();
        let unit = if days == 1 {
            let end = self.day(from, 1);
            let mut at = from;
            while at < end {
                starts.push(at);
                at += HOUR_MS;
            }
            starts.push(end);
            CostUnit::Hour
        } else if days <= room.max(7) as i64 {
            for n in 0..=days {
                starts.push(self.day(from, n));
            }
            CostUnit::Day
        } else if (days + 6) / 7 <= room.max(1) as i64 {
            for n in (0..=(days + 6) / 7).rev() {
                starts.push(self.day(to, 1 - 7 * n));
            }
            CostUnit::Week
        } else {
            let mut month = self.at(from).date().first_of_month();
            while let Ok(first) = month.at(0, 0, 0, 0).to_zoned(self.0.clone()) {
                let at = first.timestamp().as_millisecond();
                starts.push(at);
                if at > to {
                    break;
                }
                let Ok(next) = month.checked_add(1.month()) else {
                    break;
                };
                month = next;
            }
            CostUnit::Month
        };
        let mut buckets = starts
            .windows(2)
            .map(|pair| CostBucket {
                start: pair[0],
                end: pair[1],
                facts: Vec::new(),
            })
            .collect::<Vec<_>>();
        let mut n = 0;
        for fact in facts {
            while n < buckets.len() && fact.at >= buckets[n].end {
                n += 1;
            }
            let Some(bucket) = buckets.get_mut(n) else {
                break;
            };
            if fact.at >= bucket.start {
                bucket.facts.push(fact);
            }
        }
        (unit, buckets)
    }
}
