//! A visible renderer's unanswered host call and an outstanding save are
//! different faults. A hidden or sleeping computer cannot create a stall.
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use studio_platform::PendingCall;

const SAVE_WARNING: Duration = Duration::from_secs(30);
const RESPONSE_CHECKS: u8 = 4;
const PERIOD: Duration = Duration::from_secs(5);

/// Only the dedicated window-status worker writes this slot. The renderer
/// never waits for its lock. It observes a pending call once per check-in.
#[derive(Clone, Default)]
pub(in crate::workspace) struct Probe(Arc<Mutex<Option<Instant>>>);
impl Probe {
    pub(in crate::workspace) fn begin(&self) {
        *self.0.lock().unwrap() = Some(Instant::now());
    }
    pub(in crate::workspace) fn answered(&self) -> bool {
        self.0
            .lock()
            .unwrap()
            .take()
            .is_some_and(|at| at.elapsed() >= PERIOD * (u32::from(RESPONSE_CHECKS) - 1))
    }
    pub(super) fn sample(&self) -> Option<Instant> {
        *self.0.try_lock().ok()?
    }
}

#[derive(Default)]
pub(super) struct Watch {
    last: Option<Instant>,
    call: Option<Instant>,
    missed: u8,
    pub(super) host_stalled: bool,
    pub(super) save: Option<Instant>,
    pub(super) drafts: Option<Instant>,
    pub(super) save_stalled: bool,
}

impl Watch {
    pub(super) fn answered(&mut self) {
        self.call = None;
        self.missed = 0;
        self.host_stalled = false;
    }
    pub(super) fn waiting(&self, now: Instant) -> Option<Duration> {
        self.save
            .into_iter()
            .chain(self.drafts)
            .min()
            .map(|at| now.saturating_duration_since(at))
    }
    pub(super) fn current(&mut self) {
        self.save_stalled = self
            .waiting(Instant::now())
            .is_some_and(|d| d >= SAVE_WARNING);
    }

    /// A report is due once per incident even if the check stays blocked.
    pub(super) fn check(
        &mut self,
        now: Instant,
        visible: bool,
        call: Option<Instant>,
    ) -> Option<Duration> {
        let pause = self
            .last
            .replace(now)
            .is_some_and(|t| now.saturating_duration_since(t) > PERIOD * 2);
        if self.call != call {
            self.answered();
            self.call = call;
        }
        if !visible || pause {
            self.missed = 0;
        } else if let Some(at) = call
            && !self.host_stalled
        {
            self.missed = self.missed.saturating_add(1);
            if self.missed >= RESPONSE_CHECKS {
                self.host_stalled = true;
                return Some(now.saturating_duration_since(at));
            }
        }
        let saved = self.waiting(now).filter(|d| *d >= SAVE_WARNING);
        let new = saved.is_some() && !self.save_stalled;
        self.save_stalled = saved.is_some();
        saved.filter(|_| new)
    }
}

/// Snapshot only method names and elapsed times. Decoding a giant result
/// or writing diagnostics must never hold up the window or the other run.
pub(super) fn report(host: &super::native::Native, elapsed: Duration) -> Result<(), String> {
    let client = host.client.clone();
    let shell = host.window.shell.clone();
    super::native::worker("report-stall", move || {
        let waiting = client
            .pending_calls()
            .into_iter()
            .filter_map(|(method, wait)| PendingCall::new(&method, wait).ok())
            .collect();
        shell.record_stall(elapsed, waiting);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_four_consecutive_visible_misses_on_the_same_call_issue_one_report() {
        let mut watch = Watch::default();
        let t = Instant::now();
        for n in 1..=3 {
            assert_eq!(watch.check(t + PERIOD * n, true, Some(t)), None);
        }
        assert!(!watch.host_stalled);
        assert_eq!(watch.check(t + PERIOD * 4, false, Some(t)), None);
        for n in 5..=7 {
            assert_eq!(watch.check(t + PERIOD * n, true, Some(t)), None);
        }
        assert_eq!(watch.check(t + PERIOD * 25, true, Some(t)), None);
        for n in 26..=28 {
            assert_eq!(watch.check(t + PERIOD * n, true, Some(t)), None);
        }
        let next = t + PERIOD * 28;
        for n in 1..=3 {
            assert_eq!(watch.check(next + PERIOD * n, true, Some(next)), None);
        }
        assert_eq!(
            watch.check(next + PERIOD * 4, true, Some(next)),
            Some(PERIOD * 4)
        );
        assert!(watch.host_stalled);
        assert_eq!(watch.check(next + PERIOD * 5, true, Some(next)), None);
        watch.answered();
        assert!(!watch.host_stalled);
    }

    #[test]
    fn a_slow_save_survives_short_draft_writes_and_is_reported_only_once() {
        let mut w = Watch::default();
        let t = Instant::now();
        w.save = Some(t);
        for n in 1..=5 {
            w.drafts = Some(t + PERIOD * n);
            assert_eq!(w.check(t + PERIOD * n, true, None), None);
        }
        assert_eq!(w.check(t + PERIOD * 6, true, None), Some(SAVE_WARNING));
        assert!(w.save_stalled && !w.host_stalled);
        assert_eq!(w.check(t + PERIOD * 7, true, None), None);
        w.save = None;
        assert_eq!(w.check(t + PERIOD * 8, true, None), None);
        assert!(!w.save_stalled);
        assert_eq!(w.check(t + PERIOD * 11, true, None), Some(SAVE_WARNING));
    }
}
