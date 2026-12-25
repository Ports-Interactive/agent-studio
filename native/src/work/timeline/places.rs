//! Where a reply shows what its agent sent the user on the way (src/lib/shown-places.ts): files,
//! visuals and the images Codex draws. Each shows once: where a text of the agent's marks its place, a
//! message to the user, else the answer, else the last of its comments to do so; and where none does,
//! below the call that sent it, so that the work goes on under it. Once the reply ended that folds away
//! with its work, unless the answer, or a message to the user, was the next thing the agent wrote: then
//! it follows that. An image Codex drew follows the answer then in any case: its agent is told of no
//! marker for one, and it may be what the user asked for.
//!
//! An answer that shows nothing leaves the last comment that placed something in sight, as a message to
//! the user: a reply often ends with a short word on what it reported in full before.
use super::said::answer;
use crate::{
    model::{ActivityStatus, Block, Category, Message, Tool, limits::limit_of},
    text::{Marker, MarkerKind, markers_in},
};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    rc::Rc,
};

/// What calls one after the other sent, by their blocks.
#[derive(Clone, Debug, PartialEq)]
pub struct Stand {
    /// The first of the calls, which names it.
    pub first: usize,
    /// The call it stands below: the last of them, or a hook that ran for it.
    pub after: usize,
    pub markers: Vec<Marker>,
}

/// Where in a reply's work, or after a message to its user, something shows. The answer has the rest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Places {
    /// What comments place, by their blocks.
    pub comments: Vec<(usize, Vec<Marker>)>,
    pub stands: Vec<Stand>,
    /// What follows messages to the user that no text of the reply places, by their blocks.
    pub messages: BTreeMap<usize, Vec<Marker>>,
    /// The comment that shows as a message to the user, though its agent sent it as none.
    pub report: Option<usize>,
}

/// The markers of the comments of a reply, read again once one says something else: it is asked with
/// everything the reply reports.
#[derive(Debug, Default)]
pub struct Marked(HashMap<usize, (u64, usize, Rc<[Marker]>)>);

impl Marked {
    fn of(&mut self, at: usize, revision: u64, text: &str) -> Rc<[Marker]> {
        match self.0.get(&at) {
            Some((of, long, markers)) if (*of, *long) == (revision, text.len()) => markers.clone(),
            _ => {
                let markers: Rc<[Marker]> = markers_in(text).into();
                self.0.insert(at, (revision, text.len(), markers.clone()));
                markers
            }
        }
    }
}

/// A comment, or a message to the user (`told`).
struct Text {
    at: usize,
    told: bool,
    markers: Rc<[Marker]>,
}

/// What nothing has placed yet.
struct Left(HashSet<Marker>);

impl Left {
    fn take(&mut self, markers: &[Marker]) -> Vec<Marker> {
        let own = markers.iter().filter(|marker| self.0.remove(marker));
        own.cloned().collect()
    }
}

fn marker(kind: MarkerKind, id: &gpui_kit::SharedString) -> Marker {
    Marker {
        kind,
        id: id.clone(),
    }
}

impl Places {
    pub fn of(message: &Message, marked: &mut Marked) -> Self {
        let mut places = Self::default();
        let files = message.files();
        if files.is_empty() && message.visualizations.is_empty() {
            return places;
        }
        let running = message.is_running();
        let settings = message.settings.as_ref();
        // The answer of a structured reply is its JSON, which everything the reply showed follows.
        if !running && settings.is_some_and(|settings| settings.output_schema.is_some()) {
            return places;
        }
        let answer = answer(message);
        let own = answer.trim();
        let (mut texts, mut shows) = (Vec::new(), Vec::new());
        for (at, block) in message.blocks.iter().enumerate() {
            let Block::Activity(activity) = block else {
                continue;
            };
            match (&activity.tool, &activity.progress) {
                (Some(tool), _) if shows_user(tool) => shows.push(at),
                (None, Some(progress)) => {
                    let text = activity.text.trim();
                    // The answer is recorded among the comments too, as it was written.
                    if text.is_empty() || text == own {
                        continue;
                    }
                    texts.push(Text {
                        at,
                        told: message.interim.iter().any(|told| told.id == progress.id),
                        markers: marked.of(at, progress.revision, &activity.text),
                    });
                }
                _ => {}
            }
        }

        let visuals: Vec<Marker> = message
            .visualizations
            .iter()
            .map(|visual| marker(MarkerKind::Visual, &visual.id))
            .collect();
        let groups = files
            .iter()
            .map(|group| marker(MarkerKind::Files, &group.id));
        let mut left = Left(visuals.iter().cloned().chain(groups).collect());
        for text in texts.iter().filter(|text| text.told) {
            left.take(&text.markers);
        }
        let answered = !left.take(&markers_in(&answer)).is_empty();
        for text in texts.iter().rev().filter(|text| !text.told) {
            let markers = left.take(&text.markers);
            if !markers.is_empty() {
                places.comments.push((text.at, markers));
            }
        }
        places.comments.reverse();

        // Images Codex drew, which stay with the answer.
        let mut drawn = 0;
        let mut standing = HashMap::new();
        for (marker, at) in calls_of(message, &shows, visuals) {
            if !left.0.contains(&marker) {
                continue;
            }
            let drew = tool_of(&message.blocks[at]).is_some_and(draws);
            match texts.iter().find(|text| text.at > at) {
                Some(next) if next.told => {
                    let follows = places.messages.entry(next.at).or_default();
                    follows.push(marker.clone());
                }
                next if running || (next.is_some() && !drew) => {
                    standing.insert(at, marker.clone());
                }
                _ => {
                    drawn += usize::from(drew);
                    continue;
                }
            }
            left.0.remove(&marker);
        }
        places.stands = stands(&message.blocks, &shows, &standing);

        let ended = !running && limit_of(message).is_none();
        let shows_no_more = !answered && left.0.len() == drawn;
        if ended && shows_no_more && message.interim.is_empty() {
            places.report = places.comments.pop().map(|(at, _)| at);
        }
        places
    }

    /// What the comment in the block at `at` places.
    pub fn of_comment(&self, at: usize) -> Option<&[Marker]> {
        let found = self.comments.iter().find(|(comment, _)| *comment == at)?;
        Some(&found.1)
    }

    /// What shows in the work, which the answer leaves out.
    pub fn in_work(&self) -> impl Iterator<Item = &Marker> {
        let comments = self.comments.iter().flat_map(|(_, markers)| markers);
        comments.chain(self.stands.iter().flat_map(|stand| &stand.markers))
    }
}

/// Whether a call of the reply's own agent shows the user something in the reply: files, a visual, or an
/// image Codex drew (`showsUser` in src/lib/activity.ts).
pub fn shows_user(tool: &Tool) -> bool {
    let own = tool.name.strip_prefix("mcp__agent_studio__");
    let named = matches!(
        own.unwrap_or(&tool.name),
        "send_files" | "compare_files" | "visualize"
    );
    let child = tool.parent_id.as_ref().is_some_and(|id| !id.is_empty());
    !child && (named || draws(tool))
}

/// Whether it is Codex's own image generation.
fn draws(tool: &Tool) -> bool {
    tool.operation.as_deref() == Some("generateImage")
}

fn tool_of(block: &Block) -> Option<&Tool> {
    match block {
        Block::Activity(activity) => activity.tool.as_deref(),
        _ => None,
    }
}

/// The call that showed each thing, by its block. A group of files names its call, without what the
/// CLI's records have before it (`claude:toolu_…`, `codex:<thread>:<call>`). What names none, a visual,
/// the files of a Gemini chat and those a Codex chat showed before 2026-12-24, was shown by the other
/// calls in their order, where there are as many of each.
fn calls_of(message: &Message, shows: &[usize], visuals: Vec<Marker>) -> Vec<(Marker, usize)> {
    let files = message.files();
    let named: HashMap<&str, usize> = files
        .iter()
        .enumerate()
        .map(|(number, group)| (group.tool_id.as_ref(), number))
        .collect();
    let of = |number: usize| marker(MarkerKind::Files, &files[number].id);
    let mut found = Vec::new();
    // Calls that name nothing, and whether each is done.
    let (mut drew, mut sent) = (Vec::new(), Vec::new());
    for at in shows {
        let Some(tool) = tool_of(&message.blocks[*at]) else {
            continue;
        };
        let last = tool.id.rsplit(':').next().unwrap_or_default();
        let group = named.get(tool.id.as_ref()).or_else(|| named.get(last));
        match (group, tool.status) {
            (Some(group), _) => found.push((of(*group), *at)),
            (None, ActivityStatus::Running | ActivityStatus::Complete) => {
                let calls = match tool.name.ends_with("visualize") {
                    true => &mut drew,
                    false => &mut sent,
                };
                calls.push((*at, tool.status == ActivityStatus::Complete));
            }
            _ => {}
        }
    }
    let nameless = |group: &&&crate::model::SentFiles| {
        let of = &group.tool_id;
        of.starts_with("send_files-") || of.starts_with("compare_files-")
    };
    let nameless = files.iter().filter(nameless);
    let nameless = nameless.map(|group| marker(MarkerKind::Files, &group.id));
    let pairs = [(visuals, drew), (nameless.collect(), sent)];
    for (markers, calls) in pairs {
        let done = calls.iter().filter(|(_, done)| *done);
        let last = done.clone().next_back().or(calls.last());
        match (&markers[..], last) {
            // The only one is its last call's, however often its agent showed it anew.
            ([only], Some((at, _))) => found.push((only.clone(), *at)),
            _ if (done.count()..=calls.len()).contains(&markers.len()) => {
                let calls = calls.into_iter().map(|(at, _)| at);
                found.extend(markers.into_iter().zip(calls));
            }
            _ => {}
        }
    }
    found.sort_by_key(|(_, at)| *at);
    found
}

/// What `standing` calls showed, below the last of the calls that sent it one after the other: two
/// comparisons sent together stand together. The hooks that ran for a call stay above.
fn stands(blocks: &[Block], shows: &[usize], standing: &HashMap<usize, Marker>) -> Vec<Stand> {
    // A hook, a note of the call's own and the answer stand for nothing the agent did between two.
    let passes = |block: &Block| match block {
        Block::Markdown { .. } => true,
        Block::Reasoning(_) => false,
        Block::Activity(activity) => match &activity.tool {
            Some(tool) => tool.category == Category::Hook,
            None => activity.progress.is_none(),
        },
    };
    let mut stands = Vec::new();
    let mut shows = shows.iter().copied().peekable();
    if standing.is_empty() {
        return stands;
    }
    while let Some(first) = shows.next() {
        let (mut at, mut after) = (first, first);
        let mut markers = Vec::new();
        loop {
            markers.extend(standing.get(&at).cloned());
            let mut next = at + 1;
            while let Some(block) = blocks.get(next).filter(|block| passes(block)) {
                if tool_of(block).is_some() {
                    after = next;
                }
                next += 1;
            }
            if shows.next_if_eq(&next).is_none() {
                break;
            }
            (at, after) = (next, next);
        }
        if !markers.is_empty() {
            stands.push(Stand {
                first,
                after,
                markers,
            });
        }
    }
    stands
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn tool(id: &str, name: &str, more: Value) -> Value {
        let mut tool = json!({ "id": id, "name": name, "revision": 1, "category": "tool",
            "status": "complete" });
        let more = more.as_object().cloned().unwrap_or_default();
        tool.as_object_mut().unwrap().extend(more);
        json!({ "type": "activity", "text": name, "tool": tool })
    }

    fn send(id: &str) -> Value {
        let id = format!("claude:toolu_{id}");
        tool(&id, "mcp__agent_studio__compare_files", json!({}))
    }

    fn draw(id: &str, status: &str) -> Value {
        let id = format!("claude:toolu_{id}");
        let more = json!({ "status": status });
        tool(&id, "mcp__agent_studio__visualize", more)
    }

    fn run(id: &str) -> Value {
        let more = json!({ "operation": "command" });
        tool(&format!("claude:toolu_{id}"), "Run command", more)
    }

    fn hook(id: &str) -> Value {
        tool(id, "PostToolUse hook", json!({ "category": "hook" }))
    }

    fn said(id: &str, text: &str) -> Value {
        json!({ "type": "activity", "text": text, "progress": { "id": id, "revision": 1 } })
    }

    fn answered(text: &str) -> Value {
        json!({ "type": "markdown", "text": text })
    }

    fn group(id: &str, tool: &str) -> Value {
        json!({ "id": id, "revision": 1, "runId": "run", "toolId": tool, "files": [
            { "index": 0, "name": "a.png", "mediaType": "image/png", "bytes": 1 }] })
    }

    /// Groups that name the calls of `send`.
    fn sent(ids: &[&str]) -> Value {
        let groups = ids.iter().map(|id| group(id, &format!("toolu_{id}")));
        json!({ "sentFiles": groups.collect::<Vec<_>>() })
    }

    fn visuals(of: &[(&str, u64)]) -> Value {
        let visuals = of.iter().map(|(id, revision)| {
            json!({ "id": id, "revision": revision, "title": id, "source": "<p>1</p>" })
        });
        json!(visuals.collect::<Vec<_>>())
    }

    fn mark(id: &str) -> String {
        format!("<!-- files:{id} -->")
    }

    fn reply(status: &str, blocks: Vec<Value>, more: Value) -> Message {
        let mut reply = json!({ "id": "reply", "role": "assistant", "status": status,
            "createdAt": "2026-12-24T12:00:00.000Z", "runId": "run", "blocks": blocks });
        let more = more.as_object().cloned().unwrap_or_default();
        reply.as_object_mut().unwrap().extend(more);
        serde_json::from_value(reply).unwrap()
    }

    fn places(message: &Message) -> Places {
        Places::of(message, &mut Marked::default())
    }

    fn ids(markers: &[Marker]) -> String {
        let ids = markers.iter().map(|marker| marker.id.as_ref());
        ids.collect::<Vec<_>>().join(" ")
    }

    /// What stands below which block.
    fn below(message: &Message) -> Vec<(usize, String)> {
        let stands = places(message).stands.into_iter();
        stands
            .map(|stand| (stand.after, ids(&stand.markers)))
            .collect()
    }

    fn commented(message: &Message) -> Vec<(usize, String)> {
        let comments = places(message).comments.into_iter();
        comments.map(|(at, own)| (at, ids(&own))).collect()
    }

    #[test]
    fn it_stands_below_the_call_that_sent_it_while_no_text_places_it() {
        let blocks = vec![run("1"), send("crown"), run("2")];
        let message = reply("running", blocks, sent(&["crown"]));
        assert_eq!(below(&message), [(1, "crown".to_owned())]);
        let places = places(&message);
        let within: Vec<_> = places.in_work().map(|marker| marker.id.as_ref()).collect();
        assert_eq!(within, ["crown"]);
    }

    #[test]
    fn what_one_call_after_the_other_sent_stands_together_below_the_hooks_of_the_last() {
        let note = json!({ "type": "activity", "text": "Using mcp__agent_studio__compare_files" });
        let thought = json!({ "type": "reasoning", "id": "t", "revision": 1, "text": "Hm.",
            "truncated": false });
        let mut blocks = vec![send("a"), hook("h1"), note, send("b"), hook("h2"), run("1")];
        blocks.extend([send("c"), thought, send("d")]);
        let all = sent(&["a", "b", "c", "d"]);
        let message = reply("running", blocks.clone(), all.clone());
        let expected = [(4, "a b"), (6, "c"), (8, "d")].map(|(at, ids)| (at, ids.to_owned()));
        assert_eq!(below(&message), expected);
        // Once a text places the first, the others keep the stand they had.
        blocks.push(said("p1", &format!("Here is the first:\n\n{}", mark("a"))));
        let stand = places(&reply("running", blocks, all)).stands.remove(0);
        assert_eq!((stand.first, stand.after), (0, 4));
        assert_eq!(ids(&stand.markers), "b");
    }

    #[test]
    fn a_comment_shows_what_it_marks_and_the_last_to_mark_it_has_it() {
        let first = format!("First look:\n\n{}\n\nMore soon.", mark("a"));
        let mut blocks = vec![send("a"), said("p1", &first), run("1")];
        let message = |blocks: &[Value]| reply("running", blocks.to_vec(), sent(&["a"]));
        assert_eq!(commented(&message(&blocks)), [(1, "a".to_owned())]);
        assert_eq!(below(&message(&blocks)), []);
        let anew = format!("Sent anew:\n\n{}\n\n{}", mark("a"), mark("unknown"));
        blocks.push(said("p2", &anew));
        assert_eq!(commented(&message(&blocks)), [(3, "a".to_owned())]);
        // A marker in a sentence, a quote or a code block places nothing.
        let mark = mark("a");
        let inert = format!("See {mark} here.\n\n> {mark}\n\n```text\n{mark}\n```");
        blocks.push(said("p3", &inert));
        assert_eq!(commented(&message(&blocks)), [(3, "a".to_owned())]);
    }

    #[test]
    fn the_answer_has_what_it_marks_and_what_was_sent_right_before_it() {
        let end = format!("Done.\n\n{}", mark("placed"));
        let mut blocks = vec![send("early"), said("p1", "The crowns still differ.")];
        blocks.extend([send("late"), run("1"), said("p2", &end)]);
        let all = sent(&["placed", "early", "late"]);
        // While the reply runs, the comment may yet be one of many: both stand below their calls.
        let expected = [(0, "early"), (2, "late")].map(|(at, ids)| (at, ids.to_owned()));
        assert_eq!(
            below(&reply("running", blocks.clone(), all.clone())),
            expected
        );
        // The answer is recorded among the comments too, and is none of them.
        blocks.push(answered(&end));
        let message = reply("complete", blocks, all);
        assert_eq!(below(&message), [(0, "early".to_owned())]);
        assert_eq!(commented(&message), []);
        assert_eq!(places(&message).report, None);
    }

    #[test]
    fn what_no_recorded_call_sent_shows_with_the_answer() {
        // As this computer follows a reply of another whose earlier calls it does not have.
        let light = reply("complete", vec![answered("Done.")], sent(&["a"]));
        assert_eq!(places(&light), Places::default());
        let missing = reply("running", vec![run("1"), send("replaced")], sent(&["a"]));
        assert_eq!(places(&missing), Places::default());
        let none = reply("running", vec![send("a")], json!({}));
        assert_eq!(places(&none), Places::default());
    }

    #[test]
    fn the_last_report_stays_in_sight_where_the_answer_shows_nothing() {
        let sketch = format!("A sketch:\n\n{}", mark("sketch"));
        let report = format!("The oak is committed:\n\n{}", mark("oak"));
        let end = "The oak is on GitHub now.";
        let mut blocks = vec![send("sketch"), said("p1", &sketch), send("oak")];
        blocks.extend([said("p2", &report), run("push"), said("p3", end)]);
        let all = || sent(&["sketch", "oak"]);
        let with = |end: Value| {
            let mut blocks = blocks.clone();
            blocks.push(end);
            blocks
        };
        let message = reply("complete", with(answered(end)), all());
        assert_eq!(places(&message).report, Some(3));
        assert_eq!(commented(&message), [(1, "sketch".to_owned())]);
        // One that is limited keeps its work in sight, one that runs shows it, and an answer that shows
        // something has the last word.
        let mut limited = all();
        limited["usageLimit"] = json!({ "revision": 1, "text": "Limit reached" });
        assert_eq!(
            places(&reply("error", blocks.clone(), limited)).report,
            None
        );
        assert_eq!(
            places(&reply("running", blocks.clone(), all())).report,
            None
        );
        let placing = with(answered(&format!("On GitHub.\n\n{}", mark("oak"))));
        assert_eq!(places(&reply("complete", placing, all())).report, None);
        let mut last = blocks.clone();
        last.insert(5, send("last"));
        last.push(answered(end));
        let three = sent(&["sketch", "oak", "last"]);
        assert_eq!(places(&reply("complete", last, three)).report, None);
    }

    #[test]
    fn a_message_to_the_user_has_what_it_marks_and_what_was_sent_right_before_it() {
        let told = format!("Deployed.\n\n{}", mark("b"));
        let mut blocks = vec![send("a"), send("b"), said("m1", &told), run("1"), send("c")];
        let mut more = sent(&["a", "b", "c"]);
        more["interim"] = json!([{ "id": "m1" }]);
        let message = reply("running", blocks.clone(), more.clone());
        let follows = places(&message).messages;
        assert_eq!(follows.len(), 1);
        assert_eq!(ids(&follows[&2]), "a");
        assert_eq!(below(&message), [(4, "c".to_owned())]);
        // A comment never takes what a message shows, nor stands as one beside it.
        let again = format!("Again:\n\n{}\n\n{}", mark("b"), mark("c"));
        blocks.extend([said("p1", &again), answered("All done.")]);
        let message = reply("complete", blocks, more);
        assert_eq!(commented(&message), [(5, "c".to_owned())]);
        assert_eq!(places(&message).report, None);
    }

    #[test]
    fn visuals_and_files_that_name_no_call_are_found_by_their_order() {
        let mut blocks = vec![
            draw("1", "complete"),
            tool("gemini:x", "send_files", json!({})),
            run("1"),
            draw("failed", "error"),
            draw("2", "complete"),
            run("2"),
        ];
        let red = json!({ "visualizations": visuals(&[("first", 1), ("second", 1)]),
            "sentFiles": [group("red", "send_files-2")] });
        let message = reply("running", blocks.clone(), red);
        let expected = [(1, "first red"), (4, "second")].map(|(at, ids)| (at, ids.to_owned()));
        assert_eq!(below(&message), expected);
        // One drawn anew under its id stands below its last call; of several, none can be told.
        let one = json!({ "visualizations": visuals(&[("first", 2)]) });
        let message = reply("running", blocks.clone(), one.clone());
        assert_eq!(below(&message), [(4, "first".to_owned())]);
        blocks.extend([draw("3", "complete"), run("3"), draw("4", "running")]);
        let message = reply("running", blocks.clone(), one);
        assert_eq!(below(&message), [(6, "first".to_owned())]);
        let two = json!({ "visualizations": visuals(&[("first", 2), ("second", 1)]) });
        assert_eq!(below(&reply("running", blocks, two)), []);
    }

    #[test]
    fn the_calls_of_codex_are_found_by_what_they_are_called() {
        let blocks = vec![
            tool(
                "codex:thread:ig_1",
                "Generate image",
                json!({ "operation": "generateImage" }),
            ),
            run("1"),
            tool("codex:thread:exec-7", "compare_files", json!({})),
            run("2"),
        ];
        let groups = json!({ "sentFiles": [group("generated-ig_1", "codex:thread:ig_1"),
            group("pair", "exec-7")] });
        let expected = [(0, "generated-ig_1"), (2, "pair")].map(|(at, id)| (at, id.to_owned()));
        let message = reply("running", blocks.clone(), groups.clone());
        assert_eq!(below(&message), expected);
        // Its agent cannot place what it drew, which the answer has once the reply ended.
        let ends = |said: Value| {
            let more = [said, run("3"), answered("Saved.")];
            let blocks = blocks.iter().cloned().chain(more).collect();
            reply("complete", blocks, groups.clone())
        };
        let message = ends(said("p1", "Saving it to the folder."));
        assert_eq!(below(&message), [(2, "pair".to_owned())]);
        // That stands for no word of the answer's: the last report stays in sight all the same.
        let report = ends(said("p1", &format!("The two:\n\n{}", mark("pair"))));
        assert_eq!(places(&report).report, Some(4));
        assert_eq!(below(&report), []);
    }

    #[test]
    fn a_structured_reply_has_its_files_after_the_json() {
        let mut more = sent(&["a"]);
        more["settings"] = json!({ "provider": "claude", "outputSchema": "{}" });
        let blocks = vec![
            send("a"),
            said("p1", "Checking."),
            answered(r#"{"ok":true}"#),
        ];
        assert_eq!(places(&reply("complete", blocks, more)), Places::default());
    }

    #[test]
    fn a_comment_is_read_again_only_once_it_says_something_else() {
        let mut marked = Marked::default();
        let read = marked.of(1, 1, &mark("a"));
        assert!(Rc::ptr_eq(&read, &marked.of(1, 1, &mark("a"))));
        assert_eq!(ids(&marked.of(1, 2, &mark("b"))), "b");
    }
}
