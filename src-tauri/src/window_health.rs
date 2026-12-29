//! What the window did in its last minutes, and a window that stops drawing (requested
//! 2026-12-09, after the window's picture froze and took no input while its page, the app and two
//! replies ran on: nothing in `diagnostics/` said why, and Quit, the only way out, stopped both
//! replies). With each check-in the page says whether it drew a frame since the one before, how
//! long it was busy, how much input reached it and whether it had focus
//! (src/lib/window-health.ts). The watch keeps that for ten minutes, in memory, with what it sees
//! itself: whether the window was in front, how long since anyone used the keyboard or pointer,
//! and how long the window thread took to answer. The record is written to `diagnostics/` when the
//! app quits and whenever the window is built again, and a window that stops drawing while it is
//! in front and in use is built again (watchdog.rs, window_recovery.rs). See
//! docs/standards/diagnostics.md.
use serde::{Deserialize, Serialize, Serializer};
use std::{collections::VecDeque, time::Duration};

/// How far back the record goes.
pub(crate) const KEPT: Duration = Duration::from_secs(600);
/// The most samples kept, should the clock go back and keep old ones from aging out.
const MOST: usize = 1_000;
/// How long the page may go without checking in before the watch notes the moment itself: a
/// little longer than the 5 seconds between its check-ins.
pub(crate) const QUIET: Duration = Duration::from_secs(7);
/// How long the page's last check-in tells how it fares; past that it is a silent page, the
/// watch's other concern.
pub(crate) const CURRENT: Duration = Duration::from_secs(15);
/// How long a window in front and in use may go without drawing before it is built again: as
/// long as a silent page.
pub(crate) const NOT_DRAWING: Duration = Duration::from_secs(60);
/// The records `diagnostics/` keeps.
pub(crate) const KEEP_RECORDS: usize = 10;
/// How a record's file name ends.
pub(crate) const RECORD: &str = crate::diagnostics::RECORD;

/// What the page says of itself with a check-in.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PageHealth {
    /// Whether a frame was drawn since the page asked for one at its last check-in: none when it
    /// asked for none, as while hidden, or too short a time ago to tell.
    #[serde(default)]
    pub painted: Option<bool>,
    /// Milliseconds of long tasks since the last check-in, where the engine reports them.
    #[serde(default)]
    pub busy_ms: Option<u64>,
    /// Presses, pointer moves, keys and wheel turns that reached the page since then.
    pub inputs: u64,
    pub focused: bool,
}

/// What the page said at one check-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageSample {
    pub visible: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub painted: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub busy_ms: Option<u64>,
    pub inputs: u64,
    pub focused: bool,
}

impl PageSample {
    pub fn new(visible: bool, health: PageHealth) -> Self {
        Self {
            visible,
            painted: health.painted,
            busy_ms: health.busy_ms,
            inputs: health.inputs,
            focused: health.focused,
        }
    }
}

/// One moment of the record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    /// When, in milliseconds since 1970, written as a time.
    #[serde(serialize_with = "as_time")]
    pub at: u64,
    /// What the page said, when the sample came with its check-in rather than from the watch
    /// while it was quiet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<PageSample>,
    /// Whether the window was in front and not minimized.
    pub in_front: bool,
    /// How long since anyone last used the keyboard or pointer on this computer, where known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_idle_ms: Option<u64>,
    /// The longest the window thread took to run a task the watch posted since the sample before.
    pub window_thread_ms: u64,
}

fn as_time<S: Serializer>(at: &u64, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&crate::diagnostics::rfc3339(*at))
}

/// Why a record was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    /// The app quit.
    Quit,
    /// Restart to update.
    Update,
    /// Reload window in the tray menu.
    Reload,
    /// Ctrl+R.
    Shortcut,
    /// The window stopped drawing while in front and in use.
    NotDrawing,
    /// The page stopped calling for a minute while shown (`windowSilent`), which the app rebuilt
    /// the window for. Its records went with it until 2026-12-19, after two silences that each
    /// left a Codex reply looking stuck.
    Silent,
}

/// A record of the window's last minutes, as `diagnostics/` keeps it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub kind: &'static str,
    pub written_at: String,
    pub reason: Reason,
    pub version: String,
    pub process_id: u32,
    pub samples: Vec<Sample>,
}

/// The window's last minutes.
#[derive(Default)]
pub struct Minutes {
    samples: VecDeque<Sample>,
}

impl Minutes {
    pub fn add(&mut self, sample: Sample) {
        let from = sample.at.saturating_sub(millis(KEPT));
        self.samples.push_back(sample);
        while self.samples.len() > MOST || self.samples.front().is_some_and(|s| s.at < from) {
            self.samples.pop_front();
        }
    }

    pub fn samples(&self) -> Vec<Sample> {
        self.samples.iter().cloned().collect()
    }

    /// When the latest sample was taken.
    pub fn last_at(&self) -> Option<u64> {
        self.samples.back().map(|sample| sample.at)
    }

    /// What the page said at its latest check-in, if that was at most `CURRENT` before `now`.
    pub fn current_page(&self, now: u64) -> Option<PageSample> {
        let (at, page) = self
            .samples
            .iter()
            .rev()
            .find_map(|sample| sample.page.map(|page| (sample.at, page)))?;
        (now.saturating_sub(at) <= millis(CURRENT)).then_some(page)
    }
}

/// A step of the watch over the window's drawing.
#[derive(Debug, PartialEq, Eq)]
pub enum Draw {
    Fine,
    /// The window drew nothing for this long while in front and in use: it is built again.
    Stopped(Duration),
    /// It draws again, this long after it stopped.
    Again(Duration),
}

/// Whether a window in front stopped drawing while in use.
#[derive(Default)]
pub struct Drawing {
    /// How long the page has said it drew nothing while shown and in front.
    without: Duration,
    /// The window was reported and built again; nothing more is done until a page draws.
    stopped: bool,
}

impl Drawing {
    /// One step: what the page said at its current check-in (none while it is silent, which the
    /// watch reports as such), whether the window is in front, how long since anyone used the
    /// keyboard or pointer, and the time awake since the last step. Only a window someone uses is
    /// built again: a display that sleeps draws nothing either.
    pub fn step(
        &mut self,
        page: Option<PageSample>,
        in_front: bool,
        user_idle: Option<Duration>,
        awake: Duration,
    ) -> Draw {
        if page.is_some_and(|page| page.painted == Some(true)) {
            let stopped = std::mem::take(&mut self.stopped);
            let without = std::mem::take(&mut self.without);
            return if stopped {
                Draw::Again(without + awake)
            } else {
                Draw::Fine
            };
        }
        // A window built again that draws nothing either, as on a display that is off, is built
        // again no more.
        if self.stopped {
            self.without += awake;
            return Draw::Fine;
        }
        match page {
            Some(PageSample {
                visible: true,
                painted: Some(false),
                ..
            }) if in_front => self.without += awake,
            // Too soon to tell: the count holds.
            Some(PageSample {
                visible: true,
                painted: None,
                ..
            }) if in_front => {}
            // Hidden, behind another window, or silent: nobody waits for its frames.
            _ => {
                self.without = Duration::ZERO;
                return Draw::Fine;
            }
        }
        if self.without >= NOT_DRAWING && user_idle.is_some_and(|idle| idle < self.without) {
            self.stopped = true;
            return Draw::Stopped(self.without);
        }
        Draw::Fine
    }
}

/// How long since anyone used this computer's keyboard or pointer.
#[cfg(windows)]
pub fn user_idle() -> Option<Duration> {
    use windows_sys::Win32::{
        System::SystemInformation::GetTickCount,
        UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
    };
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: the structure is sized for the call, which fills it in.
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return None;
    }
    // SAFETY: reads the tick count, which wraps as the last input's does.
    let now = unsafe { GetTickCount() };
    Some(Duration::from_millis(u64::from(
        now.wrapping_sub(info.dwTime),
    )))
}

#[cfg(not(windows))]
pub fn user_idle() -> Option<Duration> {
    None
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    fn page(visible: bool, painted: Option<bool>) -> Option<PageSample> {
        Some(PageSample::new(
            visible,
            PageHealth {
                painted,
                busy_ms: Some(0),
                inputs: 0,
                focused: true,
            },
        ))
    }

    fn sample(at: u64, page: Option<PageSample>) -> Sample {
        Sample {
            at,
            page,
            in_front: true,
            user_idle_ms: Some(0),
            window_thread_ms: 0,
        }
    }

    #[test]
    fn a_window_in_front_and_in_use_that_draws_nothing_for_a_minute_is_built_again_once() {
        let mut drawing = Drawing::default();
        let used = Some(SECOND);
        for _ in 0..59 {
            assert_eq!(
                drawing.step(page(true, Some(false)), true, used, SECOND),
                Draw::Fine
            );
        }
        assert_eq!(
            drawing.step(page(true, Some(false)), true, used, SECOND),
            Draw::Stopped(NOT_DRAWING)
        );
        // The new window draws nothing either: it is not built again until a page draws.
        for _ in 0..600 {
            assert_eq!(
                drawing.step(page(true, Some(false)), true, used, SECOND),
                Draw::Fine
            );
        }
        assert_eq!(
            drawing.step(page(true, Some(true)), true, used, SECOND),
            Draw::Again(NOT_DRAWING + 601 * SECOND)
        );
        // It counts from the start again.
        for _ in 0..59 {
            drawing.step(page(true, Some(false)), true, used, SECOND);
        }
        assert_eq!(
            drawing.step(page(true, Some(false)), true, used, SECOND),
            Draw::Stopped(NOT_DRAWING)
        );
    }

    #[test]
    fn hidden_windows_windows_behind_others_and_silent_pages_start_the_count_again() {
        let used = Some(SECOND);
        for interruption in [
            (page(false, Some(false)), true),
            (page(true, Some(false)), false),
            (None, true),
            (page(true, Some(true)), true),
        ] {
            let mut drawing = Drawing::default();
            for _ in 0..50 {
                drawing.step(page(true, Some(false)), true, used, SECOND);
            }
            assert_eq!(
                drawing.step(interruption.0, interruption.1, used, SECOND),
                Draw::Fine
            );
            for _ in 0..50 {
                assert_eq!(
                    drawing.step(page(true, Some(false)), true, used, SECOND),
                    Draw::Fine
                );
            }
        }
    }

    #[test]
    fn a_check_in_too_soon_to_tell_holds_the_count() {
        let mut drawing = Drawing::default();
        let used = Some(SECOND);
        for _ in 0..30 {
            drawing.step(page(true, Some(false)), true, used, SECOND);
        }
        for _ in 0..100 {
            assert_eq!(
                drawing.step(page(true, None), true, used, SECOND),
                Draw::Fine
            );
        }
        for _ in 0..29 {
            drawing.step(page(true, Some(false)), true, used, SECOND);
        }
        assert_eq!(
            drawing.step(page(true, Some(false)), true, used, SECOND),
            Draw::Stopped(NOT_DRAWING)
        );
    }

    #[test]
    fn nobody_at_the_computer_leaves_the_window_until_someone_is() {
        let mut drawing = Drawing::default();
        // Asleep displays draw nothing: the user went away before the window stopped drawing.
        for second in 0..600 {
            let idle = Some(Duration::from_secs(120 + second));
            assert_eq!(
                drawing.step(page(true, Some(false)), true, idle, SECOND),
                Draw::Fine
            );
        }
        // Where nobody can tell, nothing is built again.
        assert_eq!(
            drawing.step(page(true, Some(false)), true, None, SECOND),
            Draw::Fine
        );
        // Someone moves the pointer: the window has drawn nothing all along.
        assert_eq!(
            drawing.step(page(true, Some(false)), true, Some(SECOND), SECOND),
            Draw::Stopped(Duration::from_secs(602))
        );
    }

    #[test]
    fn the_record_keeps_ten_minutes_and_finds_the_pages_current_check_in() {
        let mut minutes = Minutes::default();
        assert_eq!(minutes.current_page(0), None);
        let start = 1_800_000_000_000;
        for second in 0..=1_200 {
            let at = start + second * 1_000;
            minutes.add(sample(
                at,
                (second % 5 == 0).then(|| page(true, Some(true)).unwrap()),
            ));
        }
        let samples = minutes.samples();
        assert_eq!(samples.first().unwrap().at, start + 600_000);
        assert_eq!(samples.last().unwrap().at, start + 1_200_000);
        assert_eq!(minutes.last_at(), Some(start + 1_200_000));
        let now = start + 1_200_000;
        assert!(minutes.current_page(now).is_some());
        assert!(minutes.current_page(now + millis(CURRENT)).is_some());
        assert!(minutes.current_page(now + millis(CURRENT) + 1).is_none());
        // A clock that went back keeps at most `MOST` samples.
        let mut minutes = Minutes::default();
        for _ in 0..(MOST + 50) {
            minutes.add(sample(start, None));
        }
        assert_eq!(minutes.samples().len(), MOST);
    }

    #[test]
    fn records_name_their_reason_and_leave_out_what_was_not_said() {
        let record = Record {
            kind: "windowMinutes",
            written_at: crate::diagnostics::rfc3339(0),
            reason: Reason::NotDrawing,
            version: "1.0.0".into(),
            process_id: 1,
            samples: vec![
                sample(1_000, page(true, Some(false))),
                Sample {
                    at: 6_000,
                    page: None,
                    in_front: false,
                    user_idle_ms: None,
                    window_thread_ms: 12,
                },
            ],
        };
        assert_eq!(
            serde_json::to_value(&record).unwrap(),
            serde_json::json!({
                "kind": "windowMinutes",
                "writtenAt": "1970-01-01T00:00:00.000Z",
                "reason": "notDrawing",
                "version": "1.0.0",
                "processId": 1,
                "samples": [
                    {
                        "at": "1970-01-01T00:00:01.000Z",
                        "page": {
                            "visible": true,
                            "painted": false,
                            "busyMs": 0,
                            "inputs": 0,
                            "focused": true
                        },
                        "inFront": true,
                        "userIdleMs": 0,
                        "windowThreadMs": 0
                    },
                    { "at": "1970-01-01T00:00:06.000Z", "inFront": false, "windowThreadMs": 12 }
                ]
            })
        );
        for (reason, name) in [
            (Reason::Quit, "quit"),
            (Reason::Update, "update"),
            (Reason::Reload, "reload"),
            (Reason::Shortcut, "shortcut"),
        ] {
            assert_eq!(serde_json::to_value(reason).unwrap(), name);
        }
    }

    #[test]
    fn the_page_says_only_what_it_knows() {
        let health: PageHealth = serde_json::from_value(serde_json::json!({
            "painted": null, "busyMs": null, "inputs": 3, "focused": false
        }))
        .unwrap();
        assert_eq!(
            health,
            PageHealth {
                painted: None,
                busy_ms: None,
                inputs: 3,
                focused: false
            }
        );
        assert!(serde_json::from_value::<PageHealth>(serde_json::json!({
            "inputs": 0, "focused": true, "extra": 1
        }))
        .is_err());
    }

    #[cfg(windows)]
    #[test]
    fn the_time_since_the_last_input_is_known() {
        assert!(user_idle().is_some());
    }
}
