//! What the accounts balanced on a computer used together (`poolUsage` and `poolHold` in
//! src/lib/account-balance.ts): each limit they report, the average share used against the average
//! of their even-use guides.
use super::{
    limits::{Shows, Slot, visible_limits},
    pace::{Guide, Pace, Standing, against, pace},
};
use crate::{
    format::Millis,
    model::{Provider, accounts::UsageSnapshot},
};
use gpui_kit::SharedString;

/// An account's latest reading, and how it stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub connection: SharedString,
    pub snapshot: Option<UsageSnapshot>,
    /// A reading of it is under way, or its first one is due.
    pub loading: bool,
    /// It cannot be read now, so its last reading is only what it was.
    pub failed: bool,
    /// A newer reading of it is under way or due, also once its check here or its computer answers.
    pub pending: bool,
    /// The kinds of limit its bars showed after its last reading on this device.
    pub expected: Option<Vec<Slot>>,
}

/// One kind of limit as the accounts used it together. Every account counts the same, since a
/// reading reports a share of the account's limit, not an amount.
#[derive(Clone, Debug, PartialEq)]
pub struct Together {
    pub slot: Slot,
    /// The accounts the averages count: those whose current reading reports this limit.
    pub counted: usize,
    /// The accounts that may have this limit too but have no current reading of it.
    pub unread: usize,
    /// The average share used, or none while no account has a reading yet.
    pub used: Option<f64>,
    /// Against the average of what using each account evenly would have used.
    pub pace: Pace,
}

#[derive(Clone, Copy, Default)]
struct Tally {
    counted: usize,
    unread: usize,
    used: f64,
    from: f64,
    to: f64,
    daily: bool,
}

/// What the accounts used together, limit by limit (`poolUsage`). Only current readings count, as
/// only they have a guide: the last reading of an account that can be read, however old, until a
/// newer one replaces it. Until the first readings arrive, the limits the accounts may have wait
/// unmeasured.
pub fn together(provider: Provider, readings: &[Reading], now: Millis) -> Vec<Together> {
    let shows = Shows {
        provider,
        ..Shows::default()
    };
    let mut tallies: [Option<Tally>; 3] = [None; 3];
    // The limits each account whose reading may leave some out reported.
    let mut incomplete: Vec<Vec<Slot>> = Vec::new();
    for reading in readings {
        let snapshot = reading.snapshot.as_ref();
        let mut reported = Vec::new();
        for window in visible_limits(snapshot, shows) {
            let slot = Slot::of(&window);
            reported.push(slot);
            let tally = tallies[slot as usize].get_or_insert_default();
            let standing = Standing {
                failed: reading.failed,
                renewing: !reading.failed,
            };
            let guide = pace(&window, snapshot, now, standing).guide;
            let Some((guide, used)) = guide.zip(window.used_percent) else {
                tally.unread += 1;
                continue;
            };
            tally.counted += 1;
            tally.used += used;
            tally.from += guide.from;
            tally.to += guide.to;
            // A kind of limit has one length, so its accounts share their days or none do.
            tally.daily = guide.daily;
        }
        if snapshot.is_none_or(|snapshot| snapshot.partial) {
            incomplete.push(reported);
        }
    }
    let limits = Slot::ALL.into_iter().filter_map(|slot| {
        let tally = tallies[slot as usize].filter(|tally| tally.counted > 0)?;
        let average = |sum: f64| sum / tally.counted as f64;
        let lacks = |reported: &&Vec<Slot>| !reported.contains(&slot);
        let guide = Guide {
            daily: tally.daily,
            from: average(tally.from),
            to: average(tally.to),
            until: None,
        };
        Some(Together {
            slot,
            counted: tally.counted,
            unread: tally.unread + incomplete.iter().filter(lacks).count(),
            used: Some(average(tally.used)),
            pace: against(average(tally.used), guide),
        })
    });
    let limits: Vec<Together> = limits.collect();
    let waiting: Vec<&Reading> = readings
        .iter()
        .filter(|reading| reading.loading && !reading.failed)
        .collect();
    if !limits.is_empty() || waiting.is_empty() {
        return limits;
    }
    // In the places the last readings filled, when every account waiting has shown its own here.
    let known = waiting.iter().all(|reading| reading.expected.is_some());
    let shown: Vec<Slot> = waiting
        .iter()
        .filter_map(|reading| reading.expected.as_ref())
        .flatten()
        .copied()
        .collect();
    let shows = Shows {
        checking: true,
        expected: known.then_some(&shown),
        ..shows
    };
    let wait = |window| Together {
        slot: Slot::of(&window),
        counted: 0,
        unread: readings.len(),
        used: None,
        pace: Pace::unknown(""),
    };
    visible_limits(None, shows).into_iter().map(wait).collect()
}

/// What the accounts used together, as it shows: it changes once for a round of readings rather
/// than with each reading that comes in (`poolHold`). One per place it is shown.
#[derive(Default)]
pub struct Held {
    accounts: Option<(Provider, Vec<SharedString>)>,
    limits: Vec<Together>,
}

impl Held {
    pub fn show(&mut self, provider: Provider, readings: &[Reading], now: Millis) -> &[Together] {
        let accounts = readings.iter().map(|reading| reading.connection.clone());
        let accounts = Some((provider, accounts.collect()));
        if self.accounts != accounts || !readings.iter().any(|reading| reading.pending) {
            self.accounts = accounts;
            self.limits = together(provider, readings, now);
        }
        &self.limits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::{
        pace::State,
        testing::{limit, reading},
    };
    use serde_json::json;

    const NOW: Millis = 1_788_868_800_000;

    fn week(used: f64, days: f64) -> UsageSnapshot {
        let reset = json!(NOW as f64 / 1000. + days * 86_400.);
        let window = limit("week", "Weekly", Some(used), reset, 10_080., None);
        reading(Provider::Claude, NOW as f64 / 1000., vec![window])
    }

    fn account(id: &str, snapshot: Option<UsageSnapshot>) -> Reading {
        Reading {
            connection: id.to_owned().into(),
            loading: snapshot.is_none(),
            pending: snapshot.is_none(),
            snapshot,
            ..Reading::default()
        }
    }

    #[test]
    fn accounts_count_the_same_against_the_average_of_their_guides() {
        let readings = [
            account("a", Some(week(20., 6.5))),
            account("b", Some(week(80., 0.5))),
            account("c", None),
        ];
        let limits = together(Provider::Claude, &readings, NOW);
        assert_eq!(limits.len(), 1);
        let week = &limits[0];
        assert_eq!((week.slot, week.used), (Slot::Weekly, Some(50.)));
        assert_eq!((week.counted, week.unread), (2, 1));
        // The first is in its first day, the second in its last: 100 / 7 and 100 to use, together.
        let to = week.pace.recommended().unwrap();
        assert!((to - (100. / 7. + 100.) / 2.).abs() < 1e-9);
        assert_eq!(week.pace.state, State::OnTrack);
        // One that cannot be read leaves the averages.
        let failed = [Reading {
            failed: true,
            ..readings[0].clone()
        }];
        assert!(together(Provider::Claude, &failed, NOW).is_empty());
    }

    #[test]
    fn limits_wait_in_the_places_every_waiting_account_showed() {
        let waiting = |slots: Option<Vec<Slot>>| {
            let mut readings = [account("a", None), account("b", None)];
            readings[0].expected = slots;
            readings[1].expected = Some(vec![Slot::Weekly]);
            let limits = together(Provider::Claude, &readings, NOW);
            let slots: Vec<Slot> = limits.iter().map(|limit| limit.slot).collect();
            assert!(limits.iter().all(|limit| limit.used.is_none()));
            slots
        };
        assert_eq!(waiting(None), [Slot::FiveHour, Slot::Weekly]);
        assert_eq!(waiting(Some(Vec::new())), [Slot::Weekly]);
    }

    #[test]
    fn what_shows_changes_once_for_a_round_of_readings() {
        let mut held = Held::default();
        let mut show = |readings: &[Reading]| held.show(Provider::Claude, readings, NOW).to_vec();
        let first = [account("a", Some(week(20., 3.)))];
        assert_eq!(show(&first)[0].used, Some(20.));
        let mut next = [account("a", Some(week(40., 3.)))];
        next[0].pending = true;
        assert_eq!(show(&next)[0].used, Some(20.), "another reading is due");
        next[0].pending = false;
        assert_eq!(show(&next)[0].used, Some(40.));
        // Another account changes it at once.
        let mut other = [next[0].clone(), account("b", Some(week(60., 3.)))];
        other[1].pending = true;
        assert_eq!(show(&other)[0].used, Some(50.));
    }
}
