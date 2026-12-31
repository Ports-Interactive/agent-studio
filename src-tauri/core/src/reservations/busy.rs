//! A computer that another chat's build keeps busy, for the checks of the installed CLIs: what a
//! real agent does, and hears, while its own build waits for the slot.
use super::{machine::Reading, Broker};
use crate::protocol::activity::{ToolActivity, ToolDecoder};
use crate::{protocol::RunEvent, runner::EventSink};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// A computer with memory for one build at a time, which another chat builds on, and a reply of
/// `chat` there, followed as the app follows it.
pub(crate) struct Busy {
    pub broker: Arc<Broker>,
    /// Where the reply's events go.
    pub sink: EventSink,
    chat: String,
    /// Each state of each of the reply's calls, with when it came.
    seen: Arc<Mutex<Vec<(Instant, ToolActivity)>>>,
    began: Instant,
    most: Arc<AtomicUsize>,
    /// The other chat's build, once it ended.
    built: ToolActivity,
}

/// What another chat holds by name (`Busy::in_line`).
pub(crate) const FOLDER: &str = "the art folder";

impl Busy {
    pub fn new(run: &str, chat: &str) -> Self {
        Self::beside(run, chat, "cargo build", false)
    }

    /// The same, where that chat also holds the name `FOLDER` until this one has built.
    pub fn in_line(run: &str, chat: &str) -> Self {
        let busy = Self::new(run, chat);
        let key = super::named::key(FOLDER);
        busy.broker
            .take_turn("run-bench", "bench", &key, FOLDER, false, "Edit it");
        let (broker, seen) = (busy.broker.clone(), busy.seen.clone());
        tokio::spawn(async move {
            let built = || {
                let seen = seen.lock().unwrap();
                let mut calls = seen.iter().map(|(_, tool)| tool);
                calls.any(|tool| tool.runs_command() && tool.status == "complete")
            };
            while !built() {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
            broker.release_turns("bench", Some(&key));
        });
        busy
    }

    /// The same, where that chat runs a long job rather than a build, and a third reserved the
    /// computer and waits for the job (`soon`).
    pub fn measured(run: &str, chat: &str) -> Self {
        Self::beside(run, chat, "node fuzz.mjs", true)
    }

    /// The same, where that job has run for more than half an hour by now.
    pub fn measured_for_long(run: &str, chat: &str) -> Self {
        let busy = Self::measured(run, chat);
        busy.has_run(Duration::from_secs(35 * 60));
        busy
    }

    /// The other chat's work began that much earlier.
    pub fn has_run(&self, ran: Duration) {
        let mut state = self.broker.lock();
        for call in state.runs.get_mut("run-bench").unwrap().calls.values_mut() {
            let begun = call.begun.checked_sub(ran);
            call.begun = begun.expect("a computer on for that long");
        }
    }

    fn beside(run: &str, chat: &str, other: &str, measured: bool) -> Self {
        let (most, own) = (Arc::new(AtomicUsize::new(0)), chat.to_string());
        let ran = most.clone();
        let broker = Broker::new(
            Box::new(move |snapshot| {
                let works = snapshot.works.iter();
                let now = works.filter(|work| work.conversation_id == own).count();
                ran.fetch_max(now, Ordering::Relaxed);
            }),
            Box::new(|_| Some("Chunk benchmark".into())),
            Box::new(Vec::new),
            None,
        );
        broker.read_with(|| {
            Some(Reading {
                at: Instant::now(),
                busy_ms: 0,
                total_ms: 0,
                memory_total: 64 << 30,
                memory_available: 32 << 30,
                // Less than a build beside another needs.
                commit_available: Some(9 << 30),
                cores: 32,
                processes: vec![],
            })
        });
        broker.run_started("run-bench", "bench");
        let mut decoder = ToolDecoder::default();
        let mut line = |value: Value| decoder.decode("claude", &value).pop().unwrap();
        let build = line(
            json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"b","name":"Bash","input":{"command":other}}]}}),
        );
        let built = line(
            json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"b","content":"done"}]}}),
        );
        broker.tool("run-bench", &build);
        if measured {
            let settings = super::Settings {
                lull_minutes: 0.0,
                ..Default::default()
            };
            broker.set_settings(settings).unwrap();
            broker.run_started("run-frames", "frames");
            broker.reserve("run-frames", "frames", "Frame times", None);
        }
        broker.run_started(run, chat);
        let seen: Arc<Mutex<Vec<(Instant, ToolActivity)>>> = Arc::default();
        let (follower, run, record) = (broker.clone(), run.to_string(), seen.clone());
        let sink = EventSink::new(move |event| {
            if let RunEvent::Tool { tool } = &event {
                follower.tool(&run, tool);
                let state = (Instant::now(), (**tool).clone());
                record.lock().unwrap().push(state);
            }
            Ok(())
        });
        Self {
            broker,
            sink,
            chat: chat.into(),
            began: Instant::now(),
            seen,
            most,
            built,
        }
    }

    /// Ends the other chat's build `after` the first of this chat's asked for its slot, and says
    /// when it did.
    pub fn ends(&self, after: Duration) -> tokio::task::JoinHandle<SystemTime> {
        let (broker, chat, built) = (self.broker.clone(), self.chat.clone(), self.built.clone());
        tokio::spawn(async move {
            let asked = || {
                let slots = broker.snapshot().slots;
                slots.iter().any(|slot| slot.conversation_id == chat)
            };
            while !asked() {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            tokio::time::sleep(after).await;
            broker.tool("run-bench", &built);
            SystemTime::now()
        })
    }

    /// Ends the other chat's work, and says whether the window that waited for it opened.
    pub fn opens(&self) -> bool {
        assert_eq!(self.broker.snapshot().reservations[0].phase, "draining");
        self.broker.tool("run-bench", &self.built);
        self.broker.snapshot().reservations[0].phase == "open"
    }
    /// What each kind of the reply's builds and runs took, in milliseconds.
    pub fn times(&self) -> Vec<(String, Vec<u64>)> {
        let times = self.broker.lock().times.clone();
        times.into_iter().collect()
    }

    /// The reply's calls, each as it was last.
    fn calls(&self) -> Vec<ToolActivity> {
        let mut last: Vec<ToolActivity> = vec![];
        for (_, tool) in self.seen.lock().unwrap().iter() {
            match last.iter_mut().find(|t| t.id == tool.id) {
                Some(known) => *known = tool.clone(),
                None => last.push(tool.clone()),
            }
        }
        last
    }
    /// Each state of each call, by when it came, for who reads a check that failed.
    pub fn outline(&self) -> String {
        let line = |(at, tool): &(Instant, ToolActivity)| {
            let after = at.duration_since(self.began).as_secs_f64();
            let told = tool.detail().unwrap_or_default();
            format!("{after:6.1} s {} {} {told}\n", tool.name, tool.status)
        };
        self.seen.lock().unwrap().iter().map(line).collect()
    }
    /// What the window would show of the chat, at each change until the check is over: how many of
    /// its builds wait and how many run.
    pub fn watched(&self) -> Arc<Mutex<Vec<(f64, usize, usize)>>> {
        let watched: Arc<Mutex<Vec<(f64, usize, usize)>>> = Arc::default();
        let (broker, chat, began) = (self.broker.clone(), self.chat.clone(), self.began);
        let changes = watched.clone();
        tokio::spawn(async move {
            loop {
                let now = broker.snapshot();
                let waits = now.slots.iter().filter(|s| s.conversation_id == chat);
                let runs = now.works.iter().filter(|w| w.conversation_id == chat);
                let state = (waits.count(), runs.count());
                {
                    let mut changes = changes.lock().unwrap();
                    if changes.last().is_none_or(|(_, a, b)| (*a, *b) != state) {
                        changes.push((began.elapsed().as_secs_f64(), state.0, state.1));
                    }
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        });
        watched
    }
    /// Those that ran a command.
    pub fn commands(&self) -> Vec<ToolActivity> {
        let mut calls = self.calls();
        calls.retain(ToolActivity::runs_command);
        calls
    }
    /// How often its agent waited for the computer.
    pub fn waits(&self) -> usize {
        let calls = self.calls();
        let waits = calls.iter().filter(|t| t.name == "Wait for the computer");
        waits.count()
    }
    /// Whether an agent was told of the wait: the gate turned a call of its back, which Claude Code
    /// reports as a failed call and Codex as a hook that blocked, or it asked for `pc_wait`. A hook
    /// of the user's own that failed tells nothing.
    pub fn told(&self) -> bool {
        self.calls().iter().any(|tool| {
            tool.name == "Wait for the computer"
                || tool.status == "blocked"
                || (tool.status == "error" && tool.category != "hook")
        })
    }
    /// Whether the call `id` ever showed as waiting to begin.
    pub fn waited_to_begin(&self, id: &str) -> bool {
        let seen = self.seen.lock().unwrap();
        seen.iter().any(|(_, tool)| tool.id == id && tool.waiting)
    }
    /// The most builds of the chat's that ran at once.
    pub fn most(&self) -> usize {
        self.most.load(Ordering::Relaxed)
    }
}
