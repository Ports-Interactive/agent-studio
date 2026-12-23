//! What some calls come to in a line (src/lib/activity-groups.ts): Read 3 files, ran 2 commands, and
//! used 1 tool, from what each reported alone. Calls are added one by one, so that a group of
//! thousands reads none of them again as another folds into it, and those that may still change are
//! counted apart (`summary`).
#[cfg(test)]
mod tests;

use super::{
    changes::path_key,
    outcome::{Outcome, is_background, outcome},
    visual::{Mark, does, fact, is_command, is_edit, is_named, publishes_artifact, visual},
};
use crate::model::{ActivityStatus, Category, Status, Tool};
use gpui_kit::SharedString;
use std::collections::HashSet;

/// A kind of action, as a group counts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Hook,
    HookContext,
    Read,
    Edit,
    Files,
    Command,
    Search,
    Browse,
    Agent,
    /// A launch that returned while its work went on.
    Background,
    BackgroundAgent,
    Message,
    Received,
    Directory,
    Skill,
    Image,
    Generated,
    Artifact,
    Rest,
    Tool,
}

impl Kind {
    pub fn of(tool: &Tool) -> Self {
        if tool.category == Category::Hook {
            return if does(tool, "hookContext") {
                Self::HookContext
            } else {
                Self::Hook
            };
        }
        if tool.background == Some(true) {
            return Self::Background;
        }
        let agents = tool.category == Category::Agent;
        if agents && !tool.agents.is_empty() && tool.agents.iter().all(is_background) {
            return Self::BackgroundAgent;
        }
        const READS: [&str; 3] = ["Read", "Read file", "Read skill file"];
        const FINDS: [&str; 6] = [
            "Glob",
            "Grep",
            "List files",
            "Find files",
            "Search files",
            "Search file contents",
        ];
        match tool.operation.as_deref().unwrap_or_default() {
            "viewImage" => Self::Image,
            "generateImage" => Self::Generated,
            _ if does(tool, "read") || is_named(tool, &READS) => Self::Read,
            _ if is_edit(tool) => Self::Edit,
            "glob" | "grep" => Self::Files,
            _ if is_named(tool, &FINDS) => Self::Files,
            _ if is_command(tool) => Self::Command,
            _ if tool.category == Category::Search => match tool.name.as_ref() {
                "Open web page" => Self::Browse,
                _ => Self::Search,
            },
            _ if agents => Self::Agent,
            "sendMessage" => Self::Message,
            "receivedMessage" => Self::Received,
            "listAgents" => Self::Directory,
            "rest" => Self::Rest,
            _ if tool.category == Category::Skill => Self::Skill,
            _ if is_named(tool, &["View image", "view_image"]) => Self::Image,
            _ if publishes_artifact(tool) => Self::Artifact,
            _ => Self::Tool,
        }
    }

    /// The icon of its calls when they differ in detail.
    fn mark(self) -> Mark {
        match self {
            Self::Hook | Self::HookContext => Mark::Hook,
            Self::Read => Mark::File,
            Self::Edit => Mark::Edit,
            Self::Files => Mark::FindFiles,
            Self::Command => Mark::Terminal,
            Self::Search => Mark::Web,
            Self::Browse => Mark::Page,
            Self::Agent | Self::BackgroundAgent => Mark::Agent,
            Self::Background => Mark::Background,
            Self::Message | Self::Received => Mark::Message,
            Self::Directory => Mark::Directory,
            Self::Skill => Mark::Skill,
            Self::Image | Self::Generated => Mark::Image,
            Self::Artifact => Mark::Artifact,
            Self::Rest => Mark::Rest,
            Self::Tool => Mark::Tool,
        }
    }

    /// One of it and several, then what was done, what is being done, and either named without
    /// saying so; # stands for how many.
    fn words(self) -> [&'static str; 5] {
        match self {
            Self::Hook => ["hook", "hooks", "ran #", "running #", "#"],
            Self::HookContext => [
                "hook",
                "hooks",
                "received context from #",
                "receiving context from #",
                "context from #",
            ],
            Self::Read => ["file", "files", "read #", "reading #", "reads of #"],
            Self::Edit => ["file", "files", "edited #", "editing #", "edits to #"],
            Self::Files => ["file search", "file searches", "ran #", "running #", "#"],
            Self::Command => ["command", "commands", "ran #", "running #", "#"],
            Self::Search => ["web search", "web searches", "ran #", "running #", "#"],
            Self::Browse => ["web page", "web pages", "opened #", "opening #", "#"],
            Self::Agent => [
                "sub-agent",
                "sub-agents",
                "worked with #",
                "working with #",
                "#",
            ],
            // It has started, even while other calls of its group still run.
            Self::Background => [
                "background task",
                "background tasks",
                "started #",
                "started #",
                "#",
            ],
            Self::BackgroundAgent => [
                "background sub-agent",
                "background sub-agents",
                "started #",
                "started #",
                "#",
            ],
            Self::Message => [
                "agent message",
                "agent messages",
                "sent #",
                "sending #",
                "#",
            ],
            Self::Received => [
                "agent message",
                "agent messages",
                "received #",
                "receiving #",
                "#",
            ],
            Self::Directory => ["agent list", "agent lists", "checked #", "checking #", "#"],
            Self::Skill => ["skill", "skills", "used #", "using #", "#"],
            Self::Image => ["image", "images", "viewed #", "viewing #", "#"],
            Self::Generated => [
                "image",
                "images",
                "generated #",
                "generating #",
                "generations of #",
            ],
            Self::Artifact => [
                "artifact",
                "artifacts",
                "published #",
                "publishing #",
                "publishes of #",
            ],
            Self::Rest => ["rest", "rests", "took #", "taking #", "#"],
            Self::Tool => ["tool", "tools", "used #", "using #", "#"],
        }
    }
}

/// How something stands, by what tells its outcome.
type Standing = (ActivityStatus, bool);

/// The calls of one kind.
#[derive(Clone, Debug)]
struct Counted {
    kind: Kind,
    /// The place of the first of them among the calls of their group.
    first: usize,
    /// The icon they share, while they do.
    mark: Option<Mark>,
    differs: bool,
    calls: usize,
    /// Every way they stand, once.
    standings: Vec<Standing>,
    /// What counts once however often it came: a file read again, a sub-agent resumed, an artifact
    /// published anew.
    things: HashSet<String>,
    /// Calls that named none of those.
    unnamed: usize,
}

impl Counted {
    fn new(kind: Kind, first: usize) -> Self {
        Self {
            kind,
            first,
            mark: None,
            differs: false,
            calls: 0,
            standings: Vec::new(),
            things: HashSet::new(),
            unnamed: 0,
        }
    }

    fn add(&mut self, at: usize, tool: &Tool) {
        self.calls += 1;
        self.first = self.first.min(at);
        // Launches keep their own icon whatever each of them runs.
        let own = matches!(self.kind, Kind::Background | Kind::BackgroundAgent);
        if !own && !self.differs {
            let mark = visual(tool, None, false).mark;
            self.differs = self.mark.is_some_and(|known| known != mark);
            self.mark = Some(mark);
        }
        let own = [(tool.status, tool.background == Some(true))];
        let agents = tool
            .agents
            .iter()
            .map(|agent| (agent.status, is_background(agent)));
        // The status of a group of sub-agents only sums theirs up.
        let own = own.into_iter().filter(|_| tool.agents.is_empty());
        for standing in agents.chain(own) {
            if !self.standings.contains(&standing) {
                self.standings.push(standing);
            }
        }
        match self.kind {
            Kind::Artifact => {
                let link = fact(tool, "Link").or(tool.detail.as_ref());
                self.things.insert(link.unwrap_or(&tool.id).to_string());
            }
            Kind::Agent | Kind::BackgroundAgent => {
                let ids = tool
                    .agents
                    .iter()
                    .map(|agent| agent.agent_id.as_ref().unwrap_or(&agent.id));
                let own = tool.agents.is_empty().then_some(&tool.id);
                self.things.extend(ids.chain(own).map(ToString::to_string));
            }
            Kind::Read | Kind::Edit => {
                // Codex's changes and a skill's reads report their other files as facts.
                let more = tool
                    .facts
                    .iter()
                    .filter(|fact| fact.label == "Files" || fact.label == "Also read")
                    .flat_map(|fact| fact.value.split('\n'));
                let mut named = false;
                for path in tool.path.as_deref().into_iter().chain(more) {
                    if !path.trim().is_empty() {
                        named = true;
                        self.things.insert(path_key(path.trim()));
                    }
                }
                self.unnamed += usize::from(!named);
            }
            _ => {}
        }
    }
}

/// Some calls added up, kept as each is added.
#[derive(Clone, Debug, Default)]
pub struct Tally {
    kinds: Vec<Counted>,
    /// The sub-agents they hold, and whether each runs beside the reply.
    agents: Vec<(SharedString, bool)>,
}

/// The calls of one kind, of several tallies.
struct Together<'a>(Vec<&'a Counted>);

impl Together<'_> {
    fn kind(&self) -> Kind {
        self.0[0].kind
    }

    fn first(&self) -> usize {
        self.0
            .iter()
            .map(|counted| counted.first)
            .min()
            .unwrap_or(0)
    }

    fn standings(&self) -> impl Iterator<Item = &Standing> {
        self.0.iter().flat_map(|counted| &counted.standings)
    }

    /// How many the label counts of them.
    fn count(&self) -> usize {
        let things = || {
            let mut found = 0;
            for (at, counted) in self.0.iter().enumerate() {
                let new = |thing: &&String| {
                    let mut before = self.0[..at].iter();
                    !before.any(|before| before.things.contains(*thing))
                };
                found += match at {
                    0 => counted.things.len(),
                    _ => counted.things.iter().filter(new).count(),
                };
            }
            found
        };
        let sum =
            |of: fn(&Counted) -> usize| self.0.iter().map(|counted| of(counted)).sum::<usize>();
        match self.kind() {
            Kind::Artifact | Kind::Agent | Kind::BackgroundAgent => things(),
            Kind::Read | Kind::Edit => things() + sum(|counted| counted.unnamed),
            _ => sum(|counted| counted.calls),
        }
    }

    /// The icon they share, such as Git's for a run of git commands, or their kind's own.
    fn mark(&self) -> Mark {
        let mut marks = self.0.iter().map(|counted| (counted.mark, counted.differs));
        match marks.next() {
            Some((Some(mark), false)) if marks.all(|other| other == (Some(mark), false)) => mark,
            _ => self.kind().mark(),
        }
    }
}

/// How calls of a sub-agent stand, and how many so. One of its `own` runs in the background with a
/// sub-agent that does; the others are those of sub-agents one of its calls holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChildCalls {
    pub status: ActivityStatus,
    pub background: bool,
    pub own: bool,
    pub count: usize,
}

impl ChildCalls {
    /// What `tools`, the calls one sub-agent made, come to.
    pub fn of<'a>(tools: impl Iterator<Item = &'a Tool>) -> Vec<Self> {
        let mut found: Vec<Self> = Vec::new();
        let mut add = |status, background, own| {
            let same = |known: &&mut Self| {
                (known.status, known.background, known.own) == (status, background, own)
            };
            match found.iter_mut().find(same) {
                Some(known) => known.count += 1,
                None => found.push(Self {
                    status,
                    background,
                    own,
                    count: 1,
                }),
            }
        };
        for tool in tools {
            for agent in &tool.agents {
                add(agent.status, is_background(agent), false);
            }
            if tool.agents.is_empty() {
                add(tool.status, tool.background == Some(true), true);
            }
        }
        found
    }
}

/// A run of a group's label.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub text: String,
    /// It names an action some of whose calls failed or were blocked, and shows in red.
    pub failed: Option<Outcome>,
}

/// What a group's row says of its calls.
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub parts: Vec<Part>,
    pub mark: Mark,
    pub running: bool,
    /// The worst that befell a call, which the label then names without saying it was done.
    pub issue: Option<Outcome>,
    /// A stopped or an unconfirmed outcome, which the row shows beside its label.
    pub unfinished: Option<Outcome>,
    /// How many calls of its sub-agents failed, stopped or have no confirmed outcome. A sub-agent
    /// that carried on past them never reads as failed itself.
    pub children: Option<(Outcome, usize)>,
}

const ISSUES: [Outcome; 4] = [
    Outcome::Error,
    Outcome::Blocked,
    Outcome::Cancelled,
    Outcome::Unknown,
];

impl Summary {
    pub fn label(&self) -> String {
        self.parts.iter().map(|part| part.text.as_str()).collect()
    }

    /// What the row says of its sub-agents' calls: 2 calls failed.
    pub fn children_label(&self) -> Option<String> {
        let (outcome, count) = self.children?;
        let calls = if count == 1 { "call" } else { "calls" };
        let word = match outcome {
            Outcome::Error => "failed",
            Outcome::Blocked => "blocked",
            Outcome::Cancelled => "stopped",
            _ => "unconfirmed",
        };
        Some(format!("{count} {calls} {word}"))
    }
}

impl Tally {
    /// `tools` added up, each with its place among the calls of its group.
    pub fn of<'a>(tools: impl Iterator<Item = (usize, &'a Tool)>) -> Self {
        let mut tally = Self::default();
        tools.for_each(|(at, tool)| tally.add(at, tool));
        tally
    }

    pub fn add(&mut self, at: usize, tool: &Tool) {
        let kind = Kind::of(tool);
        let known = self.kinds.iter().position(|counted| counted.kind == kind);
        let known = known.unwrap_or_else(|| {
            self.kinds.push(Counted::new(kind, at));
            self.kinds.len() - 1
        });
        self.kinds[known].add(at, tool);
        let agents = tool.agents.iter();
        self.agents
            .extend(agents.map(|agent| (agent.id.clone(), is_background(agent))));
    }
}

impl Summary {
    /// What the calls of `tallies` come to in a reply that stands so, `children` telling how the
    /// calls of each of their sub-agents stand (`activityGroupSummary` and `groupIcon`).
    pub fn of(
        tallies: &[&Tally],
        reply: Status,
        mut children: impl FnMut(&str) -> Vec<ChildCalls>,
    ) -> Self {
        let mut kinds: Vec<Together> = Vec::new();
        for counted in tallies.iter().flat_map(|tally| &tally.kinds) {
            match kinds.iter_mut().find(|kind| kind.kind() == counted.kind) {
                Some(kind) => kind.0.push(counted),
                None => kinds.push(Together(vec![counted])),
            }
        }
        kinds.sort_by_key(Together::first);
        let of = |(status, background): &Standing| outcome(*status, *background, reply);
        let has = |found: &Outcome| {
            let mut standings = kinds.iter().flat_map(Together::standings);
            standings.any(|standing| of(standing) == *found)
        };
        let mut calls: Vec<(Outcome, usize)> = Vec::new();
        let mut asked = HashSet::new();
        for (id, background) in tallies.iter().flat_map(|tally| &tally.agents) {
            if asked.insert(id) {
                calls.extend(children(id).into_iter().map(|state| {
                    let aside = state.background || (state.own && *background);
                    (outcome(state.status, aside, reply), state.count)
                }));
            }
        }
        let child = |found: &Outcome| calls.iter().any(|(outcome, _)| outcome == found);
        let running = has(&Outcome::Running) || child(&Outcome::Running);
        let issue = ISSUES.into_iter().find(has);
        let of_children = ISSUES.into_iter().find(child).filter(|_| issue.is_none());
        let form = match (issue, running) {
            (Some(_), _) => 4,
            (None, true) => 3,
            (None, false) => 2,
        };
        let mut parts: Vec<Part> = Vec::new();
        let mut add = |text: String, failed: Option<Outcome>| match parts.last_mut() {
            Some(last) if last.failed.is_none() && failed.is_none() => last.text.push_str(&text),
            _ => parts.push(Part { text, failed }),
        };
        let count = kinds.len();
        for (at, counted) in kinds.iter().enumerate() {
            if at > 0 {
                let between = match (at + 1 < count, count > 2) {
                    (true, _) => ", ",
                    (false, true) => ", and ",
                    (false, false) => " and ",
                };
                add(between.into(), None);
            }
            let (words, total) = (counted.kind().words(), counted.count());
            let noun = words[usize::from(total != 1)];
            let mut text = words[form].replace('#', &format!("{total} {noun}"));
            if at == 0 {
                capitalize(&mut text);
            }
            let mut failed = [Outcome::Error, Outcome::Blocked].into_iter();
            let failed = failed.find(|failed| {
                let mut standings = counted.standings();
                standings.any(|standing| of(standing) == *failed)
            });
            add(text, failed);
        }
        let of = |found: Outcome| {
            let same = calls.iter().filter(|(outcome, _)| *outcome == found);
            (found, same.map(|(_, count)| count).sum())
        };
        Summary {
            parts,
            mark: kinds.first().map_or(Mark::Tool, Together::mark),
            running,
            issue,
            unfinished: ISSUES[2..].iter().copied().find(has),
            children: of_children.map(of),
        }
    }
}

fn capitalize(text: &mut str) {
    if let Some(first) = text.get_mut(..1) {
        first.make_ascii_uppercase();
    }
}
