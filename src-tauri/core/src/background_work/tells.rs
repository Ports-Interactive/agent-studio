//! What a chat's user writes to one of its Claude sub-agents, on that one's page, while it works.
//!
//! Claude Code takes a message for a sub-agent from Claude's own app alone (`send_task_message`, which it
//! refuses here: 2.1.358, probed 2026-12-28), so this goes the way it gives every host, its hooks. A
//! sub-agent reads what the hook of one of its calls adds with that call's result, and what the hook of its
//! end answers instead of ending. So what was written waits for whichever comes first, and stands in the
//! sub-agent's record from the start (`activity::Told`), with no place among its work until it was read:
//! nothing is lost where the sub-agent ends first.
//!
//! The agent that started the sub-agent hears of it too. Without that it took what its sub-agent did
//! otherwise for a mistake, also where the report said that the user had asked for it. In a call, as the one
//! that waits for the sub-agent, it hears with the hook of that call. In none, as it waits for one in the
//! background or writes its answer, the chat's own is told at once, and so ahead of the report (`notes`). What
//! it had not heard as its reply ended, by Stop perhaps, goes with the next message, whichever process has its
//! session then (`ToHear`). The hook of a turn's beginning is never asked for: Claude Code throws away the message
//! a turn begins with where that is answered too late (`no_hook_is_asked_for_that_can_lose_a_message`).
//!
//! The reply that runs holds the records, so it does what is asked (`Watch::told`, `Watch::does`) and
//! answers the hooks (`Watch::hears`), in the order things come to it. Nothing counts as read before the
//! CLI has the answer that holds it (`Watch::read`), and whoever wrote the words hears that they arrived
//! once they are saved, for the message box lets go of them then.
use super::{
    notes::{Notes, Seen},
    Event, Registry, State, Watch,
};
use crate::{
    chat_images,
    protocol::activity::{Told, ToolActivity, ToolDecoder},
    providers::ChatImage,
    reply_record, tool_output, App,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{HashSet, VecDeque},
    fmt, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::{oneshot, Notify};
use tokio_util::sync::CancellationToken;

/// How long the reply that runs may take to do what is asked of it.
const ANSWER_WAIT: Duration = Duration::from_secs(10);

/// Why nothing is taken back: it was read, or somebody did that before.
pub const HAS_READ: &str = "It has read this already.";
pub const TAKEN_BACK: &str = "This was taken back already.";
/// What whoever wrote to a sub-agent hears where the words are with it and not in its chat yet.
const UNSAVED: &str = "The sub-agent has this, but it could not be saved.";

/// Why nothing came of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refused {
    /// The sub-agent ended.
    Gone,
    /// No reply runs that could be asked, as between one that handed over its process and the next.
    Idle,
    /// What is taken back was read before.
    Read,
    /// It was taken back before.
    Taken,
    Silent,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Gone | Self::Idle => "This sub-agent no longer runs.",
            Self::Read => HAS_READ,
            Self::Taken => TAKEN_BACK,
            Self::Silent => "Claude did not take it.",
        })
    }
}

type Answer = Result<(), Refused>;

/// What the user wrote, as a window sends it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Words {
    id: String,
    text: String,
    /// References to the image store.
    #[serde(default)]
    images: Vec<ChatImage>,
}

impl Words {
    fn check(&self) -> Result<(), String> {
        let says = !self.text.trim().is_empty() || !self.images.is_empty();
        let named = self
            .images
            .iter()
            .all(|image| image.data.is_none() && image.validate().is_ok());
        if uuid::Uuid::parse_str(&self.id).is_err() || !says || self.text.contains('\0') || !named {
            return Err("This message cannot be sent to a sub-agent.".into());
        }
        Ok(())
    }
}

/// Words with their pictures in files, as text alone reaches a sub-agent.
#[derive(Clone, Debug)]
struct Unread {
    task: String,
    id: String,
    text: String,
    pictures: Vec<PathBuf>,
}

/// What the agent that started a sub-agent has yet to hear: `by` is its task, or none for the chat's own.
#[derive(Clone, Debug)]
struct Unheard {
    id: u64,
    /// The session whose agents it is for.
    session: Arc<str>,
    by: Option<String>,
    /// Looked at with every line of a reply for as long as it waits, and never copied for that.
    text: Arc<str>,
    /// It is on its way to the chat's own agent.
    goes: bool,
}

/// What the agents of one chat have yet to hear of their sub-agents. It is the chat's and of none of its processes,
/// so one that goes on with the session of another tells what that one's agent had not heard.
#[derive(Default)]
pub(super) struct ToHear {
    /// The session that goes on now. What is for another waits until that does again: after a rewind nobody knows
    /// those sub-agents, unless it is undone.
    session: Arc<str>,
    /// By their numbers, which rise.
    all: Vec<Unheard>,
    numbers: u64,
}

impl ToHear {
    /// Another process has the chat, with `session`: what was on its way ended with the one before.
    pub(super) fn begins(&mut self, session: &str) {
        self.session = session.into();
        self.all.iter_mut().for_each(|own| own.goes = false);
    }

    pub(super) fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// The agent `by`, or the chat's own, has `text` yet to hear.
    fn adds(&mut self, by: Option<String>, text: Arc<str>) {
        self.numbers += 1;
        self.all.push(Unheard {
            id: self.numbers,
            session: self.session.clone(),
            by,
            text,
            goes: false,
        });
    }

    fn go(&mut self, numbers: &[u64]) {
        let own = |own: &&mut Unheard| numbers.binary_search(&own.id).is_ok();
        self.all
            .iter_mut()
            .filter(own)
            .for_each(|own| own.goes = true);
    }

    fn were_heard(&mut self, numbers: &[u64]) {
        self.all
            .retain(|own| numbers.binary_search(&own.id).is_err());
    }
}

#[derive(Default)]
struct Kept {
    /// What no sub-agent has read yet, the oldest first.
    unread: Vec<Unread>,
    /// The sub-agents that were let end, whom nothing reaches unless their agent wakes them.
    over: HashSet<String>,
    /// All that was taken, by its id: what is sent twice is taken once.
    taken: HashSet<String>,
    notes: Notes,
    /// The numbers of what went ahead of messages, until one is answered.
    ahead: Vec<u64>,
}

enum What {
    Tell(Words, Vec<PathBuf>),
    TakeBack(String),
}

/// Something asked of the reply that runs.
pub(crate) struct Ask {
    /// The sub-agent's task, or the call that started it.
    agent: String,
    what: What,
    answer: oneshot::Sender<Answer>,
}

/// What came of it.
pub(crate) struct Done {
    /// The records of the reply that runs that changed, which are its to tell before whoever asked hears.
    pub records: Vec<ToolActivity>,
    came: Answer,
    answer: oneshot::Sender<Answer>,
}

impl Done {
    pub(crate) fn answers(self) {
        let _ = self.answer.send(self.came);
    }
}

/// What is under way for the sub-agents of one chat's CLI.
#[derive(Default)]
pub(super) struct Tells {
    asked: Mutex<VecDeque<Ask>>,
    added: Notify,
    kept: Mutex<Kept>,
    /// Never held as another of these is taken.
    to_hear: Arc<Mutex<ToHear>>,
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Tells {
    pub(super) fn of(to_hear: Arc<Mutex<ToHear>>) -> Self {
        Self {
            to_hear,
            ..Self::default()
        }
    }

    /// No reply is there to do what was asked: whoever asked hears so.
    pub(super) fn let_go(&self) {
        lock(&self.asked).clear();
    }

    /// The CLI started the work of a task, again perhaps, or told how it ended, or began a turn.
    pub(super) fn observe(&self, value: &Value) {
        if value["subtype"] == "init" {
            lock(&self.kept).notes.begins(value);
        }
        let Some(task) = value["task_id"].as_str() else {
            return;
        };
        match value["subtype"].as_str() {
            Some("task_started") => {
                lock(&self.kept).over.remove(task);
            }
            // One that was stopped or failed asks nothing as it ends. What it did not read stays unread.
            Some("task_notification") => {
                let mut kept = lock(&self.kept);
                kept.unread.retain(|own| own.task != task);
                kept.over.insert(task.into());
            }
            _ => {}
        }
    }

    fn does(&self, task: &str, what: What, tools: &mut ToolDecoder) -> (Answer, Vec<ToolActivity>) {
        let mut kept = lock(&self.kept);
        match what {
            What::Tell(words, _) if kept.taken.contains(&words.id) => (Ok(()), vec![]),
            What::Tell(words, pictures) => {
                let runs = tools.sub_agent(task).is_some_and(|own| own.runs);
                if !runs || kept.over.contains(task) {
                    return (Err(Refused::Gone), vec![]);
                }
                kept.taken.insert(words.id.clone());
                kept.unread.push(Unread {
                    task: task.into(),
                    id: words.id.clone(),
                    text: words.text.clone(),
                    pictures,
                });
                let told = Told::new(words.id, words.text, words.images);
                (Ok(()), tools.tells(task, told))
            }
            What::TakeBack(id) => {
                let read = tools.has_read(&id);
                if read != Some(true) {
                    // Its CLI brings it to nobody any more, whoever has the record.
                    kept.unread.retain(|own| own.id != id);
                    // Written again it is another message, also under the same id.
                    kept.taken.remove(&id);
                }
                match read {
                    None => (Err(Refused::Gone), vec![]),
                    Some(true) => (Err(Refused::Read), vec![]),
                    Some(false) => (Ok(()), tools.takes_back(&id)),
                }
            }
        }
    }
}

/// What a hook's answer adds of all this, which changes nothing until the CLI has it (`Watch::read`).
#[derive(Clone, Default)]
pub(crate) struct Adds {
    event: String,
    text: Option<String>,
    /// The sub-agent that reads its user's words with it, by its task, and those.
    reads: Option<(String, Vec<Unread>)>,
    /// What an agent hears with it of its sub-agents.
    hears: Vec<u64>,
}

impl Adds {
    fn answered(value: &Value, output: Value) -> Value {
        json!({"type":"control_response","response":{
            "subtype":"success","request_id":value["request_id"],"response":output
        }})
    }

    /// The answer to the hook `value` of a sub-agent that is about to end and has words to read: it goes
    /// on with them instead.
    pub(crate) fn holds(&self, value: &Value) -> Option<Value> {
        let text = self.text.as_ref().filter(|_| self.event == ENDS)?;
        Some(Self::answered(
            value,
            json!({"decision":"block","reason":text}),
        ))
    }

    /// Whether the CLI has these words, which were written to it last. Its pipe takes them before they are through,
    /// and says whether they were with the next ones. One that reads nothing any more keeps no Stop waiting.
    pub(crate) async fn arrives(
        &self,
        stdin: &mut (impl AsyncWrite + Unpin),
        cancel: &CancellationToken,
    ) -> io::Result<bool> {
        if self.text.is_none() {
            return Ok(false);
        }
        tokio::select! {
            biased;
            flushed = stdin.flush() => flushed.map(|()| true),
            () = cancel.cancelled() => Ok(false),
        }
    }

    /// The answer to a hook that has no other for now: these words alone.
    pub(crate) fn alone(&self, value: &Value) -> Option<Value> {
        self.text.as_ref().filter(|_| self.event != ENDS)?;
        let mut answer = Self::answered(value, json!({}));
        self.joins(&mut answer);
        Some(answer)
    }

    /// Adds them to `answer`, which answers the same hook with what else its agent is to read.
    pub(crate) fn joins(&self, answer: &mut Value) {
        let Some(text) = self.text.as_ref().filter(|_| self.event != ENDS) else {
            return;
        };
        let output = &mut answer["response"]["response"]["hookSpecificOutput"];
        let before = output["additionalContext"].as_str().map(str::to_owned);
        let all = match before {
            Some(before) => format!("{before}\n\n{text}"),
            None => text.clone(),
        };
        *output = json!({"hookEventName":self.event,"additionalContext":all});
    }
}

/// The hook a sub-agent asks as it is about to end.
const ENDS: &str = "SubagentStop";

/// `path` as the CLI that runs in WSL names it, whose folder for a drive is `/mnt/<drive>`.
fn named(path: &Path, wsl: bool) -> String {
    let path = path.to_string_lossy();
    if !wsl {
        return path.into_owned();
    }
    let own = path.replace('\\', "/");
    let own = own.strip_prefix("//?/").unwrap_or(&own);
    match own.split_once(":/") {
        Some((drive, rest)) => format!("/mnt/{}/{rest}", drive.to_lowercase()),
        None => own.to_owned(),
    }
}

/// What a sub-agent reads of what its user wrote.
fn for_the_sub_agent(words: &[Unread], wsl: bool) -> String {
    let mut text = String::from(
        "The user of this conversation follows your work in Agent Studio as you do it, and writes to you directly:",
    );
    for own in words {
        if !own.text.trim().is_empty() {
            text.push_str("\n\n");
            text.push_str(own.text.trim_end());
        }
        if !own.pictures.is_empty() {
            text.push_str("\n\nThey attached these pictures. Look at each with your Read tool:");
            for picture in &own.pictures {
                text.push_str(&format!("\n- {}", named(picture, wsl)));
            }
        }
    }
    text.push_str("\n\nTake it into account from here on, also where it changes your task, and say in your report what they asked of you.");
    text
}

/// How what an agent hears of its sub-agents begins, by which it is known for the app's words.
pub const FROM_THE_APP: &str =
    "This is from Agent Studio, the app the user has this conversation in";

/// What the agent that started the sub-agent `name` hears of it. The report of one in the background comes
/// with Claude Code's own warning that nothing in it is the user's word, so this says whose it is.
fn for_its_agent(name: &str, words: &[Unread]) -> String {
    let mut text = format!(
        "{FROM_THE_APP}, and not from a sub-agent. While your sub-agent \"{name}\" worked, the user opened its page in the app and wrote this to it:"
    );
    for own in words {
        if !own.text.trim().is_empty() {
            text.push_str("\n\n");
            text.push_str(own.text.trim_end());
        }
        match own.pictures.len() {
            0 => {}
            1 => text.push_str("\n\n(with a picture attached)"),
            many => text.push_str(&format!("\n\n(with {many} pictures attached)")),
        }
    }
    text.push_str("\n\nIt has read that, so what it does otherwise than you asked is what the user asked it for. You need not check this with them, and nothing else is asked of you.");
    text
}

impl State {
    /// The task a sub-agent is named by: its own id, or the call that started it.
    fn task_named(&self, agent: &str) -> String {
        let call = agent.strip_prefix("claude:").unwrap_or(agent);
        let mut tasks = self.tasks.iter();
        let task = tasks.find(|(_, own)| *own == call);
        task.map_or(agent, |(task, _)| task).to_owned()
    }
}

impl Watch {
    /// The reply that reads the CLI's output now.
    fn run(&self) -> Option<String> {
        self.state.lock().ok()?.following.clone()
    }

    async fn asks(&self, agent: &str, what: What) -> Answer {
        let (answer, answered) = oneshot::channel();
        {
            // A reply that ends lets go of what was asked of it, so none is asked once it did.
            let state = lock(&self.state);
            if state.following.is_none() {
                return Err(Refused::Idle);
            }
            lock(&self.tells.asked).push_back(Ask {
                agent: agent.into(),
                what,
                answer,
            });
        }
        self.tells.added.notify_one();
        match tokio::time::timeout(ANSWER_WAIT, answered).await {
            Ok(Ok(answer)) => answer,
            // The reply ended first (`Tells::let_go`).
            Ok(Err(_)) => Err(Refused::Idle),
            Err(_) => Err(Refused::Silent),
        }
    }

    /// The next thing asked of the reply that runs, for which it waits beside everything else.
    pub(crate) async fn told(&self) -> Ask {
        loop {
            let next = lock(&self.tells.asked).pop_front();
            match next {
                // Whoever asked gave it up.
                Some(ask) if ask.answer.is_closed() => {}
                Some(ask) => return ask,
                None => self.tells.added.notified().await,
            }
        }
    }

    /// Changes the records of the sub-agent of the task `task`: those of the reply that runs, `own`, whose
    /// changes are its to tell, or those of a reply that handed over its process, told from here.
    fn at<T>(
        &self,
        task: &str,
        own: &mut ToolDecoder,
        change: impl FnOnce(&mut ToolDecoder) -> (T, Vec<ToolActivity>),
    ) -> (T, Vec<ToolActivity>) {
        if own.sub_agent(task).is_some() {
            return change(own);
        }
        let (done, events) = self.at_handed(&mut lock(&self.state), task, own, change);
        self.send(events);
        (done, vec![])
    }

    /// The same for one that the reply that runs has not: what is to be told of those that have it.
    fn at_handed<T>(
        &self,
        state: &mut State,
        task: &str,
        own: &mut ToolDecoder,
        change: impl FnOnce(&mut ToolDecoder) -> (T, Vec<ToolActivity>),
    ) -> (T, Vec<Event>) {
        let mut handed = state.handed.iter_mut();
        match handed.find(|handed| handed.tools.sub_agent(task).is_some()) {
            Some(handed) => {
                let (done, records) = change(&mut handed.tools);
                (done, self.reports(&handed.run_id, records, None))
            }
            None => (change(own).0, vec![]),
        }
    }

    /// Does what was asked, in the records of `own`, the reply that runs.
    pub(crate) fn does(&self, ask: Ask, own: &mut ToolDecoder) -> Done {
        let task = lock(&self.state).task_named(&ask.agent);
        let does = |tools: &mut ToolDecoder| self.tells.does(&task, ask.what, tools);
        let (came, records) = self.at(&task, own, does);
        Done {
            records,
            came,
            answer: ask.answer,
        }
    }

    /// Takes `id` back from the sub-agent `agent` where no reply is there to do it: one that ended may have handed
    /// its records over already, for the next to come. None where that one is there by now, which has to be asked,
    /// for it may be giving the words to its CLI this moment.
    fn lets_go_of(&self, agent: &str, id: &str) -> Option<Answer> {
        let mut state = lock(&self.state);
        if state.following.is_some() {
            return None;
        }
        let task = state.task_named(agent);
        let does = |tools: &mut ToolDecoder| {
            let what = What::TakeBack(id.into());
            self.tells.does(&task, what, tools)
        };
        let nobody = &mut ToolDecoder::default();
        let (done, events) = self.at_handed(&mut state, &task, nobody, does);
        drop(state);
        self.send(events);
        Some(done)
    }

    /// What the answer to the hook `value` adds: a sub-agent reads what its user wrote, or an agent hears
    /// what its sub-agent read. `own` are the records of the reply that runs.
    pub(crate) fn hears(&self, value: &Value, wsl: bool, own: &ToolDecoder) -> Adds {
        let request = &value["request"];
        let input = &request["input"];
        let event = input["hook_event_name"].as_str().unwrap_or_default();
        let step = matches!(event, ENDS | "PostToolUse" | "PostToolUseFailure");
        if value["type"] != "control_request" || request["subtype"] != "hook_callback" || !step {
            return Default::default();
        }
        let agent = input["agent_id"].as_str().filter(|id| !id.is_empty());
        let reads: Vec<Unread> = {
            let kept = lock(&self.tells.kept);
            let theirs = kept.unread.iter();
            let theirs = theirs.filter(|own| Some(&*own.task) == agent);
            theirs.cloned().collect()
        };
        if let Some(agent) = agent {
            let mut kept = lock(&self.tells.kept);
            match event == ENDS && reads.is_empty() {
                true => kept.over.insert(agent.into()),
                false => kept.over.remove(agent),
            };
        }
        let mut texts = vec![];
        if !reads.is_empty() {
            texts.push(for_the_sub_agent(&reads, wsl));
        }
        let mut hears = vec![];
        if event != ENDS {
            for note in self.unheard(agent, own) {
                hears.push(note.id);
                texts.push(note.text.to_string());
            }
        }
        Adds {
            event: event.into(),
            text: (!texts.is_empty()).then(|| texts.join("\n\n")),
            reads: agent.map(|task| (task.into(), reads)),
            hears,
        }
    }

    /// The line that tells the chat's own agent what no call of its brings it (`notes`), where there is any, which
    /// is on its way from then on: `own` are the records of the reply that runs.
    pub(crate) fn note(&self, own: &ToolDecoder) -> Option<Value> {
        if own.is_in_a_call() || !lock(&self.tells.kept).notes.can_go() {
            return None;
        }
        let (says, text) = self.due(own)?;
        Some(lock(&self.tells.kept).notes.line(says, &text))
    }

    /// What the chat's own agent has yet to hear as a message goes to it, and reads ahead of that.
    pub(crate) fn tells_ahead(&self) -> Option<String> {
        // Of the reply that begins it is in no call yet.
        let (says, text) = self.due(&ToolDecoder::default())?;
        lock(&self.tells.kept).ahead.extend(says);
        Some(text)
    }

    /// Such a message is answered, so its agent has read that, and what went ahead of one that never was.
    pub(crate) fn is_answered(&self) {
        let mut says = std::mem::take(&mut lock(&self.tells.kept).ahead);
        // What a sub-agent of its was to hear is its own only as that one ends.
        says.sort_unstable();
        if !says.is_empty() {
            lock(&self.tells.to_hear).were_heard(&says);
        }
    }

    /// What the chat's own agent has yet to hear, with its numbers, which is on its way from then on.
    fn due(&self, own: &ToolDecoder) -> Option<(Vec<u64>, String)> {
        let all = self.unheard(None, own);
        let texts: Vec<&str> = all.iter().map(|note| &*note.text).collect();
        let says: Vec<u64> = all.iter().map(|note| note.id).collect();
        lock(&self.tells.to_hear).go(&says);
        (!says.is_empty()).then(|| (says, texts.join("\n\n")))
    }

    /// Whether every agent has what it was to hear, by what the CLI says.
    #[cfg(test)]
    pub(crate) fn has_told_all(&self) -> bool {
        lock(&self.tells.to_hear).is_empty()
    }

    /// Whether `line` is of the turn in which the CLI takes that, and so for nobody.
    pub(super) fn is_a_notes(&self, line: &str) -> bool {
        if !lock(&self.tells.kept).notes.may_be(line) {
            return false;
        }
        let Ok(value) = serde_json::from_str(line) else {
            return false;
        };
        let seen = lock(&self.tells.kept).notes.sees(&value);
        if let Seen::Heard(says) = &seen {
            lock(&self.tells.to_hear).were_heard(says);
        }
        seen != Seen::Nothing
    }

    /// The CLI has the answer `adds` went with: whom it was for has read it. The records of `own`, the
    /// reply that runs, that change by it.
    pub(crate) fn read(&self, adds: Adds, own: &mut ToolDecoder) -> Vec<ToolActivity> {
        lock(&self.tells.to_hear).were_heard(&adds.hears);
        let Some((task, words)) = adds.reads.filter(|(_, words)| !words.is_empty()) else {
            return vec![];
        };
        let read: HashSet<&str> = words.iter().map(|own| &*own.id).collect();
        let unread = |own: &Unread| !read.contains(&*own.id);
        lock(&self.tells.kept).unread.retain(unread);
        let (reached, records) = self.at(&task, own, |tools| {
            let reached = tools.sub_agent(&task);
            (reached, tools.reads(&read))
        });
        if let Some(reached) = reached {
            let text = for_its_agent(&reached.name, &words);
            lock(&self.tells.to_hear).adds(reached.by, text.into());
        }
        records
    }

    /// What `agent`, or the chat's own, has yet to hear of its sub-agents, and is not on its way to it. What one
    /// that ended was to hear is the chat's own agent's.
    fn unheard(&self, agent: Option<&str>, own: &ToolDecoder) -> Vec<Unheard> {
        let all: Vec<Unheard> = {
            let to_hear = lock(&self.tells.to_hear);
            let all = to_hear.all.iter();
            let all = all.filter(|note| !note.goes && note.session == to_hear.session);
            all.cloned().collect()
        };
        if all.is_empty() {
            return vec![];
        }
        // Never both locks at once but this one's within the state's (`Watch::does`).
        let runs = |task: &str| {
            let here = own.sub_agent(task).is_some_and(|own| own.runs);
            let elsewhere = || {
                self.state.lock().is_ok_and(|state| {
                    let mut handed = state.handed.iter();
                    handed.any(|own| own.tools.sub_agent(task).is_some_and(|own| own.runs))
                })
            };
            (here || elsewhere()) && !lock(&self.tells.kept).over.contains(task)
        };
        let is_theirs = |note: &Unheard| match (agent, note.by.as_deref()) {
            (None, Some(by)) => !runs(by),
            (agent, by) => agent == by,
        };
        all.into_iter().filter(is_theirs).collect()
    }
}

/// Puts the pictures of `words` into files their sub-agent can open, beside the results of the calls of the
/// reply `run`, which stay as long as its chat does.
async fn laid_out(app: &App, run: &str, words: &Words) -> Result<Vec<PathBuf>, String> {
    if words.images.is_empty() {
        return Ok(vec![]);
    }
    let folder = tool_output::root(app)?
        .join(run)
        .join(tool_output::key(&format!("told:{}", words.id)));
    let mut files = vec![];
    for (at, image) in words.images.iter().enumerate() {
        let hash = image.hash.as_deref().unwrap_or_default();
        let bytes = chat_images::ensure(app, hash)
            .await
            .map_err(|error| format!("{}: {error}", image.name))?;
        let ending = tool_output::extension(&image.media_type);
        files.push((folder.join(format!("image-{}.{ending}", at + 1)), bytes));
    }
    let written = crate::panics::spawn_blocking(move || {
        let write = |(path, bytes): (PathBuf, Vec<u8>)| {
            tool_output::write_file(&path, &bytes)?;
            Ok(path)
        };
        files.into_iter().map(write).collect()
    });
    written
        .await
        .unwrap_or_else(|_| Err("Cannot write an image".into()))
}

fn watch_of(app: &App, conversation: &str) -> Option<std::sync::Arc<Watch>> {
    app.try_state::<Registry>()?.of(conversation)
}

/// Has the running sub-agent `agent` of the chat `conversation` read `words` at its next step, and answers
/// once its record is saved with them. It is named by its task or by the call that started it.
pub async fn tell(app: &App, conversation: &str, agent: &str, words: Words) -> Result<(), String> {
    words.check()?;
    let gone = || Refused::Gone.to_string();
    let watch = watch_of(app, conversation).ok_or_else(gone)?;
    let run = watch.run().ok_or_else(gone)?;
    let pictures = laid_out(app, &run, &words).await?;
    let asked = watch.asks(agent, What::Tell(words, pictures)).await;
    asked.map_err(|refused| refused.to_string())?;
    let kept = reply_record::saves(app, conversation).await;
    kept.then_some(()).ok_or_else(|| UNSAVED.into())
}

/// Takes back what the user wrote to the sub-agent `agent`, which has not read it: `run` is the reply that
/// recorded it, which may have ended with it unread.
pub async fn take_back(
    app: &App,
    conversation: &str,
    run: &str,
    agent: &str,
    id: &str,
) -> Result<(), String> {
    let asked = match watch_of(app, conversation) {
        Some(watch) => loop {
            match watch.asks(agent, What::TakeBack(id.into())).await {
                Err(Refused::Idle) => {
                    if let Some(done) = watch.lets_go_of(agent, id) {
                        break done;
                    }
                }
                asked => break asked,
            }
        },
        None => Err(Refused::Gone),
    };
    match asked {
        Ok(()) => {
            reply_record::saves(app, conversation).await;
            Ok(())
        }
        // No reply that runs holds it.
        Err(Refused::Gone) => reply_record::takes_back(app, conversation, run, id).await,
        Err(refused) => Err(refused.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::background_work::Emit;
    use std::{
        pin::Pin,
        sync::Arc,
        task::{Context, Poll},
    };

    /// A chat's watch with the reply `run` reading its CLI, whose agent started `starts` (task, call,
    /// and the call of the sub-agent that started it).
    struct Chat {
        watch: Arc<Watch>,
        own: ToolDecoder,
        told: Arc<Mutex<Vec<Event>>>,
    }

    fn started(task: &str, call: &str, by: Option<&str>) -> Vec<Value> {
        let name = format!("Agent {task}");
        vec![
            json!({"type":"assistant","parent_tool_use_id":by,"message":{"content":[
                {"type":"tool_use","id":call,"name":"Agent","input":{"description":name,"prompt":"Work"}}]}}),
            json!({"type":"system","subtype":"task_started","task_id":task,"tool_use_id":call,
                "task_type":"local_agent","description":name,"is_backgrounded":false}),
        ]
    }

    impl Chat {
        fn new() -> Self {
            let told = Arc::new(Mutex::new(vec![]));
            let sink = told.clone();
            let emit: Emit = Box::new(move |event| lock(&sink).push(event));
            let watch = Watch::new("conversation", emit);
            watch.follow("run");
            let own = ToolDecoder::default();
            Self { watch, own, told }
        }

        fn with(starts: &[(&str, &str, Option<&str>)]) -> Self {
            let mut chat = Self::new();
            for (task, call, by) in starts {
                for line in started(task, call, *by) {
                    chat.line(&line);
                }
            }
            chat
        }

        /// A line of the CLI, as its reader and then the reply take it.
        fn line(&mut self, value: &Value) {
            self.watch.observe(&value.to_string());
            if !self.watch.route(value) {
                self.own.decode("claude", value);
            }
        }

        /// What the user asks, done by the reply that runs.
        async fn asks(&mut self, agent: &str, what: What) -> Answer {
            let asked = self.watch.clone();
            let agent = agent.to_owned();
            let asked = tokio::spawn(async move { asked.asks(&agent, what).await });
            let ask = self.watch.told().await;
            self.watch.does(ask, &mut self.own).answers();
            asked.await.unwrap()
        }

        async fn tells(&mut self, agent: &str, text: &str) -> (Answer, String) {
            let id = uuid::Uuid::new_v4().to_string();
            let words = Words {
                id: id.clone(),
                text: text.into(),
                images: vec![],
            };
            (self.asks(agent, What::Tell(words, vec![])).await, id)
        }

        /// What the hook of `agent` is answered with, which the CLI then has.
        fn hook(&mut self, event: &str, agent: Option<&str>) -> Adds {
            let adds = self.watch.hears(&hook(event, agent), false, &self.own);
            self.watch.read(adds.clone(), &mut self.own);
            adds
        }

        /// What the record of the call `call` says was written to that sub-agent.
        fn record(&self, call: &str) -> Value {
            recorded(&self.own, call)
        }
    }

    fn recorded(tools: &ToolDecoder, call: &str) -> Value {
        let all = serde_json::to_value(tools.records()).unwrap();
        let groups = all.as_array().unwrap().iter();
        let mut agents = groups.flat_map(|tool| tool["agents"].as_array().unwrap().clone());
        let own = agents.find(|agent| agent["id"] == call).unwrap();
        own.get("told").cloned().unwrap_or(json!([]))
    }

    fn hook(event: &str, agent: Option<&str>) -> Value {
        let mut input = json!({"hook_event_name":event,"tool_name":"Bash"});
        if let Some(agent) = agent {
            input["agent_id"] = agent.into();
        }
        json!({"type":"control_request","request_id":"hook-1","request":{
            "subtype":"hook_callback","callback_id":"studio-pc-messages","input":input}})
    }

    fn call(task: &str, id: &str) -> Value {
        json!({"type":"assistant","parent_tool_use_id":task,"message":{"content":[
            {"type":"tool_use","id":id,"name":"Bash","input":{"command":"ls"}}]}})
    }

    fn says(task: &str, id: &str, text: &str) -> Value {
        json!({"type":"assistant","uuid":id,"parent_tool_use_id":task,
            "message":{"content":[{"type":"text","text":text}]}})
    }

    #[tokio::test]
    async fn a_sub_agent_reads_what_its_user_wrote_after_its_next_call_and_its_chat_hears_of_it() {
        let mut chat = Chat::with(&[("a1", "one", None), ("a2", "two", None)]);
        chat.line(&says("one", "m1", "Begins"));
        chat.line(&call("one", "c1"));
        // By the call that started it, and by its task.
        assert_eq!(chat.tells("one", "Skip the slow tests").await.0, Ok(()));
        assert_eq!(chat.tells("a1", "And be brief").await.0, Ok(()));
        let told = chat.record("one");
        assert_eq!(told[0]["text"], "Skip the slow tests");
        assert!(told[0].get("after").is_none(), "{told}");
        // Nothing reaches another, nor its chat before it was read.
        assert!(chat.hook("PostToolUse", Some("a2")).text.is_none());
        assert!(chat.hook("PostToolUse", None).text.is_none());
        let adds = chat.hook("PostToolUse", Some("a1"));
        let text = adds.text.clone().unwrap();
        let (first, second) = (text.find("Skip the slow tests"), text.find("And be brief"));
        assert!(first.unwrap() < second.unwrap(), "{text}");
        let told = chat.record("one");
        for own in told.as_array().unwrap() {
            assert_eq!((&own["after"], &own["said"]), (&json!(1), &json!(1)));
        }
        // It joins what else that hook answers, or is all of it.
        let mut answer = json!({"response":{"response":{"hookSpecificOutput":{
            "hookEventName":"PostToolUse","additionalContext":"Another chat wrote."}}}});
        adds.joins(&mut answer);
        let output = &answer["response"]["response"]["hookSpecificOutput"];
        let all = output["additionalContext"].as_str().unwrap();
        assert!(all.starts_with("Another chat wrote.\n\nThe user"), "{all}");
        let mut answer = json!({"response":{"response":{}}});
        adds.joins(&mut answer);
        let output = &answer["response"]["response"]["hookSpecificOutput"];
        assert_eq!(output["additionalContext"], text);
        assert!(adds.holds(&hook("PostToolUse", Some("a1"))).is_none());
        // Once each: the sub-agent, then the agent that started it, with a call that failed too.
        assert!(chat.hook("PostToolUse", Some("a1")).text.is_none());
        let adds = chat.hook("PostToolUseFailure", None);
        let answer = adds.alone(&hook("PostToolUseFailure", None)).unwrap();
        let output = &answer["response"]["response"]["hookSpecificOutput"];
        assert_eq!(output["hookEventName"], "PostToolUseFailure");
        let heard = output["additionalContext"].as_str().unwrap();
        assert!(heard.contains("\"Agent a1\"") && heard.contains("Skip the slow tests"));
        let adds = chat.hook("PostToolUse", None);
        assert!(adds.alone(&hook("PostToolUse", None)).is_none());
        let mut answer = json!({"response":{"response":{}}});
        adds.joins(&mut answer);
        assert_eq!(answer["response"]["response"], json!({}));
    }

    #[tokio::test]
    async fn one_about_to_end_goes_on_with_what_waits_and_one_that_ended_reads_nothing() {
        let mut chat = Chat::with(&[("a1", "one", None)]);
        chat.line(&says("one", "m1", "Done."));
        assert_eq!(chat.tells("a1", "One more thing").await.0, Ok(()));
        let ends = hook("SubagentStop", Some("a1"));
        let adds = chat.watch.hears(&ends, false, &chat.own);
        let answer = adds.holds(&ends).unwrap();
        assert_eq!(chat.watch.read(adds, &mut chat.own).len(), 1);
        let output = &answer["response"]["response"];
        assert_eq!(output["decision"], "block");
        assert!(output["reason"]
            .as_str()
            .unwrap()
            .contains("One more thing"));
        assert_eq!(chat.record("one")[0]["said"], 1);
        // Its next end stands, and from then on it reads nothing, until its agent wakes it.
        assert!(chat.hook("SubagentStop", Some("a1")).holds(&ends).is_none());
        assert_eq!(chat.tells("a1", "Too late").await.0, Err(Refused::Gone));
        for line in started("a1", "one", None).into_iter().skip(1) {
            chat.line(&line);
        }
        assert_eq!(chat.tells("a1", "Again").await.0, Ok(()));
        // One that fails or is stopped asks nothing as it ends: what it did not read stays unread. What the CLI
        // told of that is known before the reply comes to it.
        let stopped = json!({"type":"system","subtype":"task_notification","task_id":"a1",
            "tool_use_id":"one","status":"stopped"});
        chat.watch.observe(&stopped.to_string());
        assert_eq!(chat.tells("a1", "Later").await.0, Err(Refused::Gone));
        chat.line(&stopped);
        assert!(chat.hook("PostToolUse", Some("a1")).text.is_none());
        let told = chat.record("one");
        assert_eq!(told.as_array().unwrap().len(), 2);
        assert!(told[1].get("after").is_none());
        assert_eq!(chat.tells("nobody", "Hello").await.0, Err(Refused::Gone));
    }

    #[tokio::test]
    async fn what_the_cli_never_had_was_never_read() {
        let mut chat = Chat::with(&[("a1", "one", None)]);
        assert_eq!(chat.tells("a1", "Skip the slow tests").await.0, Ok(()));
        // An answer that did not get there leaves all as it was: with the sub-agent, and with its chat.
        for event in ["PostToolUse", "SubagentStop"] {
            let adds = chat.watch.hears(&hook(event, Some("a1")), false, &chat.own);
            assert!(
                adds.text.unwrap().contains("Skip the slow tests"),
                "{event}"
            );
            assert!(chat.record("one")[0].get("after").is_none(), "{event}");
        }
        assert!(chat.hook("PostToolUse", None).text.is_none());
        assert!(chat.hook("PostToolUse", Some("a1")).text.is_some());
        assert_eq!(chat.record("one")[0]["after"], 0);
        // So does the note for its agent.
        let own = |chat: &Chat| {
            chat.watch
                .hears(&hook("PostToolUse", None), false, &chat.own)
        };
        assert!(own(&chat).text.is_some());
        assert!(chat.hook("PostToolUse", None).text.is_some());
        assert!(own(&chat).text.is_none());
    }

    /// A pipe that takes what is written and never gets it through, or fails to.
    struct Stuck(bool);

    impl AsyncWrite for Stuck {
        fn poll_write(
            self: Pin<&mut Self>,
            _: &mut Context,
            own: &[u8],
        ) -> Poll<io::Result<usize>> {
            Poll::Ready(Ok(own.len()))
        }
        fn poll_flush(self: Pin<&mut Self>, _: &mut Context) -> Poll<io::Result<()>> {
            match self.0 {
                true => Poll::Ready(Err(io::ErrorKind::BrokenPipe.into())),
                false => Poll::Pending,
            }
        }
        fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }

    #[tokio::test]
    async fn a_cli_that_reads_nothing_any_more_keeps_no_stop_waiting() {
        let mut chat = Chat::with(&[("a1", "one", None)]);
        assert_eq!(chat.tells("a1", "Skip the slow tests").await.0, Ok(()));
        let hook = hook("PostToolUse", Some("a1"));
        let adds = chat.watch.hears(&hook, false, &chat.own);
        let cancel = CancellationToken::new();
        assert!(adds.arrives(&mut tokio::io::sink(), &cancel).await.unwrap());
        assert!(adds.arrives(&mut Stuck(true), &cancel).await.is_err());
        let mut stuck = Stuck(false);
        let (arrived, ()) =
            tokio::join!(adds.arrives(&mut stuck, &cancel), async { cancel.cancel() });
        assert!(!arrived.unwrap());
        // Where nothing is added nothing is waited for.
        let (nothing, never) = (Adds::default(), CancellationToken::new());
        assert!(!nothing.arrives(&mut stuck, &never).await.unwrap());
    }

    #[tokio::test]
    async fn what_was_not_read_can_be_taken_back_and_nothing_is_taken_twice() {
        let mut chat = Chat::with(&[("a1", "one", None)]);
        let (_, id) = chat.tells("a1", "Never mind").await;
        assert_eq!(chat.asks("one", What::TakeBack(id.clone())).await, Ok(()));
        assert_eq!(chat.record("one"), json!([]));
        assert!(chat.hook("PostToolUse", Some("a1")).text.is_none());
        assert_eq!(
            chat.asks("one", What::TakeBack(id)).await,
            Err(Refused::Gone)
        );
        let (_, id) = chat.tells("a1", "Read this").await;
        assert!(chat.hook("PostToolUse", Some("a1")).text.is_some());
        assert_eq!(
            chat.asks("one", What::TakeBack(id.clone())).await,
            Err(Refused::Read)
        );
        // The same words that come again, as a call does whose answer was lost.
        let words = |id: &str| Words {
            id: id.into(),
            text: "Read this".into(),
            images: vec![],
        };
        let again = What::Tell(words(&id), vec![]);
        assert_eq!(chat.asks("a1", again).await, Ok(()));
        assert_eq!(chat.record("one").as_array().unwrap().len(), 1);
        // What was taken back and is written after all is a message again, under the same id too.
        let (_, id) = chat.tells("a1", "Read this").await;
        assert_eq!(chat.asks("a1", What::TakeBack(id.clone())).await, Ok(()));
        let again = What::Tell(words(&id), vec![]);
        assert_eq!(chat.asks("a1", again).await, Ok(()));
        assert_eq!(chat.record("one")[1]["id"], id);
        assert!(chat.hook("PostToolUse", Some("a1")).text.is_some());
    }

    #[tokio::test]
    async fn what_waits_between_two_replies_is_taken_back_there_too() {
        let mut chat = Chat::with(&[("a1", "one", None), ("a2", "two", None)]);
        let (_, never) = chat.tells("a1", "Never mind").await;
        let (_, stays) = chat.tells("a1", "This stays").await;
        let (_, lost) = chat.tells("a2", "Nor this").await;
        // The reply that ended handed the first over, and nobody holds the records of the second.
        let mut first = ToolDecoder::default();
        for line in started("a1", "one", None) {
            first.decode("claude", &line);
        }
        for (id, text) in [(&never, "Never mind"), (&stays, "This stays")] {
            first.tells("a1", Told::new(id.clone(), text.into(), vec![]));
        }
        let workflows = crate::protocol::workflow::WorkflowDecoder::default();
        chat.watch.adopt("run", (first, workflows), None, None);
        chat.watch.detach("run");
        let asked = chat.watch.asks("one", What::TakeBack(never.clone())).await;
        assert_eq!(asked, Err(Refused::Idle));
        assert_eq!(chat.watch.lets_go_of("one", &never), Some(Ok(())));
        let events = lock(&chat.told);
        let last = events.iter().rev().find_map(|event| match event {
            Event::Tool(own) => Some(serde_json::to_value(&own.tool).unwrap()),
            _ => None,
        });
        drop(events);
        let told = &last.unwrap()["agents"][0]["told"];
        assert_eq!(told.as_array().unwrap().len(), 1, "{told}");
        assert_eq!(told[0]["id"], stays);
        let gone = Some(Err(Refused::Gone));
        assert_eq!(chat.watch.lets_go_of("two", &lost), gone);
        // The reply that comes next has its CLI bring what was left there, and none of the others. It may be doing so
        // this moment, so it is asked again.
        chat.watch.follow("next");
        assert_eq!(chat.watch.lets_go_of("one", &stays), None);
        chat.own = ToolDecoder::default();
        let text = chat.hook("PostToolUse", Some("a1")).text.unwrap();
        assert!(text.contains("This stays") && !text.contains("Never mind"));
        assert!(chat.hook("PostToolUse", Some("a2")).text.is_none());
        // What it read since is not to be had back.
        chat.watch.detach("next");
        let late = chat.watch.lets_go_of("one", &stays);
        assert_eq!(late, Some(Err(Refused::Read)));
    }

    /// The reply that wrote it down may be over and nobody's any more, while the CLI still has the words.
    #[tokio::test]
    async fn what_nobody_has_a_record_of_reaches_nobody_once_it_is_taken_back() {
        let mut chat = Chat::with(&[("a1", "one", None)]);
        let (_, id) = chat.tells("a1", "Never mind").await;
        chat.own = ToolDecoder::default();
        chat.watch.follow("next");
        let asked = chat.asks("one", What::TakeBack(id)).await;
        assert_eq!(asked, Err(Refused::Gone), "its reply is asked next");
        assert!(chat.hook("PostToolUse", Some("a1")).text.is_none());
    }

    /// As Claude Code had it once: woken by another call for one of its kind, in the same reply.
    #[tokio::test]
    async fn one_that_goes_on_under_another_call_is_the_one_that_runs() {
        let mut chat = Chat::with(&[("a1", "one", None)]);
        let (_, earlier) = chat.tells("a1", "Never read").await;
        let ended = json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"one",
            "content":"Done"}]},"tool_use_result":{"status":"completed","agentId":"a1"}});
        chat.line(&ended);
        assert_eq!(chat.tells("a1", "Too late").await.0, Err(Refused::Gone));
        let again = json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"two",
            "name":"Agent","input":{"resume":"a1","prompt":"Go on"}}]}});
        chat.line(&again);
        assert_eq!(chat.tells("a1", "In time").await.0, Ok(()));
        assert_eq!(chat.record("two")[0]["text"], "In time");
        // What it never read before that stands in the record of then, from where it is taken back.
        assert_eq!(chat.record("one")[0]["text"], "Never read");
        assert_eq!(chat.asks("a1", What::TakeBack(earlier)).await, Ok(()));
        assert_eq!(chat.record("one"), json!([]));
        assert_eq!(chat.record("two")[0]["text"], "In time");
    }

    #[tokio::test]
    async fn what_reaches_it_later_is_read_wherever_that_was_written_down() {
        let mut chat = Chat::with(&[("a1", "one", None)]);
        assert_eq!(chat.tells("a1", "Earlier").await.0, Ok(()));
        let again = json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"two",
            "name":"Agent","input":{"resume":"a1","prompt":"Go on"}}]}});
        chat.line(&again);
        assert_eq!(chat.tells("a1", "Later").await.0, Ok(()));
        let text = chat.hook("PostToolUse", Some("a1")).text.unwrap();
        assert!(text.contains("Earlier") && text.contains("Later"));
        for call in ["one", "two"] {
            assert_eq!(chat.record(call)[0]["after"], 0, "{call}");
        }
    }

    #[tokio::test]
    async fn a_sub_agent_of_a_reply_that_handed_over_its_process_is_reached_through_the_next() {
        let mut chat = Chat::with(&[("a1", "one", None)]);
        let earlier = std::mem::take(&mut chat.own);
        let workflows = crate::protocol::workflow::WorkflowDecoder::default();
        chat.watch.adopt("run", (earlier, workflows), None, None);
        chat.watch.follow("next");
        chat.watch.detach("run");
        assert_eq!(chat.tells("one", "Still there?").await.0, Ok(()));
        assert!(chat.hook("PostToolUse", Some("a1")).text.is_some());
        let events = lock(&chat.told);
        let outcomes: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                Event::Tool(outcome) => Some(outcome),
                _ => None,
            })
            .collect();
        assert!(outcomes.iter().all(|own| own.run_id == "run"));
        let last = serde_json::to_value(&outcomes.last().unwrap().tool).unwrap();
        assert_eq!(last["agents"][0]["told"][0]["after"], 0);
        drop(events);
        assert!(chat.hook("PostToolUse", None).text.is_some());
    }

    #[tokio::test]
    async fn the_agent_that_started_a_sub_agent_hears_of_it_or_the_chats_own_once_that_ended() {
        let mut chat = Chat::with(&[
            ("a1", "outer", None),
            ("a2", "inner", Some("outer")),
            ("a3", "deep", Some("outer")),
        ]);
        assert_eq!(chat.tells("a2", "To the inner one").await.0, Ok(()));
        assert!(chat.hook("PostToolUse", Some("a2")).text.is_some());
        assert!(chat.hook("PostToolUse", None).text.is_none());
        let heard = chat.hook("PostToolUse", Some("a1")).text.unwrap();
        assert!(heard.contains("\"Agent a2\""), "{heard}");
        assert_eq!(chat.tells("a3", "To the deep one").await.0, Ok(()));
        assert!(chat.hook("PostToolUse", Some("a3")).text.is_some());
        // Nobody holds one from ending for what its own sub-agent read.
        let ends = hook("SubagentStop", Some("a1"));
        assert!(chat.hook("SubagentStop", Some("a1")).holds(&ends).is_none());
        let heard = chat.hook("PostToolUse", None).text.unwrap();
        assert!(heard.contains("\"Agent a3\""), "{heard}");
    }

    /// A chat whose sub-agent works in the background, and whose CLI is told what no call brings.
    fn with_one_in_the_background() -> Chat {
        let mut chat = Chat::with(&[("a1", "one", None)]);
        let launched = json!({"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result",
            "tool_use_id":"one","content":"Launched"}]},"tool_use_result":{"isAsync":true,
            "status":"async_launched","agentId":"a1"}});
        chat.line(&launched);
        chat.line(&json!({"type":"system","subtype":"init","capabilities":["msg_lifecycle_v1"]}));
        chat
    }

    /// Which of the words "First" and "Second" the agent is told.
    #[track_caller]
    fn told(note: &Option<Value>) -> [bool; 2] {
        let note = note.as_ref().expect("it is told");
        let text = note["message"]["content"][0]["text"].as_str().unwrap();
        ["First", "Second"].map(|words| text.contains(words))
    }

    /// In no call its agent is told at once, of each as it comes.
    #[tokio::test]
    async fn what_is_on_its_way_to_its_agent_goes_there_once() {
        let mut chat = with_one_in_the_background();
        let through = |note: &Option<Value>| {
            json!({"type":"command_lifecycle","state":"completed",
                "command_uuid":note.as_ref().unwrap()["uuid"]})
        };
        assert_eq!(chat.tells("a1", "First").await.0, Ok(()));
        assert!(chat.watch.note(&chat.own).is_none(), "nobody read it yet");
        assert!(chat.hook("PostToolUse", Some("a1")).text.is_some());
        let first = chat.watch.note(&chat.own);
        assert_eq!(told(&first), [true, false]);
        assert!(chat.watch.note(&chat.own).is_none());
        assert!(chat.hook("PostToolUse", None).text.is_none());
        // More goes while that is on its way, and alone.
        assert_eq!(chat.tells("a1", "Second").await.0, Ok(()));
        assert!(chat.hook("PostToolUse", Some("a1")).text.is_some());
        let second = chat.watch.note(&chat.own);
        assert_eq!(told(&second), [false, true]);
        assert!(chat.watch.observe(&through(&second).to_string()));
        assert!(!chat.watch.has_told_all());
        assert!(chat.watch.observe(&through(&first).to_string()));
        assert!(chat.watch.has_told_all());
        // In a call it hears with that, and nothing else brings it.
        chat.line(
            &json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[
            {"type":"tool_use","id":"own","name":"Bash","input":{"command":"ls"}}]}}),
        );
        assert_eq!(chat.tells("a1", "Third").await.0, Ok(()));
        assert!(chat.hook("PostToolUse", Some("a1")).text.is_some());
        assert!(chat.watch.note(&chat.own).is_none());
        let heard = chat.hook("PostToolUse", None).text.unwrap();
        assert!(heard.contains("Third") && !heard.contains("Second"));
        assert!(chat.watch.has_told_all());
    }

    /// The next message takes along what its agent has yet to hear, until it answers one.
    #[tokio::test]
    async fn what_goes_ahead_of_a_message_is_heard_once_that_is_answered() {
        let mut chat = with_one_in_the_background();
        assert!(chat.watch.tells_ahead().is_none());
        assert_eq!(chat.tells("a1", "First").await.0, Ok(()));
        assert!(chat.hook("PostToolUse", Some("a1")).text.is_some());
        assert!(chat.watch.tells_ahead().unwrap().contains("First"));
        // Nothing else brings it meanwhile, and an answer to one message says nothing of what came after that.
        assert!(chat.watch.note(&chat.own).is_none() && chat.watch.tells_ahead().is_none());
        assert_eq!(chat.tells("a1", "Second").await.0, Ok(()));
        assert!(chat.hook("PostToolUse", Some("a1")).text.is_some());
        chat.watch.is_answered();
        assert!(!chat.watch.has_told_all());
        // One that was stopped before its answer is read with the next.
        assert!(chat.watch.tells_ahead().unwrap().contains("Second"));
        assert_eq!(chat.tells("a1", "Third").await.0, Ok(()));
        assert!(chat.hook("PostToolUse", Some("a1")).text.is_some());
        assert!(!chat.watch.tells_ahead().unwrap().contains("Second"));
        chat.watch.is_answered();
        assert!(chat.watch.has_told_all());
    }

    /// What one that ends was to hear is due after what came later.
    #[tokio::test]
    async fn what_went_ahead_of_several_messages_is_heard_whatever_its_order() {
        let mut chat = Chat::with(&[
            ("a1", "outer", None),
            ("a2", "inner", Some("outer")),
            ("a3", "beside", None),
        ]);
        let earlier = std::mem::take(&mut chat.own);
        let workflows = crate::protocol::workflow::WorkflowDecoder::default();
        chat.watch.adopt("run", (earlier, workflows), None, None);
        chat.watch.follow("next");
        chat.watch.detach("run");
        for agent in ["a2", "a3"] {
            let words = format!("To {agent}");
            assert_eq!(chat.tells(agent, &words).await.0, Ok(()));
            assert!(chat.hook("PostToolUse", Some(agent)).text.is_some());
        }
        let ahead = chat.watch.tells_ahead().unwrap();
        assert!(ahead.contains("To a3") && !ahead.contains("To a2"));
        chat.hook("SubagentStop", Some("a1"));
        assert!(chat.watch.tells_ahead().unwrap().contains("To a2"));
        chat.watch.is_answered();
        assert!(chat.watch.has_told_all());
    }

    /// Another process may take the session up before its agent heard all, also of what was on its way there.
    #[tokio::test]
    async fn what_an_agent_has_yet_to_hear_is_of_its_session_and_no_process() {
        let root = tempfile::tempdir().unwrap();
        let app = App::headless(root.path());
        app.manage(Registry::default());
        let of_session = |session: &str| {
            let mut chat = with_one_in_the_background();
            chat.watch = crate::background_work::watch(&app, "conversation", session);
            chat.watch.follow("run");
            chat
        };
        let mut chat = of_session("one");
        for words in ["First", "Second"] {
            assert_eq!(chat.tells("a1", words).await.0, Ok(()));
            assert!(chat.hook("PostToolUse", Some("a1")).text.is_some());
            assert!(chat.watch.tells_ahead().is_some());
        }
        assert!(chat.watch.tells_ahead().is_none(), "both are on their way");
        // No process has the chat for a while.
        drop(chat);
        assert!(of_session("another").watch.tells_ahead().is_none());
        let next = of_session("one");
        let ahead = next.watch.tells_ahead().unwrap();
        assert!(ahead.find("First").unwrap() < ahead.find("Second").unwrap());
        next.watch.is_answered();
        assert!(of_session("one").watch.tells_ahead().is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_waits_for_a_reply_that_is_not_there() {
        let chat = Chat::with(&[("a1", "one", None)]);
        let words = || Words {
            id: uuid::Uuid::new_v4().to_string(),
            text: "Hello".into(),
            images: vec![],
        };
        // One that takes nothing in time, one that ends meanwhile, and none.
        let asked = chat.watch.asks("a1", What::Tell(words(), vec![])).await;
        assert_eq!(asked, Err(Refused::Silent));
        // Whoever asked was told that nothing came of it, so nothing does.
        let later = tokio::time::timeout(Duration::from_secs(60), chat.watch.told()).await;
        assert!(later.is_err());
        let (asked, ()) = tokio::join!(chat.watch.asks("a1", What::Tell(words(), vec![])), async {
            chat.watch.detach("run")
        });
        assert_eq!(asked, Err(Refused::Idle));
        let asked = chat.watch.asks("a1", What::Tell(words(), vec![])).await;
        assert_eq!(asked, Err(Refused::Idle));
        // Nor does it for a CLI that is gone.
        chat.watch.follow("next");
        let (asked, ()) = tokio::join!(chat.watch.asks("a1", What::Tell(words(), vec![])), async {
            chat.watch.ended()
        });
        assert_eq!(asked, Err(Refused::Idle));
        // What was given up is not done later.
        chat.watch.follow("next");
        let later = tokio::time::timeout(Duration::from_secs(60), chat.watch.told()).await;
        assert!(later.is_err());
    }

    #[tokio::test]
    async fn its_pictures_are_files_it_can_open() {
        let root = tempfile::tempdir().unwrap();
        let app = App::headless(root.path());
        let store = chat_images::root(&app).unwrap();
        // The least a picture is: each names its kind by how it begins.
        let kinds: [(&str, &[u8]); 2] = [
            ("image/png", b"\x89PNG\r\n\x1a\nfirst"),
            ("image/jpeg", b"\xff\xd8\xff\xe0second"),
        ];
        let images = kinds.map(|(kind, bytes)| {
            let stored = chat_images::store(&store, bytes).unwrap();
            json!({"id":uuid::Uuid::new_v4(),"name":"shot","mediaType":kind,"hash":stored.hash,"bytes":stored.bytes})
        });
        let words = json!({"id":uuid::Uuid::new_v4(),"text":"Look","images":images});
        let words: Words = serde_json::from_value(words).unwrap();
        let run = uuid::Uuid::new_v4().to_string();
        let files = laid_out(&app, &run, &words).await.unwrap();
        for (at, (file, (_, bytes))) in files.iter().zip(kinds).enumerate() {
            let ending = ["png", "jpg"][at];
            assert!(
                file.ends_with(format!("image-{}.{ending}", at + 1)),
                "{file:?}"
            );
            assert!(file.starts_with(tool_output::root(&app).unwrap().join(&run)));
            assert_eq!(std::fs::read(file).unwrap(), bytes);
        }
        assert_eq!(files.len(), 2);
    }

    #[test]
    fn every_step_it_goes_by_is_asked_for() {
        for has_moved in [false, true] {
            let asked = crate::reservations::tools::hooks_in(None, has_moved);
            for event in ["PostToolUse", "PostToolUseFailure", ENDS] {
                assert!(asked.get(event).is_some(), "{event}");
            }
        }
    }

    #[test]
    fn words_say_what_they_carry_and_pictures_are_named_as_the_cli_reads_them() {
        let own = |text: &str, pictures: &[&str]| Unread {
            task: "a1".into(),
            id: "1".into(),
            text: text.into(),
            pictures: pictures.iter().map(PathBuf::from).collect(),
        };
        let shot = r"\\?\E:\data\tool-output\run\key\image-1.png";
        let text = for_the_sub_agent(&[own("Like this", &[shot]), own("", &[shot, shot])], true);
        assert!(
            text.contains("\n- /mnt/e/data/tool-output/run/key/image-1.png"),
            "{text}"
        );
        let text = for_the_sub_agent(&[own("", &["E:/data/image-1.png"])], false);
        assert!(text.contains("\n- E:/data/image-1.png"), "{text}");
        let text = for_its_agent(
            "Reader",
            &[own("Like this", &[shot]), own("", &[shot, shot])],
        );
        assert!(text.contains("(with a picture attached)"), "{text}");
        assert!(text.contains("(with 2 pictures attached)"), "{text}");
        let words = |value: Value| serde_json::from_value::<Words>(value).unwrap().check();
        let id = uuid::Uuid::new_v4();
        assert!(words(json!({"id":id,"text":"Go"})).is_ok());
        assert!(words(json!({"id":id,"text":" "})).is_err());
        assert!(words(json!({"id":"1","text":"Go"})).is_err());
        assert!(words(json!({"id":id,"text":"a\0b"})).is_err());
        let image = json!({"id":uuid::Uuid::new_v4(),"name":"a.png","mediaType":"image/png","hash":"a".repeat(64),"bytes":3});
        assert!(words(json!({"id":id,"text":"","images":[image]})).is_ok());
        let inline = json!({"id":uuid::Uuid::new_v4(),"name":"a.png","mediaType":"image/png","data":"iVBORw0KGgo="});
        assert!(words(json!({"id":id,"text":"","images":[inline]})).is_err());
    }
}
