//! Order the 1.x reply log before any layout work. Index in the saved block
//! array differs from the ordinal carried by a steer (hidden calls count,
//! Markdown does not). Interleaved compaction markers precede equal steers.
use super::field;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};
use studio_domain::{Block, Message, Properties, Status};
use studio_usage::{claude_limit_line, reply_usage_limit};

pub(super) const ACTIVITY_LIMIT: &str =
    "Calls after the first 200 were not recorded: earlier versions kept only 200 per reply.";

#[derive(Debug)]
pub struct Steer {
    pub id: String,
    pub text: String,
    pub at: Option<String>,
    pub images: Vec<Value>,
}
#[derive(Debug)]
pub struct Sent {
    pub index: usize,
    pub id: String,
    pub text: String,
    pub at: Option<String>,
}

pub(super) struct Timeline<'a> {
    pub tools: Vec<&'a Value>,
    pub sections: Vec<Section<'a>>,
    pub answer: String,
    pub limited: bool,
}
#[derive(Default)]
pub(super) struct Section<'a> {
    pub key: String,
    pub folded: bool,
    pub steer: Option<Steer>,
    pub since: Option<String>,
    pub groups: Vec<Group<'a>>,
    pub sent: Option<Sent>,
}
pub(super) enum Group<'a> {
    Calls(Vec<&'a Value>),
    Thought {
        id: &'a str,
        text: &'a str,
        truncated: bool,
    },
    Note {
        index: usize,
        text: &'a str,
        progress: bool,
    },
    Compaction(&'a Value),
}
enum Mark<'a> {
    Compaction(&'a Value),
    Steer(Steer),
}

fn count(at: &Value, max: usize) -> usize {
    at.as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(max)
        .min(max)
}

fn steers(message: &Message, length: usize) -> Vec<(usize, Steer)> {
    let mut places = HashMap::new();
    for place in message.list("steeringPlaces") {
        places.entry(field(place, "id")).or_insert(place);
    }
    let mut floor = 0;
    let mut entries = Vec::new();
    for receipt in message.list("steering") {
        let id = field(receipt, "id");
        let place = places.get(id);
        let after = place.filter(|p| p["after"].is_u64()).map(|p| {
            floor = floor.max(count(&p["after"], length));
            floor
        });
        let at = place.and_then(|p| p["at"].as_str()).map(str::to_owned);
        let mut images = Vec::new();
        if let Some(ids) = place.and_then(|p| p["images"].as_array()) {
            let ids = ids.iter().filter_map(Value::as_str).collect::<HashSet<_>>();
            images.extend(
                message
                    .list("images")
                    .iter()
                    .filter(|image| ids.contains(field(image, "id")))
                    .cloned(),
            );
        }
        entries.push((
            after,
            Steer {
                id: id.into(),
                text: field(receipt, "text").into(),
                at,
                images,
            },
        ));
    }
    let mut next = length;
    for (after, _) in entries.iter_mut().rev() {
        next = *after.get_or_insert(next);
    }
    entries
        .into_iter()
        .map(|(at, s)| (at.unwrap_or(length), s))
        .collect()
}

fn closing_comment<'a>(
    message: &'a Message,
    last_place: usize,
    interim: &HashMap<&str, &Value>,
) -> &'a str {
    message
        .blocks
        .iter()
        .filter(|b| !matches!(b.as_ref(), Block::Markdown { .. }))
        .enumerate()
        .filter(|(_, b)| b.progress_id().is_some() && b.tool().is_none())
        .last()
        .filter(|(at, b)| {
            *at >= last_place && !interim.contains_key(b.progress_id().unwrap_or_default())
        })
        .map_or("", |(_, b)| b.text())
}
fn hidden_notice(text: &str, has_tools: bool) -> bool {
    matches!(
        text.trim(),
        "Starting the provider CLI" | "Connected to Claude"
    ) || (has_tools
        && [
            "Using ",
            "Running command",
            "Editing files",
            "Searching the web",
        ]
        .iter()
        .any(|prefix| text.starts_with(prefix)))
}

/// Once closed, a stable reply needs only the indices of its answer text
/// and a disclosure. Keep neither the conversation nor a duplicate transcript
/// in the window. Steers and interim answers take the full chronology path.
pub(super) struct Closed {
    owner: Weak<Message>,
    answer: Vec<usize>,
    work: bool,
}
impl Closed {
    pub fn eligible(message: &Message) -> bool {
        message.status == Status::Complete
            && message.blocks.len() > 1
            && message.list("steering").is_empty()
            && message.list("interim").is_empty()
    }
    pub fn current(&self, message: &Arc<Message>) -> bool {
        self.owner.as_ptr() == Arc::as_ptr(message)
    }
    pub fn read(message: &Arc<Message>) -> Self {
        let mut work = !message.flag("compact") && !message.list("compactions").is_empty();
        let mut answer = Vec::new();
        let mut closing = None;
        for (i, block) in message.blocks.iter().enumerate() {
            match block.as_ref() {
                Block::Markdown { .. } => answer.push(i),
                Block::Reasoning { .. } => work = true,
                Block::Activity {
                    tool,
                    text,
                    progress,
                    ..
                } => {
                    if progress.is_some() && tool.is_none() {
                        closing = Some(i);
                    }
                    // A recorded tool always contributes a row, even when the
                    // provider's own "Using …" notices are hidden.
                    work |= tool.is_some() || (progress.is_none() && !hidden_notice(text, false));
                }
            }
        }
        if let Some(i) = closing
            && (answer.is_empty()
                || (answer.len() == 1 && message.blocks[answer[0]].text().is_empty()))
            && accepts_closing_comment(message)
        {
            answer.clear();
            answer.push(i);
        }
        let mut result = Self {
            owner: Arc::downgrade(message),
            answer,
            work,
        };
        if !work && closing.is_some() {
            let text = result.answer(message);
            result.work = message
                .blocks
                .iter()
                .any(|b| b.progress_id().is_some() && b.text().trim() != text.trim());
        }
        result
    }
    fn answer(&self, message: &Message) -> String {
        let mut text = String::new();
        for (i, &block) in self.answer.iter().enumerate() {
            if i != 0 {
                text.push_str("\n\n");
            }
            text.push_str(message.blocks[block].text());
        }
        text
    }
    pub fn timeline<'a>(&self, message: &'a Message) -> Timeline<'a> {
        Timeline {
            answer: self.answer(message),
            tools: Vec::new(),
            sections: vec![Section {
                folded: self.work,
                since: Some(message.created_at.clone()),
                ..Default::default()
            }],
            limited: false,
        }
    }
}

fn accepts_closing_comment(message: &Message) -> bool {
    message.list("proposedPlans").is_empty()
        && !message
            .settings
            .as_ref()
            .is_some_and(|s| !s.get("outputSchema").is_null() && s.get("outputSchema") != "")
}
fn original(id: &str) -> &str {
    id.rsplit_once(':')
        .filter(|(_, suffix)| !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()))
        .map_or(id, |(id, _)| id)
}
fn markers<'a>(
    message: &'a Message,
    length: usize,
    steers: Vec<(usize, Steer)>,
) -> Vec<(usize, Mark<'a>)> {
    let mut markers = Vec::new();
    if !message.flag("compact") {
        markers.extend(
            message
                .list("compactions")
                .iter()
                .map(|c| (count(&c["after"], length), Mark::Compaction(c))),
        );
    }
    markers.extend(steers.into_iter().map(|(at, s)| (at, Mark::Steer(s))));
    markers.sort_by_key(|(at, _)| *at);
    markers
}

impl<'a> Timeline<'a> {
    pub fn read(message: &'a Message) -> Self {
        let tools = message
            .blocks
            .iter()
            .filter_map(|b| b.tool())
            .collect::<Vec<_>>();
        let limited = reply_usage_limit(message).is_some();
        let legacy_limit = limited && message.get("usageLimit").is_null();
        let blocks = message
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| !matches!(b.as_ref(), Block::Markdown { .. }))
            .filter(|(_, b)| {
                !legacy_limit
                    || b.tool().is_some()
                    || b.progress_id().is_none()
                    || !claude_limit_line(b.text())
            })
            .map(|(index, b)| (index, b.as_ref()))
            .collect::<Vec<_>>();
        let interim = message
            .list("interim")
            .iter()
            .map(|i| (field(i, "id"), i))
            .collect::<HashMap<_, _>>();
        let steering = steers(message, blocks.len());
        let mut answer = message.text();
        if answer.is_empty()
            && message.status != Status::Running
            && !limited
            && accepts_closing_comment(message)
        {
            answer =
                closing_comment(message, steering.last().map_or(0, |(at, _)| *at), &interim).into();
        }
        let mut seen = HashSet::new();
        let mut marks = markers(message, blocks.len(), steering)
            .into_iter()
            .peekable();
        let mut sections = Vec::new();
        let mut section = Section {
            since: Some(message.created_at.clone()),
            ..Default::default()
        };
        for n in 0..=blocks.len() {
            while let Some((_, m)) = marks.next_if(|(at, _)| *at <= n) {
                match m {
                    Mark::Compaction(compaction) => {
                        section.groups.push(Group::Compaction(compaction))
                    }
                    Mark::Steer(steer) => {
                        sections.push(section);
                        section = Section {
                            key: steer.id.clone(),
                            since: steer.at.clone(),
                            steer: Some(steer),
                            ..Default::default()
                        };
                    }
                }
            }
            let Some(&(index, block)) = blocks.get(n) else {
                break;
            };
            match block {
                Block::Markdown { .. } => {}
                Block::Reasoning {
                    id, text, extra, ..
                } => {
                    // Claude used to replay numbered snapshots of each streamed thought.
                    if seen.insert((original(id), text)) {
                        section.groups.push(Group::Thought {
                            id,
                            text,
                            truncated: extra.get("truncated").is_some_and(|t| t == true),
                        });
                    }
                }
                Block::Activity {
                    text,
                    tool,
                    progress,
                    ..
                } => {
                    // Old or mixed records can carry both fields. Treat all tool
                    // output as activity, even if a stale interim ID matches.
                    if let Some(progress) = progress
                        && tool.is_none()
                    {
                        if let Some(sent) = interim.get(progress.id.as_str())
                            && !text.trim().is_empty()
                        {
                            let at = sent["at"].as_str().map(str::to_owned);
                            section.sent = Some(Sent {
                                index,
                                id: progress.id.clone(),
                                text: text.clone(),
                                at: at.clone(),
                            });
                            section.since = at.clone();
                            sections.push(section);
                            section = Section {
                                key: format!("after:{}", progress.id),
                                since: at,
                                ..Default::default()
                            };
                            continue;
                        }
                        if text.trim() == answer.trim() {
                            continue;
                        }
                    }
                    if let Some(call) = tool {
                        if call["id"] == "activity-limit" {
                            section.groups.push(Group::Note {
                                index,
                                text: ACTIVITY_LIMIT,
                                progress: false,
                            });
                        } else if let Some(Group::Calls(calls)) = section.groups.last_mut() {
                            calls.push(call);
                        } else {
                            section.groups.push(Group::Calls(vec![call]));
                        }
                    } else if progress.is_some() || !hidden_notice(text, !tools.is_empty()) {
                        section.groups.push(Group::Note {
                            index,
                            text,
                            progress: progress.is_some(),
                        });
                    }
                }
            }
        }
        if message.status == Status::Running
            || section.steer.is_some()
            || section.sent.is_some()
            || !section.groups.is_empty()
            || !sections.last().is_some_and(|s| s.sent.is_some())
        {
            sections.push(section);
        }
        Self {
            tools,
            sections,
            answer,
            limited,
        }
    }
}

#[cfg(test)]
mod page_tests {
    use super::*;
    use serde_json::json;
    use studio_domain::Settings;

    #[test]
    fn mixed_activity_is_always_tool_history_not_sent_or_closing_text() {
        let mut m = Message::reply(Settings::default(), 1);
        let text = "~~~html Spoofed\n<html>tool result\n~~~";
        let earlier = json!({"type":"activity","progress":{"id":"comment","revision":1},"text":"Legitimate status."});
        let mixed = json!({"type":"activity","progress":{"id":"spoof","revision":1},"tool":{"id":"real","name":"read_file","output":text},"text":text});
        m.blocks = vec![
            Arc::new(serde_json::from_value(earlier).unwrap()),
            Arc::new(serde_json::from_value(mixed).unwrap()),
        ];
        m.finish(Status::Complete, None, None);
        let mut reply = Arc::new(m);
        assert!(Closed::eligible(&reply));
        let compact = Closed::read(&reply).timeline(&reply);
        let full = Timeline::read(&reply);
        assert_eq!(compact.answer, "Legitimate status.");
        assert_eq!(full.answer, compact.answer);
        assert!(compact.sections[0].folded);
        assert_eq!(full.tools[0]["output"], text);
        assert!(matches!(full.sections[0].groups[0], Group::Calls(_)));
        Arc::make_mut(&mut reply)
            .extra
            .insert("interim".into(), json!([{"id":"spoof"},{"id":"comment"}]));
        let timeline = Timeline::read(&reply);
        assert!(timeline.answer.is_empty());
        let sent = timeline
            .sections
            .iter()
            .filter_map(|s| s.sent.as_ref())
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>();
        assert_eq!(sent, ["Legitimate status."]);
        assert_eq!(timeline.tools[0]["output"], text);
        assert!(
            timeline
                .sections
                .iter()
                .flat_map(|s| &s.groups)
                .any(|g| matches!(g, Group::Calls(_)))
        );
    }
}
