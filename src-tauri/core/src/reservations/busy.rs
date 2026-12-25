//! A computer that another chat's build keeps busy, for the checks of the installed CLIs: what a
//! real agent does, and hears, while its own build waits for the slot.
use super::{machine::Reading, Broker};
use crate::protocol::activity::{ToolActivity, ToolDecoder};
use crate::{protocol::RunEvent, runner::EventSink};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// A computer that runs one build at a time, which another chat builds on, and a reply of `chat`
/// there, followed as the app follows it.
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

impl Busy {
    pub fn new(run: &str, chat: &str) -> Self {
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
                commit_available: Some(32 << 30),
                cores: 8,
                processes: vec![],
            })
        });
        broker.run_started("run-bench", "bench");
        let mut decoder = ToolDecoder::default();
        let mut line = |value: Value| decoder.decode("claude", &value).pop().unwrap();
        let build = line(
            json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"b","name":"Bash","input":{"command":"cargo build"}}]}}),
        );
        let built = line(
            json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"b","content":"done"}]}}),
        );
        broker.tool("run-bench", &build);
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
