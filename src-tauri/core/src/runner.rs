use crate::{
    protocol::{activity::ToolActivity, Decoder, RunEvent},
    providers::{chat_command, take_over, RunRequest},
};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

/// Whether this app holds a run of the reply `run`: one it runs, one whose events it keeps, or a
/// request another device made of it (`deadRunHere` in src/lib/transport.ts).
pub fn live(app: &crate::App, run: &str) -> bool {
    app.state::<Runs>().holds(run)
        || app
            .try_state::<crate::devices::Devices>()
            .is_some_and(|devices| devices.holds(run))
}

/// A request a document asked for just before the window reloaded, which no document follows.
pub const RELOADED: &str =
    "This response was interrupted when the app reloaded. Retry from the current window.";
/// Another reply of the conversation runs, and nobody stopped it.
pub const BUSY: &str = "This conversation is already responding. Stop it or wait for it to finish.";
const STOPPING: &str = "The previous response is still stopping. Try again in a moment.";
/// How long a reply waits for the one before it, stopped, to let go of its process.
const STOPPING_WAIT: Duration = Duration::from_secs(20);
/// A reply or file Undo this app owns, with the conversation it belongs to.
pub struct Run {
    pub conversation: Option<String>,
    pub cancel: CancellationToken,
    began: std::time::Instant,
    /// The reply is over and its CLI's process back with the conversation: the app only reads its
    /// account's usage once more, for which a CLI starts and takes seconds, and saves it.
    over: bool,
    /// Ends that reading, as the reply's Stop does and another turn that follows (`Runs::adopt`).
    reads: CancellationToken,
    /// Cancelled as the run is let go.
    gone: CancellationToken,
}
impl Run {
    pub fn new(conversation: Option<&str>, cancel: CancellationToken) -> Self {
        Self {
            conversation: conversation.map(Into::into),
            began: std::time::Instant::now(),
            over: false,
            reads: cancel.child_token(),
            gone: CancellationToken::new(),
            cancel,
        }
    }
}
/// The replies and file Undos this app runs, the reloads of each interface's page counted, and what
/// each reply reported, for a reloaded page to follow (reply_feed.rs).
#[derive(Default)]
pub struct Runs(
    pub Mutex<HashMap<String, Run>>,
    /// How often each interface's page loaded again, by the id the interface listens under.
    Mutex<HashMap<u64, u64>>,
    pub Arc<crate::reply_feed::Feeds>,
);
impl Runs {
    /// The page of the interface `interface` reloaded. Its replies run on, and the new document
    /// follows them again; a request the old document left waiting to begin is refused, since
    /// nothing would follow it. Other interfaces go on as they were.
    pub fn reloaded(&self, interface: u64) {
        if let Ok(_active) = self.0.lock() {
            *self.documents().entry(interface).or_default() += 1;
            self.2.detach(interface);
        }
    }

    /// Whether a reply of this conversation runs here now.
    pub fn replies_in(&self, conversation: &str) -> bool {
        let active = self.0.lock().unwrap_or_else(|own| own.into_inner());
        let mut own = active.values().filter(|run| !run.over);
        own.any(|run| run.conversation.as_deref() == Some(conversation))
    }

    /// The chats that reply here now, each with the run of its reply: the later one where a message
    /// takes over a reply that waits.
    pub fn replying(&self) -> HashMap<String, String> {
        let active = self.0.lock().unwrap_or_else(|own| own.into_inner());
        let mut own: Vec<_> = active.iter().filter(|(_, run)| !run.over).collect();
        own.sort_by_key(|(_, run)| run.began);
        own.into_iter()
            .filter_map(|(id, run)| Some((run.conversation.clone()?, id.clone())))
            .collect()
    }

    /// The document of the interface `interface`, which a reload of its page replaces.
    pub fn document(&self, interface: u64) -> u64 {
        self.documents()
            .get(&interface)
            .copied()
            .unwrap_or_default()
    }

    fn documents(&self) -> std::sync::MutexGuard<'_, HashMap<u64, u64>> {
        self.1
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Starts keeping what the admitted reply `id` reports for the interface that asked for it in
    /// `document`. A reload since then refuses it, so a reply never runs that no document follows:
    /// the new document listed the replies to follow before this one would have joined them.
    pub fn open_feed(
        &self,
        interface: u64,
        document: u64,
        id: &str,
        conversation: Option<String>,
        job: bool,
        window: crate::reply_feed::Window,
    ) -> Result<Arc<crate::reply_feed::Feed>, String> {
        let mut active = self.0.lock().map_err(|_| "Run registry lock failed")?;
        if self.document(interface) != document {
            active.remove(id);
            return Err(RELOADED.into());
        }
        Ok(self.2.open(id, conversation, job, interface, window))
    }

    /// Admit work for a conversation. Different conversations run side by side; one
    /// conversation admits a single reply or file Undo, and a stopped one keeps its place
    /// until its process has exited and released the conversation's native session. A reply
    /// that continues one waiting for background work (`after`) is admitted beside that
    /// reply only while it runs, and takes over its process once it hands it over. A reload
    /// of the page of the interface that asked (`interface`) refuses it meanwhile.
    pub async fn begin(
        &self,
        interface: u64,
        id: &str,
        conversation: Option<&str>,
        cancel: CancellationToken,
        after: Option<&str>,
    ) -> Result<(), String> {
        let document = (interface, self.document(interface));
        self.admit(id, conversation, cancel, after, Some(document))
            .await
    }

    /// The same for work no window asked for, which a reload of one changes nothing of.
    pub async fn begin_unfollowed(
        &self,
        id: &str,
        conversation: Option<&str>,
        cancel: CancellationToken,
        after: Option<&str>,
    ) -> Result<(), String> {
        self.admit(id, conversation, cancel, after, None).await
    }

    async fn admit(
        &self,
        id: &str,
        conversation: Option<&str>,
        cancel: CancellationToken,
        after: Option<&str>,
        document: Option<(u64, u64)>,
    ) -> Result<(), String> {
        let deadline = tokio::time::Instant::now() + STOPPING_WAIT;
        loop {
            {
                let mut active = self.0.lock().map_err(|_| "Run registry lock failed")?;
                if document
                    .is_some_and(|(interface, document)| document != self.document(interface))
                {
                    return Err(RELOADED.into());
                }
                let same = |run: &Run| {
                    conversation.is_some() && run.conversation.as_deref() == conversation
                };
                if let Some(previous) = after {
                    let mut others = active.iter().filter(|(_, run)| same(run));
                    let waiting = matches!(
                        (others.next(), others.next()),
                        (Some((running, run)), None) if running == previous && !run.cancel.is_cancelled()
                    );
                    if !waiting {
                        return Err(crate::providers::take_over::ENDED.into());
                    }
                    active.insert(id.into(), Run::new(conversation, cancel));
                    return Ok(());
                }
                if active
                    .values()
                    .any(|run| same(run) && !run.cancel.is_cancelled())
                {
                    return Err(BUSY.into());
                }
                if !active.values().any(same) {
                    active.insert(id.into(), Run::new(conversation, cancel));
                    return Ok(());
                }
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(STOPPING.into());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Admits a reply the app sends (sends.rs) at once, or refuses it (`BUSY`) while another of the
    /// conversation runs. One that was stopped may still be letting go of its process, which
    /// `stopped` waits for, so nobody else is admitted between the two.
    pub fn reserve(
        &self,
        id: &str,
        conversation: &str,
        cancel: CancellationToken,
    ) -> Result<(), String> {
        let mut active = self.0.lock().map_err(|_| "Run registry lock failed")?;
        let runs = |run: &Run| {
            run.conversation.as_deref() == Some(conversation) && !run.cancel.is_cancelled()
        };
        if active.contains_key(id) || active.values().any(runs) {
            return Err(BUSY.into());
        }
        active.insert(id.into(), Run::new(Some(conversation), cancel));
        Ok(())
    }

    /// Waits until the replies of the conversation before the reserved reply `id` have let go of
    /// their processes.
    pub async fn stopped(&self, id: &str, conversation: &str) -> Result<(), String> {
        let deadline = tokio::time::Instant::now() + STOPPING_WAIT;
        loop {
            let left = self
                .0
                .lock()
                .map_err(|_| "Run registry lock failed")?
                .iter()
                .any(|(other, run)| {
                    other != id && run.conversation.as_deref() == Some(conversation)
                });
            if !left {
                return Ok(());
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(STOPPING.into());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Whether the reply `run` runs here now, or its events are still kept for a window to follow
    /// (reply_feed.rs). Unknown, as when its lock failed, counts as running.
    pub fn holds(&self, run: &str) -> bool {
        let active = self
            .0
            .lock()
            .map(|active| active.contains_key(run))
            .unwrap_or(true);
        active || self.2.get(run).is_some()
    }

    /// The runs of a conversation now, each with whether it was stopped.
    pub fn of(&self, conversation: &str) -> Vec<(String, bool)> {
        self.0
            .lock()
            .map(|active| {
                active
                    .iter()
                    .filter(|(_, run)| run.conversation.as_deref() == Some(conversation))
                    .map(|(id, run)| (id.clone(), run.cancel.is_cancelled()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Admits the reply `id` that takes over a turn the conversation's parked CLI began by itself
    /// (`peer_replies`), only while nothing else runs for the conversation: a reply the window
    /// asked for meanwhile takes the process as it is, and the turn goes on unseen as before. It runs
    /// beside those that are over: Claude Code begins such a turn 7 ms after the one before (2.1.358,
    /// probed 2026-12-27), and until then none was taken while the app saved that reply. They read
    /// their account's usage no more, since this one does as it ends. The answer is what tells that
    /// they are let go (`Run::gone`), after which the chat takes the turn in, for it holds one reply
    /// that runs: one a later reply follows reads as interrupted at the next sync (`followed_past` in
    /// relay_sync/chats.rs).
    pub fn adopt(
        &self,
        id: &str,
        conversation: &str,
        cancel: CancellationToken,
    ) -> Option<Vec<CancellationToken>> {
        let mut active = self.0.lock().ok()?;
        let beside: Vec<&Run> = active
            .values()
            .filter(|run| run.conversation.as_deref() == Some(conversation))
            .collect();
        if active.contains_key(id) || beside.iter().any(|run| !run.over) {
            return None;
        }
        beside.iter().for_each(|run| run.reads.cancel());
        let gone = beside.iter().map(|run| run.gone.clone()).collect();
        active.insert(id.into(), Run::new(Some(conversation), cancel));
        Some(gone)
    }

    /// The reply `id` is over but for what the app does to save it (`Run::over`).
    fn over(&self, id: &str) {
        if let Ok(mut active) = self.0.lock() {
            if let Some(run) = active.get_mut(id) {
                run.over = true;
            }
        }
    }

    /// What ends the reading of its account's usage the reply `id` takes as it ends (`Run::reads`).
    fn reads(&self, id: &str) -> Option<CancellationToken> {
        let active = self.0.lock().ok()?;
        active.get(id).map(|run| run.reads.clone())
    }

    /// The reply or file Undo `id` ended.
    pub fn forget(&self, id: &str) {
        if let Ok(mut active) = self.0.lock() {
            if let Some(run) = active.remove(id) {
                run.gone.cancel();
            }
        }
    }
}
#[derive(Clone)]
pub struct EventSink {
    send: Arc<dyn Fn(RunEvent) -> Result<(), String> + Send + Sync>,
    /// Keeps finished tool results on this computer for a conversation's run.
    outputs: Option<crate::tool_output::Recorder>,
    /// Knows where the commands that run now print, for whoever watches one.
    printing: Option<crate::live_output::Reply>,
    /// The conversation whose screens this run's tools save, list and read.
    screens: Option<Arc<crate::screens::tools::Context>>,
    /// Where this run's time goes, which the provider's own lines tell most of.
    time: Option<Arc<Mutex<crate::protocol::time_spent::Ledger>>>,
    /// What its model is given of instructions and memories, and which of these its commands write.
    memories: Option<crate::memories::Reply>,
}
impl EventSink {
    pub fn new(f: impl Fn(RunEvent) -> Result<(), String> + Send + Sync + 'static) -> Self {
        Self {
            send: Arc::new(f),
            outputs: None,
            printing: None,
            screens: None,
            time: None,
            memories: None,
        }
    }
    /// When the run's reply began, for a run that keeps its time.
    pub fn began(&self) -> Option<std::time::Instant> {
        let ledger = self.time.as_ref()?;
        ledger.lock().unwrap_or_else(|e| e.into_inner()).began()
    }
    /// Hands the run's time ledger a line of its provider, when the run keeps one.
    pub fn time(&self, observe: impl FnOnce(&mut crate::protocol::time_spent::Ledger)) {
        if let Some(ledger) = &self.time {
            observe(&mut ledger.lock().unwrap_or_else(|e| e.into_inner()));
        }
    }
    /// Tells the run's record of memories something of its provider, when the run keeps one.
    pub fn memories(&self, tell: impl FnOnce(&crate::memories::Reply)) {
        if let Some(memories) = &self.memories {
            tell(memories);
        }
    }
    /// Sends on the record of a message the reply read just now, with when that was: nothing else of it
    /// tells, and 2.0's window says when each came (`native/src/panel/work.rs`).
    pub fn heard(&self, message: ToolActivity) {
        let message = message.dated(self.began());
        let _ = self.send(RunEvent::Tool {
            tool: Box::new(message),
        });
    }
    pub fn send(&self, event: RunEvent) -> Result<(), String> {
        if let RunEvent::Tool { tool } = &event {
            if let Some(printing) = &self.printing {
                printing.tool(tool);
            }
            if let Some(memories) = &self.memories {
                memories.tool(tool);
            }
        }
        (self.send)(event)
    }
    /// The store this run keeps its results in, for output it stages itself.
    pub fn recorder(&self) -> Option<crate::tool_output::Recorder> {
        self.outputs.clone()
    }
    /// The conversation a chat's screen tools act for, when this run has one.
    pub fn screens(&self) -> Option<Arc<crate::screens::tools::Context>> {
        self.screens.clone()
    }
    /// A test's run, whose screen tools act for this conversation.
    #[cfg(test)]
    pub fn with_screens(mut self, screens: crate::screens::tools::Context) -> Self {
        self.screens = Some(Arc::new(screens));
        self
    }
    /// A test's run, whose commands can be watched as a conversation's can.
    #[cfg(test)]
    pub fn with_printing(mut self, printing: crate::live_output::Reply) -> Self {
        self.printing = Some(printing);
        self
    }
    /// A test's run, which keeps the files it shows as a conversation's run does.
    #[cfg(test)]
    pub fn with_outputs(mut self, outputs: crate::tool_output::Recorder) -> Self {
        self.outputs = Some(outputs);
        self
    }
    /// A test's run that keeps its time ledger as a conversation's run does, begun now, with
    /// the events it reported.
    #[cfg(test)]
    #[allow(clippy::type_complexity)]
    pub fn timed(
        run_id: &str,
    ) -> (
        Self,
        Arc<Mutex<crate::protocol::time_spent::Ledger>>,
        Arc<Mutex<Vec<RunEvent>>>,
    ) {
        let ledger = Arc::new(Mutex::new(crate::protocol::time_spent::Ledger::new(run_id)));
        let events = Arc::new(Mutex::new(vec![]));
        let (time, reported) = (ledger.clone(), events.clone());
        let mut sink = Self::new(move |event| {
            time.lock().unwrap().event(&event);
            reported.lock().unwrap().push(event);
            Ok(())
        });
        sink.time = Some(ledger.clone());
        ledger.lock().unwrap().begin(std::time::Instant::now());
        (sink, ledger, events)
    }
    /// What the commands of this run print, for a reply that hands them over.
    pub fn printing(&self) -> Option<crate::live_output::Reply> {
        self.printing.clone()
    }
    /// Takes what a line of the CLI brought beside its events, before those are told: a window that
    /// hears of a result or of a command asks for it at once. The results are stored where this run
    /// keeps them, and the commands that began to print can be watched.
    pub fn takes(&self, decoder: &mut Decoder) {
        let (outputs, printing) = (decoder.take_tool_outputs(), decoder.take_printing());
        if let Some(recorder) = &self.outputs {
            for output in outputs {
                recorder.record(output);
            }
        }
        if let Some(own) = &self.printing {
            own.begin(printing);
        }
    }
}
pub async fn kill_tree(child: &mut tokio::process::Child) {
    if let Some(pid) = child.id() {
        #[cfg(windows)]
        {
            let mut kill = tokio::process::Command::new("taskkill.exe");
            kill.args(["/PID", &pid.to_string(), "/T", "/F"])
                .creation_flags(0x08000000);
            let _ = kill.output().await;
        }
        #[cfg(unix)]
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
        let _ = child.kill().await;
    }
    let _ = child.wait().await;
}

/// A chat's project folder as this computer reads it, whose repository its landing turn is
/// (`reservations::named`): a folder inside a WSL distribution through its `\\wsl.localhost`
/// path. None for a chat without a project folder.
fn reservation_folder(
    location: Option<&crate::folders::ChatLocation>,
) -> Option<std::path::PathBuf> {
    let path = location?.path.trim();
    if path.is_empty() {
        return None;
    }
    let profile = crate::profiles::current();
    match profile
        .distribution
        .as_deref()
        .or(profile.folder_distribution.as_deref())
    {
        Some(distribution) if path.starts_with('/') => Some(std::path::PathBuf::from(format!(
            r"\\wsl.localhost\{distribution}{}",
            path.replace('/', "\\")
        ))),
        _ => Some(std::path::PathBuf::from(path)),
    }
}

/// Runs a reply the window asked for, which the app records in its chat as it goes
/// (reply_record.rs): what it reports, and its end before the window hears of it.
pub async fn run(
    app: crate::App,
    request: RunRequest,
    feed: Arc<crate::reply_feed::Feed>,
    cancel: CancellationToken,
    connection_id: Option<String>,
) -> Result<String, String> {
    let record = crate::reply_record::start(&app, &request, &feed);
    let _ = feed.send(RunEvent::Activity {
        text: "Starting the provider CLI".into(),
    });
    // A panic in the reply ends it with its error, not the app (panics.rs).
    let result =
        crate::panics::caught(run_reply(app, request, feed, cancel, connection_id, None)).await;
    if let Some(record) = record {
        record.end(&result).await;
    }
    result
}

/// A reply that took over a turn its conversation's parked CLI began by itself (`peer_replies`),
/// on that process, which its output reader already forwards from the turn's start.
pub async fn run_adopted(
    app: crate::App,
    request: RunRequest,
    feed: Arc<crate::reply_feed::Feed>,
    cancel: CancellationToken,
    connection_id: Option<String>,
    process: crate::pool::Process,
) -> Result<String, String> {
    #[cfg(test)]
    if let Some(stage) = app.try_state::<crate::sends::tests::Stage>() {
        // On a test's stage its CLI is done once the turn's message was read, and the reply once the
        // test ends it.
        let (mut request, mut process) = (request, process);
        process.adopted().await;
        while let Some(line) = process.lines.recv().await {
            if matches!(&line, crate::pool::Line::Out(line) if line.contains("\"peer\"")) {
                break;
            }
        }
        let done = Ok(("complete".into(), String::new()));
        let _ = settle(&app, &mut request, process, done, true).await;
        return stage.run(&app, request, &feed, cancel).await;
    }
    let record = crate::reply_record::start(&app, &request, &feed);
    let result = crate::panics::caught(run_reply(
        app,
        request,
        feed,
        cancel,
        connection_id,
        Some(process),
    ))
    .await;
    if let Some(record) = record {
        record.end(&result).await;
    }
    result
}

async fn run_reply(
    app: crate::App,
    request: RunRequest,
    feed: Arc<crate::reply_feed::Feed>,
    cancel: CancellationToken,
    connection_id: Option<String>,
    adopted: Option<crate::pool::Process>,
) -> Result<String, String> {
    // The worktree it works in stays while it runs.
    let _held = crate::worktrees::hold(&app, &request);
    // A turn the CLI began by itself runs in its folder already, and one that was stopped by now, as with
    // its chat's deletion, needs none.
    let worktree = match adopted.is_some() || cancel.is_cancelled() {
        true => None,
        false => crate::worktrees::for_reply(&app, &request),
    };
    let usage_revision = AtomicU64::new(0);
    let changes = Arc::new(Mutex::new(None));
    let recorded_changes = changes.clone();
    let screens =
        crate::screens::tools::Context::new(&app, &request, connection_id.as_deref()).map(Arc::new);
    // Only these providers' lines tell what their model does.
    let timed = matches!(request.agent.provider.as_str(), "claude" | "codex");
    let ledger = Arc::new(Mutex::new(crate::protocol::time_spent::Ledger::new(
        &request.run_id,
    )));
    // An agent that asks where its time went hears of the reply it writes too (time_report.rs).
    if let Some(record) = feed.recorded().filter(|_| timed) {
        record.timed(ledger.clone());
    }
    let time = ledger.clone();
    // Reservations of this computer follow the commands every chat runs (reservations.rs).
    let reservations = app
        .try_state::<Arc<crate::reservations::Broker>>()
        .map(|broker| broker.inner().clone())
        .filter(|_| request.conversation_id.is_some());
    let (followed, run) = (reservations.clone(), request.run_id.clone());
    let mut output = EventSink::new(move |mut event| {
        if let (Some(broker), RunEvent::Tool { tool }) = (&followed, &event) {
            broker.tool(&run, tool);
        }
        if let RunEvent::Compaction { compaction } = &mut event {
            compaction.usage_revision = usage_revision.load(Ordering::Relaxed);
        }
        if let RunEvent::FileChanges { file_changes } = &event {
            if let Ok(mut recorded) = recorded_changes.lock() {
                *recorded = Some(file_changes.clone());
            }
        }
        if let RunEvent::Usage { usage } = &mut event {
            usage.revision = Some(usage_revision.fetch_add(1, Ordering::Relaxed) + 1);
        }
        // A running reply reports where its time went now and then, after the event that
        // found it due.
        let spent = time.lock().unwrap_or_else(|e| e.into_inner()).event(&event);
        feed.send(event)?;
        match spent {
            Some(time_spent) => feed.send(RunEvent::TimeSpent { time_spent }),
            None => Ok(()),
        }
    });
    output.screens = screens;
    output.time = timed.then(|| ledger.clone());
    if request.conversation_id.is_some() {
        // Without the record itself, which would keep the run for as long as it is kept.
        let told = output.clone();
        let memories = crate::memories::Reply::new(
            &request.run_id,
            crate::profiles::current().distribution,
            request.location.as_ref().map(|place| place.path.clone()),
            std::time::Instant::now(),
            move |event| {
                let _ = told.send(event);
            },
        );
        if let Some(asked) = request.messages.last().filter(|own| own.role == "user") {
            match request.agent.provider.as_str() {
                "claude" => memories.asked(&asked.text),
                _ => memories.skills(&asked.skills),
            }
        }
        output.memories = Some(memories);
    }
    let workflow = crate::providers::workflow_calls::context(&app, &request, connection_id.clone());
    // What turns its parked process begins by itself for other sessions' messages become, once
    // this reply has parked it. A reply that took over such a turn keeps the process's.
    let adopter = adopted
        .is_none()
        .then(|| crate::peer_replies::adopter(&app, &request, connection_id.clone()))
        .flatten();
    let opened = app.state::<crate::providers::questions::Questions>().open(
        &request.run_id,
        connection_id,
        output.clone(),
    );
    // An agent that makes a proposal is kept to its copies by its hooks, or does not run: another agent of
    // that chat has none, and nor has one nobody answers for (`context_files::keeps`).
    let folder = request.location.as_ref().map(|own| own.path.as_str());
    let is_kept = !request.tools_enabled()
        || !folder.is_some_and(crate::context_files::is_proposal)
        || reservations.is_some() && matches!(request.agent.provider.as_str(), "claude" | "codex");
    let opened = opened.and_then(|own| match is_kept {
        true => Ok(own),
        false => Err(crate::context_files::UNKEPT.into()),
    });
    let mut questions = match opened {
        Ok(questions) => questions,
        Err(error) => {
            // The turn goes on unseen in its process, which stays with the conversation.
            if let (Some(process), Some(conversation)) =
                (adopted, request.conversation_id.as_deref())
            {
                if let Some(watch) = &process.background {
                    watch.detach(&request.run_id);
                }
                parks(&app, &request.run_id, conversation, process).await;
            }
            return Err(error);
        }
    };
    questions.workflow.attach(workflow);
    if let (Some(broker), Some(conversation)) = (&reservations, request.conversation_id.as_deref())
    {
        if request.tools_enabled() && matches!(request.agent.provider.as_str(), "claude" | "codex")
        {
            let mut session = crate::reservations::tools::Session::new(
                broker.clone(),
                conversation,
                &request.run_id,
            );
            session.folder(reservation_folder(request.location.as_ref()));
            // What pc_wait waits for shows apart in the reply's time report.
            let waits = ledger.clone();
            session.held(Arc::new(move |reason| {
                waits
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .held_for(reason);
            }));
            // The messages other chats send it show in its Work history.
            let shown = output.clone();
            session.show(Arc::new(move |message| shown.heard(message)));
            questions.pc = Some(session);
        }
    }
    let tracking = matches!(request.agent.provider.as_str(), "claude" | "codex")
        && request.conversation_id.is_some();
    let mut observation = crate::spend::Observation {
        version: 1,
        revision: 1,
        run_id: request.run_id.clone(),
        before: None,
        after: None,
        run_duration_ms: None,
    };
    let provider = request.agent.provider.clone();
    let model = request.agent.model.clone();
    // A WSL distribution that keeps the reply from starting its CLI is named in its work.
    let noted = output.clone();
    let note: crate::wsl::Note = Arc::new(move |distribution| {
        let _ = noted.send(RunEvent::Activity {
            text: format!("Waiting for {distribution} to answer"),
        });
    });
    // A message that takes over a reply waiting for background work goes out at once. The
    // reading the waiting reply takes as it ends marks the same moment. A turn the CLI began by
    // itself runs already.
    if tracking && request.take_over.is_none() && adopted.is_none() {
        let before = crate::wsl::waiting(
            note.clone(),
            crate::usage::read_cancellable(
                app.clone(),
                &app.state::<crate::usage::UsageState>(),
                &provider,
                &model,
                true,
                cancel.clone(),
            ),
        )
        .await;
        // A distribution that started nothing for the reading would keep the reply waiting as
        // long again.
        if let Err(error) = &before {
            if crate::wsl::silent(error) {
                return Err(error.clone());
            }
        }
        observation.before = before.ok().map(Into::into);
        let _ = output.send(RunEvent::AccountUsage {
            account_usage: observation.clone(),
        });
    }
    let run_started = std::time::Instant::now();
    if timed {
        output.time(|ledger| ledger.begin(run_started));
    }
    let undo_request = request.clone();
    if let (Some(broker), Some(conversation)) = (&reservations, request.conversation_id.as_deref())
    {
        broker.run_started(&request.run_id, conversation);
        if adopted.is_some() {
            broker.takes_up(&request.run_id);
        }
    }
    // A panic in the turn ends the reply with its error, and what follows still runs: its
    // reservations end, its time and file changes are kept (panics.rs). `caught` boxes the turn,
    // the largest part of a reply, which every future around this one would hold and move on the
    // stack (`profiles::scope`).
    let result = match adopted {
        Some(process) => {
            crate::panics::caught(execute_adopted(
                app.clone(),
                request,
                output.clone(),
                cancel.clone(),
                questions,
                process,
            ))
            .await
        }
        None => {
            let turn = async {
                let mut request = request;
                if let Some(worktree) = worktree {
                    // Stopped, the reply leaves it to its chat's next one.
                    request.worktree = tokio::select! {
                        biased;
                        _ = cancel.cancelled() => {
                            return Ok(("cancelled".into(), String::new()));
                        }
                        made = worktree => made.map_err(|_| "Git stopped unexpectedly.")??,
                    };
                }
                let (app, cancel) = (app.clone(), cancel.clone());
                let output = Some(output.clone());
                let questions = Some(questions);
                execute(
                    app,
                    request,
                    output,
                    cancel,
                    "chat-runtime",
                    questions,
                    adopter,
                )
                .await
            };
            crate::wsl::waiting(note, crate::panics::caught(turn)).await
        }
    }
    .map(|(status, _)| status);
    // Its commands ended with it, and a reservation it held ends here.
    if let Some(broker) = &reservations {
        broker.run_ended(&undo_request.run_id);
    }
    if let Some(live) = app.try_state::<Arc<crate::live_output::Live>>() {
        live.reply_ended(&undo_request.run_id);
    }
    let run_duration_ms = run_started.elapsed().as_millis().min(9_007_199_254_740_991) as u64;
    if let Some(memories) = &output.memories {
        memories.ends().await;
    }
    let spent = ledger.lock().unwrap_or_else(|e| e.into_inner()).end();
    if let Some(time_spent) = spent {
        let _ = output.send(RunEvent::TimeSpent { time_spent });
    }
    let snapshot = changes.lock().ok().and_then(|mut s| s.take());
    if let Some(snapshot) = snapshot {
        if let Err(error) = crate::undo::capture(&app, &undo_request, &snapshot).await {
            let _ = output.send(RunEvent::Activity {
                text: format!("File Undo unavailable: {error}"),
            });
        }
    }
    if tracking {
        observation.run_duration_ms = Some(run_duration_ms);
        // A turn that follows ends this reading too, and reads it as it ends itself.
        let ends = app.state::<Runs>().reads(&undo_request.run_id);
        let cancel = ends.unwrap_or(cancel);
        if !cancel.is_cancelled() {
            observation.after = crate::usage::read_cancellable(
                app.clone(),
                &app.state::<crate::usage::UsageState>(),
                &provider,
                &model,
                true,
                cancel,
            )
            .await
            .ok()
            .map(Into::into);
        }
        observation.revision = 2;
        let _ = output.send(RunEvent::AccountUsage {
            account_usage: observation,
        });
    }
    result
}
/// The answer to a restricted background request, such as a title or a folder icon, run in the
/// isolated title runtime.
pub async fn background_text(
    app: crate::App,
    request: RunRequest,
    cancel: CancellationToken,
) -> Result<String, String> {
    let (status, text) = crate::panics::caught(execute(
        app,
        request,
        None,
        cancel,
        "title-runtime",
        None,
        None,
    ))
    .await?;
    if status == "complete" {
        Ok(text)
    } else {
        Err("Background request cancelled".into())
    }
}
/// The folder a chat's CLI works in, as that CLI names it: the launch's own folder here, and in a
/// WSL distribution the selected Linux folder or the chat's Standalone folder there.
async fn cli_folder(
    request: &RunRequest,
    exe: &crate::providers::Executable,
    root: &std::path::Path,
    command: &tokio::process::Command,
) -> Result<String, String> {
    let Some(wsl) = &exe.wsl else {
        return Ok(command
            .as_std()
            .get_current_dir()
            .unwrap_or(root)
            .to_string_lossy()
            .into_owned());
    };
    if let Some(location) = &request.location {
        return Ok(location.path.clone());
    }
    let (_, _, _, fallback) = crate::context::wsl_paths(
        &wsl.distribution,
        &crate::profiles::current(),
        &request.agent.provider,
    )
    .await?;
    Ok(
        match crate::standalone::prepare(root.parent().unwrap(), request)? {
            Some(id) => std::path::Path::new(&fallback)
                .parent()
                .ok_or("Cannot locate Standalone folder")?
                .join("standalone")
                .join(id.to_string())
                .to_string_lossy()
                .replace('\\', "/"),
            None => fallback,
        },
    )
}
pub(crate) async fn execute(
    app: crate::App,
    mut request: RunRequest,
    channel: Option<EventSink>,
    cancel: CancellationToken,
    directory: &str,
    mut questions: Option<crate::providers::questions::Session>,
    adopter: Option<crate::pool::Adopter>,
) -> Result<(String, String), String> {
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Cannot locate the app data directory")?
        .join(directory);
    std::fs::create_dir_all(&root)
        .map_err(|_| "Cannot create the conversation runtime directory")?;
    // Stop ends a reply still waiting for its CLI to be found, as in a WSL distribution that
    // starts nothing (`wsl::answered`).
    let exe = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Ok(("cancelled".into(), String::new())),
        exe = crate::providers::resolve(&request.agent.provider) => exe?,
    };
    // Conversation replies keep their tool results on this computer; titles and other
    // restricted runs have no tools to record.
    let channel = channel.map(|mut channel| {
        if let (Some(conversation), true) = (&request.conversation_id, request.tools_enabled()) {
            let distribution = exe.wsl.as_ref().map(|w| w.distribution.clone());
            channel.outputs =
                crate::tool_output::Recorder::new(&app, conversation, &request.run_id);
            if let Some(recorder) = &channel.outputs {
                recorder.distribution(distribution.clone());
            }
            channel.printing = crate::live_output::Reply::new(&app, &request.run_id, distribution);
        }
        channel
    });
    if request.agent.provider == "gemini" {
        let login = crate::providers::require_gemini_login(&exe, &cancel).await;
        if !cancel.is_cancelled() {
            login?;
        }
    }
    if cancel.is_cancelled() {
        return Ok(("cancelled".into(), String::new()));
    }
    let pool = app.state::<crate::pool::Pool>();
    if request.tools_enabled()
        && (crate::profiles::current().shared_source.is_some()
            || crate::profiles::current().shared_error.is_some())
    {
        let command = chat_command(&request, &root, &exe).await?;
        let folder = cli_folder(&request, &exe, &root, &command).await?;
        request.shared_context =
            crate::shared_context::load(&request.agent.provider, &folder).await?;
    }
    // A message that continues a reply waiting for background work takes over that reply's
    // process first: the waiting reply holds the conversation's native session until it hands
    // the process over at its idle point, where it ends.
    let mut handed = None;
    if let (Some(target), Some(conversation)) =
        (request.take_over.clone(), request.conversation_id.clone())
    {
        let session = questions.as_ref().ok_or(take_over::ENDED)?;
        let mut offer = session
            .take_over
            .request(&target, crate::pool::fingerprint(&request, &exe)?)?;
        let outcome = tokio::select! {
            outcome = &mut offer => outcome,
            _ = cancel.cancelled() => {
                // A process handed over as this reply stopped stays with its conversation.
                offer.close();
                if let Ok(Ok(process)) = offer.try_recv() {
                    parks(&app, &request.run_id, &conversation, process).await;
                }
                return Ok(("cancelled".into(), String::new()));
            }
        };
        handed = Some(outcome.map_err(|_| take_over::ENDED.to_string())??);
    }
    let prepared = async {
        request.native_session =
            crate::providers::sessions::Session::prepare(root.parent().unwrap(), &request)?;
        // Only conversation-bound Claude/Codex chats keep their process between replies. A Gemini
        // chat's process serves one reply, and the next resumes its session in a process of its own.
        let parkable = request.native_session.is_some() && !request.uses_gemini_acp();
        let fingerprint = if parkable {
            crate::pool::fingerprint(&request, &exe)?
        } else {
            String::new()
        };
        // The images this reply sends its provider, read here or from the relay. The request
        // keeps them in memory only, after its session was fingerprinted on references.
        crate::chat_images::materialize(&app, &mut request).await?;
        Ok::<_, String>((parkable, fingerprint))
    }
    .await;
    let (parkable, fingerprint) = match prepared {
        Ok(prepared) => prepared,
        Err(error) => {
            // The work a handed-over process carries runs on for the conversation.
            if let (Some(process), Some(conversation)) = (handed, &request.conversation_id) {
                parks(&app, &request.run_id, conversation, process).await;
            }
            return Err(error);
        }
    };
    let mut reused = None;
    if let Some(conversation) = request.conversation_id.as_deref().filter(|_| parkable) {
        let session = request.native_session.as_ref().expect("parkable session");
        if let Some(mut process) = handed.take() {
            if !process.serves(&fingerprint, session) {
                parks(&app, &request.run_id, conversation, process).await;
                return Err("The reply could not continue this conversation's native session. Send the message again once the reply finishes.".into());
            }
            // Its output was never parked: what the work it carries reports is this reply's
            // to read.
            reused = Some(process);
            if let Some(channel) = &channel {
                let _ = channel.send(RunEvent::TakeOver);
            }
        } else if let Some(mut parked) = pool.take(conversation) {
            if parked.serves(&fingerprint, session) {
                parked.claim().await;
                reused = Some(parked);
            } else if parked.healthy {
                // Changed launch identity or session: start over. Claude model and
                // thinking budgets are acknowledged in-band before the next prompt.
                parked.finish().await;
            } else {
                parked.kill().await;
            }
        }
    }
    if let (Some(process), Some(conversation)) = (handed, &request.conversation_id) {
        parks(&app, &request.run_id, conversation, process).await;
        return Err(take_over::ENDED.into());
    }
    let mut config_cwd = None;
    if let Some(mut session) = request.native_session.take() {
        session.prepare_transfer(&app, &request).await?;
        request.native_session = Some(session);
    }
    let mut process = match reused {
        Some(process) => process,
        None => {
            let mut command = tokio::select! {
                command = chat_command(&request, &root, &exe) => command?,
                _ = cancel.cancelled() => return Ok(("cancelled".into(), String::new())),
            };
            // A fresh Claude process resumes its session from the transcript, which Claude Code's
            // cleanup may have deleted: then the reply starts a new session instead.
            if let Some(session) = request.native_session.as_mut() {
                let launch = command.as_std();
                let cwd = if exe.wsl.is_some() {
                    let args: Vec<_> = launch.get_args().collect();
                    args.windows(2)
                        .find(|a| a[0] == "--agent-studio-cwd")
                        .map(|a| a[1].to_string_lossy().into_owned())
                } else {
                    launch
                        .get_current_dir()
                        .map(|p| p.to_string_lossy().into_owned())
                };
                session.set_fork_folder(cwd.clone());
                let missing = tokio::select! {
                    missing = session.verify_transcript(&exe, cwd) => missing,
                    _ = cancel.cancelled() => return Ok(("cancelled".into(), String::new())),
                };
                if missing {
                    if request.compact {
                        return Err("Claude Code no longer has this chat's earlier session on this computer, so there is nothing to compact. Send a message to start a new session from the saved messages.".into());
                    }
                    command = chat_command(&request, &root, &exe).await?;
                }
            }
            if request.agent.provider == "claude"
                && request.agent.model.is_empty()
                && request.native_session.as_ref().is_some_and(|s| s.resumed)
            {
                let model = crate::providers::defaults::claude_model(
                    &exe,
                    &request,
                    command.as_std().get_current_dir().unwrap_or(&root),
                    &cancel,
                )
                .await;
                if cancel.is_cancelled() {
                    return Ok(("cancelled".into(), String::new()));
                }
                command.args(["--model", &model?]);
            }
            if let Some(session) = request
                .native_session
                .as_ref()
                .filter(|s| !s.resumed || s.switched_account)
            {
                if let Some(channel) = &channel {
                    if let Some(provider) = session.imported() {
                        let app = if provider == "codex" {
                            "Codex"
                        } else {
                            "Claude Code"
                        };
                        let text = if session.import_missing {
                            format!("The {app} session this chat was imported from is no longer on this computer, so this reply continues from the imported messages. Earlier tool details are not carried over.")
                        } else {
                            format!("Continuing this imported chat from its {app} session, with its tool results and context. Agent Studio continues a copy, so the original stays as it was in {app}.")
                        };
                        let _ = channel.send(RunEvent::Progress {
                            id: "studio-import".into(),
                            revision: 1,
                            text,
                        });
                    } else if session.transcript_missing {
                        let _ = channel.send(RunEvent::Progress { id: "studio-session-missing".into(), revision: 1, text: "Claude Code no longer has this chat's earlier session on this computer (it removes sessions unused for a while), so this reply continues from the saved messages. Earlier tool details and compacted context are not carried over.".into() });
                    } else if session.history_rewritten {
                        if request.messages.len() > 1 {
                            let _ = channel.send(RunEvent::Progress {
                                id: "studio-session-rewound".into(),
                                revision: 1,
                                text: crate::providers::sessions::REWIND_REPLAYED.into(),
                            });
                        }
                    } else if session.moved() {
                        let _ = channel.send(RunEvent::Progress { id: "studio-moved".into(), revision: 1, text: "Going on in this chat's worktree, with its tool results and context. Live terminals and background processes stay behind.".into() });
                    } else if session.switched_account {
                        let _ = channel.send(RunEvent::Progress { id: "studio-account-switch".into(), revision: 1, text: "Continuing the latest native conversation history under the selected account. Saved tool results and compacted context are carried forward; live terminals and background processes are not restarted.".into() });
                    } else if request.messages.len() > 1 {
                        let _ = channel.send(RunEvent::Progress { id: "studio-session-bootstrap".into(), revision: 1, text: "Continuing this older chat from its saved messages. Native session history is retained from this reply onward; earlier unrecorded tool details are unavailable.".into() });
                    }
                }
            }
            // A Gemini chat opens its session in the folder its CLI works in.
            config_cwd = if request.uses_gemini_acp() {
                Some(cli_folder(&request, &exe, &root, &command).await?)
            } else if exe.wsl.is_some() {
                request
                    .location
                    .as_ref()
                    .map(|location| location.path.clone())
            } else {
                command
                    .as_std()
                    .get_current_dir()
                    .map(|p| p.to_string_lossy().into_owned())
            };
            let direct_waits =
                crate::reservations::codex_gate::launches_direct_waits(command.as_std());
            let child = command
                .spawn()
                .map_err(|_| "Could not launch the provider CLI. Check Connections.")?;
            // What a chat's CLI starts belongs to the chat, on Windows and inside WSL
            // (reservations/jobs.rs).
            if let (Some(conversation), true) =
                (request.conversation_id.as_deref(), request.tools_enabled())
            {
                if let Some(broker) = app.try_state::<Arc<crate::reservations::Broker>>() {
                    broker.jobs.adopt(conversation, &child, exe.wsl.as_ref());
                }
            }
            let session_id = request
                .native_session
                .as_ref()
                .map(|s| s.id().to_string())
                .unwrap_or_default();
            // Work a chat leaves running in the background outlives its reply.
            let watch = request
                .conversation_id
                .as_deref()
                .filter(|_| {
                    parkable
                        && channel.is_some()
                        && (request.agent.provider == "claude" || request.uses_codex_server())
                })
                .map(|conversation| crate::background_work::watch(&app, conversation, &session_id));
            let mut observer = crate::background_work::observer(
                channel
                    .as_ref()
                    .and_then(|_| crate::live_usage::observer(&app, &request.agent.provider)),
                watch.clone(),
            );
            // What its Claude session sends other sessions and reads from them, with Claude
            // Code's own SendMessage, shows as chat_message's messages do (reservations/peers.rs).
            if let (Some(conversation), Some(broker), true) = (
                request.conversation_id.as_deref(),
                app.try_state::<Arc<crate::reservations::Broker>>(),
                channel.is_some() && request.uses_claude_visualizer(),
            ) {
                observer = Some(crate::reservations::peers::observer(
                    broker.inner().clone(),
                    conversation.into(),
                    exe.wsl
                        .is_none()
                        .then(crate::profiles::claude_config_dir)
                        .flatten()
                        .map(|folder| folder.join("sessions")),
                    observer,
                ));
            }
            let mut process = crate::pool::Process::new_observed(
                exe.clone(),
                child,
                fingerprint,
                session_id,
                observer,
            )?;
            process.background = watch;
            process.direct_waits = direct_waits;
            process.plans = plans_before(root.parent(), &request).await;
            process
        }
    };
    process.adopt_turns(adopter);
    let reused = process.turns > 0;
    if reused
        && request.agent.provider == "claude"
        && request.agent.model.trim().is_empty()
        && process
            .claude_settings
            .as_ref()
            .is_none_or(|s| !s.uses_default_model())
    {
        // Query the selected profile/folder without a model turn, then update the
        // existing chat process. Never infer that an acknowledged null reset worked.
        let default = async {
            let command = chat_command(&request, &root, &exe).await?;
            crate::providers::defaults::claude_model(
                &exe,
                &request,
                command.as_std().get_current_dir().unwrap_or(&root),
                &cancel,
            )
            .await
        };
        // The reader handles cancellation and releases its owned process tree.
        let result = default.await;
        match result {
            Ok(model) => request.claude_default_model = Some(model),
            Err(error) => {
                match request.conversation_id.as_deref() {
                    // Work an earlier reply handed over with this process runs on.
                    Some(conversation) if process.carried.is_some() => {
                        parks(&app, &request.run_id, conversation, process).await
                    }
                    _ => process.finish().await,
                }
                return if cancel.is_cancelled() {
                    Ok(("cancelled".into(), String::new()))
                } else {
                    Err(error)
                };
            }
        }
    }
    if matches!(request.agent.provider.as_str(), "codex" | "claude") {
        if let Some(channel) = &channel {
            let _ = channel.send(RunEvent::FileChanges {
                file_changes: crate::protocol::file_changes::Snapshot::empty(),
            });
        }
    }
    let result = if request.uses_codex_server() {
        crate::providers::codex_chat::run(
            &mut process,
            &request,
            channel.as_ref(),
            cancel,
            questions
                .as_mut()
                .ok_or("Question channel is unavailable")?,
            config_cwd.as_deref(),
            reused,
        )
        .await
    } else if request.uses_gemini_acp() {
        crate::providers::gemini_acp::run(
            &mut process,
            &mut request,
            channel.as_ref(),
            cancel,
            questions
                .as_mut()
                .ok_or("Question channel is unavailable")?,
            // Set with its launch: a Gemini chat's process serves one reply.
            config_cwd.as_deref().unwrap_or_default(),
        )
        .await
    } else {
        stream_turn(
            &mut process,
            &request,
            channel.as_ref(),
            cancel,
            questions.as_mut(),
            reused,
        )
        .await
    };
    settle(&app, &mut request, process, result, parkable).await
}

/// The plans the replies before this one made, as its chat is saved. The session a new process goes on with keeps
/// their tasks, and a call names only the one it is about.
async fn plans_before(
    data: Option<&std::path::Path>,
    request: &RunRequest,
) -> crate::protocol::plan::Plans {
    let (Some(data), Some(conversation)) = (data, request.conversation_id.clone()) else {
        return Vec::new();
    };
    if request.agent.provider != "claude" || request.native_session.is_none() {
        return Vec::new();
    }
    let data = data.to_path_buf();
    let read = crate::panics::spawn_blocking(move || crate::saved::plans(&data, &conversation));
    read.await.ok().flatten().unwrap_or_default()
}

/// A reply that took over a turn its conversation's parked Claude CLI began by itself, for another
/// session's message or its background work's report (`peer_replies`): nothing is written to begin
/// it, and the process parks again as after any reply. Its native session stays as the last reply
/// bound it: the turn adds to the session a message the chat records as one another chat sent, or
/// as the report, which the next reply's history names as received (`sessions::PEER_MESSAGE`,
/// `sessions::REPORT_MESSAGE`).
async fn execute_adopted(
    app: crate::App,
    mut request: RunRequest,
    mut channel: EventSink,
    cancel: CancellationToken,
    mut questions: crate::providers::questions::Session,
    mut process: crate::pool::Process,
) -> Result<(String, String), String> {
    if let Some(conversation) = &request.conversation_id {
        let distribution = process.exe.wsl.as_ref().map(|w| w.distribution.clone());
        channel.outputs = crate::tool_output::Recorder::new(&app, conversation, &request.run_id);
        if let Some(recorder) = &channel.outputs {
            recorder.distribution(distribution.clone());
        }
        channel.printing = crate::live_output::Reply::new(&app, &request.run_id, distribution);
    }
    process.adopted().await;
    let _ = channel.send(RunEvent::FileChanges {
        file_changes: crate::protocol::file_changes::Snapshot::empty(),
    });
    let result = take_turn(
        &mut process,
        &request,
        Some(&channel),
        cancel,
        Some(&mut questions),
        Turn::Adopted,
    )
    .await;
    settle(&app, &mut request, process, result, true).await
}

/// Leaves the process of the reply `run`, which is over, with its conversation.
async fn parks(app: &crate::App, run: &str, conversation: &str, process: crate::pool::Process) {
    app.state::<Runs>().over(run);
    let pool = app.state::<crate::pool::Pool>();
    pool.park(conversation, process).await;
}

/// Where a reply's process goes once its turn ended: to the conversation's next reply that took it
/// over, back to the pool for the next reply, or ended.
pub(crate) async fn settle(
    app: &crate::App,
    request: &mut RunRequest,
    mut process: crate::pool::Process,
    result: Result<(String, String), String>,
    parkable: bool,
) -> Result<(String, String), String> {
    // A turn its process begins by itself from now on becomes the next reply (`Runs::adopt`).
    app.state::<Runs>().over(&request.run_id);
    let pool = app.state::<crate::pool::Pool>();
    process.turns += 1;
    // It describes only the turn that just ended, never one this process serves later.
    let limited = std::mem::take(&mut process.limited);
    if let Some(watch) = &process.background {
        watch.detach(&request.run_id);
    }
    // The next message took this reply's process over while it waited for background work.
    if let Some(next) = process.hand_off.take() {
        // Its native session lock goes first, so the next reply can prepare its own.
        request.native_session = None;
        if let Err(Ok(process)) = next.send(Ok(process)) {
            // The next reply stopped meanwhile: the process stays with the conversation.
            if let Some(conversation) = request.conversation_id.as_deref() {
                pool.park(conversation, process).await;
            }
        }
        return result;
    }
    let park =
        parkable && process.healthy && waits_for_next_reply(&result, limited) && process.alive();
    if park {
        pool.park(request.conversation_id.as_deref().unwrap(), process)
            .await;
    } else if process.healthy {
        process.finish().await;
    } else {
        process.kill().await;
    }
    result
}

/// How a reply's turn begins on its process.
#[derive(Clone, Copy, PartialEq)]
enum Turn {
    /// A process launched for this reply, which initializes it before the prompt.
    Fresh,
    /// A parked process an earlier reply initialized, which takes the prompt at once.
    Reused,
    /// A turn the parked process began by itself, with nothing to send (`execute_adopted`).
    Adopted,
}
/// Whether a reply's end leaves its CLI waiting for the conversation's next reply: a finished
/// or cleanly interrupted turn, or one the account's usage limit refused (`Process::limited`),
/// so the reply that continues the chat after the reset resumes in the same process.
fn waits_for_next_reply(result: &Result<(String, String), String>, limited: bool) -> bool {
    match result {
        Ok((status, _)) => status == "complete" || status == "cancelled",
        Err(_) => limited,
    }
}
/// How long a Claude reply waits for the turn that reports finished background tasks to the
/// model. The CLI starts that turn right after its previous result, or says that it rests, which
/// ends the wait at once (`background::rests`).
const FOLLOW_UP_GRACE: Duration = if cfg!(test) {
    Duration::from_secs(2)
} else {
    Duration::from_secs(15)
};
/// How long a /compact reply waits, once its compaction is confirmed, for the CLI's count of what
/// the compacted context holds (`Decoder::measure_compacted`), which it answers in milliseconds
/// from its own state. A CLI that does not answer by then ends the reply without that reading.
const MEASURE_GRACE: Duration = Duration::from_secs(5);
/// Asks the CLI to end its turn in-band, so that it stays usable for the next reply.
async fn interrupt(process: &mut crate::pool::Process, id: &str) -> std::io::Result<()> {
    let line = format!("{{\"type\":\"control_request\",\"request_id\":\"{id}\",\"request\":{{\"subtype\":\"interrupt\"}}}}\n");
    process.stdin.write_all(line.as_bytes()).await
}
/// Applies the next of a reply's settings, and once all stand hands the CLI its message: whether that went. What its
/// agent has yet to hear of its sub-agents by then goes along, among what is ahead of the message.
async fn goes_on(
    settings: &mut crate::providers::claude_settings::Update,
    process: &mut crate::pool::Process,
    request: &RunRequest,
    lifetime: &mut crate::providers::visualize::ClaudeInputLifetime,
) -> Result<bool, String> {
    if !settings.advance(process).await? {
        return Ok(false);
    }
    let watch = process.background.as_ref();
    let told = watch.and_then(|watch| watch.tells_ahead());
    if told.is_some() {
        lifetime.brings_context();
    }
    let message = request.payload(told.as_deref());
    if process.stdin.write_all(message.as_bytes()).await.is_err() {
        process.healthy = false;
        return Err(crate::providers::claude_settings::NOT_SENT.into());
    }
    Ok(true)
}
/// One reply over a stream-json process: Claude chats (persistent), Claude background
/// queries, and Antigravity (one prompt, then input closes).
async fn stream_turn(
    process: &mut crate::pool::Process,
    request: &RunRequest,
    channel: Option<&EventSink>,
    cancel: CancellationToken,
    questions: Option<&mut crate::providers::questions::Session>,
    reused: bool,
) -> Result<(String, String), String> {
    let turn = if reused { Turn::Reused } else { Turn::Fresh };
    take_turn(process, request, channel, cancel, questions, turn).await
}
async fn take_turn(
    process: &mut crate::pool::Process,
    request: &RunRequest,
    channel: Option<&EventSink>,
    cancel: CancellationToken,
    mut questions: Option<&mut crate::providers::questions::Session>,
    turn: Turn,
) -> Result<(String, String), String> {
    use crate::pool::Line;
    // This reply reads the process's output from now on, and reports the calls it makes.
    if let Some(watch) = &process.background {
        watch.follow(&request.run_id);
    }
    if cancel.is_cancelled() {
        process.healthy = false;
        return Ok(("cancelled".into(), String::new()));
    }
    let (reused, adopted) = (turn != Turn::Fresh, turn == Turn::Adopted);
    let claude_visualizer = request.uses_claude_visualizer();
    // A turn the CLI began by itself runs in a chat's process, which a reply binds to its session.
    let persistent = claude_visualizer && (request.native_session.is_some() || adopted);
    // A turn the CLI began by itself has its message: nothing is sent to begin it, and its request
    // holds the parked reply's settings without their messages (`peer_replies::template`).
    let mut input_lifetime = crate::providers::visualize::ClaudeInputLifetime::with_context(
        !adopted && (request.native_session.is_none() || request.native_context().is_some()),
    );
    let mut stdin_open = true;
    let mut initialized = reused;
    let mut prompt_sent = adopted;
    let mut settings = crate::providers::claude_settings::Update::new(
        &request.agent,
        process.claude_settings.as_ref(),
        reused,
        request.claude_default_model.as_deref(),
    )?;
    let send_failed = "Could not send input to the provider CLI.";
    if !claude_visualizer {
        // Background and text-only runs send one prompt and close their input.
        process
            .stdin
            .write_all(request.stdin_payload().as_bytes())
            .await
            .map_err(|_| send_failed)?;
        prompt_sent = true;
        stdin_open = false;
        process.stdin.shutdown().await.map_err(|_| send_failed)?;
    } else if adopted {
        // Its settings are those of the reply that parked it, and its session is bound already.
    } else if reused {
        if let Some(session) = &request.native_session {
            session.bind(session.id(), false)?;
        }
        prompt_sent = goes_on(&mut settings, process, request, &mut input_lifetime).await?;
    } else {
        // The process keeps these hooks for every later reply, each answering them as it runs:
        // compactions, and in a chat that can reserve this computer, its gate before commands
        // and the messages other chats send it after each call.
        let mut hooks = crate::providers::after_compaction::hooks();
        if let (Some(all), serde_json::Value::Object(loaded)) =
            (hooks.as_object_mut(), crate::memories::hooks())
        {
            all.extend(loaded);
        }
        if questions.as_ref().is_some_and(|q| q.pc.is_some()) {
            // What its user writes to a sub-agent goes by these too (`background_work::tells`).
            let folder = request.location.as_ref().map(|own| own.path.as_str());
            let gate = crate::reservations::tools::hooks_in(folder);
            if let (Some(all), serde_json::Value::Object(gate)) = (hooks.as_object_mut(), gate) {
                all.extend(gate);
            }
        }
        let init = serde_json::json!({"type":"control_request","request_id":"studio-init","request":{"subtype":"initialize","hooks":hooks}});
        process
            .stdin
            .write_all(format!("{init}\n").as_bytes())
            .await
            .map_err(|_| send_failed)?;
    }
    let mut decoder = Decoder::default();
    if let Some(began) = channel.and_then(EventSink::began) {
        decoder.time_from(began);
    }
    if !reused {
        let resumes =
            |s: &crate::providers::sessions::Session| s.resumed || s.transfer_path.is_some();
        process.cost_total = (!request.native_session.as_ref().is_some_and(resumes)).then_some(0.0);
    }
    decoder.cost_baseline = process.cost_total;
    decoder.after_plans(process.plans.clone());
    decoder.expect_structured_output = request.agent.output_schema.is_some() && !request.compact;
    let mut tool_tick = tokio::time::interval(Duration::from_secs(1));
    tool_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    decoder.compactions.manual = request.compact;
    let mut visualizer = crate::providers::visualize::Visualizer::with_tools({
        let mut tools = crate::providers::workflow_calls::tools(
            request.workflow_tools(),
            request.mission.is_some(),
        );
        if questions.as_ref().is_some_and(|q| q.pc.is_some()) {
            tools.extend(crate::reservations::tools::tools());
        }
        tools
    });
    // What a compaction hears again, worked out once its hooks ask (`after_compaction`).
    let mut compaction_guidance = crate::providers::after_compaction::Guidance::default();
    let mut sender = crate::providers::sent_files::FileSender::default();
    let mut published =
        crate::providers::published_artifacts::PublishedArtifacts::after(&request.messages);
    let mut screen_tools = crate::screens::tools::Agent::default();
    let screen_context = channel.and_then(EventSink::screens);
    // Files this reply shows are checked and kept where the conversation runs.
    let staging = crate::providers::sent_files::Staging::new(
        &request.run_id,
        process.exe.wsl.as_ref().map(|w| w.distribution.clone()),
        channel,
        cancel.clone(),
    );
    // Background work an earlier reply handed over with this process, which this reply goes on
    // waiting for as for its own.
    let took_over = process.carried.is_some();
    if let Some(carried) = process.carried.take() {
        input_lifetime.inherit(carried);
    }
    // That work may start a turn before the CLI takes this reply's message, and so does a resumed
    // session whose earlier CLI ended with commands still running: it reports them stopped and
    // ends that notice's turn without a request first. The CLI replays each message it takes
    // (--replay-user-messages), so only a result after the replay can end a reply; the first
    // reply after a restart otherwise ended at the notice without an answer, its message unread.
    // A compaction ends at its own result.
    let mut prompt_replayed = !claude_visualizer || request.compact;
    // The idle stretch this reply waits in, by number: its turn ended while background work it
    // waits for continues, and no turn has started since. The next message may take over here.
    let mut waiting: Option<u64> = None;
    let mut stretches = 0;
    let mut session_received = false;
    let interrupt_deadline = tokio::time::sleep(crate::pool::INTERRUPT_GRACE);
    tokio::pin!(interrupt_deadline);
    let mut interrupting = false;
    // An idle CLI answers Stop with acknowledgements only, never a result.
    let mut stopping = HashSet::new();
    // Stop reached the CLI: the turn it interrupted ended, or an idle CLI acknowledged it.
    let mut stopped = false;
    // It cut the reply short, rather than come as its last turn was ending.
    let mut cut = false;
    let follow_up_deadline = tokio::time::sleep(FOLLOW_UP_GRACE);
    tokio::pin!(follow_up_deadline);
    let mut awaiting_follow_up = false;
    // A /compact reply asks what its compaction left before it ends (`MEASURE_GRACE`): asked,
    // then over once answered, refused or out of time.
    let measure_deadline = tokio::time::sleep(MEASURE_GRACE);
    tokio::pin!(measure_deadline);
    let (mut measure_asked, mut measure_over) = (false, false);
    let mut steering: HashMap<String, crate::providers::steering::Delivery> = HashMap::new();
    // What other chats write to this one, which it reads at once while it only waits, and the id of
    // such a message handed to the idle CLI until the CLI replays it, having taken it.
    let mut mail = questions
        .as_ref()
        .and_then(|q| q.pc.as_ref())
        .map(|pc| pc.mail());
    let mut handed: Option<String> = None;
    // The chats that messages of Claude Code's own SendMessage went to, as each is found.
    let (found, mut addressees) = tokio::sync::mpsc::unbounded_channel::<(String, String)>();
    let mut diagnostics = String::new();
    // The mode the CLI last reported: an approved plan decision changes it during a reply.
    let mut planning = request.agent.plan_mode;
    let watch = process.background.clone();
    loop {
        let only_waits = handed.is_none()
            && (waiting.is_some() || questions.as_ref().is_some_and(|q| q.workflow.waits()));
        let (answer_rx, steering_rx, elicitation_rx, take_over_rx, workflow_rx, pc_rx) =
            match questions.as_mut() {
                Some(q) => (
                    Some(&mut q.rx),
                    Some(&mut q.steering.rx),
                    Some(&mut q.elicitation.rx),
                    Some(&mut q.take_over.rx),
                    Some(&mut q.workflow.rx),
                    q.pc.as_mut().map(|pc| &mut pc.rx),
                ),
                None => (None, None, None, None, None, None),
            };
        let mut turn_ended = false;
        tokio::select! {
            biased;
            _ = tool_tick.tick() => {
                for event in decoder.tool_tick() {
                    if let (Some(watch), RunEvent::Tool { tool }) = (&process.background, &event) { watch.tool(&request.run_id, tool); }
                    if let Some(channel) = channel { if channel.send(event).is_err() { cancel.cancel(); } }
                }
                if let Some(watch) = &process.background { watch.tick(); }
            }
            // The compaction it confirmed stands: Stop waits the moment its count takes.
            _ = cancel.cancelled(), if !interrupting && !(measure_asked && !measure_over) => {
                if let Some(q) = &questions { q.close(); }
                if let Some(q) = &questions { q.elicitation.close(); }
                if let Some(q) = &questions { q.workflow.close(); }
                if let Some(q) = &questions { q.steering.ready(false); }
                if persistent && prompt_sent && stdin_open {
                    let id = format!("studio-interrupt-{}", process.turns + 1);
                    if interrupt(process, &id).await.is_ok() {
                        interrupting = true;
                        stopping.insert(id);
                        // Background work this reply waits for would otherwise start an unobserved
                        // turn in the parked process. Servers left for the user keep running.
                        for (index, task) in input_lifetime.stoppable().into_iter().enumerate() {
                            let id = format!("studio-stop-{}-{index}", process.turns + 1);
                            let stop = serde_json::json!({"type":"control_request","request_id":id,"request":{"subtype":"stop_task","task_id":task}});
                            if process.stdin.write_all(format!("{stop}\n").as_bytes()).await.is_ok() { stopping.insert(id); }
                        }
                        interrupt_deadline.as_mut().reset(tokio::time::Instant::now() + crate::pool::INTERRUPT_GRACE);
                        continue;
                    }
                }
                process.healthy = false;
                process.kill().await;
                break Ok(("cancelled".to_string(), decoder.text));
            }
            _ = &mut interrupt_deadline, if interrupting => {
                if !stopped || input_lifetime.awaited.turn_active() {
                    process.healthy = false;
                    process.kill().await;
                    break Ok(("cancelled".to_string(), decoder.text));
                }
                // No turn came for a report left unread, so the CLI is idle.
                turn_ended = true;
            }
            _ = &mut follow_up_deadline, if awaiting_follow_up && !interrupting && handed.is_none() => {
                // No turn came to report the finished tasks, so the model already has them.
                awaiting_follow_up = false;
                input_lifetime.awaited.release();
                turn_ended = prompt_replayed;
            }
            _ = &mut measure_deadline, if measure_asked && !measure_over => {
                // The CLI did not count the compacted context: the reply ends without it.
                measure_over = true;
                turn_ended = true;
            }
            Some(delivery) =async { match answer_rx { Some(rx) => rx.recv().await, None => std::future::pending().await } }, if !interrupting => {
                let result = if stdin_open && questions.as_ref().unwrap().can_deliver(&delivery) {
                    process.stdin.write_all(format!("{}\n", delivery.payload).as_bytes()).await.map_err(|_| "Could not send answers to Claude.".to_string())
                } else {
                    Err("Claude is no longer waiting for answers.".into())
                };
                // Until a native mode status confirms the transition, this
                // process cannot be reused under its old permission identity.
                if result.is_ok() && delivery.payload["response"]["response"]["updatedPermissions"].is_array() {
                    process.fingerprint.clear();
                }
                questions.as_ref().unwrap().delivered(delivery, result);
            },
            Some(delivery) = async { match steering_rx { Some(rx) => rx.recv().await, None => std::future::pending().await } }, if !interrupting => {
                let payload = serde_json::json!({"type":"user","uuid":delivery.input.id,"origin":{"kind":"human"},"message":{"role":"user","content":[{"type":"text","text":delivery.said("claude")}]}});
                if process.stdin.write_all(format!("{payload}\n").as_bytes()).await.is_err() {
                    questions.as_ref().unwrap().steering.delivered(delivery, Err("Could not send steering to Claude.".into()));
                    process.healthy = false; break Err(send_failed.into());
                }
                steering.insert(delivery.input.id.clone(), delivery);
                // The CLI reads it once the running call returns: a wait for a workflow run or
                // for chats its agent started ends.
                questions.as_ref().unwrap().workflow.end_waits(crate::providers::workflow_calls::Writer::User, None);
            },
            Some(delivery) = async { match workflow_rx { Some(rx) => rx.recv().await, None => std::future::pending().await } }, if !interrupting => {
                let q = &questions.as_ref().unwrap().workflow;
                let result = if stdin_open && q.can_deliver(&delivery) {
                    process.stdin.write_all(format!("{}\n", delivery.payload).as_bytes()).await.map_err(|_| "Could not send the workflow's answer to Claude.".to_string())
                } else { Err("Claude is no longer waiting for this workflow call.".into()) };
                q.delivered(delivery, result);
            },
            Some(delivery) = async { match elicitation_rx { Some(rx) => rx.recv().await, None => std::future::pending().await } }, if !interrupting => {
                let q = &questions.as_ref().unwrap().elicitation;
                let result = if stdin_open && q.can_deliver(&delivery) {
                    process.stdin.write_all(format!("{}\n", delivery.payload).as_bytes()).await.map_err(|_| "Could not send MCP input to Claude.".to_string())
                } else { Err("This MCP request is no longer waiting.".into()) };
                q.delivered(delivery, result);
            },
            // The answer to a call of the reservation tools, which may have waited for the computer.
            Some(answer) = async { match pc_rx { Some(rx) => rx.recv().await, None => std::future::pending().await } }, if !interrupting => {
                // A call the gate held begins, or its agent reads why it did not.
                for event in decoder.gate_answers(&answer) {
                    if let Some(channel) = channel { if channel.send(event).is_err() { cancel.cancel(); } }
                }
                if stdin_open && process.stdin.write_all(format!("{answer}\n").as_bytes()).await.is_err() {
                    process.healthy = false;
                    break Err(send_failed.into());
                }
            },
            Some((record, chat)) = addressees.recv() => {
                if let Some(event) = decoder.went_to(&record, &chat) {
                    if let Some(channel) = channel { if channel.send(event).is_err() { cancel.cancel(); } }
                }
            },
            // What the user writes to one of its sub-agents, or takes back, which its record says.
            asked = async { match &watch { Some(watch) => watch.told().await, None => std::future::pending().await } }, if persistent && prompt_sent && stdin_open && !interrupting => {
                if let Some(mut done) = watch.as_ref().map(|watch| watch.does(asked, decoder.calls())) {
                    for tool in std::mem::take(&mut done.records) {
                        if let Some(channel) = channel { if channel.send(RunEvent::Tool { tool: Box::new(tool) }).is_err() { cancel.cancel(); } }
                    }
                    done.answers();
                }
            },
            // One task of it the user ends alone, while the reply goes on (`background_work::stop`).
            line = async { match &watch { Some(watch) => watch.asked().await, None => std::future::pending().await } }, if persistent && prompt_sent && stdin_open && !interrupting => {
                if process.stdin.write_all(format!("{line}\n").as_bytes()).await.is_err() {
                    process.healthy = false;
                    break Err(send_failed.into());
                }
            },
            line = process.lines.recv() => match line {
                Some(Line::Err(line)) => {
                    if request.agent.provider == "gemini" && line.trim().to_lowercase().starts_with("authentication required") {
                        process.healthy = false;
                        break Err(provider_error(&line).into());
                    }
                    diagnostics.push_str(&line);
                    diagnostics.push('\n');
                }
                Some(Line::Out(line)) => {
                    let mut routed = false;
                    if claude_visualizer {
                        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) {
                            if initialized && !prompt_sent {
                                match settings.acknowledge(&value, &process.session_id) {
                                    Ok(true) => {
                                        prompt_sent = goes_on(&mut settings, process, request, &mut input_lifetime).await?;
                                        continue;
                                    }
                                    Err(error) => { process.healthy = false; break Err(error); }
                                    Ok(false) => {}
                                }
                                // Late prior-turn text/results must not complete this reply
                                // or bind its history before the settings are acknowledged.
                                if value["type"] != "control_request" {
                                    // Work taken over with the process keeps reporting meanwhile.
                                    if took_over {
                                        if let Some(watch) = &process.background { watch.route(&value); }
                                        input_lifetime.track(&value);
                                    }
                                    continue;
                                }
                                // Only SDK tool discovery is needed between turns. Never
                                // accept an old question or visualization as this reply's work.
                                let discovery = value["request"]["subtype"] == "mcp_message"
                                    && value["request"]["server_name"] == "agent_studio"
                                    && matches!(value["request"]["message"]["method"].as_str(), Some("initialize" | "notifications/initialized" | "ping" | "tools/list"));
                                // A sub-agent taken over with the process reads what waits for it, as it may
                                // end before those settings stand.
                                let told = watch.as_ref().map(|watch| watch.hears(&value, process.exe.wsl.is_some(), decoder.calls())).unwrap_or_default();
                                let read = told.holds(&value).or_else(|| told.alone(&value));
                                let reads = read.is_some();
                                let response = if let Some(answer) = read { answer } else if let Some(answer) = compaction_guidance.answer(&value, || request.compaction_context()) { answer } else if discovery { visualizer.claude_response(&value) } else {
                                    serde_json::json!({"type":"control_response","response":{"subtype":"error","request_id":value["request_id"],"error":"Unavailable while applying next-reply settings"}})
                                };
                                process.stdin.write_all(format!("{response}\n").as_bytes()).await.map_err(|_| send_failed)?;
                                if let Some(watch) = watch.as_ref().filter(|_| reads) {
                                    if told.arrives(&mut process.stdin, &cancel).await.map_err(|_| send_failed)? {
                                        for tool in watch.read(told, decoder.calls()) {
                                            if let Some(channel) = channel { if channel.send(RunEvent::Tool { tool: Box::new(tool) }).is_err() { cancel.cancel(); } }
                                        }
                                    }
                                }
                                continue;
                            }
                            // Lines about the sub-agents of a reply that handed this process over
                            // belong to that reply, apart from file edits, which are this reply's.
                            routed = process.background.as_ref().is_some_and(|watch| watch.route(&value));
                            if let Some(channel) = channel { channel.time(|ledger| ledger.claude(&value)); channel.memories(|own| own.claude(&value)); }
                            if routed {
                                for event in decoder.decode_file_changes(&request.agent.provider, &value) {
                                    if let Some(channel) = channel { if channel.send(event).is_err() { cancel.cancel(); } }
                                }
                            }
                            if value["parent_tool_use_id"].is_null()
                                && (matches!(value["type"].as_str(), Some("assistant" | "stream_event" | "user"))
                                    || (value["type"] == "system" && value["subtype"] == "init"))
                            {
                                // The message that began the reply: the one it sent, another
                                // session's, or for a report of background work, which comes with
                                // no message, the turn's first of the model's own (`peer_replies`).
                                let began = value["type"] == "user" || (adopted && value["type"] == "assistant");
                                if began && value["uuid"].as_str() == Some(request.run_id.as_str()) {
                                    prompt_replayed = true;
                                }
                                // A turn started, so the reply's text may change from here.
                                if waiting.take().is_some() {
                                    if let Some(channel) = channel { let _ = channel.send(RunEvent::BackgroundWait { wait: None }); }
                                }
                                // The answer of the turn before starts again ahead of what this
                                // line brings, such as the steer that began the turn.
                                if let Some(event) = decoder.turn_started() {
                                    if let Some(channel) = channel { if channel.send(event).is_err() { cancel.cancel(); } }
                                }
                            }
                            // Where Claude Code compacts the conversation by itself, asked as a
                            // request of the reply's own begins; the decoder reads the answer.
                            if prompt_sent && stdin_open && !interrupting && !request.compact {
                                if let Some(question) = decoder.compact_question(&value, process.turns + 1) {
                                    let _ = process.stdin.write_all(format!("{question}\n").as_bytes()).await;
                                }
                            }
                            if value["type"] == "user" && value["parent_tool_use_id"].is_null() {
                                if let Some(delivery) = value["uuid"].as_str().and_then(|id| steering.remove(id)) {
                                    questions.as_ref().unwrap().steering.delivered(delivery, Ok(()));
                                }
                                if handed.is_some() && value["uuid"].as_str() == handed.as_deref() { handed = None; }
                            }
                            if value["type"] == "system" && value["subtype"] == "init" && value["parent_tool_use_id"].is_null() {
                                if let Some(session) = &request.native_session {
                                    // A follow-up turn's init keeps this reply's confirmed input.
                                    let result = value["session_id"].as_str().ok_or("Claude did not report a native session identity".to_string()).and_then(|id| session.bind(id, session_received).map(|()| id.to_string()));
                                    match result { Ok(id) => process.session_id = id, Err(error) => { process.healthy = false; break Err(error); } }
                                }
                                // A turn that begins after Stop, for a report still queued, ends as
                                // it begins: the model has the report, and acts on it once asked.
                                if interrupting {
                                    let id = format!("studio-interrupt-{}-{}", process.turns + 1, uuid::Uuid::new_v4());
                                    if interrupt(process, &id).await.is_ok() {
                                        stopping.insert(id);
                                        interrupt_deadline.as_mut().reset(tokio::time::Instant::now() + crate::pool::INTERRUPT_GRACE);
                                    }
                                }
                            }
                            // An answer to something from before the message says nothing of whether that came.
                            if !session_received && prompt_replayed && (value["type"] == "assistant" || (request.compact && value["type"] == "system" && value["subtype"] == "compact_boundary")) && value["parent_tool_use_id"].is_null() {
                                if let Some(session) = &request.native_session {
                                    if let Err(error) = session.bind(&process.session_id, true) { process.healthy = false; break Err(error); }
                                }
                                session_received = true;
                                if let Some(q) = &questions { q.steering.ready(!request.compact && !interrupting); }
                            }
                            // Its agent has read what went ahead of its message as it answers that, and not as it
                            // answers something from before.
                            let answers = value["type"] == "assistant" || value["event"]["type"] == "message_start" || value["subtype"] == "compact_boundary";
                            if prompt_replayed && answers && value["parent_tool_use_id"].is_null() {
                                if let Some(watch) = &watch { watch.is_answered(); }
                            }
                            if value["type"] == "control_response" && value["response"]["request_id"] == "studio-init" && !initialized {
                                if value["response"]["subtype"] != "success" { process.healthy = false; break Err("Claude could not initialize conversation tools. Check its CLI version.".into()); }
                                initialized = true;
                                prompt_sent = goes_on(&mut settings, process, request, &mut input_lifetime).await?;
                                continue;
                            }
                            if let Some(questions) = &mut questions { questions.observe_claude(&value); questions.elicitation.observe(&value, None); }
                            if let Some(pc) = questions.as_ref().and_then(|q| q.pc.as_ref()) { pc.observe(&value); }
                            // Track the CLI's actual permission mode in the parked-process
                            // identity. The next reply still applies its explicit mode choice.
                            if value["type"] == "system" && value["parent_tool_use_id"].is_null()
                                && matches!(value["subtype"].as_str(), Some("init" | "status"))
                                && (value["session_id"].is_null() || value["session_id"].as_str() == Some(process.session_id.as_str())) {
                                if let Some(mode) = value["permissionMode"].as_str().filter(|m| matches!(*m,"plan" | "bypassPermissions")) {
                                    planning = mode == "plan";
                                    let mut effective = request.clone();
                                    effective.agent.plan_mode = planning;
                                    if effective.native_session.is_some() { process.fingerprint = crate::pool::fingerprint(&effective, &process.exe)?; }
                                }
                            }
                            for event in visualizer.observe_claude(&value) { if let Some(channel) = channel { if channel.send(event).is_err() { cancel.cancel(); } } }
                            for event in sender.observe_claude(&value) { if let Some(channel) = channel { if channel.send(event).is_err() { cancel.cancel(); } } }
                            for event in published.observe_claude(&value) { if let Some(channel) = channel { if channel.send(event).is_err() { cancel.cancel(); } } }
                            for event in screen_tools.observe_claude(&value) { if let Some(channel) = channel { if channel.send(event).is_err() { cancel.cancel(); } } }
                            if let Some(q) = &mut questions { q.workflow.observe_claude(&value); }
                            if value["type"] == "control_request" {
                                // A hook of a sub-agent's call tells the reasoning effort and the
                                // model it runs at, which its record shows.
                                if value["request"]["subtype"] == "hook_callback" {
                                    if let Some(watch) = &process.background { watch.hook(&value); }
                                    for event in decoder.claude_hook(&value) {
                                        if let (Some(watch), RunEvent::Tool { tool }) = (&process.background, &event) { watch.tool(&request.run_id, tool); }
                                        if let Some(channel) = channel { if channel.send(event).is_err() { cancel.cancel(); } }
                                    }
                                }
                                // A sub-agent reads what the user wrote to it at the end of a step, and
                                // goes on with it where it was about to end. Nobody is told anything as the
                                // reply is being stopped: it ends, and a CLI that hangs takes no more words.
                                let told = watch.as_ref().filter(|_| !interrupting);
                                let told = told.map(|watch| watch.hears(&value, process.exe.wsl.is_some(), decoder.calls())).unwrap_or_default();
                                // It has read that once the CLI has the answer, and not before.
                                let reads = |told, decoder: &mut Decoder| {
                                    for tool in watch.as_ref().map(|watch| watch.read(told, decoder.calls())).unwrap_or_default() {
                                        if let Some(channel) = channel { if channel.send(RunEvent::Tool { tool: Box::new(tool) }).is_err() { cancel.cancel(); } }
                                    }
                                };
                                if let Some(answer) = told.holds(&value) {
                                    process.stdin.write_all(format!("{answer}\n").as_bytes()).await.map_err(|_| send_failed)?;
                                    if told.arrives(&mut process.stdin, &cancel).await.map_err(|_| send_failed)? { reads(told, &mut decoder); }
                                    continue;
                                }
                                // Before a command: another chat may hold this computer for a measurement.
                                if let Some(mut answer) = questions.as_ref().and_then(|q| q.pc.as_ref()).and_then(|pc| pc.gate(&value)) {
                                    if let Some(answer) = &mut answer { told.joins(answer); }
                                    match answer {
                                        Some(answer) => {
                                            process.stdin.write_all(format!("{answer}\n").as_bytes()).await.map_err(|_| send_failed)?;
                                            if told.arrives(&mut process.stdin, &cancel).await.map_err(|_| send_failed)? { reads(told, &mut decoder); }
                                        }
                                        // The gate holds the call until there is room for its work.
                                        None => for event in decoder.gate_holds(&value) {
                                            if let Some(channel) = channel { if channel.send(event).is_err() { cancel.cancel(); } }
                                        },
                                    }
                                    continue;
                                }
                                // A compaction, automatic or /compact, asks for the guidance its summary replaced.
                                if let Some(answer) = compaction_guidance.answer(&value, || request.compaction_context()) {
                                    process.stdin.write_all(format!("{answer}\n").as_bytes()).await.map_err(|_| send_failed)?;
                                    continue;
                                }
                                let own_session = value["session_id"].is_null() || value["session_id"].as_str() == Some(process.session_id.as_str());
                                if let Some(response) = questions.as_mut().and_then(|q| q.claude_plan(&value, initialized && prompt_sent && !interrupting && !request.compact && own_session)) {
                                    if let Some(response) = response { process.stdin.write_all(format!("{response}\n").as_bytes()).await.map_err(|_| send_failed)?; }
                                    continue;
                                }
                                if let Some(response) = questions.as_mut().and_then(|q| q.elicitation.claude(&value, initialized && prompt_sent && !interrupting && !request.compact && own_session)) {
                                    if let Some(response) = response { process.stdin.write_all(format!("{response}\n").as_bytes()).await.map_err(|_| send_failed)?; }
                                    continue;
                                }
                                if let Some(response) = questions.as_mut().and_then(|q| q.claude(&value)) {
                                    if let Some(response) = response { let _ = process.stdin.write_all(format!("{response}\n").as_bytes()).await; }
                                    continue;
                                }
                                if value["request"]["subtype"] == "can_use_tool" {
                                    let response = crate::providers::questions::refuse_tool(&value, planning);
                                    process.stdin.write_all(format!("{response}\n").as_bytes()).await.map_err(|_| send_failed)?;
                                    continue;
                                }
                                if let Some(response) = input_lifetime.awaited.claude_response(&value) {
                                    process.stdin.write_all(format!("{response}\n").as_bytes()).await.map_err(|_| send_failed)?;
                                    continue;
                                }
                                if let Some(response) = questions.as_mut().and_then(|q| q.workflow.claude(&value)) {
                                    if let Some(response) = response { process.stdin.write_all(format!("{response}\n").as_bytes()).await.map_err(|_| send_failed)?; }
                                    continue;
                                }
                                if let Some(response) = screen_tools.claude(&value, screen_context.as_deref()).await {
                                    process.stdin.write_all(format!("{response}\n").as_bytes()).await.map_err(|_| send_failed)?;
                                    continue;
                                }
                                if let Some(response) = sender.claude(&value, &staging).await {
                                    process.stdin.write_all(format!("{response}\n").as_bytes()).await.map_err(|_| send_failed)?;
                                    continue;
                                }
                                // Reserving this computer: the answer comes once the call is done.
                                if questions.as_ref().and_then(|q| q.pc.as_ref()).and_then(|pc| pc.claude(&value)).is_some() {
                                    continue;
                                }
                                let response = visualizer.claude_response(&value);
                                let _ = process.stdin.write_all(format!("{response}\n").as_bytes()).await;
                                continue;
                            }
                            let context_result = input_lifetime.is_context_result(&value);
                            // A turn the CLI began for taken-over work before this reply's
                            // message never ends the reply, nor one it ends with another chat's
                            // message still to take, which begins its next.
                            turn_ended = input_lifetime.ended(&value) && prompt_replayed && handed.is_none();
                            // A zero-turn acknowledgement of injected history is not a reply, nor
                            // is the empty turn of a notice before the CLI takes the message.
                            if context_result || (!prompt_replayed && !took_over && crate::providers::visualize::empty_result(&value)) { continue; }
                            let result = value["type"] == "result" && value["parent_tool_use_id"].is_null();
                            if result {
                                if let Some(began) = crate::protocol::follow_cost(&mut process.cost_total, &value) { decoder.cost_baseline = Some(began); }
                            }
                            if interrupting {
                                // Stop ends the reply at the interrupted turn's result, even with
                                // background work left. An idle CLI only acknowledges the requests.
                                let idle = !input_lifetime.awaited.turn_active();
                                let mut over = result;
                                if let Some(id) = value["response"]["request_id"].as_str().filter(|_| value["type"] == "control_response") {
                                    if stopping.remove(id) && id.starts_with("studio-stop-") && value["response"]["subtype"] != "success" { process.healthy = false; }
                                    over |= stopping.is_empty() && idle;
                                }
                                stopped |= over;
                                cut |= over && (!result || value["is_error"] == true);
                                // A finished task's report still queued begins another turn at once,
                                // which Stop ends as well, unless the CLI says that it rests.
                                turn_ended = stopped && idle && !input_lifetime.awaited.unread();
                            } else if result && !turn_ended && handed.is_none() && (prompt_replayed || took_over) && !input_lifetime.awaited.folded() && !input_lifetime.expects_follow_up() {
                                // A report already there, which the CLI starts its next turn with,
                                // is nothing to wait for.
                                if let Some(channel) = channel { let _ = channel.send(RunEvent::Activity { text: "Waiting for background work to finish".into() }); }
                                // The CLI is idle until the work reports: the next message may
                                // take over this reply from here.
                                if persistent && !request.compact && prompt_replayed {
                                    stretches += 1;
                                    waiting = Some(stretches);
                                    if let Some(channel) = channel { let _ = channel.send(RunEvent::BackgroundWait { wait: waiting }); }
                                }
                            }
                            let expecting = !interrupting && input_lifetime.expects_follow_up();
                            if expecting && !awaiting_follow_up { follow_up_deadline.as_mut().reset(tokio::time::Instant::now() + FOLLOW_UP_GRACE); }
                            awaiting_follow_up = expecting;
                        }
                    }
                    let events = if routed { vec![] } else { decoder.decode(&request.agent.provider, &line) };
                    if let Some(channel) = channel { channel.takes(&mut decoder); }
                    if let Some(pc) = questions.as_ref().and_then(|q| q.pc.as_ref()) {
                        for sent in decoder.take_letters() { pc.find_addressee(&process.exe, sent, &found); }
                    }
                    for event in events {
                        if let (Some(watch), RunEvent::Tool { tool }) = (&process.background, &event) { watch.tool(&request.run_id, tool); }
                        if matches!(event, RunEvent::Plan { .. }) { process.plans = decoder.plans(); }
                        if let Some(channel) = channel { if channel.send(event).is_err() { cancel.cancel(); } }
                    }
                }
                None => {
                    process.healthy = false;
                    let success = process.child.wait().await.map_err(|_| "Could not collect the provider process result")?.success();
                    if !success || decoder.failure.is_some() {
                        if let Some(limit) = decoder.usage_limit { break Err(limit.text); }
                        let diagnostic = format!("{} {}", diagnostics, decoder.failure.unwrap_or_default()).to_lowercase();
                        break Err(provider_error(&diagnostic).into());
                    }
                    if request.agent.provider == "gemini" && !decoder.completed { break Err("Antigravity ended before confirming the response. Try again.".into()); }
                    if claude_visualizer && stdin_open { break Err("Claude exited before confirming the final reply. Partial output has been kept.".into()); }
                    if decoder.text.trim().is_empty() && !visualizer.has_visuals() && !sender.has_files() && !published.has_artifacts() && !screen_tools.has_screens() { break Err("The CLI exited without a text response. Check Connections or try another model.".into()); }
                    break Ok(("complete".to_string(), decoder.text));
                }
            },
            // Its agent hears of its sub-agents what no call of its brings it (`background_work::notes`): after the
            // output branch, by which it is known whether it is in one. What is due before this reply's message is
            // there goes with that (`goes_on`), and so does what a stopped one had yet to hear.
            Some(line) = async { watch.as_ref()?.note(decoder.calls()) }, if persistent && prompt_sent && !interrupting => {
                if process.stdin.write_all(format!("{line}\n").as_bytes()).await.is_err() {
                    process.healthy = false;
                    break Err(send_failed.into());
                }
            },
            // After the output branch, so a turn the CLI already reported refuses the request.
            Some(next) = async { match take_over_rx { Some(rx) => rx.recv().await, None => std::future::pending().await } }, if !interrupting => {
                let refusal = if waiting != Some(next.wait) || !steering.is_empty() {
                    Some(take_over::BUSY)
                } else if next.fingerprint != process.fingerprint {
                    Some(take_over::CHANGED)
                } else {
                    None
                };
                if let Some(reason) = refusal {
                    let _ = next.reply.send(Err(reason.into()));
                    continue;
                }
                if next.reply.is_closed() {
                    continue;
                }
                // The CLI is idle, so the next message starts a turn at once. This reply ends
                // here and hands over its process and the work it still waits for.
                if let Some(q) = &mut questions {
                    q.close();
                    q.elicitation.close();
                    q.steering.ready(false);
                    if let Some(pc) = &mut q.pc {
                        for answer in pc.let_go() {
                            let _ = process.stdin.write_all(format!("{answer}\n").as_bytes()).await;
                        }
                    }
                }
                process.carried = Some(input_lifetime.carry());
                if let Some(watch) = &process.background {
                    let printing = channel.and_then(EventSink::printing);
                    if let Some(printing) = &printing { printing.goes_on(); }
                    watch.adopt(&request.run_id, decoder.hand_over(), channel.and_then(EventSink::recorder), printing);
                }
                process.hand_off = Some(next.reply);
                break Ok(("complete".into(), decoder.text));
            }
            // Another chat wrote to this one while it only waits: it reads that now. After the
            // output branch too, so a turn the CLI already began takes it with its next call.
            _ = async { match mail.as_mut() { Some(mail) => mail.arrives(false).await, None => std::future::pending().await } }, if only_waits && !interrupting => {
                let Some(messages) = mail.as_ref().and_then(|mail| mail.read()) else { continue };
                if waiting.take().is_none() {
                    questions.as_ref().unwrap().workflow.end_waits(crate::providers::workflow_calls::Writer::Chat, Some(&messages));
                    continue;
                }
                // The idle CLI begins a turn with it, after which the reply waits on.
                if let Some(channel) = channel { let _ = channel.send(RunEvent::BackgroundWait { wait: None }); }
                let id = uuid::Uuid::new_v4().to_string();
                let text = format!("{messages}\n\n{}", crate::reservations::tools::WHILE_WAITING);
                let payload = serde_json::json!({"type":"user","uuid":id,"message":{"role":"user","content":[{"type":"text","text":text}]}});
                if process.stdin.write_all(format!("{payload}\n").as_bytes()).await.is_err() {
                    process.healthy = false;
                    break Err(send_failed.into());
                }
                handed = Some(id);
            }
        }
        // The CLI counted the compacted context, or refused to: the /compact reply ends now.
        if measure_asked && !measure_over && !decoder.measuring() {
            measure_over = true;
            turn_ended = true;
        }
        if turn_ended {
            if let Some(q) = &mut questions {
                q.close();
                q.elicitation.close();
                q.steering.ready(false);
                // A sub-agent left at work in the background may have a call held.
                if let Some(pc) = &mut q.pc {
                    for answer in pc.let_go() {
                        let _ = process
                            .stdin
                            .write_all(format!("{answer}\n").as_bytes())
                            .await;
                    }
                }
            }
            if !steering.is_empty() || handed.is_some() {
                // A late input can become Claude's next turn. Stop the owned process
                // before parking to avoid an unobserved follow-up and uncertain billing.
                process.healthy = false;
                process.kill().await;
            }
            if persistent {
                if interrupting {
                    // An interrupted turn reports an execution error; the CLI stays usable.
                    break Ok((
                        if decoder.failure.is_some() || cut {
                            "cancelled"
                        } else {
                            "complete"
                        }
                        .to_string(),
                        decoder.text,
                    ));
                }
                if let Some(failure) = decoder.failure.take() {
                    // The provider's own line names the limit that stopped the reply and its reset.
                    // The CLI refused only that request and waits for the next message.
                    if let Some(limit) = decoder.usage_limit.take() {
                        process.limited = true;
                        break Err(limit.text);
                    }
                    process.healthy = false;
                    break Err(provider_error(&format!("{diagnostics} {failure}")).into());
                }
                if request.compact {
                    if !decoder.compactions.completed() {
                        process.healthy = false;
                        break Err("Claude ended without confirming compaction. The conversation was preserved.".into());
                    }
                    // No request follows the compaction in its own reply, so the reply asks the
                    // CLI what the compacted context holds, the reading it leaves.
                    if !measure_asked {
                        measure_asked = true;
                        let question = decoder.measure_compacted(process.turns + 1);
                        let asked = match question {
                            Some(question) => process
                                .stdin
                                .write_all(format!("{question}\n").as_bytes())
                                .await
                                .is_ok(),
                            None => false,
                        };
                        if asked {
                            measure_deadline
                                .as_mut()
                                .reset(tokio::time::Instant::now() + MEASURE_GRACE);
                            continue;
                        }
                        measure_over = true;
                    }
                    // Another line ended a turn meanwhile: the count is still due.
                    if !measure_over {
                        continue;
                    }
                    if let Some(channel) = channel {
                        let _ = channel.send(RunEvent::Text {
                            text: "Context compacted.".into(),
                        });
                    }
                    break Ok(("complete".into(), "Context compacted.".into()));
                }
                // Another session's message may need no words back, only its calls, such as a
                // message of its own in return.
                if decoder.text.trim().is_empty()
                    && !visualizer.has_visuals()
                    && !sender.has_files()
                    && !published.has_artifacts()
                    && !adopted
                {
                    process.healthy = false;
                    break Err("The CLI finished without a text response. Check Connections or try another model.".into());
                }
                break Ok(("complete".to_string(), decoder.text));
            }
            // Chats without a conversation identity still end with their process.
            stdin_open = false;
            let _ = process.stdin.shutdown().await;
        }
    }
}
fn provider_error(diagnostic: &str) -> &'static str {
    let diagnostic = diagnostic.to_lowercase();
    if diagnostic.contains("structured")
        || diagnostic.contains("json-schema")
        || diagnostic.contains("json schema")
    {
        return "The provider could not return the requested structured JSON output. Check the schema, retry, or disable structured output.";
    }
    if diagnostic.contains("no conversation found") || diagnostic.contains("session not found") {
        "Claude could not resume this conversation's native session. Its saved history was preserved. Check the selected CLI profile, or start a new conversation; no message was replayed."
    } else if diagnostic.contains("another claude code process is refreshing") {
        // Several of the account's CLIs renewed an expired login at once, as when the app
        // starts after a night: the login itself is fine, so the account stays signed in.
        "Another Claude Code process was renewing this account's login. Try again in a moment."
    } else if diagnostic.contains("prompt is too long") {
        "The conversation is too long for the model's context. Try again, or compact it first."
    } else if diagnostic.contains("selected folder is unavailable") {
        "The selected folder is unavailable. Choose an existing folder before sending."
    } else if diagnostic.contains("unsupported_client")
        || diagnostic.contains("client is no longer supported")
    {
        "Google retired Gemini CLI access for individual subscriptions. Install Antigravity CLI (agy) in Connections; repeating Gemini CLI sign-in will not fix this."
    } else if diagnostic.contains("quota")
        || diagnostic.contains("rate limit")
        || diagnostic.contains("usage limit")
        || diagnostic.contains("resource_exhausted")
    {
        "The provider's usage limit was reached. Try another agent or wait for your limit to reset."
    } else if diagnostic.contains("model")
        && (diagnostic.contains("not found")
            || diagnostic.contains("not supported")
            || diagnostic.contains("invalid")
            || diagnostic.contains("unknown"))
    {
        "That model is not available to this CLI account. Choose another model from the chat header."
    } else if diagnostic.contains("ineligible")
        || diagnostic.contains("not eligible")
        || diagnostic.contains("access denied")
    {
        "The provider rejected this account's access. Check your account's eligibility with the provider; repeating sign-in may not resolve it."
    } else if diagnostic.contains("auth")
        || diagnostic.contains("login")
        || diagnostic.contains("sign in")
        || diagnostic.contains("credentials")
    {
        "Your CLI login needs attention. Open Connections, sign in, and try again."
    } else {
        "The provider CLI could not complete the request. Check its login, model access, and connection, then try again."
    }
}
#[cfg(test)]
#[path = "runner_claude_tests.rs"]
mod claude_tests;

#[cfg(test)]
#[path = "elicitation_native_tests.rs"]
mod elicitation_native_tests;

#[cfg(test)]
#[path = "claude_native_tests.rs"]
mod claude_native_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// The interface that asks for the tests' replies, as the desktop window does.
    const WINDOW: u64 = 1;

    #[test]
    fn a_message_a_reply_read_is_recorded_with_when_it_came() {
        let seen = Arc::new(Mutex::new(vec![]));
        let told = seen.clone();
        let mut output = EventSink::new(move |event| {
            told.lock()
                .unwrap()
                .push(serde_json::to_value(event).unwrap());
            Ok(())
        });
        let read = || {
            let from = "the chat \"Chunk benchmark\" (id 3f2a91c0)";
            ToolActivity::received_message("studio-message:ui:1", from, "It is done.", false)
        };
        // A reply that keeps no time has none to tell.
        output.heard(read());
        let mut ledger = crate::protocol::time_spent::Ledger::new("run");
        ledger.begin(std::time::Instant::now() - std::time::Duration::from_secs(90));
        output.time = Some(Arc::new(Mutex::new(ledger)));
        output.heard(read());
        let seen = seen.lock().unwrap();
        let [untimed, timed] = [0, 1].map(|at| &seen[at]["tool"]);
        assert_eq!(untimed["operation"], "receivedMessage");
        assert_eq!(untimed.get("startMs"), None);
        let at = timed["startMs"].as_u64().expect("When it came");
        assert!((90_000..120_000).contains(&at), "{at}");
        // It took none of the reply's time.
        assert_eq!(timed.get("elapsedMs"), None);
    }

    #[tokio::test]
    async fn conversations_run_side_by_side_but_each_admits_one_reply() {
        let runs = Runs::default();
        let other_app = Runs::default();
        let current = CancellationToken::new();
        let unrelated = CancellationToken::new();
        runs.begin(WINDOW, "current", Some("a"), current.clone(), None)
            .await
            .unwrap();
        other_app
            .begin(WINDOW, "other", Some("a"), unrelated.clone(), None)
            .await
            .unwrap();
        assert!(runs
            .begin(WINDOW, "next", Some("a"), CancellationToken::new(), None)
            .await
            .unwrap_err()
            .contains("already responding"));
        let beside = CancellationToken::new();
        runs.begin(WINDOW, "beside", Some("b"), beside.clone(), None)
            .await
            .unwrap();
        runs.begin(WINDOW, "unscoped", None, CancellationToken::new(), None)
            .await
            .unwrap();
        assert!(!current.is_cancelled() && !beside.is_cancelled());
        runs.reloaded(WINDOW);
        assert!(
            !current.is_cancelled() && !beside.is_cancelled() && !unrelated.is_cancelled(),
            "a reload stops no reply"
        );
        assert!(runs.0.lock().unwrap().contains_key("current"));
    }

    #[tokio::test]
    async fn a_message_that_continues_a_reply_runs_beside_only_that_running_reply() {
        let runs = Runs::default();
        let waiting = CancellationToken::new();
        runs.begin(WINDOW, "waiting", Some("a"), waiting.clone(), None)
            .await
            .unwrap();
        let refused = |result: Result<(), String>| result.unwrap_err() == take_over::ENDED;
        // A reply that is not the conversation's running one cannot be continued.
        assert!(refused(
            runs.begin(
                WINDOW,
                "stray",
                Some("a"),
                CancellationToken::new(),
                Some("other")
            )
            .await
        ));
        assert!(refused(
            runs.begin(
                WINDOW,
                "elsewhere",
                Some("b"),
                CancellationToken::new(),
                Some("waiting")
            )
            .await
        ));
        runs.begin(
            WINDOW,
            "next",
            Some("a"),
            CancellationToken::new(),
            Some("waiting"),
        )
        .await
        .unwrap();
        // Only one message continues it, and nothing else starts meanwhile.
        assert!(refused(
            runs.begin(
                WINDOW,
                "again",
                Some("a"),
                CancellationToken::new(),
                Some("waiting")
            )
            .await
        ));
        assert!(runs
            .begin(WINDOW, "plain", Some("a"), CancellationToken::new(), None)
            .await
            .unwrap_err()
            .contains("already responding"));
        runs.0.lock().unwrap().remove("next");
        // A stopping reply no longer waits for anything.
        waiting.cancel();
        assert!(refused(
            runs.begin(
                WINDOW,
                "late",
                Some("a"),
                CancellationToken::new(),
                Some("waiting")
            )
            .await
        ));
    }

    #[tokio::test]
    async fn a_turn_the_cli_begins_runs_beside_a_reply_that_is_over() {
        let (runs, token) = (Runs::default(), CancellationToken::new);
        runs.begin(WINDOW, "last", Some("a"), token(), None)
            .await
            .unwrap();
        assert!(runs.adopt("turn", "a", token()).is_none(), "one works on");
        runs.over("last");
        let beside = runs.adopt("turn", "a", token()).unwrap();
        // One at a time, whatever else the conversation has.
        assert!(runs.adopt("another", "a", token()).is_none());
        let busy = Err(BUSY.into());
        assert_eq!(runs.reserve("message", "a", token()), busy);
        let next = runs.begin(WINDOW, "next", Some("a"), token(), None);
        assert_eq!(next.await, busy);
        assert!(runs.adopt("elsewhere", "b", token()).unwrap().is_empty());
        // The chat takes each in once those before it are saved, however soon they are over.
        runs.over("turn");
        let third = runs.adopt("third", "a", token()).unwrap();
        let left = |of: &[CancellationToken]| of.iter().filter(|run| !run.is_cancelled()).count();
        assert_eq!((left(&beside), left(&third)), (1, 2));
        runs.forget("last");
        assert_eq!((left(&beside), left(&third)), (0, 1));
        runs.forget("turn");
        assert_eq!(left(&third), 0);
    }

    #[tokio::test]
    async fn a_reply_that_is_over_reads_its_account_s_usage_until_a_turn_follows_or_it_is_stopped()
    {
        let (runs, token) = (Runs::default(), CancellationToken::new);
        for (chat, stop) in [("followed", token()), ("stopped", token())] {
            runs.begin(WINDOW, chat, Some(chat), stop.clone(), None)
                .await
                .unwrap();
            runs.over(chat);
            let reads = runs.reads(chat).unwrap();
            assert!(!reads.is_cancelled());
            match chat {
                "followed" => drop(runs.adopt("turn", chat, token()).unwrap()),
                _ => stop.cancel(),
            }
            assert!(reads.is_cancelled());
            // That is no Stop: whoever sends a message now is told that the chat replies.
            assert_eq!(stop.is_cancelled(), chat == "stopped");
        }
    }

    #[tokio::test]
    async fn a_reply_keeps_its_conversation_across_a_reload() {
        let runs = Runs::default();
        let old = CancellationToken::new();
        runs.begin(WINDOW, "old", Some("a"), old.clone(), None)
            .await
            .unwrap();
        runs.reloaded(WINDOW);
        // The reloaded window follows the running reply rather than starting another.
        assert!(runs
            .begin(WINDOW, "new", Some("a"), CancellationToken::new(), None)
            .await
            .unwrap_err()
            .contains("already responding"));
        runs.begin(
            WINDOW,
            "elsewhere",
            Some("b"),
            CancellationToken::new(),
            None,
        )
        .await
        .unwrap();
        assert!(!old.is_cancelled());
    }

    #[tokio::test]
    async fn replacement_waits_for_a_stopped_reply_to_end() {
        let runs = Runs::default();
        let old = CancellationToken::new();
        runs.begin(WINDOW, "old", Some("a"), old.clone(), None)
            .await
            .unwrap();
        old.cancel();
        let replacement = CancellationToken::new();
        let next = runs.begin(WINDOW, "new", Some("a"), replacement.clone(), None);
        tokio::pin!(next);
        assert!(tokio::time::timeout(Duration::from_millis(75), &mut next)
            .await
            .is_err());
        assert!(!runs.0.lock().unwrap().contains_key("new"));
        // Another conversation does not wait for this one's process to exit.
        runs.begin(
            WINDOW,
            "elsewhere",
            Some("b"),
            CancellationToken::new(),
            None,
        )
        .await
        .unwrap();
        runs.0.lock().unwrap().remove("old");
        next.await.unwrap();
        assert!(runs.0.lock().unwrap().contains_key("new"));
        assert!(!replacement.is_cancelled());
    }

    #[tokio::test]
    async fn a_reload_refuses_a_request_waiting_in_the_previous_document() {
        let runs = Runs::default();
        let old = CancellationToken::new();
        runs.begin(WINDOW, "old", Some("a"), old.clone(), None)
            .await
            .unwrap();
        old.cancel();
        let next = runs.begin(WINDOW, "stale", Some("a"), CancellationToken::new(), None);
        tokio::pin!(next);
        assert!(tokio::time::timeout(Duration::from_millis(75), &mut next)
            .await
            .is_err());
        runs.reloaded(WINDOW);
        runs.0.lock().unwrap().remove("old");
        assert!(next.await.unwrap_err().contains("app reloaded"));
        assert!(runs.0.lock().unwrap().is_empty());
        runs.begin(WINDOW, "current", Some("a"), CancellationToken::new(), None)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_reload_of_one_interface_refuses_nothing_another_asked_for() {
        const OTHER: u64 = 2;
        let runs = Runs::default();
        let old = CancellationToken::new();
        runs.begin(WINDOW, "old", Some("a"), old.clone(), None)
            .await
            .unwrap();
        old.cancel();
        let next = runs.begin(OTHER, "next", Some("a"), CancellationToken::new(), None);
        tokio::pin!(next);
        assert!(tokio::time::timeout(Duration::from_millis(75), &mut next)
            .await
            .is_err());
        runs.reloaded(WINDOW);
        runs.0.lock().unwrap().remove("old");
        next.await.unwrap();
        assert!(runs.0.lock().unwrap().contains_key("next"));
    }

    #[tokio::test]
    async fn a_reload_refuses_nothing_the_app_or_another_device_began() {
        let runs = Runs::default();
        let old = CancellationToken::new();
        runs.begin(WINDOW, "old", Some("a"), old.clone(), None)
            .await
            .unwrap();
        old.cancel();
        let next = runs.begin_unfollowed("next", Some("a"), CancellationToken::new(), None);
        tokio::pin!(next);
        assert!(tokio::time::timeout(Duration::from_millis(75), &mut next)
            .await
            .is_err());
        runs.reloaded(WINDOW);
        runs.0.lock().unwrap().remove("old");
        next.await.unwrap();
        assert!(runs.0.lock().unwrap().contains_key("next"));
    }

    #[tokio::test]
    async fn a_reply_asked_for_before_a_reload_never_runs_unfollowed() {
        let runs = Runs::default();
        let window: crate::reply_feed::Window = Arc::new(|_| Ok(()));
        let document = runs.document(WINDOW);
        runs.begin(WINDOW, "late", Some("a"), CancellationToken::new(), None)
            .await
            .unwrap();
        runs.reloaded(WINDOW);
        let refused = runs.open_feed(
            WINDOW,
            document,
            "late",
            Some("a".into()),
            false,
            window.clone(),
        );
        assert_eq!(refused.err().as_deref(), Some(RELOADED));
        assert!(runs.0.lock().unwrap().is_empty());
        assert!(runs.2.live().is_empty());
        // A request of the current document joins the replies a reload would list.
        let document = runs.document(WINDOW);
        runs.begin(WINDOW, "current", Some("a"), CancellationToken::new(), None)
            .await
            .unwrap();
        runs.open_feed(WINDOW, document, "current", Some("a".into()), false, window)
            .unwrap();
        runs.reloaded(WINDOW);
        assert_eq!(runs.2.live().len(), 1);
    }

    #[test]
    fn retired_clients_and_quota_do_not_restart_authentication() {
        let error = provider_error("Authentication succeeded. Failed to sign in: This client is no longer supported for Gemini Code Assist for individuals.");
        assert!(error.contains("Antigravity"));
        assert!(!error.contains("login needs attention"));
        assert!(provider_error("auth error: RESOURCE_EXHAUSTED").contains("usage limit"));
        assert!(provider_error("Authentication required").contains("login needs attention"));
        assert!(
            provider_error("bash: cd: permission denied\nSelected folder is unavailable")
                .contains("Choose an existing folder")
        );
        // Claude Code's own lines when another of its processes held the renewal, and when it
        // refused a conversation too long for the model: neither is a signed-out account.
        let renewing = provider_error(" success Failed to refresh OAuth token: another Claude Code process is refreshing it or exited mid-refresh. This is usually transient; retry in a minute, and if it persists close other Claude Code processes or sign in again");
        assert!(renewing.contains("Try again in a moment"));
        assert!(!renewing.contains("login needs attention"));
        assert!(provider_error(" success Prompt is too long").contains("compact it first"));
    }
}
