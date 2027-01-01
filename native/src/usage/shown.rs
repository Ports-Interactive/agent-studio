//! A limit of an account, worked out for every place that shows it: how it stands, and all it says once the pointer
//! rests on it.
use super::{
    estimate::share_label,
    limits::{Shows, Slot, at, is_stale, percentage, reset_label, reset_time, visible_limits},
    pace::{Pace, Standing, pace},
    readings::Stands,
    stand::{Stand, percent},
};
use crate::{
    format::Millis,
    kit::{El, el},
    model::{
        ChatSettings, Provider,
        accounts::{LimitWindow, UsageSnapshot},
    },
};
use gpui_kit::SharedString;

#[derive(Clone, Debug, PartialEq)]
pub struct Limit {
    pub window: LimitWindow,
    pub slot: Slot,
    pub pace: Pace,
    /// Its reading is only what it was.
    pub old: bool,
    /// The open chat's part of what was used, in points.
    pub share: f64,
}

/// The limits that show for a chat of `settings`, of whose account `stands` is the reading. Fable's own week shows for
/// its models alone, or with `fable` for every one of Claude's.
pub fn of_chat(settings: &ChatSettings, stands: &Stands, fable: bool, now: Millis) -> Vec<Limit> {
    let reading = &stands.reading;
    let snapshot = reading.snapshot.as_ref();
    let shows = Shows {
        provider: settings.provider,
        model: match fable && settings.provider == Provider::Claude {
            true => "fable",
            false => &settings.model,
        },
        checking: stands.is_checking(),
        expected: reading.expected.as_deref(),
    };
    let windows = visible_limits(snapshot, shows).into_iter();
    let limits = windows.map(|window| Limit::new(window, snapshot, now, stands.standing()));
    limits.collect()
}

impl Limit {
    pub fn new(
        window: LimitWindow,
        snapshot: Option<&UsageSnapshot>,
        now: Millis,
        standing: Standing,
    ) -> Self {
        let stale = is_stale(&window, snapshot, now, standing.renewing);
        Self {
            slot: Slot::of(&window),
            pace: pace(&window, snapshot, now, standing),
            old: snapshot.is_some() && (standing.failed || stale),
            share: 0.,
            window,
        }
    }

    /// Its own name, where it is of another length than others of its kind: the 30 days of an account without a
    /// subscription stand in the place of a week.
    pub fn own_name(&self) -> Option<SharedString> {
        (!self.slot.is_usual(&self.window)).then(|| self.window.label.clone())
    }

    /// What it is called beside the others.
    pub fn name(&self) -> SharedString {
        self.own_name().unwrap_or(self.slot.label().into())
    }

    /// The same where there is little room.
    pub fn short(&self) -> SharedString {
        self.own_name().unwrap_or(match self.slot {
            Slot::FiveHour => "5h".into(),
            Slot::Weekly => "Week".into(),
            Slot::FableWeekly => "Fable".into(),
        })
    }

    pub fn used(&self) -> Option<f64> {
        self.window.used_percent
    }

    /// Nothing is left of it, by a reading that still tells.
    pub fn is_full(&self) -> bool {
        self.stand().is_full()
    }

    pub fn stand(&self) -> Stand {
        Stand::new(self.used(), self.pace, self.old)
    }

    /// When it starts again, in a few letters.
    pub fn resets(&self, now: Millis) -> Option<String> {
        reset_time(&self.window.resets_at).map(|then| at(then, now))
    }

    /// The open chat's part of what was used.
    pub fn chat(&self) -> Option<String> {
        (self.share > 0.).then(|| format!("this chat {}", share_label(self.share)))
    }

    /// How much of it a day, or an hour, lasts until its reset.
    pub fn lasts(&self, now: Millis) -> Option<String> {
        let budget = self.pace.budget.filter(|_| !self.is_full())?;
        let article = if budget.unit == "hour" { "an" } else { "a" };
        let until = self.resets(now)?;
        let share = percentage(budget.share);
        Some(format!(
            "{share} {article} {} lasts until {until}",
            budget.unit
        ))
    }

    /// Told whole, in a card of its own: beside a chat, and where an account is managed.
    pub fn card(&self, name: SharedString, now: Millis) -> El {
        let stand = self.stand();
        let says = format!("{name}: {}", self.says(now));
        let lasts = self.lasts(now).map(|lasts| format!(" {lasts}."));
        let resets = self.used().map(|_| match self.resets(now) {
            Some(then) if self.is_full() => format!("Back {then}"),
            _ => reset_label(&self.window.resets_at, now),
        });
        let share = match self.used() {
            Some(_) => format!("{} used", stand.percent()),
            None => "Checking…".into(),
        };
        el("div.limit.paced")
            .attr("data-tone", stand.tone().word())
            .role("group")
            .title(format!("{says}{}", lasts.unwrap_or_default()))
            .says(says)
            .child(
                el("span")
                    .child(el("b").child(name))
                    .children(resets.map(|resets| el("small").child(resets))),
            )
            .child(stand.marked())
            .child(
                el("span")
                    .child(el("b").child(share))
                    .children(stand.sentence())
                    .children(self.chat().map(|chat| el("small").child(chat))),
            )
    }

    /// All it says as one points at it, and to assistive technology (`limitTitle`): what is used, what is expected and
    /// by when, how far off that is, when it resets, and the open chat's part. A reading that is only what it was says
    /// so.
    pub fn says(&self, now: Millis) -> String {
        let Some(used) = self.used() else {
            return "Checking usage".into();
        };
        // Some languages end a month's short name with a dot of its own.
        let reset = reset_label(&self.window.resets_at, now);
        let reset = reset.trim_end_matches('.');
        let share = format!("{} used", percent(Some(used)));
        let own = match self.old {
            true => format!("Last reported {share}"),
            false => {
                let expected = self.pace.expected();
                let expected = expected.map(|expected| {
                    let by = self.pace.by_when(now);
                    format!("{}% expected {by}", expected.round())
                });
                let all = [Some(share), expected, self.pace.sentence(used)];
                all.into_iter().flatten().collect::<Vec<_>>().join(", ")
            }
        };
        let chat = self.share > 0.;
        let chat = chat.then(|| format!(" This chat: {}.", share_label(self.share)));
        format!("{own}. {reset}.{}", chat.unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        format,
        model::Provider,
        usage::testing::{limit, reading},
    };
    use serde_json::json;

    /// 2026-12-22T15:00:00Z, a Tuesday.
    const NOW: Millis = 1_797_951_600_000;

    fn week(used: Option<f64>, standing: Standing) -> Limit {
        let resets = json!((NOW + 84 * 3_600_000) as f64 / 1000.);
        let window = limit("week", "Weekly", used, resets, 10_080., None);
        Limit::new(window.clone(), Some(&read(window)), NOW, standing)
    }

    fn read(window: LimitWindow) -> UsageSnapshot {
        reading(Provider::Claude, NOW as f64 / 1000., vec![window])
    }

    #[test]
    fn pointing_at_a_limit_says_it_whole() {
        format::set_locale("en-US");
        let now = Standing::default();
        let by = at(NOW + 12 * 3_600_000, NOW);
        let resets = at(NOW + 84 * 3_600_000, NOW);
        let says = |used| week(Some(used), now).says(NOW);
        assert_eq!(
            says(63.),
            format!("63% used, 57% expected by {by}, 6% over pace. Resets {resets}.")
        );
        assert_eq!(
            says(50.),
            format!("50% used, 57% expected by {by}, on pace. Resets {resets}.")
        );
        assert_eq!(
            says(100.),
            format!("100% used, 57% expected by {by}, used up. Resets {resets}.")
        );
        let mut of_chat = week(Some(34.), now);
        of_chat.share = 6.3;
        assert!(
            of_chat.says(NOW).ends_with(". This chat: ≈ 6.3%."),
            "{}",
            of_chat.says(NOW)
        );
        let failed = Standing {
            failed: true,
            ..now
        };
        for used in [63., 100.] {
            let old = week(Some(used), failed);
            let says = format!("Last reported {used}% used. Resets {resets}.");
            assert_eq!((old.says(NOW), old.is_full()), (says, false));
        }
        let mut spent = week(Some(100.), now);
        spent.window.resets_at = json!(null);
        let spent = Limit::new(spent.window.clone(), Some(&read(spent.window)), NOW, now);
        assert_eq!(
            (spent.says(NOW).as_str(), spent.is_full()),
            ("100% used, used up. Reset time not reported.", true)
        );
        assert_eq!(week(None, now).says(NOW), "Checking usage");
        // The sentence ends once in every language: in some a month's short name has a dot of its own.
        format::set_locale("pt-BR");
        let mut far = week(Some(63.), now);
        far.window.resets_at = json!((NOW + 20 * 86_400_000) as f64 / 1000.);
        let far = far.says(NOW);
        assert!(far.ends_with(" de jan."), "{far}");
    }

    #[test]
    fn a_limit_of_another_length_goes_by_its_own_name() {
        let named = |minutes: f64, label: &str| {
            let window = limit("own", label, Some(3.), json!(null), minutes, None);
            let own = Limit::new(window, None, NOW, Standing::default());
            (own.name().to_string(), own.short().to_string())
        };
        assert_eq!(named(10_080., "Weekly"), ("Weekly".into(), "Week".into()));
        assert_eq!(named(43_200., "30-day"), ("30-day".into(), "30-day".into()));
        assert_eq!(named(300., "5-hour"), ("5-hour".into(), "5h".into()));
        assert_eq!(named(180., "3-hour"), ("3-hour".into(), "3-hour".into()));
    }

    #[test]
    fn what_is_left_is_told_for_each_day_until_the_reset() {
        format::set_locale("en-US");
        let resets = at(NOW + 84 * 3_600_000, NOW);
        let lasts = |used| week(Some(used), Standing::default()).lasts(NOW);
        assert_eq!(
            lasts(50.),
            Some(format!("12.5% a day lasts until {resets}"))
        );
        assert_eq!(lasts(100.), None);
    }
}
