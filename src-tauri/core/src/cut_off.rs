//! Replies the computer or Agent Studio cut off by stopping (asked for on 2026-12-28, after a restart
//! of the computer: a chat cut off looked, once the app was open again, like one that had ended, and
//! its user had to find each and tell it to continue; docs/decisions/a-cut-off-chat-waits.md). The
//! app marks such a reply with what stopped, and when: as it ends the reply because it stops itself
//! (`Stopping`), or at its next start, where nothing could be saved any more (server/restarted.rs).
//! The chat then waits for its user, who has it go on from there (sends/after_stop.rs): nothing goes
//! on by itself, since what a chat ran may be what stops the computer.
//!
//! src/lib/cut-off.ts holds the two fields as the Viewer and the relay read them: change both together.
use crate::{
    chat_files::WORKSPACE,
    protocol::RunEvent,
    relay_sync::{
        chats::INTERRUPTED,
        json::{get, list, text, time, truthy},
    },
    App,
};
use serde_json::{json, Map, Value};
use std::{
    path::Path,
    sync::{Mutex, MutexGuard, PoisonError},
};

/// What a reply that was cut off is marked with: when (`at`), by what (`by`), `asked` where its user had
/// Agent Studio restart the computer (restart.rs), and `saved` where its agent had saved where it stood
/// for that and ended the reply itself. A turn its CLI began by itself after that has the same mark, with
/// `since` when that reply began (`reply_record::left_before`).
pub const MARK: &str = "cutOff";
/// What the message its chat goes on with carries: what had stopped (`by`), or `none` where the
/// restart it had saved for was called off.
pub const MESSAGE: &str = "afterStop";
/// `by` of a message after a restart that did not come.
pub const CALLED_OFF: &str = "none";

/// What stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// The computer restarted, turned off or lost its power, or its user signed out.
    Computer,
    /// Agent Studio was quit, or closed to update.
    Quit,
    /// Agent Studio ended by itself, or was ended.
    App,
}

impl By {
    pub fn name(self) -> &'static str {
        match self {
            Self::Computer => "computer",
            Self::Quit => "quit",
            Self::App => "app",
        }
    }
}

/// A stop, as the replies it cut off tell of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stop {
    /// When, as JavaScript's `toISOString` writes it.
    pub at: String,
    pub by: By,
    /// Its user had Agent Studio restart the computer.
    pub asked: bool,
}

impl Stop {
    pub fn now(by: By) -> Self {
        Self {
            at: crate::diagnostics::rfc3339(crate::diagnostics::now_ms()),
            by,
            asked: false,
        }
    }

    /// The mark of a reply it cut off, or of one whose agent had `saved` where it stood.
    pub fn mark(&self, saved: bool) -> Value {
        let mut mark = json!({"at": self.at, "by": self.by.name()});
        for (name, holds) in [("asked", self.asked), ("saved", saved)] {
            if holds {
                mark[name] = true.into();
            }
        }
        mark
    }

    /// Marks `reply`, whose agent saved where it stood and ended it since the computer was to restart.
    pub fn follows(&self, reply: &mut Map<String, Value>, asked: Option<&Value>) {
        if waits_for_its_user(reply, asked) {
            reply.insert(MARK.into(), self.mark(true));
        }
    }

    /// Ends `reply` as cut off by this stop. `asked` is the message it answers.
    pub fn ends(&self, reply: &mut Map<String, Value>, asked: Option<&Value>) {
        reply.insert("status".into(), "cancelled".into());
        reply.insert("error".into(), INTERRUPTED.into());
        reply.remove("backgroundWait");
        reply.remove("awaits");
        reply.remove("resting");
        if waits_for_its_user(reply, asked) {
            reply.insert(MARK.into(), self.mark(false));
        }
    }
}

/// Whether a chat waits for its user to go on from this reply, once a stop cut it off. A workflow
/// sends its own chats on by itself, and after a compaction there is nothing to go on with.
fn waits_for_its_user(reply: &Map<String, Value>, asked: Option<&Value>) -> bool {
    !truthy(reply.get("compact"))
        && !truthy(reply.get("idleCompact"))
        && asked.and_then(|asked| text(asked, "sentBy")) != Some("workflow")
}

/// The mark of the message a chat ends in (`cutOffReply`): only a chat that ends in a reply that was
/// cut off can go on from it.
pub fn of(last: &Value) -> Option<&Value> {
    get(last, MARK).filter(|mark| {
        mark.is_object()
            && text(last, "role") == Some("assistant")
            && text(last, "status") != Some("running")
    })
}

/// When the work began that a stop cut off with the reply `last`: what other chats did for it goes on with it
/// (`started_chats::cut_off_with`).
pub fn since(last: &Value) -> &str {
    let mark = get(last, MARK).and_then(|mark| text(mark, "since"));
    mark.or_else(|| text(last, "createdAt")).unwrap_or_default()
}

/// Whether a chat waits for its user to go on from the reply it ends in: nothing the app sends by itself
/// passes that reply, and nobody is told that its chat has finished.
pub fn waits(messages: &[Value]) -> bool {
    messages.last().and_then(of).is_some()
}

/// Whether the stop this mark tells of came. A computer that was to restart runs on where its user
/// called that off, or another program kept it on.
pub fn came(mark: &Value) -> bool {
    let at = time(text(mark, "at"));
    text(mark, "by") != Some(By::Computer.name())
        || computer_began().is_none_or(|began| began as f64 > at)
}

/// Whether the computer began anew since the stop this mark tells of, whatever made that: a Mac has the app
/// quit as it restarts, and whoever closed Agent Studio may have restarted the computer after that.
pub fn restarted_since(mark: &Value) -> bool {
    let at = time(text(mark, "at"));
    computer_began().is_some_and(|began| began as f64 > at)
}

/// What a reply that was cut off had asked its user, which they can still answer: its chat goes on
/// with the answer rather than without it. A plan to approve is shown again instead, by the agent
/// that goes on, since only the reply that asked could have acted on the approval.
pub fn asks(last: &Value) -> Vec<&Value> {
    if of(last).is_none() {
        return Vec::new();
    }
    list(last, "questions")
        .iter()
        .filter(|asked| asked["status"] == "pending" && !truthy(asked.get("planApproval")))
        .collect()
}

// ---- While the app stops ----------------------------------------------------------------------------

/// The stop this app is about to make, once it is: the replies it ends from then on are cut off by
/// it, unlike one its user stops.
#[derive(Default)]
pub struct Stops(Mutex<Vec<Stop>>);

impl Stops {
    fn lock(&self) -> MutexGuard<'_, Vec<Stop>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Held while the app stops. Dropped, it goes on after all, as when an update could not be installed.
pub struct Stopping(App);

impl Drop for Stopping {
    fn drop(&mut self) {
        if let Some(stops) = self.0.try_state::<Stops>() {
            stops.lock().pop();
        }
    }
}

/// The app is about to stop: every reply it ends until the answer is dropped was cut off by that.
pub fn stopping(app: &App, by: By) -> Stopping {
    app.state::<Stops>().lock().push(Stop::now(by));
    Stopping(app.clone())
}

/// The same as it restarts the computer for its user.
pub fn restarting(app: &App) -> Stopping {
    app.state::<Stops>().lock().push(Stop {
        asked: true,
        ..Stop::now(By::Computer)
    });
    Stopping(app.clone())
}

/// The stop the app makes now, if it does: the first that began, since a quit that follows a restart
/// of the computer is part of it. A session that Windows ends may lose its CLIs before this app, whose
/// replies then end as if they had failed.
pub fn stops(app: &App) -> Option<Stop> {
    let own = app.try_state::<Stops>()?.lock().first().cloned();
    own.or_else(|| session_ends().then(|| Stop::now(By::Computer)))
}

/// Whether Windows is ending this session, as it restarts, turns off or signs its user out.
pub fn session_ends() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};
        // SAFETY: it only reads what Windows tells of the session.
        unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
    }
    #[cfg(not(windows))]
    false
}

/// Whether this event of the reply `run` is told to nobody, its record included: the questions of a reply
/// that ends as the app stops, or for a restart of the computer, are withdrawn from its CLI, but stay its
/// user's to answer.
pub fn leaves_out(app: &App, run: &str, event: &RunEvent) -> bool {
    let withdrawn = matches!(event, RunEvent::Question { question, .. }
        if question.status == "cancelled" && question.plan_approval.is_none());
    withdrawn && (stops(app).is_some() || crate::restart::ends_for_it(app, run))
}

// ---- As it starts again -----------------------------------------------------------------------------

/// The stop before this start, as far as the files tell. A computer that lost its power saved
/// nothing of it, so it is dated by the last save of a chat, which one that replies makes every few
/// seconds, and was the computer's where that began anew since. Read it before this start saves a
/// chat.
pub fn last_stop(root: &Path) -> Stop {
    let now = crate::diagnostics::now_ms();
    let at = WORKSPACE.last_saved(root).unwrap_or(now).min(now);
    Stop {
        at: crate::diagnostics::rfc3339(at),
        by: stopped_by(at, computer_began()),
        asked: false,
    }
}

fn stopped_by(at: u64, began: Option<u64>) -> By {
    if began.is_some_and(|began| began > at) {
        By::Computer
    } else {
        By::App
    }
}

/// When the computer started, or its user signed in, if that was later: Windows' Shut down ends every
/// program and signs the user out, while its own clock of how long it is up runs on (fast startup).
#[cfg(windows)]
fn computer_began() -> Option<u64> {
    use windows_sys::Win32::System::{
        RemoteDesktop::{
            WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfo, WTSINFOW,
            WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION,
        },
        SystemInformation::GetTickCount64,
    };
    /// From 1601, where Windows' times begin, to 1970, in milliseconds.
    const EPOCH: i64 = 11_644_473_600_000;
    let (mut info, mut bytes) = (std::ptr::null_mut(), 0u32);
    // SAFETY: Windows writes the pointer to what it allocated and its size, which is read only where
    // it holds the whole structure, and freed once.
    let signed_in = unsafe {
        let answered = WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            WTS_CURRENT_SESSION,
            WTSSessionInfo,
            &mut info,
            &mut bytes,
        );
        if answered == 0 || info.is_null() {
            0
        } else {
            let whole = bytes as usize >= std::mem::size_of::<WTSINFOW>();
            let at = if whole {
                std::ptr::read_unaligned(info.cast::<WTSINFOW>()).LogonTime
            } else {
                0
            };
            WTSFreeMemory(info.cast());
            at / 10_000 - EPOCH
        }
    };
    // SAFETY: it only reads the clock.
    let up = unsafe { GetTickCount64() };
    let booted = crate::diagnostics::now_ms().saturating_sub(up);
    Some(booted.max(u64::try_from(signed_in).unwrap_or(0)))
}

#[cfg(target_os = "macos")]
fn computer_began() -> Option<u64> {
    let mut at = libc::timeval {
        tv_sec: 0,
        tv_usec: 0,
    };
    let mut bytes = std::mem::size_of::<libc::timeval>();
    // SAFETY: the system writes at most `bytes` into `at`, which is that large.
    let answered = unsafe {
        libc::sysctlbyname(
            c"kern.boottime".as_ptr(),
            (&raw mut at).cast(),
            &mut bytes,
            std::ptr::null_mut(),
            0,
        )
    };
    (answered == 0)
        .then(|| u64::try_from(at.tv_sec).ok())
        .flatten()
        .map(|seconds| seconds * 1000)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn computer_began() -> Option<u64> {
    let stat = std::fs::read_to_string("/proc/stat").ok()?;
    booted(&stat)
}

/// The start `/proc/stat` tells, in milliseconds.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn booted(stat: &str) -> Option<u64> {
    let line = stat.lines().find_map(|line| line.strip_prefix("btime "))?;
    line.trim()
        .parse::<u64>()
        .ok()
        .map(|seconds| seconds * 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(fields: Value) -> Map<String, Value> {
        let mut reply = json!({"id": "r", "role": "assistant", "status": "running", "runId": "run",
            "blocks": [], "backgroundWait": 1, "awaits": ["c"], "resting": {"revision": 1}});
        for (name, value) in fields.as_object().unwrap() {
            reply[name] = value.clone();
        }
        reply.as_object().unwrap().clone()
    }

    #[test]
    fn a_stop_ends_a_reply_and_says_when_and_by_what() {
        let stop = Stop {
            at: "2026-12-28T23:46:00.000Z".into(),
            by: By::Computer,
            asked: false,
        };
        let mut cut = reply(json!({}));
        stop.ends(&mut cut, Some(&json!({"role": "user"})));
        assert_eq!(cut["status"], "cancelled");
        assert_eq!(cut["error"], INTERRUPTED);
        for waited in ["backgroundWait", "awaits", "resting"] {
            assert!(!cut.contains_key(waited), "{waited}");
        }
        let last = Value::Object(cut);
        assert_eq!(
            of(&last),
            Some(&json!({"at": "2026-12-28T23:46:00.000Z", "by": "computer"}))
        );
        assert!(waits(&[json!({"role": "user"}), last]));
        assert_eq!(stop.mark(true)["saved"], true);
        let asked = Stop {
            asked: true,
            ..stop
        };
        assert_eq!(asked.mark(false)["asked"], true);
        assert!(asked.mark(false).get("saved").is_none());
    }

    #[test]
    fn a_computer_that_runs_on_since_before_a_stop_did_not_stop() {
        let mark = |at: String, by: &str| json!({"at": at, "by": by});
        let now = || crate::diagnostics::rfc3339(crate::diagnostics::now_ms());
        assert!(!came(&mark(now(), "computer")));
        assert!(came(&mark("2001-01-01T00:00:00.000Z".into(), "computer")));
        // Whoever reads of another stop is in the app that started since.
        assert!(came(&mark(now(), "quit")) && came(&mark(now(), "app")));
    }

    #[test]
    fn a_workflow_goes_on_by_itself_and_a_compaction_has_nothing_to_go_on_with() {
        let stop = Stop::now(By::Quit);
        for (fields, asked) in [
            (json!({}), json!({"role": "user", "sentBy": "workflow"})),
            (json!({"compact": true}), json!({"role": "user"})),
            (
                json!({"compact": true, "idleCompact": true}),
                json!({"role": "user", "idleCompact": true}),
            ),
        ] {
            let mut cut = reply(fields);
            stop.ends(&mut cut, Some(&asked));
            // It was interrupted all the same, which a workflow tells by.
            assert_eq!(cut["error"], INTERRUPTED);
            assert!(!cut.contains_key(MARK));
        }
        // One that went on after a usage limit is the user's.
        let mut cut = reply(json!({}));
        stop.ends(&mut cut, Some(&json!({"role": "user", "sentBy": "limit"})));
        assert!(cut.contains_key(MARK));
    }

    #[test]
    fn only_a_reply_that_ended_waits_and_still_asks_what_it_had_asked() {
        let mark = json!({"at": "2026-12-28T23:46:00.000Z", "by": "app"});
        let asked = |status: &str| json!({"id": status, "status": status, "questions": [{"id": "q", "question": "Which?"}]});
        let mut last = json!({"role": "assistant", "status": "cancelled", MARK: mark,
            "questions": [asked("answered"), asked("pending"), asked("cancelled")]});
        assert!(of(&last).is_some());
        assert_eq!(asks(&last), [&asked("pending")]);
        // Nobody can act on the approval of a plan any more.
        last["questions"][1]["planApproval"] = json!({"action": "exit", "text": "A plan"});
        assert!(asks(&last).is_empty());
        last["status"] = "running".into();
        assert!(of(&last).is_none() && asks(&last).is_empty());
        assert!(of(&json!({"role": "user", MARK: mark})).is_none());
        assert!(of(&json!({"role": "assistant", "status": "cancelled"})).is_none());
    }

    #[test]
    fn what_began_since_the_last_save_is_what_stopped() {
        assert_eq!(stopped_by(1_000, Some(1_001)), By::Computer);
        // The computer ran on, so Agent Studio alone had ended.
        assert_eq!(stopped_by(1_000, Some(900)), By::App);
        assert_eq!(stopped_by(1_000, None), By::App);
    }

    #[test]
    fn this_computer_began_before_now() {
        let began = computer_began().expect("the system tells when it began");
        let now = crate::diagnostics::now_ms();
        assert!(began <= now, "{began} is after {now}");
        // Not at the beginning of its times, which would tell of no stop ever.
        assert!(now - began < 400 * 24 * 60 * 60 * 1000, "{began}");
        assert_eq!(
            booted("cpu  1 2 3\nbtime 1798506000\nprocesses 4\n"),
            Some(1_798_506_000_000)
        );
        assert_eq!(booted("cpu  1 2 3\n"), None);
    }

    #[test]
    fn the_last_save_of_a_chat_dates_the_stop() {
        let folder = tempfile::tempdir().unwrap();
        let chats = folder.path().join("chats");
        std::fs::create_dir(&chats).unwrap();
        let at = |name: &str, seconds: u64| {
            let file = std::fs::File::create(chats.join(name)).unwrap();
            let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds);
            file.set_modified(time).unwrap();
        };
        at("a0000000-0000-4000-8000-000000000000.1.json", 1_798_500_000);
        at("b0000000-0000-4000-8000-000000000000.2.json", 1_798_500_600);
        // Not a chat's.
        at("notes.txt", 1_798_500_900);
        let stop = last_stop(folder.path());
        assert_eq!(stop.at, "2026-12-28T23:30:00.000Z");
    }

    #[test]
    fn the_app_stops_until_it_goes_on_after_all() {
        let folder = tempfile::tempdir().unwrap();
        let app = crate::App::headless(folder.path());
        assert_eq!(stops(&app), None);
        app.manage(Stops::default());
        assert_eq!(stops(&app), None);
        let restart = restarting(&app);
        let quit = stopping(&app, By::Quit);
        assert_eq!(stops(&app).unwrap().by, By::Computer);
        assert!(stops(&app).unwrap().asked);
        drop(quit);
        assert_eq!(stops(&app).unwrap().by, By::Computer);
        drop(restart);
        assert_eq!(stops(&app), None);
    }
}
