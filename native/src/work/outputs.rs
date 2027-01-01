//! What calls returned: read from the computer that ran them, which keeps it, as a step shows some of it
//! or a reader opens a call (src/lib/tool-output.ts). Never saved, synced or exported.
//!
//! What was read stays for a while, so that opening a call again asks nothing of that computer.
//! What shows is never let go of, however large it is.
use super::{
    lane::Lane,
    opened,
    tested::{self, Score},
};
use crate::{
    chat::Of,
    client::Host,
    model::HasModel,
    text::highlight,
    ui::{Code, Lines},
};
use futures::{StreamExt, channel::mpsc};
use gpui_kit::{App, AppContext as _, Context, Entity, EntityId, Global, SharedString, Task};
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
    /// How the tests went it tells of, where it was read for those.
    pub score: Option<Rc<Score>>,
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
    /// The command whose tests are counted in it.
    pub tests: Option<SharedString>,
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
    /// Those whose work shows it once it arrives: a reply and the same one in a copy of its chat, for two.
    waits: Vec<Rc<Lane>>,
    _reading: Option<Task<()>>,
}

impl Entry {
    fn waits_for(&mut self, lane: &Rc<Lane>) {
        let same = |own: &Rc<Lane>| own.of.message == lane.of.message;
        if matches!(self.read, Read::Reading) && !self.waits.iter().any(same) {
            self.waits.push(lane.clone());
        }
    }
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

/// All of them, for whoever hears of what arrived otherwise.
pub(super) fn id(cx: &App) -> Option<EntityId> {
    let Kept(outputs) = cx.try_global::<Kept>()?;
    Some(outputs.entity_id())
}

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
                entry.waits_for(lane);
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

/// Asks again for a result that could not be read, unless that was asked for since.
pub fn retry(asked: &Asked, of: &Of, cx: &mut App) {
    outputs(cx).update(cx, |outputs, _| {
        let entry = outputs.entries.get(asked);
        if entry.is_some_and(|entry| matches!(entry.read, Read::Failed(_))) {
            outputs.entries.remove(asked);
        }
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
        let key = asked.clone();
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
                // Some programs tell of their tests in the one and some in the other.
                let score = reads.tests.and_then(|command| {
                    let both: [&str; 2] = [&output.stdout.text, &output.stderr.text];
                    tested::score(&both.join("\n"), &command)
                });
                Ok::<_, String>((output, stdout, stderr, score))
            });
            let made = made.await;
            // At once: whoever shows it has to know, as it grows, whether its reader waited for it.
            cx.update(|cx| {
                let waits = outputs.update(cx, |outputs, cx| {
                    if away {
                        outputs.turn_over();
                    }
                    outputs.arrived(&key, made, cx)
                });
                for lane in waits.unwrap_or_default() {
                    let opened = key.full || lane.has_opened(&key.tool, cx);
                    opened::brings(&lane.of, &key.tool, opened, cx);
                }
            });
        });
        let entry = Entry {
            read: Read::Reading,
            used: cx.background_executor().now(),
            bytes: 0,
            waits: vec![lane.clone()],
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

    /// Answers whose work shows it.
    fn arrived(
        &mut self,
        asked: &Asked,
        made: Result<(Output, Code, Code, Option<Score>), String>,
        cx: &mut Context<Self>,
    ) -> Vec<Rc<Lane>> {
        let now = cx.background_executor().now();
        let mut waits = Vec::new();
        if let Some(entry) = self.entries.get_mut(asked) {
            waits = std::mem::take(&mut entry.waits);
            entry.used = now;
            entry._reading = None;
            entry.read = match made {
                Ok((output, stdout, stderr, score)) => {
                    entry.bytes = output.stdout.text.len() + output.stderr.text.len();
                    Read::Ready(Rc::new(Shown {
                        output,
                        stdout: Rc::new(stdout),
                        stderr: Rc::new(stderr),
                        score: score.map(Rc::new),
                    }))
                }
                Err(error) => Read::Failed(error.into()),
            };
        }
        self.trim(now);
        cx.notify();
        waits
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        model::{Chat, Model},
        work::kept::Work,
    };
    use gpui_kit::TestAppContext;
    use std::cell::RefCell;

    /// The reply of a chat and that of a copy of it have the same calls. What one of these returned is read once,
    /// whoever asks for it meanwhile, and both hear of it.
    #[gpui_kit::test]
    fn a_result_is_read_once_for_everybody_who_shows_it(cx: &mut TestAppContext) {
        let staged = cx.update(|cx| Model::stage(json!({ "conversations": [] }), 0, cx));
        staged.holds("read_tool_output");
        let lanes = ["reply", "its-copy"].map(|message| {
            let of = Of {
                chat: cx.new(|_| Chat::default()),
                chat_id: format!("chat-of-{message}").into(),
                message: message.into(),
                last: true,
                read_only: false,
            };
            let work = Rc::new(RefCell::new(Work::new(of.chat.downgrade())));
            Lane::reading(&of, &work, "history".into(), false)
        });
        let asked = Asked {
            run: "run".into(),
            tool: "call".into(),
            full: false,
            size: 12,
        };
        let reads = |cx: &mut TestAppContext| {
            let read = |lane| cx.update(|cx| read(&asked, Reads::default(), lane, cx));
            let read = [&lanes[0], &lanes[1], &lanes[0]].map(read);
            cx.run_until_parked();
            (read, staged.asked("read_tool_output").len())
        };
        let heard = |cx: &mut TestAppContext| {
            let of = |message| cx.update(|cx| opened::came(message, cx));
            ["reply", "its-copy"].map(of)
        };
        let (read, count) = reads(cx);
        assert!(read.iter().all(|read| matches!(read, Read::Reading)) && count == 1);
        // A button from before asks for nothing that is on its way.
        cx.update(|cx| retry(&asked, &lanes[0].of, cx));
        assert_eq!(reads(cx).1, 1);
        staged.release("read_tool_output", Err("It is off.".into()));
        cx.run_until_parked();
        assert_eq!(heard(cx), [1, 1]);
        let (read, count) = reads(cx);
        assert!(read.iter().all(|read| matches!(read, Read::Failed(_))) && count == 1);
        cx.update(|cx| retry(&asked, &lanes[1].of, cx));
        assert_eq!(reads(cx).1, 2);
        let output = json!({ "truncated": false, "images": [],
            "stdout": { "text": "Done.", "bytes": 5, "complete": true },
            "stderr": { "text": "", "bytes": 0, "complete": true } });
        staged.release("read_tool_output", Ok(output));
        cx.run_until_parked();
        assert_eq!(heard(cx), [2, 2]);
        let (read, count) = reads(cx);
        assert!(read.iter().all(|read| matches!(read, Read::Ready(_))) && count == 2);
    }
}
