use super::*;
use serde_json::json;

const RUN: &str = "d0000000-0000-4000-8000-0000000000d1";
const OTHER: &str = "d0000000-0000-4000-8000-0000000000d2";

fn map(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        other => panic!("{other} is no message"),
    }
}

/// The changes as they are written, each as its JSON, in no order of their own: that is the fields'.
fn written(before: Value, now: Value) -> Vec<String> {
    let changes = differ(&map(before), &map(now));
    sorted(changes.iter().map(|change| json!(change)))
}
fn sorted(changes: impl IntoIterator<Item = Value>) -> Vec<String> {
    let mut changes: Vec<_> = changes.into_iter().map(|one| one.to_string()).collect();
    changes.sort();
    changes
}

/// Makes what changed in `before`, as it comes back from a file.
fn made(before: &Value, now: &Value) -> Value {
    let changes = differ(&map(before.clone()), &map(now.clone()));
    let text = serde_json::to_string(&changes).unwrap();
    let changes: Vec<Change> = serde_json::from_str(&text).unwrap();
    let mut message = before.clone();
    make(&mut message, &changes).expect("its changes are of this message");
    message
}

fn reply(run: &str, blocks: Value) -> Value {
    json!({"id": format!("m-{run}"), "role": "assistant", "runId": run, "blocks": blocks, "status": "running"})
}

/// A chat's file with these messages, and where each of them is in it.
fn chat(messages: &[Value]) -> String {
    // A long history before them, and text after them.
    let first =
        json!({"id": "m0", "role": "user", "blocks": [{"type": "markdown", "text": "é 😀"}]});
    let mut all = vec![first];
    all.extend(messages.iter().cloned());
    format!(
        r#"{{"id":"a", "title":"\u00e9","messages":{}, "updatedAt":"2027-01-01T00:00:00.000Z"}}"#,
        Value::Array(all)
    )
}

fn message_of(chat: &str, run: &str) -> Value {
    let chat: Value = serde_json::from_str(chat).unwrap();
    let messages = chat["messages"].as_array().unwrap();
    let own = messages.iter().find(|message| message["runId"] == run);
    own.cloned().expect("the chat holds the reply")
}

#[test]
fn a_save_names_what_is_new_and_nothing_else() {
    let call = |revision: u64, elapsed: u64| json!({"type": "activity", "text": "Run", "order": 0, "tool": {"id": "t1", "revision": revision, "elapsedMs": elapsed, "command": "cargo test", "facts": []}});
    // A command ran on.
    assert_eq!(
        written(
            json!({"blocks": [call(1, 0)], "status": "running"}),
            json!({"blocks": [call(2, 15_000)], "status": "running"}),
        ),
        sorted([
            json!([["blocks", 0, "tool", "elapsedMs"], 15_000]),
            json!([["blocks", 0, "tool", "revision"], 2]),
        ])
    );
    // A call came, a field came and another one went.
    assert_eq!(
        written(
            json!({"blocks": [call(1, 0)], "backgroundWait": 1}),
            json!({"blocks": [call(1, 0), call(3, 9)], "usage": {"input": 1}}),
        ),
        sorted([
            json!([["backgroundWait"]]),
            json!([["blocks", 1], call(3, 9)]),
            json!([["usage"], {"input": 1}]),
        ])
    );
    // A text that is written on, and one that is another.
    let said = "All that it said until now, in letters as é and 😀";
    assert_eq!(
        written(
            json!({"blocks": [{"text": said}], "error": "Short"}),
            json!({"blocks": [{"text": format!("{said}. And then some.")}], "error": "Other"}),
        ),
        sorted([
            json!([["blocks", 0, "text"], said.len(), ". And then some."]),
            json!([["error"], "Other"]),
        ])
    );
    // A list that got shorter, and a value of another kind.
    assert_eq!(
        written(
            json!({"blocks": [1, 2, 3], "plan": {"steps": []}}),
            json!({"blocks": [1, 5], "plan": null}),
        ),
        sorted([
            json!([["blocks", 1], 5]),
            json!([["blocks", 2]]),
            json!([["plan"], null]),
        ])
    );
    assert!(written(json!({"a": [1.5]}), json!({"a": [1.5]})).is_empty());
}

#[test]
fn a_text_is_cut_only_between_its_letters() {
    let same = "x".repeat(40);
    for (was, is) in [
        // Letters that begin with the same bytes.
        ("é", "è"),
        ("😀", "😁"),
        ("aé", "a"),
        ("", "é"),
        ("日本", "日本語"),
    ] {
        let (was, is) = (format!("{same}{was}"), format!("{same}{is}"));
        assert_eq!(
            made(&json!({"text": was}), &json!({"text": is})),
            json!({"text": is})
        );
    }
}

/// Where the items of a list moved on by one, each of them is another one than before.
#[test]
fn what_would_be_longer_than_the_value_itself_is_that_value() {
    let item =
        |n: usize| json!({"id": n, "name": format!("Item {n}"), "done": n.is_multiple_of(2)});
    let list = |from: usize| (from..from + 200).map(item).collect::<Vec<_>>();
    let (before, now) = (
        json!({"id": "m", "agents": list(0)}),
        json!({"id": "m", "agents": list(1)}),
    );
    let changes = differ(&map(before.clone()), &map(now.clone()));
    assert_eq!(
        changes,
        [Change::Is(
            vec![Step::Field("agents".into())],
            json!(list(1))
        )]
    );
    assert_eq!(made(&before, &now), now);
    // A message of which everything is another.
    let fields = |from: u64| {
        let fields = (from..from + 100).map(|n| (format!("field{n}"), json!(n)));
        Value::Object(fields.collect())
    };
    let changes = differ(&map(fields(0)), &map(fields(50)));
    assert_eq!(changes, [Change::Is(Vec::new(), fields(50))]);
    assert_eq!(made(&fields(0), &fields(50)), fields(50));
}

/// A generator of its own, the same at each run.
struct Random(u64);
impl Random {
    fn below(&mut self, below: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % below
    }
    fn text(&mut self) -> String {
        let letters = ["a", "é", "😀", "\"", "\\", "\n", " word", "日", "\u{0}"];
        let length = self.below(60);
        (0..length)
            .map(|_| letters[self.below(letters.len() as u64) as usize])
            .collect()
    }
    fn value(&mut self, depth: u64) -> Value {
        match self.below(if depth == 0 { 5 } else { 8 }) {
            0 => Value::Null,
            1 => (self.below(3) == 0).into(),
            2 => self.below(1_000).into(),
            3 => json!(self.below(1_000) as f64 / 7.0),
            4 => self.text().into(),
            5 => (0..self.below(6)).map(|_| self.value(depth - 1)).collect(),
            _ => {
                let fields = (0..self.below(6))
                    .map(|_| (format!("f{}", self.below(8)), self.value(depth - 1)));
                Value::Object(fields.collect())
            }
        }
    }
    /// The value as it may be a moment later: most of it as it was.
    fn later(&mut self, value: &Value, depth: u64) -> Value {
        match value {
            _ if self.below(12) == 0 => self.value(depth),
            Value::String(text) => match self.below(4) {
                0 => format!("{text}{}", self.text()).into(),
                1 => {
                    let text: String = text.chars().take(self.below(50) as usize).collect();
                    text.into()
                }
                _ => value.clone(),
            },
            Value::Array(list) => {
                let mut list: Vec<Value> = list
                    .iter()
                    .map(|value| self.later(value, depth.saturating_sub(1)))
                    .collect();
                match self.below(6) {
                    0 => list.truncate(self.below(4) as usize),
                    1 => list.insert(0, self.value(1)),
                    2 | 3 => list.push(self.value(1)),
                    _ => {}
                }
                Value::Array(list)
            }
            Value::Object(fields) => {
                let mut later = Map::new();
                for (name, value) in fields {
                    if self.below(10) > 0 {
                        later.insert(name.clone(), self.later(value, depth.saturating_sub(1)));
                    }
                }
                if self.below(4) == 0 {
                    later.insert(format!("f{}", self.below(8)), self.value(1));
                }
                Value::Object(later)
            }
            other => other.clone(),
        }
    }
}

#[test]
fn what_changed_makes_the_later_state_of_any_message() {
    let mut random = Random(0x2545_F491_4F6C_DD1D);
    let mut changed = 0;
    for _ in 0..20_000 {
        let before = loop {
            let value = random.value(4);
            if value.is_object() {
                break value;
            }
        };
        let now = loop {
            let value = random.later(&before, 4);
            if value.is_object() {
                break value;
            }
        };
        assert_eq!(made(&before, &now), now, "{before}");
        changed += usize::from(before != now);
    }
    assert!(changed > 10_000);
}

/// A line that adds these changes to the message of `run` in this chat.
fn line(chat: &str, run: &str, changes: Vec<Change>) -> Vec<u8> {
    let at = place(chat, run).unwrap();
    let (run, of) = (run.to_owned(), digest(&chat[at.0..at.1]));
    let addition = Addition {
        run,
        at,
        of,
        changes,
    };
    addition.line().unwrap()
}

/// Three saves of one reply and one of another in the same chat, and the chat as each left it.
fn saves() -> (String, Vec<Vec<u8>>, Vec<[Value; 2]>) {
    let (first, second) = (reply(RUN, json!([])), reply(OTHER, json!([{"text": "é"}])));
    let own = chat(&[first.clone(), second.clone()]);
    let said = |text: &str| json!([{"type": "markdown", "text": text}]);
    let states = [
        (RUN, reply(RUN, said("One 😀"))),
        (OTHER, reply(OTHER, said("Two"))),
        (RUN, reply(RUN, said("One 😀 and more"))),
        (RUN, reply(RUN, said("Another"))),
    ];
    let mut now = [first, second];
    let (mut lines, mut left) = (Vec::new(), vec![now.clone()]);
    for (run, state) in states {
        let held = &mut now[usize::from(run == OTHER)];
        let changes = differ(&map(held.clone()), &map(state.clone()));
        lines.push(line(&own, run, changes));
        *held = state;
        left.push(now.clone());
    }
    (own, lines, left)
}

#[test]
fn a_chat_is_what_its_file_holds_with_what_was_added_since() {
    let (own, lines, left) = saves();
    let all = lines.concat();
    let mut ends = 0;
    for (saves, stands) in left.iter().enumerate() {
        ends += saves.checked_sub(1).map_or(0, |last| lines[last].len());
        let (additions, whole) = read(&all[..ends]);
        assert_eq!((additions.len(), whole), (saves, ends as u64));
        let (now, all) = with(own.clone(), &additions);
        assert!(all);
        assert_eq!(message_of(&now, RUN), stands[0]);
        assert_eq!(message_of(&now, OTHER), stands[1]);
        // All around these messages is as the file has it, to the letter.
        assert!(now.starts_with(r#"{"id":"a", "title":"\u00e9","messages":["#));
        assert!(now.ends_with(r#"], "updatedAt":"2027-01-01T00:00:00.000Z"}"#));
    }
    assert_eq!(ends, all.len());
    assert_eq!(with(own.clone(), &[]), (own, true));
}

#[test]
fn what_a_crash_cut_short_counts_for_nothing() {
    let (own, lines, left) = saves();
    let all = lines.concat();
    let whole_ones = |upto: usize| {
        let mut ends = 0;
        let whole = lines.iter().take_while(|line| {
            ends += line.len();
            ends <= upto
        });
        whole.count()
    };
    for cut in 0..=all.len() {
        // The power went, and the disk has nothing or zeros for what it had yet to write.
        for behind in [&b""[..], &[0; 40]] {
            let lines = [&all[..cut], behind].concat();
            let (additions, whole) = read(&lines);
            let saves = whole_ones(cut);
            assert_eq!(additions.len(), saves, "cut at {cut}");
            assert!(whole <= cut as u64);
            let (now, _) = with(own.clone(), &additions);
            assert_eq!(message_of(&now, RUN), left[saves][0]);
            assert_eq!(message_of(&now, OTHER), left[saves][1]);
        }
    }
}

/// A folder that somebody put back from before can have another chat in a file of the same name, and one that
/// is as long by chance.
#[test]
fn what_was_added_to_a_message_is_for_no_other() {
    let (own, lines, left) = saves();
    let (additions, _) = read(&lines.concat());
    let last = &left[lines.len()];
    for (was, is, stays) in [
        // No messages at all, the reply of another run, and one with another word.
        ("m-d0000000", "{\"d0000000", None),
        ("0000000000d1", "0000000000e1", Some((OTHER, &last[1]))),
        (r#""text":"é""#, r#""text":"è""#, Some((RUN, &last[0]))),
    ] {
        let other = own.replace(was, is);
        assert!(other != own && other.len() == own.len(), "{was}");
        let (now, all) = with(other.clone(), &additions);
        assert!(!all);
        // What was added to the message that is as it was counts.
        let Some((run, added)) = stays else {
            assert_eq!(now, other);
            continue;
        };
        assert_eq!(message_of(&now, run), *added);
        let read = |text: &str| serde_json::from_str::<Value>(text).unwrap()["messages"].clone();
        let (now, other) = (read(&now), read(&other));
        let differ = (0..3).filter(|at| now[*at] != other[*at]).count();
        assert_eq!(differ, 1, "{was}");
    }
    let longer = format!(" {own}");
    assert_eq!(with(longer.clone(), &additions), (longer, false));
}

#[test]
fn a_change_that_is_none_of_the_message_s_counts_for_nothing_nor_does_what_follows_it() {
    let (own, _, _) = saves();
    let line = |changes: Value| line(&own, RUN, serde_json::from_value(changes).unwrap());
    let good = line(json!([[["blocks", 0], {"text": "Good"}]]));
    let after = line(json!([[["blocks", 1], {"text": "After"}]]));
    for odd in [
        json!([[["status"], "odd"], [["blocks", 5], 1]]),
        json!([[["status"], "odd"], [["nowhere", "field"], 1]]),
        json!([[["status"], "odd"], [["nowhere"]]]),
        json!([[["status"], "odd"], [["blocks", 1]]]),
        json!([[["status"], "odd"], [["status"], 99, "more"]]),
        json!([[["status"], "odd"], [["blocks"], 0, "more"]]),
        json!([[["status"], "odd"], [["status", 0], 1]]),
    ] {
        let lines = [good.clone(), line(odd.clone()), after.clone()].concat();
        let (additions, _) = read(&lines);
        assert_eq!(additions.len(), 3);
        let (chat, all) = with(own.clone(), &additions);
        assert!(!all);
        let now = message_of(&chat, RUN);
        assert_eq!(now["blocks"], json!([{"text": "Good"}]), "{odd}");
        assert_eq!(now["status"], "running");
        // Whoever would add to it is told.
        let at = additions[0].at;
        let (text, of) = (&own[at.0..at.1], &additions[0].of);
        let made = |count: usize| message(text, of, additions.iter().take(count)).unwrap();
        assert!(made(1).1 && !made(2).1 && !made(3).1);
        assert_eq!(made(3).0, now);
    }
}

/// scripts/chat-additions.ts reads chats for the checks that drive a real build. Both read these alike
/// (src/lib/chat-additions.test.ts).
#[test]
fn the_cases_it_shares_with_the_scripts_are_read_so() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("cases.json")).unwrap();
    assert!(cases.len() > 5);
    for case in &cases {
        let text = |field: &str| case[field].as_str().unwrap().to_owned();
        let (additions, _) = read(text("lines").as_bytes());
        let (now, _) = with(text("own"), &additions);
        let now: Value = serde_json::from_str(&now).unwrap();
        assert_eq!(now, case["now"], "{}", case["case"]);
    }
}
