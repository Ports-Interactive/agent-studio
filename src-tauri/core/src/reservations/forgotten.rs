//! A computer for the checks of the installed CLIs on which a real agent starts a page server in the
//! background that works for nobody, as one did on 2026-12-24, and another chat then measures: what
//! the agent hears of it and does, and what its CLI stops (`behind`).
use super::{machine, BackgroundWork, Broker, Settings};
use crate::background_work::Watch;
use crate::{protocol::RunEvent, runner::EventSink};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Node reads a watched folder that was deleted without end, so a page server beside a build of its
/// page kept a core busy: this one does so by itself, and says which process it is. It runs a step
/// above the others' priority: beside other chats' builds it got less than a quarter of a core for ten
/// seconds at a time, and counted as idle.
const SERVE: &str = "import http from 'node:http';
import os from 'node:os';
import { writeFileSync } from 'node:fs';
os.setPriority(os.constants.priority.PRIORITY_ABOVE_NORMAL);
http.createServer((_, answer) => answer.end('ok')).listen(0, '127.0.0.1');
writeFileSync(new URL('./pid', import.meta.url), String(process.pid));
setInterval(() => { const until = Date.now() + 80; while (Date.now() < until); }, 100);
";

pub(crate) struct Forgotten {
    pub broker: Arc<Broker>,
    /// Where the reply's events go.
    pub sink: EventSink,
    /// Follows what the chat's CLI keeps running.
    pub watch: Arc<Watch>,
    folder: PathBuf,
    seen: Arc<Mutex<Vec<(Instant, String)>>>,
    began: Instant,
}

impl Forgotten {
    /// Of a reply `run` of `chat`, whose agent finds the server in `folder`.
    pub fn new(run: &str, chat: &str, folder: &Path) -> Self {
        std::fs::write(folder.join("serve.mjs"), SERVE).unwrap();
        let (made, watched) = (Arc::new(OnceLock::<Arc<Broker>>::new()), chat.to_string());
        let told = made.clone();
        let watch = Watch::new(
            chat,
            Box::new(move |_| {
                if let Some(broker) = told.get() {
                    broker.changed();
                }
            }),
        );
        let lists = watch.clone();
        let broker = Broker::new(
            Box::new(|_| {}),
            Box::new(|_| Some("Chunk benchmark".into())),
            Box::new(move || {
                let runs = lists.snapshot().runs.into_iter();
                runs.map(|run| BackgroundWork::of(&watched, run)).collect()
            }),
            None,
        );
        let _ = made.set(broker.clone());
        broker.read_with(machine::read);
        broker
            .set_settings(Settings {
                lull_minutes: 0.0,
                ..Default::default()
            })
            .unwrap();
        broker.run_started("run-bench", "bench");
        broker.run_started(run, chat);
        let (began, seen) = (Instant::now(), Arc::<Mutex<Vec<_>>>::default());
        let (follower, run, record) = (broker.clone(), run.to_string(), seen.clone());
        let sink = EventSink::new(move |event| {
            if let RunEvent::Tool { tool } = &event {
                follower.tool(&run, tool);
                let detail = tool.detail().unwrap_or_default();
                let behind = if tool.background {
                    " in the background"
                } else {
                    ""
                };
                let line = format!("{} {}{behind} {detail}", tool.name, tool.status);
                let mut seen = record.lock().unwrap();
                // Its clock alone moves on every second.
                if !seen.iter().rev().take(6).any(|(_, last)| *last == line) {
                    seen.push((Instant::now(), line));
                }
            }
            if let RunEvent::Text { text } = &event {
                let mut seen = record.lock().unwrap();
                if !seen
                    .last()
                    .is_some_and(|(_, last)| last.starts_with("answers"))
                {
                    seen.push((Instant::now(), format!("answers {text}")));
                }
            }
            Ok(())
        });
        Self {
            broker,
            sink,
            watch,
            folder: folder.into(),
            seen,
            began,
        }
    }

    pub fn serve(&self) -> String {
        let path = self.folder.join("serve.mjs");
        path.to_string_lossy().replace('\\', "/")
    }
    /// The server's process, once it began.
    fn process(folder: &Path) -> Option<u32> {
        let text = std::fs::read_to_string(folder.join("pid")).ok()?;
        text.trim().parse().ok()
    }
    /// Whether the server runs now.
    pub fn serves(&self) -> bool {
        let pid = Self::process(&self.folder);
        let runs = |read: machine::Reading| read.processes.iter().any(|p| Some(p.pid) == pid);
        pid.is_some() && machine::read().is_some_and(runs)
    }
    /// Has the other chat reserve the computer once the server runs, measure for two seconds once its
    /// window opened, and release it: its report.
    pub fn measures(&self) -> tokio::task::JoinHandle<super::Report> {
        let (broker, folder) = (self.broker.clone(), self.folder.clone());
        tokio::spawn(async move {
            while Self::process(&folder).is_none() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            broker.reserve("run-bench", "bench", "Frame times", None);
            while broker.snapshot().reservations[0].phase != "open" {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
            broker.release("bench").unwrap()
        })
    }
    /// Notes `what`, for who reads the check.
    pub fn note(&self, what: &str) {
        let line = (Instant::now(), format!("- {what}"));
        self.seen.lock().unwrap().push(line);
    }
    /// Each state of each call, by when it came, for who reads the check.
    pub fn outline(&self) -> String {
        let line = |(at, line): &(Instant, String)| {
            let after = at.duration_since(self.began).as_secs_f64();
            format!("{after:6.1} s {line}\n")
        };
        self.seen.lock().unwrap().iter().map(line).collect()
    }
    /// That the chat heard of its server, handed it over, and that its CLI stopped it, by the report of
    /// the chat that measured.
    pub fn check(&self, report: &super::Report, answer: &str) {
        let record = &report.record;
        eprintln!("{}{}\n{record:#}\n{answer}", self.outline(), report.text);
        let told = &record["told"][0];
        let after = told["atMs"].as_u64().expect("its chat was told nothing");
        // A server on a busy computer works in fewer of the readings.
        assert!((18_000..90_000).contains(&after), "told after {after} ms");
        assert!(told["readMs"].is_u64(), "it did not read that");
        let asked = &record["asks"][0];
        assert_eq!(asked["ended"], "handed over", "{asked}");
        let outcomes = asked["programs"].as_array().unwrap().iter();
        let outcomes: Vec<&Value> = outcomes.map(|program| &program["outcome"]).collect();
        assert_eq!(outcomes[0], "stopped", "{asked}");
        assert!(!outcomes.iter().any(|one| *one == "failed"), "{asked}");
        assert!(!self.serves(), "the server still runs");
        assert_eq!(record["contaminated"], false, "{}", report.text);
        assert!(answer.contains("stopped"), "{answer}");
    }
}
