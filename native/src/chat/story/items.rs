//! A reply's work as entries to read, in the order it was done: what the agent said, what it thought
//! and each step it took. Files it read one after another share an entry, and so do the changes of
//! one file one after another. The steps of its plan are the headings above them.
use crate::{
    look::arranged::{Thoughts, Work as Shows},
    model::{ActivityStatus, Block, Message, Tool},
    ui::made_of,
    work::{
        command, looks,
        tally::Kind,
        timeline::{Entry, Part, shows_user, tool_at},
        visual::{Mark, visual},
    },
};
use agent_studio_core::command_reads::{Act, Reads};
use gpui_kit::SharedString;
use std::rc::Rc;

/// What a step does, as far as its line and what came of it differ.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Sort {
    Read,
    Find,
    /// Lists what lies in a folder.
    List,
    /// Asks Git what it knows.
    Git,
    Edit,
    Web,
    Test,
    Build,
    Run,
    Agents,
    Other,
}

impl Sort {
    pub fn of(tool: &Tool) -> Self {
        let runs = || match tool.command.as_deref().map(command::kind) {
            Some(Mark::Test) => Self::Test,
            Some(Mark::Build) if tool.command.as_deref().is_some_and(command::makes) => Self::Build,
            _ => Self::Run,
        };
        match Kind::of(tool) {
            Kind::Read | Kind::Image => Self::Read,
            Kind::Edit => Self::Edit,
            Kind::Files => Self::Find,
            Kind::Folder => Self::List,
            Kind::Git => Self::Git,
            Kind::Search | Kind::Browse => Self::Web,
            Kind::Command => runs(),
            Kind::Background if tool.command.is_some() => runs(),
            Kind::Agent | Kind::BackgroundAgent => Self::Agents,
            _ => Self::Other,
        }
    }

    /// Whether its line is what was run, under what that is for.
    pub fn runs(self) -> bool {
        matches!(self, Self::Test | Self::Build | Self::Run)
    }

    /// Whether it only looks at something, which its line names.
    pub fn looks(self) -> bool {
        matches!(self, Self::Read | Self::Find | Self::List | Self::Git)
    }

    /// Whether what it printed shows under its line.
    pub fn prints(self) -> bool {
        self.runs() || self == Self::Find
    }

    /// What the calls of a finished reply come to is counted by.
    pub fn icon(self, tool: &Tool) -> &'static str {
        match self {
            Self::Read => match Kind::of(tool) {
                Kind::Image => "image",
                _ => "file-text",
            },
            Self::Find => "search",
            Self::List => "folder-tree",
            Self::Git => "git-graph",
            Self::Edit => "file-pen",
            Self::Web => "globe",
            Self::Test => "flask-conical",
            Self::Build => "hammer",
            Self::Agents => "bot",
            Self::Run | Self::Other => match visual(tool, None, false).mark {
                Mark::PullRequest => Mark::PullRequest.icon(),
                Mark::Git => "git-graph",
                // Every other command is one.
                _ if self == Self::Run => "terminal",
                mark => mark.icon(),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// What the agent said of its work on the way, by its block.
    Said(usize),
    /// What the app noted of it.
    Note(usize),
    Thought(usize),
    /// Files read one after another, by calls nobody said the purpose of.
    Looks(Rc<[usize]>),
    /// A call, or the changes of one file one after another.
    Step(Rc<[usize]>),
    /// Calls one after another, and the thoughts between them where those fold, summed up in a line.
    Group(Rc<[usize]>),
    /// Where the context was compacted, by its place in the message.
    Compaction(usize),
    /// What calls sent the user, by its place among what the work shows (`work::timeline::Places`).
    Sent(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// Its name among those of the reply, which stays as more joins it.
    pub key: SharedString,
    pub what: What,
    /// Moves with whatever it shows.
    pub stamp: u64,
    /// When it began, in milliseconds into the reply, where that is known.
    pub from: Option<u64>,
}

/// A step of the plan, as the heading above what was done for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
    pub title: SharedString,
    pub from: u64,
    /// When the plan went on to another, or the reply ended.
    pub to: Option<u64>,
}

/// What was done for one step of the plan, or before there was one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stretch {
    pub key: SharedString,
    pub head: Option<Chapter>,
    pub items: Vec<Item>,
}

/// Whether a call only keeps the plan up to date, which the headings tell.
fn keeps_plan(tool: &Tool) -> bool {
    let kept = matches!(
        tool.name.as_ref(),
        "TodoWrite" | "TaskCreate" | "TaskUpdate" | "TaskList" | "TaskGet" | "studio_update_plan"
    ) || tool.name.ends_with("__studio_update_plan");
    kept && matches!(
        tool.status,
        ActivityStatus::Running | ActivityStatus::Complete
    )
}

/// Whether a call showed the user something, which stands where it was sent or where a text places it.
fn is_shown(tool: &Tool) -> bool {
    tool.status == ActivityStatus::Complete && shows_user(tool)
}

/// The one file an edit changed.
fn edited(tool: &Tool) -> Option<&SharedString> {
    tool.path.as_ref().filter(|path| !path.is_empty())
}

/// The entries of the part `part` of a reply, shown as `shows` has it.
pub fn items(message: &Message, part: &Part, shows: Shows, thoughts: Thoughts) -> Vec<Item> {
    let reads = shows == Shows::Read;
    let mut items: Vec<Item> = Vec::new();
    // The calls of the last entry, while another can join it.
    let mut open: Vec<usize> = Vec::new();
    for group in &part.groups {
        let (what, stamp) = match &group.entry {
            Entry::Calls(calls) => {
                for at in &calls.shown {
                    let Some(tool) = tool_at(message, *at) else {
                        continue;
                    };
                    if keeps_plan(tool) || is_shown(tool) {
                        continue;
                    }
                    call(message, *at, tool, reads, &mut items, &mut open);
                }
                continue;
            }
            Entry::Reasoning(_) if thoughts == Thoughts::Hidden => continue,
            // Summed up, what it thought is one more of its steps.
            Entry::Reasoning(at) if !reads && thoughts == Thoughts::Grouped => {
                let begun = open.is_empty();
                open.push(*at);
                let what = What::Group(open.as_slice().into());
                match items.last_mut().filter(|_| !begun) {
                    Some(item) => {
                        item.stamp = made_of((item.stamp, at, group.stamp));
                        item.what = what;
                    }
                    None => items.push(Item {
                        key: group.key.clone(),
                        what,
                        stamp: group.stamp,
                        from: items.last().and_then(|item| item.from),
                    }),
                }
                continue;
            }
            Entry::Reasoning(at) => (What::Thought(*at), group.stamp),
            Entry::Comment(at) | Entry::Said(at) => (What::Said(*at), group.stamp),
            Entry::Note(at) => (What::Note(*at), group.stamp),
            Entry::Shown(stand) => (What::Sent(*stand), group.stamp),
            Entry::Compaction(at) => {
                let moved = message.compactions[*at].revision;
                (
                    What::Compaction(*at),
                    made_of((group.stamp, moved, message.is_running())),
                )
            }
        };
        open.clear();
        let from = items.last().and_then(|item| item.from);
        items.push(Item {
            key: group.key.clone(),
            what,
            stamp,
            from,
        });
    }
    items
}

/// Adds the call at `at` to the entry before it, or begins one with it.
fn call(
    message: &Message,
    at: usize,
    tool: &Tool,
    reads: bool,
    items: &mut Vec<Item>,
    open: &mut Vec<usize>,
) {
    let sort = Sort::of(tool);
    let stamp = |item: &Item| made_of((item.stamp, at, tool.revision, tool.status as u8));
    let joins = |item: &Item| match &item.what {
        What::Group(_) => !reads,
        What::Looks(_) => reads && sort == Sort::Read && looks::purpose(tool).is_none(),
        What::Step(own) => {
            let same = || {
                let first = own.first().and_then(|at| tool_at(message, *at))?;
                Some(Sort::of(first) == Sort::Edit && edited(first)? == edited(tool)?)
            };
            reads && sort == Sort::Edit && same() == Some(true)
        }
        _ => false,
    };
    if let Some(item) = items
        .last_mut()
        .filter(|item| !open.is_empty() && joins(item))
    {
        open.push(at);
        item.stamp = stamp(item);
        let own: Rc<[usize]> = open.as_slice().into();
        item.what = match &item.what {
            What::Looks(_) => What::Looks(own),
            What::Step(_) => What::Step(own),
            _ => What::Group(own),
        };
        return;
    }
    *open = vec![at];
    let own: Rc<[usize]> = open.as_slice().into();
    let mut item = Item {
        key: format!("call:{}", tool.id).into(),
        what: match (reads, sort) {
            (false, _) => What::Group(own),
            // What one is for has a line of its own.
            (true, Sort::Read) if looks::purpose(tool).is_none() => What::Looks(own),
            (true, _) => What::Step(own),
        },
        stamp: 0,
        from: tool.start_ms.or(items.last().and_then(|item| item.from)),
    };
    item.stamp = stamp(&item);
    items.push(item);
}

/// The steps of the plan a reply worked at, as its computer told them.
pub fn chapters(message: &Message) -> Vec<Chapter> {
    let steps = message
        .time_spent
        .as_ref()
        .and_then(|spent| spent.steps.as_ref());
    let steps = steps.map(Vec::as_slice).unwrap_or_default();
    let ended = (!message.is_running()).then(|| message.duration_ms.unwrap_or(0.) as u64);
    let mut chapters: Vec<Chapter> = Vec::new();
    for (at, step) in steps.iter().enumerate() {
        let Some(title) = &step.title else {
            continue;
        };
        let to = steps.get(at + 1).map(|next| next.at).or(ended);
        chapters.push(Chapter {
            title: title.clone(),
            from: step.at,
            to: to.map(|to| to.max(step.at)),
        });
    }
    chapters
}

/// The entries under the headings of the plan. One goes under the step that was being worked at as it
/// began; what has no time of its own goes with what is above it.
pub fn stretches(items: Vec<Item>, chapters: &[Chapter], key: &str) -> Vec<Stretch> {
    let mut stretches = vec![Stretch {
        key: format!("{key}/first").into(),
        ..Stretch::default()
    }];
    let mut ahead = chapters.iter().enumerate().peekable();
    let mut begin = |until: u64, stretches: &mut Vec<Stretch>| {
        while let Some((at, chapter)) = ahead.next_if(|(_, chapter)| chapter.from <= until) {
            stretches.push(Stretch {
                key: format!("{key}/step-{at}").into(),
                head: Some(chapter.clone()),
                items: Vec::new(),
            });
        }
    };
    for item in items {
        if let Some(from) = item.from {
            begin(from, &mut stretches);
        }
        let last = stretches.last_mut().expect("there is always one");
        last.items.push(item);
    }
    begin(u64::MAX, &mut stretches);
    // A step the plan went past with nothing done for it says nothing, unless it is worked at now.
    let count = stretches.len();
    let mut at = 0;
    stretches.retain(|stretch| {
        at += 1;
        let now = at == count && stretch.head.as_ref().is_some_and(|head| head.to.is_none());
        now || !stretch.items.is_empty()
    });
    stretches
}

/// The text of the block at `at`, as far as that is words.
pub fn words(message: &Message, at: usize) -> SharedString {
    match message.blocks.get(at) {
        Some(Block::Activity(activity)) => activity.text.clone(),
        Some(Block::Reasoning(reasoning)) => reasoning.text.clone(),
        Some(Block::Markdown { text }) => text.clone(),
        None => SharedString::default(),
    }
}

/// What some calls came to, in a line (`sumOf`): Read 3 files, searched and ran 2 commands. `failed` is
/// asked how many tests of a call did, where that is known; `folder` is the one the reply works in.
pub fn summed(
    message: &Message,
    calls: &[usize],
    folder: Option<&str>,
    failed: impl Fn(&Tool) -> Option<usize>,
) -> String {
    let tools: Vec<(Sort, &Tool)> = calls
        .iter()
        .filter_map(|at| tool_at(message, *at))
        .filter(|tool| !keeps_plan(tool))
        .map(|tool| (Sort::of(tool), tool))
        .collect();
    let of = |sorts: &'static [Sort]| tools.iter().filter(|(sort, _)| sorts.contains(sort));
    let is_image = |tool: &Tool| Kind::of(tool) == Kind::Image;
    let looked = |sort: &'static [Sort], act: Act| {
        let own = of(sort).filter(|(_, tool)| !is_image(tool));
        let own = own.map(|(_, tool)| looks::looks(tool).unwrap_or_default());
        let own: Vec<Reads> = own.collect();
        looks::count(own.iter(), act, folder)
    };
    let edited = || {
        let mut files: Vec<&str> = of(&[Sort::Edit])
            .map(|(_, tool)| tool.path.as_deref().unwrap_or(tool.id.as_ref()))
            .collect();
        files.sort_unstable();
        files.dedup();
        files.len()
    };
    let many = |count: usize, one: &str| crate::kit::many(count, one, &format!("{one}s"));
    let mut said: Vec<String> = Vec::new();
    match looked(&[Sort::Read], Act::Read) {
        0 => {}
        count => said.push(format!("read {}", many(count, "file"))),
    }
    let images = of(&[Sort::Read]).filter(|(_, tool)| is_image(tool));
    match images.count() {
        0 => {}
        count => said.push(format!("viewed {}", many(count, "image"))),
    }
    match of(&[Sort::Find]).count() {
        0 => {}
        1 => said.push("searched".into()),
        count => said.push(format!("searched {count} times")),
    }
    match looked(&[Sort::List], Act::List) {
        0 => {}
        count => said.push(format!("listed {}", many(count, "folder"))),
    }
    if of(&[Sort::Git]).next().is_some() {
        said.push("checked Git".into());
    }
    if of(&[Sort::Web]).next().is_some() {
        said.push("looked it up".into());
    }
    match edited() {
        0 => {}
        count => said.push(format!("edited {}", many(count, "file"))),
    }
    match of(&[Sort::Run, Sort::Build]).count() {
        0 => {}
        count => said.push(format!("ran {}", many(count, "command"))),
    }
    if let Some((_, last)) = of(&[Sort::Test]).next_back() {
        said.push(match failed(last).filter(|failed| *failed > 0) {
            Some(failed) => format!("tested, {failed} failed"),
            None if last.status == ActivityStatus::Error => "tested, which failed".into(),
            None => "tested".into(),
        });
    }
    if of(&[Sort::Agents]).next().is_some() {
        said.push("started agents".into());
    }
    match of(&[Sort::Other]).count() {
        0 => {}
        1 if said.is_empty() => said.push("used a tool".into()),
        count => said.push(format!("used {}", many(count, "tool"))),
    }
    let text = match said.as_slice() {
        [] => "thought".to_owned(),
        [one] => one.clone(),
        [all @ .., last] => format!("{} and {last}", all.join(", ")),
    };
    let mut letters = text.chars();
    let first = letters.next().map(|letter| letter.to_ascii_uppercase());
    first.into_iter().chain(letters).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::timeline::Timeline;
    use serde_json::{Value, json};

    fn call(id: &str, name: &str, at: u64, more: Value) -> Value {
        let mut tool = json!({ "id": id, "name": name, "category": "tool", "status": "complete",
            "startMs": at, "elapsedMs": 900 });
        let more = more.as_object().unwrap().clone();
        tool.as_object_mut().unwrap().extend(more);
        json!({ "type": "activity", "text": "", "tool": tool })
    }

    fn reply(blocks: Vec<Value>, more: Value) -> Message {
        let mut reply = json!({ "id": "r", "role": "assistant", "status": "complete",
            "durationMs": 90_000, "blocks": blocks });
        let more = more.as_object().unwrap().clone();
        reply.as_object_mut().unwrap().extend(more);
        serde_json::from_value(reply).unwrap()
    }

    fn shown(message: &Message, shows: Shows) -> Vec<Item> {
        let timeline = Timeline::of(message);
        items(message, &timeline.parts[0], shows, Thoughts::Plain)
    }

    /// Each entry by what it is and how many calls it holds.
    fn told(items: &[Item]) -> Vec<String> {
        let told = items.iter().map(|item| match &item.what {
            What::Looks(own) => format!("looks {}", own.len()),
            What::Step(own) => format!("step {}", own.len()),
            What::Group(own) => format!("group {}", own.len()),
            What::Said(_) => "said".into(),
            What::Thought(_) => "thought".into(),
            _ => "else".into(),
        });
        told.collect()
    }

    fn work() -> Message {
        let file = |path: &str| json!({ "path": path });
        let run = |command: &str| json!({ "command": command, "commandRun": true });
        reply(
            vec![
                call("a", "Read", 1_000, file("a.rs")),
                call("b", "Read", 2_000, file("b.rs")),
                json!({ "type": "reasoning", "id": "t", "revision": 1, "text": "Hm." }),
                call("c", "Read", 5_000, file("a.rs")),
                call("d", "Edit", 11_000, file("a.rs")),
                call("e", "Edit", 12_000, file("a.rs")),
                call("f", "Edit", 13_000, file("b.rs")),
                call("g", "TodoWrite", 20_000, json!({})),
                call("h", "Bash", 21_000, run("cargo test")),
                call("i", "Bash", 30_000, run("git push")),
            ],
            json!({ "timeSpent": { "version": 1, "revision": 1, "runId": "r", "spent": {},
                "steps": [{ "at": 10_000, "title": "Write it" }, { "at": 20_500, "title": "Test it" },
                    { "at": 25_000 }] } }),
        )
    }

    #[test]
    fn what_is_alike_one_after_another_shares_an_entry() {
        let message = work();
        let read = shown(&message, Shows::Read);
        assert_eq!(
            told(&read),
            [
                "looks 2", "thought", "looks 1", "step 2", "step 1", "step 1", "step 1"
            ]
        );
        // Summed up, all calls between two texts are one, but for what keeps the plan.
        assert_eq!(
            told(&shown(&message, Shows::Steps)),
            ["group 2", "thought", "group 6"]
        );
        // A thought that folds is one of them.
        let timeline = Timeline::of(&message);
        let folded = items(
            &message,
            &timeline.parts[0],
            Shows::Steps,
            Thoughts::Grouped,
        );
        assert_eq!(told(&folded), ["group 9"]);
    }

    #[test]
    fn the_steps_of_the_plan_stand_over_what_was_done_for_them() {
        let message = work();
        let read = shown(&message, Shows::Read);
        let all = stretches(read, &chapters(&message), "p");
        let named: Vec<_> = all
            .iter()
            .map(|stretch| {
                let head = stretch.head.as_ref().map(|head| head.title.to_string());
                (head.unwrap_or_default(), stretch.items.len())
            })
            .collect();
        let expected = [("", 3), ("Write it", 2), ("Test it", 2)];
        let expected = expected.map(|(name, count)| (name.to_owned(), count));
        assert_eq!(named, expected);
        // A step ends as the plan goes on, or stops.
        assert_eq!(all[2].head.as_ref().unwrap().to, Some(25_000));
    }

    #[test]
    fn some_calls_come_to_a_line() {
        let message = work();
        let timeline = Timeline::of(&message);
        assert_eq!(
            summed(&message, &timeline.calls, None, |_| None),
            "Read 2 files, edited 2 files, ran 1 command and tested"
        );
        assert_eq!(summed(&message, &[], None, |_| None), "Thought");
    }

    #[test]
    fn pictures_it_looked_at_count_apart_from_files() {
        let views = |path: &str| json!({ "path": path, "operation": "viewImage" });
        let message = reply(
            vec![
                call("a", "View image", 1_000, views("before.png")),
                call("b", "View image", 2_000, views("after.png")),
                call(
                    "c",
                    "Read",
                    3_000,
                    json!({ "path": "a.rs", "operation": "read" }),
                ),
            ],
            json!({}),
        );
        let calls = Timeline::of(&message).calls;
        let says = |calls: &[usize]| summed(&message, calls, None, |_| None);
        assert_eq!(says(&calls[..2]), "Viewed 2 images");
        assert_eq!(says(&calls), "Read 1 file and viewed 2 images");
    }

    #[test]
    fn a_message_that_was_sent_and_one_that_came_have_a_mark_each() {
        let with = |operation: &str| json!({ "operation": operation, "detail": "Fix the build" });
        let message = reply(
            vec![
                call("a", "Message a chat", 1_000, with("sendMessage")),
                call(
                    "b",
                    "Message from another chat",
                    2_000,
                    with("receivedMessage"),
                ),
            ],
            json!({}),
        );
        let icons = message.tools().map(|tool| Sort::of(tool).icon(tool));
        assert_eq!(icons.collect::<Vec<_>>(), ["arrow-up-right", "mail"]);
    }

    #[test]
    fn a_command_that_only_looks_is_a_read_as_that_of_a_tool_is() {
        let run =
            |command: &str| json!({ "command": command, "commandRun": true, "shell": "bash" });
        let mut described = run("cat src/c.rs");
        described["detail"] = "See how it ends".into();
        let message = reply(
            vec![
                call(
                    "a",
                    "Bash",
                    1_000,
                    run("cd /e/one && sed -n 1,80p src/a.rs"),
                ),
                call(
                    "b",
                    "Read",
                    2_000,
                    json!({ "path": "E:\\one\\src\\a.rs", "operation": "read" }),
                ),
                call("c", "Bash", 3_000, run("head -5 src/a.rs src/b.rs")),
                call("d", "Bash", 4_000, described),
                call("e", "Bash", 5_000, run("cat src/d.rs")),
                call("f", "Bash", 6_000, run("grep -rn foo src")),
                call("g", "Bash", 7_000, run("ls src")),
                call("h", "Bash", 8_000, run("git log --oneline")),
                call("i", "Bash", 9_000, run("git push")),
            ],
            json!({}),
        );
        // What one is for stands in a line of its own.
        assert_eq!(
            told(&shown(&message, Shows::Read)),
            [
                "looks 3", "step 1", "looks 1", "step 1", "step 1", "step 1", "step 1"
            ]
        );
        let timeline = Timeline::of(&message);
        assert_eq!(
            summed(&message, &timeline.calls, Some("E:\\one"), |_| None),
            "Read 4 files, searched, listed 1 folder, checked Git and ran 1 command"
        );
        let icons = ["d", "f", "g", "h", "i"].map(|id| {
            let tool = message.tools().find(|tool| tool.id == id).unwrap();
            Sort::of(tool).icon(tool)
        });
        assert_eq!(
            icons,
            [
                "file-text",
                "search",
                "folder-tree",
                "git-graph",
                "git-graph"
            ]
        );
    }
}
