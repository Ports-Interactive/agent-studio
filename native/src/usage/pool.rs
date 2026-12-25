//! What the accounts new chats may take used together (`poolUsage` and `poolHold` in
//! src/lib/account-balance.ts): of each limit the average share used against the average of their
//! even-use guides.
use super::{
    limits::Slot,
    pace::{Guide, Pace, against},
};
use crate::model::accounts::UsageSnapshot;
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
    /// The accounts the averages count: those whose current reading reports this limit.
    pub counted: usize,
    /// The average share used.
    pub used: f64,
    /// Against the average of what using each account evenly would have used.
    pub pace: Pace,
}

/// What each used of a limit and its even-use guide, together. Only current readings have a guide:
/// the last reading of an account that can be read, however old, until a newer one replaces it.
pub fn together(own: impl Iterator<Item = (f64, Guide)>) -> Option<Together> {
    let (mut counted, mut used, mut from, mut to, mut daily) = (0, 0., 0., 0., false);
    for (share, guide) in own {
        counted += 1;
        used += share;
        from += guide.from;
        to += guide.to;
        // A kind of limit has one length, so its accounts share their days or none do.
        daily = guide.daily;
    }
    let average = |sum: f64| sum / counted as f64;
    let guide = Guide {
        daily,
        from: average(from),
        to: average(to),
        until: None,
    };
    (counted > 0).then(|| Together {
        counted,
        used: average(used),
        pace: against(average(used), guide),
    })
}

/// What the accounts used together, as it shows: it changes once for a round of readings rather
/// than with each reading that comes in (`poolHold`). One per place it is shown.
#[derive(Default)]
pub struct Held {
    accounts: Vec<SharedString>,
    limits: Vec<Option<Together>>,
}

impl Held {
    /// What `accounts` used together as `read` has it, or as it was while readings of them are due.
    pub fn show(
        &mut self,
        accounts: Vec<SharedString>,
        due: bool,
        read: impl FnOnce() -> Vec<Option<Together>>,
    ) -> &[Option<Together>] {
        if self.accounts != accounts || !due {
            self.accounts = accounts;
            self.limits = read();
        }
        &self.limits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::pace::State;

    fn guide(to: f64) -> Guide {
        Guide {
            daily: true,
            from: to - 10.,
            to,
            until: None,
        }
    }

    #[test]
    fn accounts_count_the_same_against_the_average_of_their_guides() {
        let week = together([(20., guide(15.)), (80., guide(100.))].into_iter()).unwrap();
        assert_eq!((week.counted, week.used), (2, 50.));
        assert_eq!(week.pace.recommended(), Some(57.5));
        assert_eq!(week.pace.state, State::OnTrack);
        assert_eq!(together(std::iter::empty()), None);
    }

    #[test]
    fn what_shows_changes_once_for_a_round_of_readings() {
        let mut held = Held::default();
        let mut show = |accounts: &[&'static str], due: bool, used: f64| {
            let accounts = accounts.iter().map(|id| SharedString::from(*id)).collect();
            let read = || vec![together([(used, guide(50.))].into_iter())];
            held.show(accounts, due, read)[0].as_ref().unwrap().used
        };
        assert_eq!(show(&["a"], false, 20.), 20.);
        assert_eq!(show(&["a"], true, 40.), 20., "another reading is due");
        assert_eq!(show(&["a"], false, 40.), 40.);
        // Another account changes it at once.
        assert_eq!(show(&["a", "b"], true, 50.), 50.);
    }
}
