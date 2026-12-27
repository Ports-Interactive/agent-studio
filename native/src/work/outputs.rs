//! What calls returned: read from the computer that ran them, which keeps it, as a step shows some of it
//! or a reader opens a call (src/lib/tool-output.ts). Never saved, synced or exported.
//!
//! What was read stays for a while, so that opening a call again asks nothing of that computer.
//! What shows is never let go of, however large it is.
use super::{lane::Lane, opened};
use crate::{
    chat::Of,
    client::Host,
    model::HasModel,
    text::highlight,
    ui::{Code, Lines},
};
use futures::{StreamExt, channel::mpsc};
use gpui_kit::{App, AppContext as _, Context, Entity, Global, SharedString, Task};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{HashMap, VecDeque},
    rc::Rc,
    time::{Duration, Instant},
};

/// How many results are kept that no longer show, and how much text of them.
pub(super) const KEPT: usize = 48;
pub(super) const KEPT_BYTES: usize = 48_000_000;
/// What was not drawn for this long no longer shows.
pub(super) const SHOWS: Duration = Duration::from_secs(5);
/// Results read from other computers at a time: each comes whole through the relay.
const AT_ONCE: usize = 2;
/// Lines past this many are shown without their colors.
const COLORED: usize = 3000;

/// One stream of a result. Computers before 2026-10-10 returned only the beginning and the end of a
/// long one, which is then not `complete`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Stream {
    pub text: SharedString,
    pub bytes: u64,
    pub complete: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultImage {
    pub index: u64,
    pub media_type: SharedString,
    pub bytes: u64,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
}

/// What a call returned, as its computer keeps it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Output {
    #[serde(default)]
    pub start_line: Option<u64>,
    pub truncated: bool,
    pub stdout: Stream,
    pub stderr: Stream,
    pub images: Vec<ResultImage>,
    #[serde(default)]
    pub images_omitted: u64,
    /// The command and the input whole, where the call's record shortened them.
    #[serde(default)]
    pub command: Option<SharedString>,
    #[serde(default)]
    pub input: Option<SharedString>,
}

/// A result, ready to show.
pub struct Shown {
    pub output: Output,
    pub stdout: Rc<Code>,
    pub stderr: Rc<Code>,
}

/// Which result to read.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Asked {
    pub run: SharedString,
    pub tool: SharedString,
    /// As much of it as its computer sends, where that sends only its ends otherwise.
    pub full: bool,
    /// How large it is: a command in the background has another once it ended.
    pub size: u64,
}

/// What shapes how it shows.
#[derive(Clone, Debug, Default)]
pub struct Reads {
    pub connection: Option<SharedString>,
    /// The language of the file it is the content of.
    pub language: Option<&'static str>,
    /// It is a file's content, whose lines are numbered.
    pub file: bool,
    /// The number of its first line, where its computer says none.
    pub from: Option<u64>,
}

#[derive(Clone)]
pub enum Read {
    Reading,
    Ready(Rc<Shown>),
    Failed(SharedString),
}

struct Entry {
    read: Read,
    used: Instant,
    bytes: usize,
    _reading: Option<Task<()>>,
}

pub struct Outputs {
    entries: HashMap<Asked, Entry>,
    /// Reads that wait for one of another computer's to end.
    waiting: VecDeque<mpsc::Sender<()>>,
    away: usize,
}

#[derive(Clone)]
struct Kept(Entity<Outputs>);

impl Global for Kept {}

fn outputs(cx: &mut App) -> Entity<Outputs> {
    if let Some(Kept(outputs)) = cx.try_global::<Kept>() {
        return outputs.clone();
    }
    let outputs = cx.new(|_| Outputs {
        entries: HashMap::new(),
        waiting: VecDeque::new(),
        away: 0,
    });
    cx.set_global(Kept(outputs.clone()));
    outputs
}

/// What the call returned, which is asked for the first time. The message of `lane` is made again once it
/// arrives.
pub fn read(asked: &Asked, reads: Reads, lane: &Rc<Lane>, cx: &mut App) -> Read {
    let outputs = outputs(cx);
    let now = cx.background_executor().now();
    if let Some(entry) = outputs.read(cx).entries.get(asked) {
        let read = entry.read.clone();
        outputs.update(cx, |outputs, _| {
            if let Some(entry) = outputs.entries.get_mut(asked) {
                entry.used = now;
            }
        });
        return read;
    }
    outputs.update(cx, |outputs, cx| outputs.begin(asked, reads, lane, cx));
    Read::Reading
}

/// The result, if it is known already.
pub fn known(asked: &Asked, cx: &App) -> Option<Rc<Shown>> {
    let Kept(outputs) = cx.try_global::<Kept>()?;
    match &outputs.read(cx).entries.get(asked)?.read {
        Read::Ready(shown) => Some(shown.clone()),
        _ => None,
    }
}

/// Lets go of the results that could not be read of those `of` says, which whoever shows them next asks
/// for anew: why they could not be may have passed.
pub fn forget_failed(of: impl Fn(&Asked) -> bool, cx: &mut App) {
    let Some(Kept(outputs)) = cx.try_global::<Kept>().cloned() else {
        return;
    };
    outputs.update(cx, |outputs, _| {
        let entries = &mut outputs.entries;
        entries.retain(|asked, entry| !(matches!(entry.read, Read::Failed(_)) && of(asked)));
    });
}

/// Asks again for a result that could not be read.
pub fn retry(asked: &Asked, of: &Of, cx: &mut App) {
    outputs(cx).update(cx, |outputs, _| {
        outputs.entries.remove(asked);
    });
    opened::moved(of, cx);
}

/// The lines of a stream, in the colors of the language it is written in.
fn lines(stream: &Stream, language: Option<&str>, first: Option<u64>) -> Code {
    let code = Code::new(stream.text.clone());
    let language = language.filter(|_| stream.complete && code.count() <= COLORED);
    let language = language.and_then(highlight::language);
    let paints = language.map(|language| highlight::runs(language, code.text()));
    // Numbers need the whole text: what a shortened one leaves out would shift them.
    let first = first.filter(|_| stream.complete);
    code.painted(paints.unwrap_or_default()).numbered(first)
}

impl Outputs {
    fn begin(&mut self, asked: &Asked, reads: Reads, lane: &Rc<Lane>, cx: &mut Context<Self>) {
        let (client, host) = {
            let model = cx.model();
            let workspace = model.workspace.read(cx);
            (
                model.client.clone(),
                workspace.host_of(reads.connection.as_deref()),
            )
        };
        let mut arguments = json!({ "runId": asked.run, "toolId": asked.tool });
        if let Some(connection) = &reads.connection {
            arguments["connectionId"] = json!(connection);
        }
        if asked.full {
            arguments["full"] = true.into();
        }
        let turn = (host != Host::Here).then(|| self.turn()).flatten();
        let away = host != Host::Here;
        let (key, lane) = (asked.clone(), lane.clone());
        let reading = cx.spawn(async move |outputs, cx| {
            if let Some(mut turn) = turn {
                turn.next().await;
            }
            let read = client.at::<Output>(&host, "read_tool_output", arguments);
            let made = cx.background_spawn(async move {
                let output = read.await?;
                let first = output.start_line.or(reads.from).filter(|_| reads.file);
                let stdout = lines(&output.stdout, reads.language, first);
                let stderr = lines(&output.stderr, None, None);
                Ok::<_, String>((output, stdout, stderr))
            });
            let made = made.await;
            // At once: whoever shows it has to know, as it grows, whether its reader waited for it.
            cx.update(|cx| {
                let _ = outputs.update(cx, |outputs, cx| {
                    if away {
                        outputs.turn_over();
                    }
                    outputs.arrived(&key, made, cx);
                });
                match key.full || lane.has_opened(&key.tool, cx) {
                    true => opened::moved(&lane.of, cx),
                    false => opened::comes(&lane.of, cx),
                }
            });
        });
        let entry = Entry {
            read: Read::Reading,
            used: cx.background_executor().now(),
            bytes: 0,
            _reading: Some(reading),
        };
        self.entries.insert(asked.clone(), entry);
    }

    /// Takes a place among the reads of other computers, or waits for one.
    fn turn(&mut self) -> Option<mpsc::Receiver<()>> {
        if self.away < AT_ONCE {
            self.away += 1;
            return None;
        }
        let (over, turn) = mpsc::channel(1);
        self.waiting.push_back(over);
        Some(turn)
    }

    fn turn_over(&mut self) {
        match self.waiting.pop_front() {
            Some(mut next) => {
                let _ = next.try_send(());
            }
            None => self.away -= 1,
        }
    }

    fn arrived(
        &mut self,
        asked: &Asked,
        made: Result<(Output, Code, Code), String>,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        if let Some(entry) = self.entries.get_mut(asked) {
            entry.used = now;
            entry._reading = None;
            entry.read = match made {
                Ok((output, stdout, stderr)) => {
                    entry.bytes = output.stdout.text.len() + output.stderr.text.len();
                    Read::Ready(Rc::new(Shown {
                        output,
                        stdout: Rc::new(stdout),
                        stderr: Rc::new(stderr),
                    }))
                }
                Err(error) => Read::Failed(error.into()),
            };
        }
        self.trim(now);
        cx.notify();
    }

    /// Lets go of what was shown longest ago, past what is kept.
    fn trim(&mut self, now: Instant) {
        let mut past: Vec<(Instant, usize, Asked)> = self
            .entries
            .iter()
            .filter(|(_, entry)| !matches!(entry.read, Read::Reading))
            .filter(|(_, entry)| now.saturating_duration_since(entry.used) > SHOWS)
            .map(|(asked, entry)| (entry.used, entry.bytes, asked.clone()))
            .collect();
        past.sort_by_key(|(used, ..)| *used);
        let mut bytes: usize = self.entries.values().map(|entry| entry.bytes).sum();
        for (_, size, asked) in past {
            if self.entries.len() <= KEPT && bytes <= KEPT_BYTES {
                break;
            }
            self.entries.remove(&asked);
            bytes -= size;
        }
    }
}
