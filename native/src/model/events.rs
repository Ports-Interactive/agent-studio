//! What a running reply reports, applied to its message as it arrives: `applyRunEvent` in
//! src/lib/activity.ts, whose rules the core follows for the copy it saves
//! (src-tauri/core/src/reply_record/apply.rs). The tests set the two beside each other.
use super::{message::*, read::json};
use gpui_kit::SharedString;
use serde::Deserialize;
use serde_json::value::RawValue;
use std::{collections::HashMap, sync::Arc};

/// Several of a reply's events.
#[derive(Clone, Debug, Default)]
pub struct Delivery {
    pub events: Vec<Event>,
}

impl Delivery {
    /// A message of the core's feed (reply_feed.rs). An event it cannot read is left out.
    pub fn read(raw: &RawValue) -> Self {
        #[derive(Deserialize)]
        struct Sent {
            #[serde(default)]
            events: Vec<Box<RawValue>>,
        }
        let Some(sent) = json::<Sent>(raw.get()) else {
            return Self::default();
        };
        let events = sent.events.iter().filter_map(|event| Event::read(event));
        Self {
            events: events.collect(),
        }
    }
}

/// Something a reply reported.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Its answer so far, which replaces the one before. None starts it again.
    Text(SharedString),
    Note(SharedString),
    Comment {
        id: SharedString,
        revision: u64,
        text: SharedString,
        /// When it was sent the user as a message, where it was.
        interim: Option<SharedString>,
    },
    Tool(Box<Tool>),
    Reasoning(Reasoning),
    Usage(Box<Usage>),
    AccountUsage(Box<AccountUsage>),
    Error(Option<SharedString>),
    Plan(Box<Plan>),
    ProposedPlan(ProposedPlan),
    FileChanges(Arc<FileChanges>),
    Visualization(Visualization),
    Artifact(ArtifactRecord),
    PublishedArtifact {
        artifact: PublishedArtifact,
        /// The reply made, changed or opened it, so a window that follows the reply shows it.
        open: bool,
        /// A page already shown follows the change without loading again.
        live: bool,
    },
    SentFiles(Box<SentFiles>),
    Screen(ScreenCard),
    Question {
        question: Box<Question>,
        /// The call whose draft it replaces.
        draft: Option<SharedString>,
    },
    QuestionDraft(QuestionDraft),
    Elicitation(Elicitation),
    Steering {
        steering: Steering,
        at: Option<SharedString>,
        images: Vec<Image>,
        about: Option<About>,
    },
    Compaction(Compaction),
    Workflow(Box<WorkflowProgress>),
    NativeWorkflows(Box<NativeWorkflows>),
    /// The idle stretch a Claude reply waits in, or none once a turn started.
    BackgroundWait(Option<u64>),
    /// The reply took over the process of the one it follows, and joins its chat.
    TakeOver,
    UsageLimit(UsageLimit),
    TimeSpent(Box<TimeSpent>),
    Memory(Box<MemoryUse>),
    Rerouted(Rerouted),
    Goal(Goal),
    /// The skills its agent can use changed.
    SkillsChanged,
}

impl Event {
    pub fn read(raw: &RawValue) -> Option<Self> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Read<'a> {
            kind: &'a str,
            #[serde(default)]
            id: Option<SharedString>,
            #[serde(default)]
            revision: Option<u64>,
            #[serde(default)]
            text: Option<SharedString>,
            #[serde(default)]
            interim: Option<SharedString>,
            #[serde(default)]
            wait: Option<u64>,
            #[serde(default)]
            at: Option<SharedString>,
            #[serde(default)]
            open: Option<bool>,
            #[serde(default)]
            live: Option<bool>,
            #[serde(default)]
            draft: Option<SharedString>,
            #[serde(borrow, default)]
            images: Option<&'a RawValue>,
            #[serde(borrow, default)]
            tool: Option<&'a RawValue>,
            #[serde(borrow, default)]
            account_usage: Option<&'a RawValue>,
            #[serde(borrow, default)]
            plan: Option<&'a RawValue>,
            #[serde(borrow, default)]
            proposed_plan: Option<&'a RawValue>,
            #[serde(borrow, default)]
            file_changes: Option<&'a RawValue>,
            #[serde(borrow, default)]
            visualization: Option<&'a RawValue>,
            #[serde(borrow, default)]
            artifact: Option<&'a RawValue>,
            #[serde(borrow, default)]
            published_artifact: Option<&'a RawValue>,
            #[serde(borrow, default)]
            sent_files: Option<&'a RawValue>,
            #[serde(borrow, default)]
            screen: Option<&'a RawValue>,
            #[serde(borrow, default)]
            question: Option<&'a RawValue>,
            #[serde(borrow, default)]
            question_draft: Option<&'a RawValue>,
            #[serde(borrow, default)]
            elicitation: Option<&'a RawValue>,
            #[serde(borrow, default)]
            steering: Option<&'a RawValue>,
            #[serde(borrow, default)]
            about: Option<&'a RawValue>,
            #[serde(borrow, default)]
            compaction: Option<&'a RawValue>,
            #[serde(borrow, default)]
            workflow: Option<&'a RawValue>,
            #[serde(borrow, default)]
            native_workflows: Option<&'a RawValue>,
            #[serde(borrow, default)]
            usage_limit: Option<&'a RawValue>,
            #[serde(borrow, default)]
            time_spent: Option<&'a RawValue>,
            #[serde(borrow, default)]
            memory: Option<&'a RawValue>,
            #[serde(borrow, default)]
            rerouted: Option<&'a RawValue>,
            #[serde(borrow, default)]
            goal: Option<&'a RawValue>,
        }
        fn part<T: serde::de::DeserializeOwned>(raw: Option<&RawValue>) -> Option<T> {
            json(raw?.get())
        }
        let read: Read = serde_json::from_str(raw.get()).ok()?;
        let some = |text: Option<SharedString>| text.filter(|text| !text.is_empty());
        Some(match read.kind {
            "text" => Self::Text(read.text.unwrap_or_default()),
            "activity" => Self::Note(read.text.unwrap_or_default()),
            "progress" => Self::Comment {
                id: read.id?,
                revision: read.revision?,
                text: read.text?,
                interim: read.interim,
            },
            "tool" => Self::Tool(part(read.tool)?),
            "reasoning" => Self::Reasoning(json(raw.get())?),
            "usage" => Self::Usage(json(raw.get())?),
            "accountusage" => Self::AccountUsage(part(read.account_usage)?),
            "error" => Self::Error(read.text),
            "plan" => Self::Plan(part(read.plan)?),
            "proposedplan" => Self::ProposedPlan(part(read.proposed_plan)?),
            "filechanges" => Self::FileChanges(part(read.file_changes)?),
            "visualization" => Self::Visualization(part(read.visualization)?),
            "artifact" => Self::Artifact(part(read.artifact)?),
            "publishedartifact" => Self::PublishedArtifact {
                artifact: part(read.published_artifact)?,
                open: read.open == Some(true),
                live: read.live == Some(true),
            },
            "sentfiles" => Self::SentFiles(part(read.sent_files)?),
            "screen" => Self::Screen(part(read.screen)?),
            "question" => Self::Question {
                question: part(read.question)?,
                draft: some(read.draft),
            },
            "questiondraft" => Self::QuestionDraft(part(read.question_draft)?),
            "elicitation" => Self::Elicitation(part(read.elicitation)?),
            "steering" => Self::Steering {
                steering: part(read.steering)?,
                at: some(read.at),
                images: part(read.images).unwrap_or_default(),
                about: part(read.about),
            },
            "compaction" => Self::Compaction(part(read.compaction)?),
            "workflow" => Self::Workflow(part(read.workflow)?),
            "nativeworkflow" => Self::NativeWorkflows(part(read.native_workflows)?),
            "backgroundwait" => Self::BackgroundWait(read.wait.filter(|wait| *wait > 0)),
            "takeover" => Self::TakeOver,
            "usagelimit" => Self::UsageLimit(part(read.usage_limit)?),
            "timespent" => Self::TimeSpent(part(read.time_spent)?),
            "memory" => Self::Memory(part(read.memory)?),
            "rerouted" => Self::Rerouted(part(read.rerouted)?),
            "goal" => Self::Goal(part(read.goal)?),
            "skillschanged" => Self::SkillsChanged,
            _ => return None,
        })
    }
}

/// What a block is found by: reasoning, a call or a comment by its id, a note by its text.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Key {
    Answer,
    Reasoning(SharedString),
    Tool(SharedString),
    Comment(SharedString),
    Note(SharedString),
}

impl Key {
    fn of(block: &Block) -> Self {
        match block {
            Block::Markdown { .. } => Self::Answer,
            Block::Reasoning(reasoning) => Self::Reasoning(reasoning.id.clone()),
            Block::Activity(activity) => match (&activity.tool, &activity.progress) {
                (Some(tool), _) => Self::Tool(tool.id.clone()),
                (_, Some(progress)) => Self::Comment(progress.id.clone()),
                _ => Self::Note(activity.text.clone()),
            },
        }
    }
}

/// Where each block of a running reply's message sits, so that an event of a reply with thousands
/// of calls finds its own at once. Blocks are only added at the end or changed in their place.
#[derive(Debug, Default)]
pub struct Places {
    keys: HashMap<Key, usize>,
    indexed: usize,
}

impl Places {
    fn find(&mut self, blocks: &[Block], key: &Key) -> Option<usize> {
        if self.indexed > blocks.len() {
            *self = Self::default();
        }
        for (at, block) in blocks.iter().enumerate().skip(self.indexed) {
            self.keys.entry(Key::of(block)).or_insert(at);
        }
        self.indexed = blocks.len();
        self.keys.get(key).copied()
    }
}

/// What an event did to its message, for what is drawn of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applied {
    Nothing,
    /// Only how long a running call has run moved on, or where the reply's time went.
    Clock,
    Changed,
}

/// The later of two records, the one held when both are the same (`latestUsageLimit`).
fn latest<T>(held: &mut Option<T>, incoming: T, revision: impl Fn(&T) -> u64) -> Applied {
    if held
        .as_ref()
        .is_some_and(|held| revision(&incoming) <= revision(held))
    {
        return Applied::Nothing;
    }
    *held = Some(incoming);
    Applied::Changed
}

/// Each of a list's items once, by its id, at its latest revision, in the order they came.
fn merge<T>(
    items: &mut Vec<T>,
    incoming: T,
    id: impl Fn(&T) -> &SharedString,
    revision: impl Fn(&T) -> u64,
) -> Applied {
    match items.iter().position(|item| id(item) == id(&incoming)) {
        Some(at) if revision(&items[at]) >= revision(&incoming) => Applied::Nothing,
        Some(at) => {
            items[at] = incoming;
            Applied::Changed
        }
        None => {
            items.push(incoming);
            Applied::Changed
        }
    }
}

/// What a call says of the rests of the reply's own agent: one that began, or that ended
/// (`restOf`).
fn rest_of(tool: &Tool) -> Option<Resting> {
    if !tool.is_rest() || tool.parent_id.as_ref().is_some_and(|id| !id.is_empty()) {
        return None;
    }
    // Rests follow each other, so when each began in its reply orders their beginnings and ends.
    let revision = 2 * tool.start_ms.unwrap_or(0);
    Some(match tool.until {
        Some(until) if tool.status == ActivityStatus::Running => Resting {
            revision,
            until: Some(until),
            up_next: tool.detail.clone().filter(|detail| !detail.is_empty()),
        },
        _ => Resting {
            revision: revision + 1,
            ..Resting::default()
        },
    })
}

/// Whether two records of a running call differ only in how long it has run (`sameButClock`).
fn same_but_clock(before: &Tool, after: &Tool) -> bool {
    let running = |tool: &Tool| tool.status == ActivityStatus::Running;
    // Sub-agent groups and hooks are not timed, and a group's record can be large.
    if !running(before)
        || !running(after)
        || matches!(after.category, Category::Agent | Category::Hook)
    {
        return false;
    }
    let still = |tool: &Tool| {
        let mut tool = tool.clone();
        tool.revision = 0;
        tool.elapsed_ms = None;
        if let Some(progress) = &mut tool.progress {
            progress.at_elapsed_ms = 0;
        }
        tool
    };
    before.elapsed_ms.is_some() == after.elapsed_ms.is_some() && still(before) == still(after)
}

/// Which of a reply's lists keeps a group of files: the kinds an earlier release reads go where it
/// reads them (`filesField`).
fn files_list<'a>(message: &'a mut Message, group: &SentFiles) -> &'a mut Vec<SentFiles> {
    let kinds = |test: fn(FileKind) -> bool| {
        let mut files = group.files.iter();
        files.all(|file| test(file_kind(&file.media_type)))
    };
    if kinds(|kind| matches!(kind, FileKind::Image | FileKind::Model)) {
        &mut message.sent_files
    } else if kinds(|kind| !matches!(kind, FileKind::Audio | FileKind::Unknown)) {
        &mut message.extra_sent_files
    } else {
        &mut message.later_sent_files
    }
}

/// What a shown file is, which decides how it shows (`fileKind` in src/lib/sent-files.ts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Image,
    Model,
    Table,
    Document,
    Video,
    Audio,
    /// A kind a later release added.
    Unknown,
}

/// The kind of a media type (src/lib/tool-output.ts).
pub fn file_kind(media_type: &str) -> FileKind {
    match media_type {
        "image/png" | "image/jpeg" | "image/webp" | "image/gif" => FileKind::Image,
        "model/gltf-binary" | "model/gltf+json" | "model/obj" | "model/stl" | "model/fbx" => {
            FileKind::Model
        }
        "text/csv"
        | "text/tab-separated-values"
        | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
        | "application/vnd.ms-excel.sheet.macroEnabled.12" => FileKind::Table,
        "text/markdown" => FileKind::Document,
        "video/mp4" | "video/webm" | "video/quicktime" => FileKind::Video,
        "audio/mpeg" | "audio/mp4" | "audio/aac" | "audio/wav" | "audio/flac" | "audio/ogg"
        | "audio/webm" => FileKind::Audio,
        _ => FileKind::Unknown,
    }
}

/// Applies an event of a reply to its message, whose blocks `places` finds.
pub fn apply(message: &mut Message, places: &mut Places, event: Event) -> Applied {
    let applied = change(message, places, event);
    if applied != Applied::Nothing {
        message.changed();
    }
    applied
}

fn change(message: &mut Message, places: &mut Places, event: Event) -> Applied {
    use Applied::*;
    let assistant = message.is_reply();
    let own = |run: &SharedString| message.run_id.as_ref() == Some(run);
    match event {
        // The reply that sent it takes its place in the chat as it arrives (replies.rs), and a
        // draft is only shown.
        Event::TakeOver | Event::QuestionDraft(_) | Event::SkillsChanged => Nothing,
        Event::BackgroundWait(wait) if assistant => {
            if message.background_wait == wait {
                return Nothing;
            }
            message.background_wait = wait;
            Changed
        }
        Event::ProposedPlan(plan) if assistant => {
            let held = message
                .proposed_plans
                .iter()
                .find(|held| held.id == plan.id);
            if held.is_some_and(|held| held.complete) {
                return Nothing;
            }
            merge(
                &mut message.proposed_plans,
                plan,
                |plan| &plan.id,
                |plan| plan.revision,
            )
        }
        Event::Elicitation(form) if assistant && own(&form.run_id) => {
            let held = message.elicitations.iter().find(|held| held.id == form.id);
            if held.is_some_and(|held| held.status != "pending") {
                return Nothing;
            }
            merge(
                &mut message.elicitations,
                form,
                |form| &form.id,
                |form| form.revision,
            )
        }
        Event::Compaction(mut compaction) if assistant => {
            let previous = message.compactions.iter().find(|c| c.id == compaction.id);
            // A marker joins the reply's work where it began.
            if previous.is_none() && compaction.after.is_none() {
                compaction.after = Some(message.recorded_work());
            }
            let later = previous.is_none_or(|held| compaction.revision > held.revision);
            // A copy that came through the relay can count fewer before it: the larger place is
            // that of the computer that ran the reply.
            compaction.after = compaction.after.max(previous.and_then(|held| held.after));
            // The context it emptied is unknown until the next reading of it.
            if compaction.status == "complete"
                && later
                && let Some(usage) = &mut message.usage
                && usage.revision.unwrap_or(0) <= compaction.usage_revision.unwrap_or(0)
            {
                usage.context_input = None;
            }
            merge(
                &mut message.compactions,
                compaction,
                |compaction| &compaction.id,
                |compaction| compaction.revision,
            )
        }
        Event::Steering {
            steering,
            at,
            images,
            about,
        } if assistant && own(&steering.run_id) => {
            if message.steering.iter().any(|held| held.id == steering.id) {
                return Nothing;
            }
            // It divides the reply's work where it arrived.
            let place = SteeringPlace {
                id: steering.id.clone(),
                after: message.recorded_work(),
                at,
                images: (!images.is_empty())
                    .then(|| images.iter().map(|image| image.id.clone()).collect()),
                about,
            };
            message.steering.push(steering);
            message.steering.sort_by_key(|steering| steering.sequence);
            if !message
                .steering_places
                .iter()
                .any(|held| held.id == place.id)
            {
                message.steering_places.push(place);
                message.steering_places.sort_by(|a, b| a.id.cmp(&b.id));
            }
            for image in images {
                if !message.images.iter().any(|held| held.id == image.id) {
                    message.images.push(image);
                }
            }
            Changed
        }
        Event::UsageLimit(limit) if assistant => {
            latest(&mut message.usage_limit, limit, |limit| limit.revision)
        }
        Event::Goal(goal) if assistant => latest(&mut message.goal, goal, |goal| goal.revision),
        Event::Rerouted(rerouted) if assistant => {
            message.rerouted = Some(rerouted);
            Changed
        }
        Event::TimeSpent(spent) if assistant && own(&spent.run_id) => {
            match latest(&mut message.time_spent, spent, |spent| spent.revision) {
                Nothing => Nothing,
                _ => {
                    message.time_told = None;
                    Clock
                }
            }
        }
        Event::Memory(memory) if assistant && own(&memory.run_id) => {
            latest(&mut message.memory, memory, |memory| memory.revision)
        }
        Event::Reasoning(reasoning) if assistant && !reasoning.text.is_empty() => {
            let key = Key::Reasoning(reasoning.id.clone());
            match places.find(&message.blocks, &key) {
                None => message.blocks.push(Block::Reasoning(reasoning)),
                Some(at) => match &mut message.blocks[at] {
                    Block::Reasoning(held) if reasoning.revision > held.revision => {
                        *held = reasoning
                    }
                    _ => return Nothing,
                },
            }
            Changed
        }
        Event::AccountUsage(usage) if assistant && own(&usage.run_id) => {
            // Its last reading completes the first (`latestAccountUsage`).
            latest(&mut message.account_usage, usage, |usage| usage.revision)
        }
        Event::FileChanges(changes) if assistant => {
            latest(&mut message.file_changes, changes, |changes| {
                changes.revision
            })
        }
        Event::Question { question, .. } if assistant => merge(
            &mut message.questions,
            *question,
            |question| &question.id,
            |question| question.revision,
        ),
        Event::Visualization(visual) if assistant => merge(
            &mut message.visualizations,
            visual,
            |visual| &visual.id,
            |visual| visual.revision,
        ),
        Event::Artifact(artifact) if assistant => merge(
            &mut message.artifacts,
            artifact,
            |artifact| &artifact.id,
            |artifact| artifact.revision,
        ),
        Event::PublishedArtifact { artifact, .. } if assistant => merge(
            &mut message.published_artifacts,
            artifact,
            |artifact| &artifact.id,
            |artifact| artifact.revision,
        ),
        Event::SentFiles(group) if assistant && own(&group.run_id) => merge(
            files_list(message, &group),
            *group,
            |group| &group.id,
            |group| group.revision,
        ),
        Event::Screen(card) if assistant => merge(
            &mut message.screens,
            card,
            |card| &card.id,
            |card| card.revision,
        ),
        Event::NativeWorkflows(workflows) => {
            latest(&mut message.native_workflows, workflows, |workflows| {
                workflows.revision
            })
        }
        Event::Plan(plan) => latest(&mut message.plan, plan, |plan| plan.revision),
        Event::Workflow(workflow) => latest(&mut message.workflow, workflow, |workflow| {
            workflow.revision
        }),
        Event::Tool(tool) => {
            if assistant
                && message.is_running()
                && let Some(rest) = rest_of(&tool)
                && message
                    .resting
                    .as_ref()
                    .is_none_or(|held| rest.revision >= held.revision)
            {
                message.resting = Some(rest);
            }
            // The images its user showed a sub-agent are the reply's, as those of a steer are.
            let told = tool.agents.iter().flat_map(|agent| &agent.told);
            for image in told.flat_map(|told| &told.images) {
                if !message.images.iter().any(|held| held.id == image.id) {
                    message.images.push(image.clone());
                }
            }
            match places.find(&message.blocks, &Key::Tool(tool.id.clone())) {
                Some(at) => {
                    let Block::Activity(held) = &mut message.blocks[at] else {
                        return Nothing;
                    };
                    let before = held.tool.as_deref();
                    if before.is_some_and(|before| tool.revision <= before.revision) {
                        return Nothing;
                    }
                    let clock = before.is_some_and(|before| same_but_clock(before, &tool));
                    held.text = tool.name.clone();
                    held.tool = Some(tool);
                    if clock { Clock } else { Changed }
                }
                None => {
                    message.blocks.push(Block::Activity(Box::new(Activity {
                        text: tool.name.clone(),
                        order: Some(message.blocks.len() as u64),
                        tool: Some(tool),
                        progress: None,
                    })));
                    Changed
                }
            }
        }
        Event::Comment {
            id,
            revision,
            text,
            interim,
        } => {
            let mut applied = Nothing;
            if let (true, Some(at)) = (assistant, interim) {
                let at = Some(at).filter(|at| !at.is_empty());
                applied = sent(&mut message.interim, Interim { id: id.clone(), at });
            }
            let progress = Progress {
                id: id.clone(),
                revision,
            };
            match places.find(&message.blocks, &Key::Comment(id)) {
                Some(at) => {
                    let Block::Activity(held) = &mut message.blocks[at] else {
                        return applied;
                    };
                    if held
                        .progress
                        .as_ref()
                        .is_some_and(|p| p.revision >= revision)
                    {
                        return applied;
                    }
                    held.text = text;
                    held.progress = Some(progress);
                }
                None => message.blocks.push(Block::Activity(Box::new(Activity {
                    text,
                    order: Some(message.blocks.len() as u64),
                    tool: None,
                    progress: Some(progress),
                }))),
            }
            Changed
        }
        Event::Text(said) => match places.find(&message.blocks, &Key::Answer) {
            Some(at) => {
                let Block::Markdown { text } = &mut message.blocks[at] else {
                    return Nothing;
                };
                if *text == said {
                    return Nothing;
                }
                *text = said;
                Changed
            }
            None if said.is_empty() => Nothing,
            None => {
                message.blocks.push(Block::Markdown { text: said });
                Changed
            }
        },
        Event::Note(text) => {
            let key = Key::Note(text.clone());
            if places.find(&message.blocks, &key).is_some() {
                return Nothing;
            }
            message.blocks.push(Block::Activity(Box::new(Activity {
                text,
                order: Some(message.blocks.len() as u64),
                ..Activity::default()
            })));
            Changed
        }
        Event::Usage(usage) => {
            let held = message.usage.as_ref().and_then(|usage| usage.revision);
            if held.is_some_and(|held| usage.revision.is_none_or(|revision| revision <= held)) {
                return Nothing;
            }
            message.usage = Some(*usage);
            Changed
        }
        Event::Error(text) => {
            if message.error == text {
                return Nothing;
            }
            message.error = text;
            Changed
        }
        // Only a reply records the rest.
        _ => Nothing,
    }
}

/// The messages a reply sent its user while it went on, in the order they were sent
/// (`mergeInterim`).
fn sent(messages: &mut Vec<Interim>, message: Interim) -> Applied {
    match messages.iter_mut().find(|held| held.id == message.id) {
        Some(held) if held.at.is_some() || message.at.is_none() => return Applied::Nothing,
        Some(held) => *held = message,
        None => messages.push(message),
    }
    let at = |message: &Interim| message.at.clone().unwrap_or_default();
    messages.sort_by(|a, b| at(a).cmp(&at(b)).then_with(|| a.id.cmp(&b.id)));
    Applied::Changed
}

/// Ends a reply as the app records its end (`reply_record::apply::end`).
pub fn end(message: &mut Message, end: Result<String, String>, elapsed_ms: f64) {
    match end {
        Ok(status) => {
            message.status = match status.as_str() {
                "running" => Status::Running,
                "error" => Status::Error,
                "cancelled" => Status::Cancelled,
                _ => Status::Complete,
            }
        }
        Err(error) => {
            message.status = Status::Error;
            message.error = Some(error.into());
        }
    }
    let read = message.account_usage.as_ref();
    let read = read.and_then(|usage| usage.run_duration_ms);
    message.duration_ms = Some(read.map_or(elapsed_ms, |ms| ms as f64));
    message.background_wait = None;
    message.resting = None;
    message.changed();
}

/// The drafts of questions a reply shows, after an event of it (`applyQuestionDraft`). Answers
/// whether they changed.
pub fn draft(drafts: &mut Vec<QuestionDraft>, event: &Event) -> bool {
    let next = match event {
        // The recorded question replaces its draft for good.
        Event::Question {
            draft: Some(id), ..
        } => {
            let held = drafts.iter().find(|draft| draft.id == *id);
            QuestionDraft {
                id: id.clone(),
                revision: held.map_or(0, |draft| draft.revision) + 1,
                questions: Vec::new(),
                closed: Some(true),
            }
        }
        Event::QuestionDraft(draft) => draft.clone(),
        _ => return false,
    };
    match drafts.iter_mut().find(|draft| draft.id == next.id) {
        Some(held) if held.closed == Some(true) || held.revision >= next.revision => false,
        Some(held) => {
            *held = next;
            true
        }
        None => {
            drafts.push(next);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_studio_core::reply_record::apply as core;
    use serde_json::{Map, Value, json};

    const RUN: &str = "00000000-0000-4000-8000-000000000001";

    fn raw(value: &Value) -> Box<RawValue> {
        RawValue::from_string(value.to_string()).unwrap()
    }

    fn reply() -> Value {
        json!({
            "id": "00000000-0000-4000-8000-0000000000aa",
            "role": "assistant",
            "status": "running",
            "createdAt": "2026-12-22T10:00:00.000Z",
            "runId": RUN,
            "blocks": [],
        })
    }

    fn tool(id: &str, revision: u64, more: Value) -> Value {
        let mut tool = json!({
            "id": id, "revision": revision, "category": "tool", "name": "Bash",
            "status": "running", "facts": [], "sources": [], "agents": [],
        });
        let more = more.as_object().unwrap().clone();
        tool.as_object_mut().unwrap().extend(more);
        json!({ "kind": "tool", "tool": tool })
    }

    fn uuid(number: u64) -> String {
        format!("00000000-0000-4000-8000-{number:012}")
    }

    /// Every kind of event, several times over and out of order.
    fn events() -> Vec<Value> {
        let steer = |number: u64| {
            json!({ "kind": "steering", "at": "2026-12-22T10:01:00.000Z", "steering": {
                "id": uuid(number), "text": "Look at the tests too", "runId": RUN, "sequence": number,
            } })
        };
        let page = |revision: u64| {
            json!({ "kind": "publishedartifact", "open": true, "publishedArtifact": {
                "id": uuid(70), "revision": revision, "title": "Report",
                "url": format!("https://claude.ai/code/artifact/{}", uuid(70)),
            } })
        };
        let files = |id: &str, media: &str, revision: u64| {
            json!({ "kind": "sentfiles", "sentFiles": {
                "id": id, "revision": revision, "runId": RUN, "toolId": "t9",
                "files": [{ "index": 0, "name": "a", "mediaType": media, "bytes": 12 }],
            } })
        };
        let question = |revision: u64, status: &str| {
            let mut question = json!({
                "id": uuid(50), "revision": revision, "status": status,
                "questions": [{ "id": "q1", "header": "Color", "question": "Which?",
                    "options": [{ "label": "Red", "description": "" }], "multiSelect": false }],
            });
            if status == "answered" {
                question["response"] = json!({ "requestId": uuid(50), "skipped": false,
                    "answers": [{ "id": "q1", "values": ["Red"] }] });
            }
            json!({ "kind": "question", "question": question })
        };
        vec![
            json!({ "kind": "reasoning", "id": "r1", "revision": 1, "text": "Think", "truncated": false }),
            tool("t1", 1, json!({ "command": "npm test", "elapsedMs": 1000 })),
            tool("t1", 2, json!({ "command": "npm test", "elapsedMs": 2000 })),
            json!({ "kind": "usage", "revision": 1, "input": 10, "contextInput": 900, "model": "opus" }),
            json!({ "kind": "progress", "id": "p1", "revision": 1, "text": "Reading" }),
            json!({ "kind": "compaction", "compaction": { "id": "c1", "revision": 1,
                "status": "running", "trigger": "auto" } }),
            json!({ "kind": "reasoning", "id": "r1", "revision": 3, "text": "Think more", "truncated": false }),
            json!({ "kind": "reasoning", "id": "r1", "revision": 2, "text": "Late", "truncated": false }),
            steer(2),
            tool(
                "t1",
                3,
                json!({ "command": "npm test", "status": "complete", "elapsedMs": 2500,
                "output": { "lines": 3, "bytes": 40, "exitCode": 0 } }),
            ),
            tool("t1", 2, json!({ "command": "late" })),
            steer(1),
            steer(2),
            json!({ "kind": "compaction", "compaction": { "id": "c1", "revision": 2,
                "status": "complete", "trigger": "auto", "usageRevision": 4, "preTokens": 5 } }),
            json!({ "kind": "progress", "id": "p1", "revision": 2, "text": "Reading on",
                "interim": "2026-12-22T10:02:00.000Z" }),
            json!({ "kind": "progress", "id": "p0", "revision": 1, "text": "Before",
                "interim": "2026-12-22T10:01:00.000Z" }),
            json!({ "kind": "activity", "text": "A note" }),
            json!({ "kind": "activity", "text": "A note" }),
            json!({ "kind": "plan", "plan": { "revision": 2, "steps": [
                { "id": "1", "title": "Read", "status": "running" }] } }),
            json!({ "kind": "plan", "plan": { "revision": 1, "steps": [] } }),
            json!({ "kind": "proposedplan", "proposedPlan": { "id": "plan", "revision": 1,
                "text": "Do", "complete": false, "truncated": false } }),
            json!({ "kind": "proposedplan", "proposedPlan": { "id": "plan", "revision": 2,
                "text": "Do it", "complete": true, "truncated": false } }),
            json!({ "kind": "proposedplan", "proposedPlan": { "id": "plan", "revision": 3,
                "text": "No", "complete": true, "truncated": false } }),
            question(1, "pending"),
            question(2, "answered"),
            question(1, "pending"),
            json!({ "kind": "elicitation", "elicitation": { "id": uuid(60), "runId": RUN,
                "revision": 1, "status": "pending", "mode": "form", "serverName": "github" } }),
            json!({ "kind": "elicitation", "elicitation": { "id": uuid(60), "runId": RUN,
                "revision": 2, "status": "accepted", "mode": "form", "serverName": "github" } }),
            json!({ "kind": "elicitation", "elicitation": { "id": uuid(61), "runId": uuid(9),
                "revision": 1, "status": "pending", "mode": "form", "serverName": "another run's" } }),
            json!({ "kind": "visualization", "visualization": { "id": "v", "revision": 1,
                "title": "Chart", "source": "<p>1</p>" } }),
            json!({ "kind": "visualization", "visualization": { "id": "v", "revision": 2,
                "title": "Chart", "source": "<p>2</p>" } }),
            json!({ "kind": "artifact", "artifact": { "id": "a", "revision": 1, "title": "Page",
                "source": "<p></p>", "language": "html" } }),
            page(1),
            page(2),
            files("one", "image/png", 1),
            files("two", "text/csv", 1),
            files("three", "audio/mpeg", 1),
            files("one", "image/png", 2),
            json!({ "kind": "screen", "screen": { "id": uuid(80), "revision": 1,
                "title": "Builds", "environmentId": uuid(81) } }),
            json!({ "kind": "filechanges", "fileChanges": { "revision": 1, "edits": [
                { "id": "e", "files": [{ "path": "a.rs", "kind": "modified", "hunks": [
                    { "oldStart": 1, "oldLines": 1, "newStart": 1, "newLines": 1,
                        "lines": ["-a", "+b"] }] }] }] } }),
            json!({ "kind": "usagelimit", "usageLimit": { "revision": 1, "text": "You've hit your limit" } }),
            json!({ "kind": "goal", "goal": { "revision": 1, "objective": "Ship", "status": "active",
                "tokensUsed": 5, "timeUsedSeconds": 6 } }),
            json!({ "kind": "rerouted", "rerouted": { "from": "a", "to": "b" } }),
            json!({ "kind": "timespent", "timeSpent": { "version": 1, "revision": 1, "runId": RUN,
                "spent": { "model": 100 } } }),
            json!({ "kind": "workflow", "workflow": { "revision": 1, "name": "W", "steps": [
                { "title": "One", "status": "running" }] } }),
            json!({ "kind": "backgroundwait", "wait": 3 }),
            json!({ "kind": "backgroundwait", "wait": null }),
            tool(
                "rest",
                1,
                json!({ "operation": "rest", "until": 1_800_000_000_000_u64,
                "startMs": 50, "detail": "Check the build" }),
            ),
            tool(
                "rest",
                2,
                json!({ "operation": "rest", "status": "complete", "startMs": 50 }),
            ),
            json!({ "kind": "text", "text": "The" }),
            json!({ "kind": "text", "text": "The answer" }),
            json!({ "kind": "usage", "revision": 5, "input": 20, "output": 4 }),
            json!({ "kind": "usage", "revision": 4, "input": 1 }),
            json!({ "kind": "error", "text": "Lost the connection" }),
        ]
    }

    /// The window shows what the app saves: every event, in many orders, makes the same message.
    #[test]
    fn a_reply_reads_as_the_app_records_it() {
        let events = events();
        for seed in 0..200_u64 {
            let mut order: Vec<usize> = (0..events.len()).collect();
            if seed > 0 {
                // The same shuffles each time.
                let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
                for at in (1..order.len()).rev() {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    order.swap(at, (state % (at as u64 + 1)) as usize);
                }
            }
            let mut saved: Map<String, Value> = reply().as_object().unwrap().clone();
            let mut saved_places = core::Places::default();
            let mut shown: Message = json(&reply().to_string()).unwrap();
            let mut places = Places::default();
            for at in order {
                let event = &events[at];
                core::apply(&mut saved, &mut saved_places, event);
                if let Some(event) = Event::read(&raw(event)) {
                    apply(&mut shown, &mut places, event);
                }
            }
            let saved: Message = json(&Value::Object(saved).to_string()).unwrap();
            shown.changes = 0;
            assert_eq!(shown, saved, "order {seed}");
        }
    }

    #[test]
    fn a_call_that_only_runs_on_is_told_apart() {
        let mut shown: Message = json(&reply().to_string()).unwrap();
        let mut places = Places::default();
        let mut hear = |event: Value| {
            let event = Event::read(&raw(&event)).unwrap();
            apply(&mut shown, &mut places, event)
        };
        let run = |revision, elapsed: u64| tool("t", revision, json!({ "elapsedMs": elapsed }));
        assert_eq!(hear(run(1, 0)), Applied::Changed);
        assert_eq!(hear(run(2, 1000)), Applied::Clock);
        assert_eq!(hear(run(2, 1000)), Applied::Nothing);
        let done = tool("t", 3, json!({ "elapsedMs": 1500, "status": "complete" }));
        assert_eq!(hear(done), Applied::Changed);
        assert_eq!(shown.changes, 3);
    }

    #[test]
    fn a_draft_goes_as_its_question_comes() {
        let mut drafts = Vec::new();
        let written = |revision| {
            Event::QuestionDraft(QuestionDraft {
                id: "call".into(),
                revision,
                ..QuestionDraft::default()
            })
        };
        assert!(draft(&mut drafts, &written(1)));
        assert!(!draft(&mut drafts, &written(1)));
        assert!(draft(&mut drafts, &written(2)));
        let asked = Event::Question {
            question: Box::default(),
            draft: Some("call".into()),
        };
        assert!(draft(&mut drafts, &asked));
        assert_eq!(drafts[0].closed, Some(true));
        assert!(!draft(&mut drafts, &written(9)), "it stays gone");
    }
}
