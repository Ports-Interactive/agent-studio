//! What the window did in its last minutes, and a window that stops drawing, as 1.x keeps them
//! (src-tauri/src/window_health.rs). With each check-in the window says whether it drew a frame
//! since the one before, how much input reached it and whether it had focus. The watch keeps that
//! for ten minutes, in memory, with what it sees itself: whether the window was in front, how long
//! since anyone used the keyboard or pointer, and how long the window's thread took to answer. The
//! record is written to `diagnostics/` when the app quits and whenever the window is built again,
//! and a window that stops drawing while it is in front and in use is built again (watchdog.rs).
//! See docs/standards/diagnostics.md.
use agent_studio_core::diagnostics::{RECORD, millis, prune, rfc3339, stamp};
use serde::{Serialize, Serializer};
use std::{collections::VecDeque, path::Path, time::Duration};

/// How far back the record goes.
pub(crate) const KEPT: Duration = Duration::from_secs(600);
/// The most samples kept, should the clock go back and keep old ones from aging out.
const MOST: usize = 1_000;
/// How often the window says how it fares.
pub const CHECK_IN: Duration = Duration::from_secs(5);
/// How long the window's last check-in tells how it fares; past that its thread is stuck, the
/// watch's other concern.
const CURRENT: Duration = Duration::from_secs(15);
/// How long a window in front and in use may go without drawing before it is built again.
const NOT_DRAWING: Duration = Duration::from_secs(60);
/// The records `diagnostics/` keeps.
const KEEP_RECORDS: usize = 10;

/// What the window says of itself with a check-in, under the names 1.x's page said it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Said {
    pub visible: bool,
    /// Whether a frame came since the window asked for one at its last check-in: none when it
    /// asked for none, as while hidden, or too short a time ago to tell.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub painted: Option<bool>,
    /// Presses, pointer moves, keys and wheel turns that reached the window since then.
    pub inputs: u64,
    pub focused: bool,
}

/// One moment of the record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    /// When, in milliseconds since 1970, written as a time.
    #[serde(serialize_with = "as_time")]
    pub at: u64,
    /// What the window said, when its thread answered.
    #[serde(rename = "page", skip_serializing_if = "Option::is_none")]
    pub window: Option<Said>,
    /// Whether the window was in front and not minimized.
    pub in_front: bool,
    /// How long since anyone last used the keyboard or pointer on this computer, where known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_idle_ms: Option<u64>,
    /// The longest the window thread took to run a task the watch posted since the sample before.
    pub window_thread_ms: u64,
}

fn as_time<S: Serializer>(at: &u64, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&rfc3339(*at))
}

/// Why a record was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    /// The app quit.
    Quit,
    /// Restart to update.
    Update,
    /// Reload window, in the tray menu or Ctrl+R.
    Reload,
    /// The window stopped drawing while in front and in use.
    NotDrawing,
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

impl Record {
    /// Writes the record to `folder`, keeping the newest.
    pub fn write(&self, folder: &Path, at: u64) -> Result<(), String> {
        std::fs::create_dir_all(folder).map_err(|_| "Cannot create the diagnostics folder")?;
        let bytes = serde_json::to_vec_pretty(self).map_err(|_| "Cannot encode the record")?;
        std::fs::write(folder.join(format!("{}{RECORD}", stamp(at))), bytes)
            .map_err(|_| "Cannot write the record")?;
        prune(folder, KEEP_RECORDS, |name| name.ends_with(RECORD));
        Ok(())
    }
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

    /// What the window said at its latest check-in, if that was at most `CURRENT` before `now`.
    pub fn said(&self, now: u64) -> Option<Said> {
        let mut samples = self.samples.iter().rev();
        let (at, said) = samples.find_map(|sample| sample.window.map(|said| (sample.at, said)))?;
        (now.saturating_sub(at) <= millis(CURRENT)).then_some(said)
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
    /// How long the window has said it drew nothing while shown and in front.
    without: Duration,
    /// The window was reported and built again; nothing more is done until one draws.
    stopped: bool,
}

impl Drawing {
    /// One step: what the window said at its current check-in (none while its thread is stuck, which
    /// the watch reports as such), whether it is in front, how long since anyone used the keyboard
    /// or pointer, and the time awake since the last step. Only a window someone uses is built
    /// again: a display that sleeps draws nothing either.
    pub fn step(
        &mut self,
        said: Option<Said>,
        in_front: bool,
        user_idle: Option<Duration>,
        awake: Duration,
    ) -> Draw {
        if said.is_some_and(|said| said.painted == Some(true)) {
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
        match said {
            Some(Said {
                visible: true,
                painted: Some(false),
                ..
            }) if in_front => self.without += awake,
            // Too soon to tell: the count holds.
            Some(Said {
                visible: true,
                painted: None,
                ..
            }) if in_front => {}
            // Hidden, behind another window, or stuck: nobody waits for its frames.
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

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    fn said(visible: bool, painted: Option<bool>) -> Option<Said> {
        Some(Said {
            visible,
            painted,
            inputs: 0,
            focused: true,
        })
    }

    fn sample(at: u64, window: Option<Said>) -> Sample {
        Sample {
            at,
            window,
            in_front: true,
            user_idle_ms: Some(0),
            window_thread_ms: 0,
        }
    }

    #[test]
    fn a_window_in_front_and_in_use_that_draws_nothing_for_a_minute_is_built_again_once() {
        let mut drawing = Drawing::default();
        let nothing = said(true, Some(false));
        let mut step = |said, seconds: u32| {
            let mut last = Draw::Fine;
            for _ in 0..seconds {
                last = drawing.step(said, true, Some(SECOND), SECOND);
            }
            last
        };
        assert_eq!(step(nothing, 59), Draw::Fine);
        assert_eq!(step(nothing, 1), Draw::Stopped(NOT_DRAWING));
        // The new window draws nothing either: it is not built again until one draws.
        assert_eq!(step(nothing, 600), Draw::Fine);
        let drew = said(true, Some(true));
        assert_eq!(step(drew, 1), Draw::Again(NOT_DRAWING + 601 * SECOND));
        // It counts from the start again.
        assert_eq!(step(nothing, 59), Draw::Fine);
        assert_eq!(step(nothing, 1), Draw::Stopped(NOT_DRAWING));
    }

    #[test]
    fn a_window_nobody_uses_or_sees_owes_no_frames() {
        let nothing = said(true, Some(false));
        let mut drawing = Drawing::default();
        // Nobody touched the computer since before it stopped, as while its display sleeps.
        for _ in 0..600 {
            assert_eq!(
                drawing.step(nothing, true, Some(600 * SECOND), SECOND),
                Draw::Fine
            );
        }
        // Someone comes back to it.
        assert!(matches!(
            drawing.step(nothing, true, Some(SECOND), SECOND),
            Draw::Stopped(_)
        ));
        let mut drawing = Drawing::default();
        for (said, in_front) in [(nothing, false), (said(false, None), true), (None, true)] {
            for _ in 0..600 {
                assert_eq!(
                    drawing.step(said, in_front, Some(SECOND), SECOND),
                    Draw::Fine
                );
            }
        }
        // Too soon to tell holds the count without adding to it.
        for _ in 0..59 {
            drawing.step(nothing, true, Some(SECOND), SECOND);
            drawing.step(said(true, None), true, Some(SECOND), SECOND);
        }
        assert!(matches!(
            drawing.step(nothing, true, Some(SECOND), SECOND),
            Draw::Stopped(_)
        ));
    }

    #[test]
    fn the_record_goes_back_ten_minutes() {
        let mut minutes = Minutes::default();
        for second in 0..1_000u64 {
            minutes.add(sample(second * 1_000, said(true, None)));
        }
        let samples = minutes.samples();
        assert_eq!(samples.first().map(|sample| sample.at), Some(399_000));
        assert_eq!(samples.len(), 601);
        assert!(minutes.said(1_010_000).is_some());
        assert_eq!(minutes.said(1_020_000), None);
    }

    #[test]
    fn a_record_reads_as_1_x_writes_it() {
        let folder = tempfile::tempdir().unwrap();
        let record = Record {
            kind: "windowMinutes",
            written_at: rfc3339(0),
            reason: Reason::NotDrawing,
            version: "2.0.0".into(),
            process_id: 7,
            samples: vec![sample(0, said(true, Some(true))), sample(1, None)],
        };
        record.write(folder.path(), 0).unwrap();
        let file = folder.path().join(format!("{}{RECORD}", stamp(0)));
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        assert_eq!(
            written,
            serde_json::json!({
                "kind": "windowMinutes",
                "writtenAt": "1970-01-01T00:00:00.000Z",
                "reason": "notDrawing",
                "version": "2.0.0",
                "processId": 7,
                "samples": [
                    {
                        "at": "1970-01-01T00:00:00.000Z",
                        "page": { "visible": true, "painted": true, "inputs": 0, "focused": true },
                        "inFront": true,
                        "userIdleMs": 0,
                        "windowThreadMs": 0,
                    },
                    {
                        "at": "1970-01-01T00:00:00.001Z",
                        "inFront": true,
                        "userIdleMs": 0,
                        "windowThreadMs": 0,
                    },
                ],
            })
        );
    }
}
