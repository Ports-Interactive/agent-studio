//! The calls of a running reply, each with a row of its own that says what it is doing until it folds
//! into its group's summary (`liveGroupItems` in src/lib/activity-groups.ts).
//!
//! Each running call keeps its row, and so does the latest call of the reply's last group until
//! the agent starts another or moves on. One the reader opened stays until they close it. Every
//! other call folds and stays so. The summary takes over the row of the first call it folded, which
//! turns into the summary in place.
use super::{
    outcome::{Outcome, of_tool},
    tally::Tally,
    timeline::{Calls, Entry, Group},
};
use crate::model::{Status, Tool};
use gpui_kit::SharedString;
use std::collections::{HashMap, HashSet};

/// Finds the calls that groups name by their places.
pub type Tools<'a> = &'a dyn Fn(usize) -> Option<&'a Tool>;

/// Rows a group shows at most. Those above them are counted, and their calls go on.
const ROWS: usize = 6;

/// What stands in a running reply's group of calls, from its top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Item {
    /// The calls that folded.
    Summary,
    /// This many more run than have a row.
    More(usize),
    Call(usize),
    /// A call that folded and runs again, as when a later sub-agent joins its record.
    Again(usize),
}

/// What tells which calls of a group have a row.
#[derive(Clone, Copy)]
pub struct Now<'a> {
    pub tools: Tools<'a>,
    pub reply: Status,
    /// Whether the reader has the row of a call open.
    pub open: &'a dyn Fn(&Tool) -> bool,
}

/// The calls of one group, by their blocks.
#[derive(Debug, Default)]
pub struct Fold {
    /// How many of the group's calls were looked at.
    read: usize,
    /// Those that have not folded.
    rows: Vec<usize>,
    /// Those that folded, in the order they did.
    folded: Vec<usize>,
    /// Those of them with a row all the same.
    again: Vec<usize>,
    /// Those of them that may still change, which are counted apart.
    loose: Vec<usize>,
    settled: Tally,
    /// The call that folded first.
    first: Option<usize>,
}

impl Fold {
    /// Takes in what changed of the group: calls that came, and `touched`, those of it that
    /// changed. The latest call of the `last` thing the reply shows keeps its row.
    fn follow(&mut self, group: &Calls, touched: &[usize], last: bool, now: Now) {
        let tool = now.tools;
        let runs = |tool: &Tool| of_tool(tool, now.reply) == Outcome::Running;
        let known = self.read;
        self.rows
            .extend(&group.shown[known.min(group.shown.len())..]);
        self.read = group.shown.len();
        let latest = group.shown.last().filter(|_| last);
        // Folded before, and another now: what was counted of it stands no longer.
        let mut recount = false;
        for at in touched {
            let folded = !self.rows.contains(at) && group.shown.binary_search(at).is_ok();
            if folded && !self.loose.contains(at) {
                self.loose.push(*at);
                recount = true;
            }
        }
        if recount {
            self.recount(now.tools);
        }
        let rows = std::mem::take(&mut self.rows);
        for at in rows {
            let Some(tool) = tool(at) else { continue };
            if runs(tool) || Some(&at) == latest || (now.open)(tool) {
                self.rows.push(at);
                continue;
            }
            self.first.get_or_insert(at);
            self.folded.push(at);
            // The record that holds sub-agents goes on with each of them.
            if tool.agents.is_empty() {
                self.settled.add(at, tool);
            } else {
                self.loose.push(at);
            }
        }
        let shows = |at: &usize| tool(*at).is_some_and(|tool| runs(tool) || (now.open)(tool));
        self.again = self.loose.iter().copied().filter(shows).collect();
    }

    /// Whether some of its calls may fold, or show again, without a change of their own.
    fn is_live(&self) -> bool {
        !self.rows.is_empty() || !self.again.is_empty()
    }

    /// What stands in the group.
    pub fn items(&self) -> Vec<Item> {
        let mut rows: Vec<Item> = self.rows.iter().map(|at| Item::Call(*at)).collect();
        let again = self.again.iter();
        rows.extend(again.map(|at| match Some(*at) == self.first {
            true => Item::Again(*at),
            false => Item::Call(*at),
        }));
        rows.sort_by_key(|item| match item {
            Item::Call(at) | Item::Again(at) => *at,
            _ => 0,
        });
        let more = rows.len().saturating_sub(ROWS);
        let summary = (!self.folded.is_empty()).then_some(Item::Summary);
        let counted = (more > 0).then_some(Item::More(more));
        let shown = rows.into_iter().skip(more);
        summary.into_iter().chain(counted).chain(shown).collect()
    }

    /// The call whose row the summary took over.
    pub fn first(&self) -> Option<usize> {
        self.first
    }

    /// The calls the summary holds, in the order they were made.
    pub fn folded(&self) -> Vec<usize> {
        let mut folded = self.folded.clone();
        folded.sort_unstable();
        folded
    }

    /// Those of them that run now.
    pub fn runs_again(&self) -> &[usize] {
        &self.again
    }

    /// Takes the group as it is after the reply's work was divided anew: calls it no longer has
    /// are let go of, wherever they were.
    fn refit(&mut self, group: &Calls, tools: Tools) {
        let has = |at: &usize| group.shown.binary_search(at).is_ok();
        self.rows.retain(has);
        self.folded.retain(has);
        self.loose.retain(has);
        self.again.retain(has);
        let known: HashSet<usize> = self.rows.iter().chain(&self.folded).copied().collect();
        let new = group.shown.iter().filter(|at| !known.contains(at));
        self.rows.extend(new);
        self.rows.sort_unstable();
        self.read = group.shown.len();
        if !self.first.is_some_and(|first| self.folded.contains(&first)) {
            self.first = self.folded.first().copied();
        }
        self.recount(tools);
    }

    fn recount(&mut self, tools: Tools) {
        let settled = self.folded.iter().filter(|at| !self.loose.contains(at));
        self.settled = Tally::of(settled.filter_map(|at| Some((*at, tools(*at)?))));
    }

    /// Has what the summary counts, the calls that are done and those that may still change, added
    /// up by `with`.
    pub fn count<R>(&self, tools: Tools, with: impl FnOnce(&[&Tally]) -> R) -> R {
        let loose = self.loose.iter();
        let loose = Tally::of(loose.filter_map(|at| Some((*at, tools(*at)?))));
        with(&[&self.settled, &loose])
    }
}

/// The folds of a part of the work, by its groups.
#[derive(Debug, Default)]
pub struct Folds {
    groups: HashMap<SharedString, Fold>,
    /// The division of the work they were last brought up to.
    division: u64,
}

impl Folds {
    /// Brings them up to `groups`. `touched` are the calls that changed, by their groups, `last` the
    /// group whose latest call keeps its row, and `division` moves as the work is divided anew.
    pub fn follow(
        &mut self,
        groups: &[Group],
        touched: &HashMap<usize, Vec<usize>>,
        last: Option<usize>,
        division: u64,
        now: Now,
    ) {
        let divided = std::mem::replace(&mut self.division, division) != division;
        for (at, group) in groups.iter().enumerate() {
            let Entry::Calls(calls) = &group.entry else {
                continue;
            };
            if calls.shown.is_empty() {
                continue;
            }
            let touched = touched.get(&at).map(Vec::as_slice).unwrap_or_default();
            let known = self.groups.get_mut(&group.key);
            let settled = known.as_ref().is_some_and(|fold| !fold.is_live());
            if settled && touched.is_empty() && !divided {
                continue;
            }
            let fold = match known {
                Some(fold) => fold,
                None => self.groups.entry(group.key.clone()).or_default(),
            };
            if divided {
                fold.refit(calls, now.tools);
            }
            fold.follow(calls, touched, last == Some(at), now);
        }
    }

    pub fn of(&self, group: &str) -> Option<&Fold> {
        self.groups.get(group)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        model::{ActivityStatus, Agent, Block, Message},
        work::{tally::Summary, timeline::tool_at},
    };
    use serde_json::json;

    const DONE: &str = "complete";
    const RUNS: &str = "running";

    /// A running reply with a call for each of these, which stand so.
    fn reply(calls: &[(&str, &str)]) -> Message {
        let blocks: Vec<_> = calls
            .iter()
            .map(|(id, status)| {
                json!({ "type": "activity", "text": "Bash", "tool": { "id": id, "category": "tool",
                    "name": "Run command", "status": status } })
            })
            .collect();
        serde_json::from_value(json!({ "id": "r", "role": "assistant", "status": "running",
            "createdAt": "", "blocks": blocks }))
        .unwrap()
    }

    /// A group's fold as a reply goes on, by the names of its calls.
    #[derive(Default)]
    struct Kept {
        fold: Fold,
        open: HashSet<&'static str>,
        before: Option<Message>,
    }

    impl Kept {
        fn items(&mut self, message: Message, last: bool) -> Vec<String> {
            let all: Vec<usize> = (0..message.blocks.len()).collect();
            let calls = Calls {
                all: all.clone(),
                shown: all.clone(),
            };
            let changed = |at: &usize| {
                let before = self.before.as_ref();
                let before = before.and_then(|before| before.blocks.get(*at));
                before.is_some_and(|before| *before != message.blocks[*at])
            };
            let touched: Vec<usize> = all.into_iter().filter(changed).collect();
            let open = |tool: &Tool| self.open.contains(tool.id.as_ref());
            let now = Now {
                tools: &|at| tool_at(&message, at),
                reply: message.status,
                open: &open,
            };
            self.fold.follow(&calls, &touched, last, now);
            let name = |at: usize| tool_at(&message, at).unwrap().id.to_string();
            let items = self.fold.items().into_iter().map(|item| match item {
                Item::Summary => {
                    let folded: Vec<String> = self.fold.folded().into_iter().map(name).collect();
                    let first = name(self.fold.first().unwrap());
                    format!("{first}: {}", folded.join(" "))
                }
                Item::More(more) => format!("{more} more"),
                Item::Call(at) => name(at),
                Item::Again(at) => format!("{} again", name(at)),
            });
            let items = items.collect();
            self.before = Some(message);
            items
        }

        fn label(&self) -> String {
            let message = self.before.as_ref().unwrap();
            let count = |tallies: &[&Tally]| Summary::of(tallies, message.status, |_| Vec::new());
            self.fold.count(&|at| tool_at(message, at), count).label()
        }
    }

    #[test]
    fn each_running_call_has_a_row_and_the_latest_keeps_its_own_until_the_agent_moves_on() {
        let mut group = Kept::default();
        assert_eq!(group.items(reply(&[("a", RUNS)]), true), ["a"]);
        // Done, it stays until another starts.
        assert_eq!(group.items(reply(&[("a", DONE)]), true), ["a"]);
        let two = [("a", DONE), ("b", RUNS)];
        assert_eq!(group.items(reply(&two), true), ["a: a", "b"]);
        assert_eq!(group.label(), "Ran 1 command");
        let three = [("a", DONE), ("b", RUNS), ("c", RUNS)];
        assert_eq!(group.items(reply(&three), true), ["a: a", "b", "c"]);
        let done = [("a", DONE), ("b", DONE), ("c", DONE)];
        assert_eq!(group.items(reply(&done), true), ["a: a b", "c"]);
        // The agent wrote something: the group is over.
        assert_eq!(group.items(reply(&done), false), ["a: a b c"]);
        assert_eq!(group.label(), "Ran 3 commands");
    }

    #[test]
    fn a_folded_call_stays_folded_whatever_folds_first() {
        let mut group = Kept::default();
        let calls = [("a", RUNS), ("b", DONE), ("c", RUNS)];
        assert_eq!(group.items(reply(&calls), true), ["b: b", "a", "c"]);
        // The summary stays where it is as an earlier call joins it.
        let calls = [("a", DONE), ("b", DONE), ("c", RUNS)];
        assert_eq!(group.items(reply(&calls), true), ["b: a b", "c"]);
    }

    #[test]
    fn a_row_the_reader_opened_stays_until_they_close_it() {
        let mut group = Kept::default();
        group.open.insert("a");
        group.items(reply(&[("a", RUNS)]), true);
        let two = [("a", DONE), ("b", RUNS)];
        assert_eq!(group.items(reply(&two), true), ["a", "b"]);
        assert_eq!(group.items(reply(&two), false), ["a", "b"]);
        group.open.clear();
        assert_eq!(group.items(reply(&two), false), ["a: a", "b"]);
    }

    #[test]
    fn rows_past_the_sixth_are_counted() {
        let mut group = Kept::default();
        let names = ["a", "b", "c", "d", "e", "f", "g", "h", "i"];
        let calls: Vec<_> = names.iter().map(|name| (*name, RUNS)).collect();
        assert_eq!(
            group.items(reply(&calls), true),
            ["3 more", "d", "e", "f", "g", "h", "i"]
        );
        let calls: Vec<_> = names
            .iter()
            .map(|name| (*name, if *name < "e" { DONE } else { RUNS }))
            .collect();
        assert_eq!(
            group.items(reply(&calls), true),
            ["a: a b c d", "e", "f", "g", "h", "i"]
        );
    }

    #[test]
    fn a_folded_call_has_a_row_again_while_it_runs_again() {
        let mut group = Kept::default();
        let with = |status, agents: &[(&'static str, ActivityStatus)]| {
            let mut reply = reply(&[("agents", status), ("b", RUNS)]);
            let Block::Activity(activity) = &mut reply.blocks[0] else {
                panic!("it is a call");
            };
            let tool = activity.tool.as_mut().unwrap();
            tool.category = crate::model::Category::Agent;
            tool.name = "Sub-agents".into();
            tool.agents = agents
                .iter()
                .map(|(id, status)| Agent {
                    id: (*id).into(),
                    status: *status,
                    ..Agent::default()
                })
                .collect();
            reply
        };
        let (done, runs) = (ActivityStatus::Complete, ActivityStatus::Running);
        assert_eq!(
            group.items(with(DONE, &[("x", done)]), true),
            ["agents: agents", "b"]
        );
        assert_eq!(group.label(), "Worked with 1 sub-agent");
        let more = with(RUNS, &[("x", done), ("y", runs)]);
        assert_eq!(
            group.items(more, true),
            ["agents: agents", "agents again", "b"]
        );
        assert_eq!(group.label(), "Working with 2 sub-agents");
        let over = with(DONE, &[("x", done), ("y", done)]);
        assert_eq!(group.items(over, true), ["agents: agents", "b"]);
        assert_eq!(group.label(), "Worked with 2 sub-agents");
    }

    #[test]
    fn a_group_divided_anew_keeps_what_folded() {
        let message = reply(&[("a", DONE), ("b", DONE), ("c", DONE), ("d", RUNS)]);
        let group = |shown: &[usize]| {
            let shown = shown.to_vec();
            let all = shown.clone();
            [Group {
                key: "tools:a".into(),
                entry: Entry::Calls(Calls { all, shown }),
                stamp: 0,
            }]
        };
        let now = Now {
            tools: &|at| tool_at(&message, at),
            reply: Status::Running,
            open: &|_| false,
        };
        let mut folds = Folds::default();
        let mut follow = |shown: &[usize], last, division| {
            folds.follow(&group(shown), &HashMap::new(), last, division, now);
            let fold = folds.of("tools:a").unwrap();
            (fold.items(), fold.folded(), fold.first())
        };
        let whole = follow(&[0, 1, 2, 3], Some(0), 0);
        assert_eq!(whole.0, [Item::Summary, Item::Call(3)]);
        // A steer after the second call.
        let before = follow(&[0, 1], None, 1);
        assert_eq!((before.0, before.1), (vec![Item::Summary], vec![0, 1]));
        // A call that showed among them all along belongs to a sub-agent after all.
        let without = follow(&[1], None, 2);
        assert_eq!((without.1, without.2), (vec![1], Some(1)));
    }

    #[test]
    fn a_folded_call_whose_outcome_comes_late_is_counted_as_it_ended() {
        let mut group = Kept::default();
        let three = |status| reply(&[("a", DONE), ("b", status), ("c", RUNS)]);
        assert_eq!(group.items(three("unknown"), true), ["a: a b", "c"]);
        assert_eq!(group.label(), "2 commands");
        assert_eq!(group.items(three("complete"), true), ["a: a b", "c"]);
        assert_eq!(group.label(), "Ran 2 commands");
        group.items(three("error"), true);
        assert_eq!(group.label(), "2 commands");
    }
}
