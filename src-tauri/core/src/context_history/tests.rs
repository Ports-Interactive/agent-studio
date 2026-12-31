use super::{
    sources::{records, tells, Source},
    *,
};
use serde_json::{json, Value};
use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
};

const AGENT: usize = Kind::Agent as usize;
const INSTRUCTIONS: usize = Kind::Instructions as usize;
const MEMORY: usize = Kind::Memory as usize;
const FILES: usize = Kind::Files as usize;
const COMMANDS: usize = Kind::Commands as usize;
const TALK: usize = Kind::Talk as usize;

/// The moment `second` seconds into the fixtures' day.
fn at(second: i64) -> i64 {
    1_798_416_000_000 + second * 1000
}

fn stamp(second: i64) -> String {
    format!("2026-12-28T00:{:02}:{:02}.000Z", second / 60, second % 60)
}

fn file(lines: &[Value]) -> tempfile::NamedTempFile {
    let file = tempfile::Builder::new()
        .suffix(".jsonl")
        .tempfile()
        .unwrap();
    adds(file.path(), lines);
    file
}

fn adds(path: &Path, lines: &[Value]) {
    let mut file = File::options().append(true).open(path).unwrap();
    for line in lines {
        writeln!(file, "{line}").unwrap();
    }
}

fn asks(second: i64, text: &str) -> Value {
    let mut own = tells_it(second, text);
    own["origin"] = json!({"kind": "human"});
    own
}

/// Words nobody wrote, as the app gives a session with those of its user, or while it waits.
fn tells_it(second: i64, text: &str) -> Value {
    json!({"type": "user", "timestamp": stamp(second), "message": {"role": "user", "content": text}})
}

/// A request of `size` tokens and what was answered.
fn answers(second: i64, id: &str, size: u64, content: Value) -> Value {
    json!({"type": "assistant", "timestamp": stamp(second), "message": {
        "id": id, "model": "claude-opus-5-6", "content": content,
        "usage": {"input_tokens": 10, "cache_read_input_tokens": size - 10, "output_tokens": 400}}})
}

fn calls(id: &str, tool: &str, input: Value) -> Value {
    json!([{"type": "tool_use", "id": id, "name": tool, "input": input}])
}

fn result(second: i64, id: &str, text: &str) -> Value {
    json!({"type": "user", "timestamp": stamp(second), "message": {"role": "user", "content": [
        {"type": "tool_result", "tool_use_id": id, "content": [{"type": "text", "text": text}]}]}})
}

fn attached(second: i64, attachment: Value) -> Value {
    json!({"type": "attachment", "timestamp": stamp(second), "attachment": attachment})
}

fn compacted(second: i64) -> [Value; 2] {
    [
        json!({"type": "system", "subtype": "compact_boundary", "timestamp": stamp(second),
            "compactMetadata": {"trigger": "auto", "preTokens": 90_000}}),
        json!({"type": "user", "isCompactSummary": true, "timestamp": stamp(second),
            "message": {"role": "user", "content": "It went well. ".repeat(400)}}),
    ]
}

const NOTE: &str = "C:\\Users\\me\\.claude\\projects\\C--app\\memory\\tides.md";
const SESSION: &str = "00000000-0000-4000-8000-00000000c1a0";

fn id(at: usize) -> String {
    uuid::Uuid::from_u128(0xabc_0000 + at as u128).to_string()
}

/// These lines as Claude Code writes them, each with its id and that of the one it goes on from: the next after
/// `last` lines of before.
fn chained(lines: Vec<Value>, last: usize) -> Vec<Value> {
    let mut at = last;
    let each = lines.into_iter().map(|mut line| {
        line["sessionId"] = SESSION.into();
        // What it notes for itself has none.
        if line["type"] == "queue-operation" {
            return line;
        }
        let parent = (at > 0).then(|| id(at));
        at += 1;
        line["uuid"] = id(at).into();
        let is_boundary = line["subtype"] == "compact_boundary";
        let named = if is_boundary {
            "logicalParentUuid"
        } else {
            "parentUuid"
        };
        line[named] = parent.into();
        line
    });
    each.collect()
}

/// Two replies: the first reads a memory and a file, and the second builds, is compacted and goes on.
fn chat() -> Vec<Value> {
    let mut lines = vec![
        json!({"type": "queue-operation", "operation": "enqueue", "timestamp": stamp(9)}),
        asks(10, "When do they turn?"),
        attached(
            10,
            json!({"type": "instructions", "files": [
            {"path": "C:\\app\\CLAUDE.md", "type": "Project", "content": "Be kind. ".repeat(300)},
            {"path": NOTE.replace("tides", "MEMORY"), "type": "AutoMem", "content": "- [Tides](tides.md)"}]}),
        ),
        attached(
            10,
            json!({"type": "prompt_snapshot", "systemPrompt": ["never told of"]}),
        ),
        answers(
            12,
            "a",
            30_000,
            calls("1", "Read", json!({"file_path": NOTE})),
        ),
        result(13, "1", &"Twice a day. ".repeat(200)),
        answers(
            15,
            "b",
            32_000,
            calls(
                "2",
                "Bash",
                json!({"command": "cat src/a.rs", "description": "Read the chart"}),
            ),
        ),
        result(16, "2", &"fn draw() {}\n".repeat(1_000)),
        answers(18, "c", 40_000, json!([{"type": "text", "text": "Twice."}])),
        asks(60, "Build it."),
        answers(
            62,
            "d",
            41_000,
            calls(
                "3",
                "Bash",
                json!({"command": "cargo build", "description": "Build it"}),
            ),
        ),
        json!({"type": "assistant", "isSidechain": true, "timestamp": stamp(63), "message": {
            "id": "aside", "content": [], "usage": {"input_tokens": 900_000}}}),
        result(70, "3", &"Compiling\n".repeat(20_000)),
        answers(72, "e", 90_000, json!([{"type": "text", "text": "Built."}])),
    ];
    lines.extend(compacted(80));
    lines.push(attached(
        80,
        json!({"type": "instructions", "files": [
        {"path": "C:\\app\\CLAUDE.md", "type": "Project", "content": "Be kind. ".repeat(300)}]}),
    ));
    lines.push(answers(
        90,
        "f",
        34_000,
        json!([{"type": "text", "text": "All done."}]),
    ));
    chained(lines, 0)
}

fn asked(replies: &[i64], one: Option<usize>) -> Question {
    Question {
        replies: replies
            .iter()
            .map(|second| reply(*second, None, &[]))
            .collect(),
        one,
        ..Question::default()
    }
}

/// A reply that began and ended at these seconds, by the names of these lines.
fn reply(began: i64, ended: Option<i64>, lines: &[usize]) -> Own {
    Own {
        began: at(began),
        ended: ended.map(at),
        names: lines.iter().filter_map(|line| id_of(&id(*line))).collect(),
        ..Own::default()
    }
}

/// What the picture has at the end of a reply is what that is said to be made of.
#[track_caller]
fn agrees(own: &History, reply: usize) {
    let one = own.one.as_ref().unwrap();
    let mut all = Kinds::default();
    for part in one.begins.iter().chain(&one.parts) {
        all[part.kind] += part.size;
    }
    for (_, held) in &one.before {
        all.iter_mut().zip(held).for_each(|(all, own)| *all += own);
    }
    let (.., last) = own.replies[reply].points.last().unwrap();
    let is_near = all
        .iter()
        .zip(last)
        .all(|(one, other)| one.abs_diff(*other) < 9);
    assert!(is_near, "{all:?} is not {last:?}");
}

/// What these files of one chat tell of what is asked.
fn tell_of(files: &[&Path], provider: Provider, asked: &Question) -> Option<History> {
    let sources = files.iter().map(|file| Source {
        file: file.to_path_buf(),
        until: None,
    });
    tells(sources.collect(), provider, asked).unwrap()
}

fn told(files: &[&tempfile::NamedTempFile], provider: &str, one: Option<usize>) -> History {
    let files: Vec<&Path> = files.iter().map(|file| file.path()).collect();
    let provider = Provider::named(provider).unwrap();
    tell_of(&files, provider, &asked(&[10, 60], one)).unwrap()
}

#[test]
fn a_chat_of_claude_tells_what_it_held() {
    let file = file(&chat());
    let own = told(&[&file], "claude", Some(0));
    let requests: Vec<_> = own.replies.iter().map(|reply| reply.requests).collect();
    assert_eq!(requests, [3, 3]);
    // Every point adds up to what was measured, and the instructions stay as large.
    let points = &own.replies[0].points;
    let sums: Vec<u64> = points.iter().map(|(.., held)| held.iter().sum()).collect();
    for (sum, size) in sums.iter().zip([30_000, 32_000, 40_000]) {
        assert!(sum.abs_diff(size) <= 4, "{sums:?}");
    }
    let of = |kind: usize| {
        points
            .iter()
            .map(|(.., held)| held[kind])
            .collect::<Vec<_>>()
    };
    assert_eq!(of(INSTRUCTIONS)[0], of(INSTRUCTIONS)[2]);
    assert_eq!((of(FILES)[1], of(COMMANDS)[2]), (0, 0));
    assert!(of(MEMORY)[1] > of(MEMORY)[0] && of(FILES)[2] > 3_000);
    assert_eq!(points[0].1, 2_000);
    // What the first reply left, piece by piece.
    let one = own.one.unwrap();
    let names = |parts: &[Part]| {
        let names = parts.iter().map(|part| (part.kind, part.name.clone()));
        names.collect::<Vec<_>>()
    };
    let begins = [
        (AGENT, "System prompt and tools".to_owned()),
        (INSTRUCTIONS, "CLAUDE.md".to_owned()),
        (MEMORY, "MEMORY.md".to_owned()),
    ];
    assert_eq!(names(&one.begins), begins);
    let came = names(&one.parts);
    for part in [
        (TALK, "You"),
        (MEMORY, "tides"),
        (FILES, "Read the chart"),
        (TALK, "Thinking"),
    ] {
        assert!(came.contains(&(part.0, part.1.to_owned())), "{came:?}");
    }
    let note = one.parts.iter().find(|part| part.name == "tides").unwrap();
    assert_eq!(
        (note.path.as_deref(), note.at),
        (Some(&*NOTE.replace('\\', "/")), Some(2_000))
    );
    assert!(one.before.is_empty());
    let all = one
        .begins
        .iter()
        .chain(&one.parts)
        .map(|part| part.size)
        .sum::<u64>();
    assert!(all.abs_diff(40_000) <= 12, "{all}");
}

#[test]
fn a_compaction_begins_anew() {
    let file = file(&chat());
    let own = told(&[&file], "claude", Some(1));
    let second = &own.replies[1];
    let cut = Compacted {
        at: 0.6667,
        from: 90_000,
        to: Some(34_000),
    };
    assert_eq!((&own.replies[0].cuts, &second.cuts), (&vec![], &vec![cut]));
    assert!(second.points[1].2[COMMANDS] > 30_000);
    assert_eq!(second.points[2].2[COMMANDS], 0);
    // Nothing of the first reply is there any more, and the summary lay there first.
    let one = own.one.unwrap();
    assert!(one.before.is_empty() && one.parts.is_empty(), "{one:?}");
    assert!(one.begins.iter().any(|part| part.name == "Summary"));
}

/// However many requests a reply has, nothing is said to be at its end but what came after the last of them.
#[test]
fn what_came_before_the_end_is_said_to_have() {
    let told = [0.5, 0.123_456, 0.999_99, 1.].map(short);
    assert_eq!(told, [0.5, 0.1235, 0.9999, 1.]);
}

/// What was compacted away is nothing that a reply after it has which asked nothing.
#[test]
fn a_reply_after_a_compaction_has_nothing_of_before() {
    let lines = chat();
    let of = |lines: &[Value], replies: &[i64], one: usize| {
        let file = file(lines);
        let own = tell_of(&[file.path()], Provider::Claude, &asked(replies, Some(one)));
        own.unwrap().one.is_some()
    };
    let ended = &lines[..lines.len() - 1];
    assert!(of(ended, &[10, 60], 1) && !of(ended, &[10, 60, 95], 2));
    assert!(of(&lines, &[10, 60, 95], 2) && of(&lines[..13], &[10, 60, 65], 2));
}

#[test]
fn what_a_reply_left_is_told_of_the_next() {
    let lines = chat();
    let file = file(&lines[..12]);
    let own = told(&[&file], "claude", Some(1));
    let one = own.one.unwrap();
    let (reply, held) = one.before[0];
    assert_eq!((one.before.len(), reply), (1, 0));
    assert!(held[MEMORY] > 0 && held[FILES] > held[MEMORY]);
    // A reply that asked nothing yet has what the one before it left.
    let file = self::file(&lines[..9]);
    let own = told(&[&file], "claude", Some(1));
    assert_eq!(own.replies[1], Reply::default());
    assert!(own.one.unwrap().parts.is_empty());
}

#[test]
fn a_record_that_grows_is_gone_on_with() {
    let lines = chat();
    let file = file(&lines[..7]);
    let whole = |own: &History| {
        own.replies
            .iter()
            .map(|own| own.requests)
            .collect::<Vec<_>>()
    };
    assert_eq!(whole(&told(&[&file], "claude", None)), [2, 0]);
    // A line that is being written waits for its end.
    let mut own = File::options().append(true).open(file.path()).unwrap();
    let text = lines[8].to_string();
    write!(own, "{}", &text[..40]).unwrap();
    assert_eq!(whole(&told(&[&file], "claude", None)), [2, 0]);
    writeln!(own, "{}", &text[40..]).unwrap();
    assert_eq!(whole(&told(&[&file], "claude", None)), [3, 0]);
    // One that became another is read from its beginning, also where it is as long.
    std::fs::write(file.path(), "").unwrap();
    adds(file.path(), &lines[..5]);
    assert_eq!(whole(&told(&[&file], "claude", None)), [1, 0]);
    let text = std::fs::read_to_string(file.path()).unwrap();
    let other = text.replace(&stamp(12), &stamp(61));
    assert_eq!(text.len(), other.len());
    std::fs::write(file.path(), other).unwrap();
    assert_eq!(whole(&told(&[&file], "claude", None)), [0, 1]);
}

/// A fork has the lines it keeps with their ids and times, after something its CLI noted as it was made.
#[test]
fn a_fork_goes_on_from_where_it_was_compacted() {
    let lines = chat();
    // It has the compaction and all after it, and the one before all of the chat, gone on with since.
    let mut old = lines.clone();
    let on = answers(
        200,
        "z",
        500_000,
        json!([{"type": "text", "text": "Elsewhere."}]),
    );
    old.extend(chained(vec![asks(199, "Go on elsewhere."), on], 60));
    let noted = json!({"type": "queue-operation", "sessionId": SESSION, "timestamp": stamp(300)});
    let forks = |lines: &[Value]| {
        let all: Vec<Value> = [&noted].into_iter().chain(lines).cloned().collect();
        file(&all)
    };
    let before = file(&old);
    let kept = &lines[lines.len() - 4..];
    let whole = told(&[&file(&lines)], "claude", Some(1));
    assert_eq!(told(&[&before, &forks(kept)], "claude", Some(1)), whole);
    // One that has all of it needs nothing of the one before.
    assert_eq!(told(&[&before, &forks(&lines)], "claude", Some(1)), whole);
    // Looked at before it said anything, it comes to the same once it does.
    let own = forks(&[]);
    assert_eq!(
        told(&[&before, &own], "claude", None).replies[0].requests,
        3
    );
    // Until then it has nothing of what the one before went on with by itself, nor has a reply of its own that runs by
    // then: also where that one asks its model again while it does.
    let early = |replies: Vec<Own>| {
        let asked = Question {
            replies,
            ..Question::default()
        };
        let own = tell_of(&[before.path(), own.path()], Provider::Claude, &asked).unwrap();
        own.replies
            .iter()
            .map(|own| own.requests)
            .collect::<Vec<_>>()
    };
    let last = reply(60, Some(95), &[]);
    assert_eq!(early(vec![reply(10, None, &[]), last.clone()]), [3, 3]);
    let runs = reply(150, None, &[900]);
    assert_eq!(
        early(vec![reply(10, None, &[]), last, runs.clone()]),
        [3, 3, 0]
    );
    let named = [reply(10, Some(19), &[1]), reply(60, Some(95), &[9]), runs];
    assert_eq!(early(named.into()), [3, 3, 0]);
    adds(own.path(), kept);
    assert_eq!(told(&[&before, &own], "claude", Some(1)), whole);
}

/// Nor has a chat whose own record is not there, as before its first message or once somebody deleted it.
#[test]
fn a_fork_without_a_record_has_what_it_came_from_had_by_then() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("projects/C--app");
    std::fs::create_dir_all(&folder).unwrap();
    let text: Vec<String> = chat().iter().map(|line| format!("{line}\n")).collect();
    std::fs::write(folder.join(format!("{SESSION}.jsonl")), text.concat()).unwrap();
    let sessions = [id(77), SESSION.to_owned()];
    let of = |sessions: &[String], replies: &[Own]| {
        let asked = Question {
            replies: replies.to_vec(),
            ..Question::default()
        };
        let own = tell(dir.path(), Provider::Claude, sessions, &asked);
        let own = own.unwrap().unwrap().replies;
        own.iter().map(|own| own.requests).collect::<Vec<_>>()
    };
    let last = [reply(10, Some(19), &[])];
    assert_eq!(of(&sessions, &last), [3]);
    assert_eq!(of(&sessions[1..], &last), [6]);
    // Its first reply runs by now, in a session that has yet to write anything. What the one it came from went on with
    // before and since is none of either, whether anything has a name or not.
    for (names, own) in [(&[1][..], &[500][..]), (&[], &[])] {
        let runs = Own {
            runs: true,
            ..reply(65, None, own)
        };
        let replies = [reply(10, Some(19), names), runs];
        assert_eq!(of(&sessions, &replies), [3, 0], "{names:?}");
    }
}

/// What its user told a reply in the end is of that, and not the first of what was taken back after it.
#[test]
fn what_a_reply_was_told_in_the_end_is_its_own() {
    let lines = [
        asks(10, "When?"),
        answers(12, "a", 30_000, json!([])),
        asks(18, "And where?"),
        answers(19, "b", 31_000, json!([])),
        asks(60, "Sink it."),
        answers(62, "c", 41_000, json!([])),
    ];
    let file = file(&chained(lines.into(), 0));
    let requests = |own: Own| {
        let asked = Question {
            replies: vec![own],
            is_over: true,
            one: None,
            ..Question::default()
        };
        let own = tell_of(&[file.path()], Provider::Claude, &asked).unwrap();
        own.replies[0].requests
    };
    assert_eq!(requests(reply(10, Some(19), &[1, 3])), 2);
    // Taken back with all that came after it.
    assert_eq!(requests(reply(10, Some(12), &[1])), 1);
    // Nor does what the app tells it as it goes on begin another, and what an agent of its own does only once it ended.
    let peer = |second: i64| {
        let mut own = tells_it(second, "Here it is.");
        own["origin"] = json!({"kind": "peer", "from": "a1b2"});
        own
    };
    let plain = |second: i64| tells_it(second, "The chat you wait for has ended.");
    let lines = |second: Value| {
        [
            asks(10, "When?"),
            answers(12, "a", 30_000, json!([])),
            second,
            answers(19, "b", 31_000, json!([])),
            tells_it(60, "It is Monday."),
            asks(60, "Sink it."),
            answers(62, "c", 41_000, json!([])),
        ]
    };
    for (second, ended, count) in [
        (plain(18), Some(20), 2),
        (plain(18), None, 2),
        (plain(18), Some(13), 2),
        (peer(18), Some(20), 2),
        (peer(18), None, 2),
        (peer(18), Some(13), 1),
    ] {
        let file = self::file(&chained(lines(second).into(), 0));
        let asked = Question {
            replies: vec![reply(10, ended, &[1])],
            is_over: true,
            ..Question::default()
        };
        let own = tell_of(&[file.path()], Provider::Claude, &asked).unwrap();
        assert_eq!(own.replies[0].requests, count, "{ended:?}");
    }
}

/// Replies go by what their record calls them, and not by when the app says they began.
#[test]
fn a_reply_is_what_its_record_calls_so() {
    let lines = chat();
    let file = file(&lines);
    let of = |replies: Vec<Own>| {
        let asked = Question {
            one: Some(replies.len() - 1),
            replies,
            is_over: false,
            ..Question::default()
        };
        tell_of(&[file.path()], Provider::Claude, &asked).unwrap()
    };
    let whole = told(&[&file], "claude", Some(1));
    let named = of(vec![reply(10, None, &[1]), reply(60, None, &[9])]);
    assert_eq!(named, whole);
    // The clock was set back meanwhile, and one failed before it came to its session.
    let late = of(vec![
        reply(10, None, &[1]),
        reply(11, None, &[700]),
        reply(12, None, &[9]),
    ]);
    let requests: Vec<usize> = late.replies.iter().map(|own| own.requests).collect();
    assert_eq!(requests, [3, 0, 3]);
    assert_eq!(late.one, whole.one);
}

/// The report of something that ran begins a reply nobody asked for, which is called as the first answer to it is.
#[test]
fn a_reply_to_a_report_is_called_as_its_answer_is() {
    let mut report = asks(30, "<task-notification>It is built.</task-notification>");
    report["origin"] = json!({"kind": "task-notification"});
    let lines = [
        asks(10, "Build it."),
        answers(12, "a", 30_000, json!([])),
        report,
        answers(32, "b", 31_000, json!([])),
        answers(33, "c", 32_000, json!([])),
    ];
    let file = file(&chained(lines.into(), 0));
    let of = |replies: &[Own], others: &[usize], is_over: bool| {
        let asked = Question {
            replies: replies.to_vec(),
            others: others.iter().filter_map(|line| id_of(&id(*line))).collect(),
            is_over,
            ..Question::default()
        };
        let own = tell_of(&[file.path()], Provider::Claude, &asked).unwrap();
        own.replies
            .iter()
            .map(|own| own.requests)
            .collect::<Vec<_>>()
    };
    let both = [reply(10, Some(13), &[1]), reply(36, None, &[4])];
    assert_eq!(of(&both, &[], false), [1, 2]);
    // Taken back it is none of the one before it, which has it where no reply took it over, whether it waited or not.
    assert_eq!(of(&both[..1], &[4], true), [1]);
    assert_eq!(of(&both[..1], &[], true), [3]);
}

/// In one record a chat may go on in several ways, of which the last is the chat.
#[test]
fn what_a_chat_went_back_from_is_none_of_it() {
    let calls_of = |id: &str| {
        answers(
            62,
            id,
            40_100,
            calls(
                "9",
                "Read",
                json!({"file_path": NOTE.replace("tides", "wrong")}),
            ),
        )
    };
    let lines = chat();
    // The second reply was asked for otherwise first, and that was let go of.
    let mut went = lines[..9].to_vec();
    let mut away = chained(
        vec![
            asks(50, "Sink it."),
            calls_of("x"),
            result(63, "9", "Never. "),
        ],
        went.len() - 1,
    );
    for (at, line) in away.iter_mut().enumerate() {
        line["uuid"] = id(500 + at).into();
        if at > 0 {
            line["parentUuid"] = id(499 + at).into();
        }
    }
    went.extend(away);
    went.extend_from_slice(&lines[9..]);
    let whole = |lines: &[Value]| told(&[&file(lines)], "claude", Some(1));
    // All of it is as if that had never been.
    assert_eq!(whole(&went), whole(&lines));
    // Begun anew from its first words, it has nothing of before.
    let mut anew = lines.clone();
    let mut again = vec![asks(100, "Hello?"), answers(102, "n", 25_000, json!([]))];
    again = chained(again, 0);
    for (at, line) in again.iter_mut().enumerate() {
        line["uuid"] = id(700 + at).into();
        if at > 0 {
            line["parentUuid"] = id(699 + at).into();
        }
    }
    anew.extend(again);
    let own = whole(&anew);
    assert_eq!([own.replies[0].requests, own.replies[1].requests], [0, 1]);
    assert!(own.replies[1].cuts.is_empty());
}

/// A command somebody gave begins something as their words do, though its line names nobody. Taken back, it is none of the
/// reply before, which nothing but the record tells then.
#[test]
fn a_command_that_was_taken_back_is_none_of_the_reply_before() {
    let command = "<command-message>review</command-message>\n<command-name>/review</command-name>";
    let mut lines = vec![
        asks(10, "First."),
        answers(12, "a", 30_000, json!([])),
        tells_it(20, "<task-notification>It ran.</task-notification>"),
        answers(22, "b", 31_000, json!([])),
    ];
    lines.push(tells_it(30, command));
    lines.push(answers(32, "c", 40_000, json!([])));
    let file = file(&chained(lines, 0));
    let requests = |replies: Vec<Own>, is_over: bool| {
        let asked = Question {
            replies,
            is_over,
            ..Question::default()
        };
        let own = tell_of(&[file.path()], Provider::Claude, &asked).unwrap();
        let replies = own.replies.into_iter().map(|own| own.requests);
        replies.collect::<Vec<_>>()
    };
    // The report of what it had running is its own.
    let first = reply(10, Some(13), &[1]);
    assert_eq!(requests(vec![first.clone()], true), [2]);
    let both = vec![first, reply(30, None, &[5])];
    assert_eq!(requests(both, false), [2, 1]);
}

/// The replies of a chat that was imported are called by names of the app's own, which its record has none of. Once what it
/// went on with is taken back they have what they had, also where the last of them was cut off, or where what was sent
/// instead was stopped before its session had it.
#[test]
fn an_imported_chat_that_went_back_has_what_it_had() {
    let of_claude = chained(
        vec![
            asks(10, "First."),
            answers(12, "a", 9_000, json!([])),
            asks(20, "Second."),
            answers(22, "b", 9_500, json!([])),
            // What it had running reports, which is its own.
            tells_it(24, "<task-notification>It ran.</task-notification>"),
            answers(25, "e", 9_600, json!([])),
            asks(26, "Go on."),
            answers(42, "c", 9_800, json!([])),
            answers(44, "d", 19_000, json!([])),
        ],
        0,
    );
    let of_codex = [
        started(10, 21),
        count(12, 9_000, 1),
        started(20, 22),
        count(22, 9_500, 2),
        count(25, 9_600, 3),
        started(26, 23),
        count(42, 9_800, 4),
        count(44, 19_000, 5),
    ];
    // Only of Codex does the app know what the last was called.
    for (provider, lines, others) in [
        (Provider::Claude, &of_claude[..], None),
        (Provider::Codex, &of_codex[..], Some(23)),
    ] {
        let file = file(lines);
        let requests = |replies: &[Own]| {
            let asked = Question {
                replies: replies.to_vec(),
                others: others.and_then(|own| id_of(&id(own))).into_iter().collect(),
                is_over: true,
                ..Question::default()
            };
            let own = tell_of(&[file.path()], provider, &asked).unwrap();
            let replies = own.replies.into_iter().map(|own| own.requests);
            replies.collect::<Vec<_>>()
        };
        // The importer has a reply of Claude's begin with its first answer, and last as long as since its user asked.
        for second in [(20, Some(26)), (20, None), (22, Some(28)), (22, None)] {
            let own = [
                reply(10, Some(13), &[901]),
                reply(second.0, second.1, &[902]),
                reply(60, Some(61), &[903]),
            ];
            assert_eq!(requests(&own[..2]), [1, 2], "{provider:?} {second:?}");
            assert_eq!(requests(&own), [1, 2, 0], "{provider:?} {second:?}");
        }
    }
}

/// A compaction is something a reply had that did nothing else, and what is there after it nobody knows.
#[test]
fn an_imported_chat_that_went_back_keeps_its_compaction() {
    let mut lines = vec![asks(10, "First."), answers(12, "a", 9_000, json!([]))];
    let mut asked_for = compacted(20);
    asked_for[0]["compactMetadata"]["trigger"] = "manual".into();
    lines.extend(asked_for);
    lines.extend([asks(40, "Go on."), answers(42, "b", 9_800, json!([]))]);
    let file = file(&chained(lines, 0));
    // The importer has the reply begin with what the command said, which may be a moment later.
    for (late, wants) in [(0, [(1, 0), (0, 1)]), (1, [(1, 1), (0, 0)])] {
        let mut second = reply(20, Some(21), &[902]);
        second.began += late;
        let asked = Question {
            replies: vec![reply(10, Some(13), &[901]), second],
            one: Some(1),
            is_over: true,
            ..Question::default()
        };
        let own = tell_of(&[file.path()], Provider::Claude, &asked).unwrap();
        let told = own.replies.iter().map(|own| (own.requests, own.cuts.len()));
        assert_eq!(told.collect::<Vec<_>>(), wants);
        assert!(own.one.is_none());
    }
}

/// What came right after an imported reply is told by its order there: the importer has that begin with its first answer,
/// before which the next may have been asked already, and say that it lasted as long as since its user asked.
#[test]
fn an_imported_reply_ends_where_the_next_is_asked() {
    let of = |second: i64, cut: bool| {
        let mut lines = vec![asks(1, "First."), answers(11, "a", 9_000, json!([]))];
        if cut {
            let mut asked_for = compacted(second);
            asked_for[0]["compactMetadata"]["trigger"] = "manual".into();
            lines.extend(asked_for);
            lines.push(tells_it(second, "<command-name>/compact</command-name>"));
        } else {
            lines.push(asks(second, "Second."));
        }
        lines.push(answers(18, "b", 9_800, json!([])));
        let file = file(&chained(lines, 0));
        let asked = Question {
            replies: vec![reply(11, Some(21), &[901])],
            is_over: true,
            ..Question::default()
        };
        let own = tell_of(&[file.path()], Provider::Claude, &asked).unwrap();
        (own.replies[0].requests, own.replies[0].cuts.len())
    };
    // Queued before that was answered, sent at once, and a while after.
    assert_eq!([8, 12, 16].map(|second| of(second, false)), [(1, 0); 3]);
    assert_eq!([12, 16].map(|second| of(second, true)), [(1, 0); 2]);
}

/// Of a chat whose every reply was stopped before its session had it the record tells what was taken back alone.
#[test]
fn a_chat_that_never_reached_its_session_has_nothing_of_it() {
    let lines = [asks(30, "First."), answers(32, "a", 9_000, json!([]))];
    let file = file(&chained(lines.into(), 0));
    let stopped = reply(10, Some(11), &[901]);
    let next = |ended: Option<i64>| Own {
        runs: ended.is_none(),
        ..reply(40, ended, &[902])
    };
    for replies in [
        vec![stopped.clone()],
        vec![stopped.clone(), next(None)],
        vec![stopped, next(Some(41))],
    ] {
        let asked = Question {
            replies,
            is_over: true,
            ..Question::default()
        };
        assert_eq!(tell_of(&[file.path()], Provider::Claude, &asked), None);
    }
}

/// What a page was asked for with may be a key, and is told nobody.
#[test]
fn a_page_is_called_by_where_it_lies() {
    let fetch = json!({"url": "https://me:secret@docs.example.com/guide/tides/?token=abc#top", "prompt": "Read it"});
    let lines = [
        asks(10, "Read it."),
        answers(12, "a", 30_000, calls("1", "WebFetch", fetch)),
        result(13, "1", "Twice a day."),
        answers(15, "b", 31_000, json!([])),
    ];
    let own = told(&[&file(&chained(lines.into(), 0))], "claude", Some(0));
    let parts = own.one.unwrap().parts;
    assert!(
        parts
            .iter()
            .any(|part| part.name == "docs.example.com/guide/tides"),
        "{parts:?}"
    );
}

/// Several calls at once have their results hang on the lines of each, which goes back to nothing.
#[test]
fn the_results_of_several_calls_are_all_there() {
    let read = |id: &str, name: &str| {
        calls(
            id,
            "Read",
            json!({"file_path": NOTE.replace("tides", name)}),
        )
    };
    let mut lines = chained(
        vec![
            asks(10, "Both."),
            answers(12, "a", 30_000, read("1", "one")),
            answers(12, "a", 30_000, read("2", "two")),
            result(13, "1", &"One. ".repeat(900)),
            result(13, "2", &"Two. ".repeat(900)),
            answers(15, "b", 33_000, json!([{"type": "text", "text": "Read."}])),
        ],
        0,
    );
    lines[3]["parentUuid"] = lines[1]["uuid"].clone();
    lines[4]["parentUuid"] = lines[2]["uuid"].clone();
    let own = told(&[&file(&lines)], "claude", Some(0));
    assert_eq!(own.replies[0].requests, 2);
    let parts = own.one.unwrap().parts;
    let of = |name: &str| parts.iter().find(|part| part.name == name).unwrap().size;
    assert!(
        of("one") > 1_000 && of("one").abs_diff(of("two")) < 9,
        "{parts:?}"
    );
}

/// What a compaction kept word for word lies in the context after it as well.
#[test]
fn what_a_compaction_kept_is_there_after_it() {
    let mut lines = chat();
    // Of what was there it keeps the last answer and the call before that, with its result.
    let kept: Vec<Value> = [10, 12, 13].map(|at| lines[at]["uuid"].clone()).into();
    let boundary = lines
        .iter_mut()
        .find(|line| line["subtype"] == "compact_boundary");
    boundary.unwrap()["compactMetadata"]["preservedMessages"] = json!({"uuids": kept});
    let own = told(&[&file(&lines)], "claude", Some(1)).one.unwrap();
    let build = own.begins.iter().find(|part| part.name == "Build it");
    let plain = told(&[&file(&chat())], "claude", Some(1)).one.unwrap();
    assert!(build.is_some_and(|part| part.kind == COMMANDS && part.size > 1_000));
    assert!(!plain.begins.iter().any(|part| part.name == "Build it"));
    // It is so where the compaction stands first in the record of a fork.
    let whole = told(&[&file(&lines)], "claude", Some(1));
    let (before, after) = lines.split_at(lines.len() - 4);
    let own = told(&[&file(before), &file(after)], "claude", Some(1));
    assert_eq!(own, whole);
    // And the next compaction may keep the same once more.
    let mut again = compacted(100);
    again[0]["compactMetadata"]["preservedMessages"] = json!({"uuids": kept});
    let mut more: Vec<Value> = again.into();
    more.push(answers(110, "g", 30_000, json!([])));
    let count = lines.len() - 1;
    lines.extend(chained(more, count));
    let own = told(&[&file(&lines)], "claude", Some(1));
    agrees(&own, 1);
    let begins = own.one.unwrap().begins;
    let build = begins.iter().find(|part| part.name == "Build it");
    assert!(build.is_some_and(|part| part.size > 1_000), "{begins:?}");
}

/// What went before a message goes back stands in the record until the next one goes.
#[test]
fn what_a_chat_took_back_is_none_of_its_last_reply() {
    let file = file(&chat());
    let tell = |ended: Option<i64>, names: &[usize], is_over: bool| {
        let asked = Question {
            replies: vec![reply(10, ended, names)],
            is_over,
            one: Some(0),
            ..Question::default()
        };
        tell_of(&[file.path()], Provider::Claude, &asked).unwrap()
    };
    assert_eq!(tell(Some(19), &[], false).replies[0].requests, 6);
    // Where nobody knows when it ended, the next words were the first of what was taken back.
    assert_eq!(tell(None, &[], true), tell(Some(19), &[], true));
    assert_eq!(tell(None, &[1], true), tell(Some(19), &[], true));
    let own = tell(Some(19), &[], true);
    assert_eq!((own.replies[0].requests, own.replies[0].cuts.len()), (3, 0));
    assert_eq!(own.replies[0], told(&[&file], "claude", None).replies[0]);
    let names: Vec<String> = own
        .one
        .unwrap()
        .parts
        .into_iter()
        .map(|own| own.name)
        .collect();
    assert!(!names.contains(&"Build it".to_owned()), "{names:?}");
}

/// A message that waited goes as the reply before it ends, and is none of that, however soon it was asked.
#[test]
fn what_was_taken_back_may_have_begun_at_once() {
    let lines = [
        asks(10, "When?"),
        answers(12, "a", 30_000, json!([])),
        asks(20, "Sink it."),
        answers(20, "b", 41_000, json!([])),
    ];
    let file = file(&chained(lines.into(), 0));
    for names in [&[1][..], &[]] {
        let asked = Question {
            replies: vec![reply(10, Some(19), names)],
            is_over: true,
            one: None,
            ..Question::default()
        };
        let own = tell_of(&[file.path()], Provider::Claude, &asked).unwrap();
        assert_eq!(own.replies[0].requests, 1);
    }
}

/// Words that waited say when they were written, which is while the reply before them still asked its model.
#[test]
fn words_that_waited_take_nothing_of_the_reply_before() {
    let lines = [
        asks(10, "When?"),
        answers(13, "a", 30_000, json!([])),
        asks(12, "And then?"),
        answers(15, "b", 31_000, json!([])),
    ];
    let own = file(&chained(lines.into(), 0));
    let question = asked(&[10, 14], Some(1));
    let own = tell_of(&[own.path()], Provider::Claude, &question).unwrap();
    assert_eq!([own.replies[0].requests, own.replies[1].requests], [1, 1]);
    let parts = &own.one.as_ref().unwrap().parts;
    assert!(parts.iter().any(|part| part.name == "You"), "{parts:?}");
}

/// A compaction is of the reply it was in, as large as its CLI says it was by then.
#[test]
fn a_compaction_is_of_the_reply_it_was_in() {
    let mut lines = chat();
    // Before the second reply asked its model for the first time.
    let compacted = compacted(61);
    lines.splice(10.., chained(vec![asks(60, "Build it.")], 9));
    lines.extend(chained(compacted.into(), 10));
    let last = answers(65, "k", 8_000, json!([]));
    lines.extend(chained(vec![last], 12));
    let own = told(&[&file(&lines)], "claude", None);
    let cut = Compacted {
        at: 0.,
        from: 90_000,
        to: Some(8_000),
    };
    assert_eq!(
        (&own.replies[0].cuts, &own.replies[1].cuts),
        (&vec![], &vec![cut])
    );
}

/// Of a reply that asked its model a thousand times no more is told than can be seen, and always how full it got.
#[test]
fn the_most_there_was_is_always_told() {
    let mut lines = vec![asks(10, "Go on.")];
    let sizes: Vec<u64> = (0..5_000)
        .map(|at| if at == 1_234 { 450_000 } else { 20_000 + at })
        .collect();
    lines.extend(sizes.iter().enumerate().map(|(at, size)| {
        let mut line = answers(20, &at.to_string(), *size, json!([]));
        let time = chrono::DateTime::from_timestamp_millis(self::at(20) + at as i64 * 100);
        line["timestamp"] = time.unwrap().to_rfc3339().into();
        line
    }));
    let question = asked(&[10], None);
    let file = file(&chained(lines, 0));
    let own = tell_of(&[file.path()], Provider::Claude, &question).unwrap();
    let reply = &own.replies[0];
    let sums = reply
        .points
        .iter()
        .map(|(.., held)| held.iter().sum::<u64>());
    let (count, most) = (reply.points.len(), sums.max().unwrap());
    assert_eq!(reply.requests, 5_000);
    assert!((1_000..1_700).contains(&count), "{count}");
    assert!(most.abs_diff(450_000) < 5, "{most}");
}

/// So is how full it got after a compaction, though right before that it was fuller.
#[test]
fn the_most_after_a_compaction_is_told_too() {
    let mut told = Told::default();
    for at in 0..5_000_u64 {
        if at == 2_501 {
            told.cut(at as i64 * 100, None, &[]);
        }
        let size = match at {
            2_500 => 450_000,
            2_502 => 42_000,
            _ => 20_000 + at,
        };
        let asked = told.asks();
        told.request(asked, at as i64 * 100, size);
    }
    let own = seen(&told, &(0..5_000), 200, &[2_501]);
    assert!(own.contains(&2_500) && own.contains(&2_502), "{own:?}");
    assert!(own.len() < 210);
}

/// What nobody can make sense of is passed over, and a record that says nothing of any request tells of none.
#[test]
fn a_record_may_say_anything() {
    let huge = json!({"type": "assistant", "timestamp": stamp(12), "message": {"id": "a", "model": "m",
        "content": [], "usage": {"input_tokens": u64::MAX, "cache_read_input_tokens": 20, "output_tokens": u64::MAX}}});
    let odd = |lines: &[Value], provider: Provider| {
        let file = file(lines);
        tell_of(&[file.path()], provider, &asked(&[10], Some(0)))
    };
    assert_eq!(odd(&[], Provider::Claude), None);
    assert_eq!(
        odd(
            &[asks(11, "Hi"), huge.clone(), json!([1]), json!("x")],
            Provider::Claude
        ),
        None
    );
    let after = answers(14, "b", 20_000, json!([]));
    let own = odd(
        &chained(vec![asks(11, "Hi"), huge, after], 0),
        Provider::Claude,
    );
    assert_eq!(own.unwrap().replies[0].requests, 1);
    let far = json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "Hi"}],
        "internal_chat_message_metadata_passthrough": {"create_time": 1e300}});
    let counted = [
        payload(11, "response_item", far),
        count(12, u64::MAX, 5),
        count(13, 9_000, 9),
    ];
    assert_eq!(
        odd(&counted, Provider::Codex).unwrap().replies[0].requests,
        1
    );
    // Replies nobody could have had.
    let file = file(&chat());
    let odd = |began: i64, ended: i64| Own {
        began,
        ended: Some(ended),
        names: vec![0, u128::MAX],
        ..Own::default()
    };
    for is_over in [true, false] {
        let question = Question {
            replies: vec![odd(i64::MIN, i64::MAX), odd(i64::MAX, i64::MIN)],
            one: Some(1),
            is_over,
            ..Question::default()
        };
        let own = tell_of(&[file.path()], Provider::Claude, &question);
        assert!(own.is_some(), "{is_over}");
    }
}

/// The record of a session is one of its agent's own folder, and of that session.
#[test]
fn a_record_is_looked_for_where_its_agent_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    let (one, two) = (config.join("projects/one"), config.join("projects/two"));
    let out = dir.path().join("out");
    for folder in [&one, &two, &out] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let name = format!("{SESSION}.jsonl");
    let sessions = [SESSION.to_owned()];
    let found = || records(&config, Provider::Claude, &sessions);
    let says = |folder: &Path, session: &str| {
        let line = json!({"type": "mode", "sessionId": session});
        std::fs::write(folder.join(&name), format!("{line}\n")).unwrap();
    };
    // A folder that leads elsewhere is none of its.
    says(&out, SESSION);
    crate::linking::make_link(&out, &config.join("projects/linked"), true).unwrap();
    assert_eq!(found(), []);
    says(&one, "another");
    assert_eq!(found(), []);
    says(&one, SESSION);
    let own = one.canonicalize().unwrap().join(&name);
    assert_eq!(
        found(),
        [Source {
            file: own,
            until: None
        }]
    );
    // Of two the one that was written last.
    says(&two, SESSION);
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    let file = File::options().write(true).open(two.join(&name)).unwrap();
    file.set_modified(later).unwrap();
    let own = two.canonicalize().unwrap().join(&name);
    assert_eq!(found()[0].file, own);
    // No name is a way out of there.
    assert_eq!(
        records(&config, Provider::Claude, &["../out/a".to_owned()]),
        []
    );
}

fn payload(second: i64, kind: &str, payload: Value) -> Value {
    json!({"timestamp": stamp(second), "type": kind, "payload": payload})
}

fn message(second: i64, role: &str, kind: &str, text: &str) -> Value {
    let about = json!({"content_item_kinds": [kind], "create_time": at(second) as f64 / 1000.});
    payload(
        second,
        "response_item",
        json!({"type": "message", "role": role,
        "content": [{"type": "input_text", "text": text}],
        "internal_chat_message_metadata_passthrough": about}),
    )
}

fn count(second: i64, input: u64, all: u64) -> Value {
    payload(
        second,
        "event_msg",
        json!({"type": "token_count", "info": {
        "total_token_usage": {"total_tokens": all}, "model_context_window": 258_400,
        "last_token_usage": {"input_tokens": input, "reasoning_output_tokens": 500}}}),
    )
}

fn item(second: i64, own: Value) -> Value {
    payload(second, "response_item", own)
}

/// Something a script or a call of Codex ran, by the id Codex gives it.
fn ran(second: i64, id: &str, command: &str) -> Value {
    let own = json!({"type": "CommandExecution", "id": id, "command": ["bash", "-lc", command]});
    payload(
        second,
        "event_msg",
        json!({"type": "item_completed", "item": own}),
    )
}

fn script(second: i64, id: &str) -> Value {
    let own = json!({"type": "custom_tool_call", "call_id": id, "name": "exec", "input": "run()"});
    item(second, own)
}

fn printed(second: i64, id: &str, text: &str) -> Value {
    let output = json!([{"type": "input_text", "text": text}]);
    let own = json!({"type": "custom_tool_call_output", "call_id": id, "output": output});
    item(second, own)
}

/// Pieces by their kinds and names.
type Names = Vec<(usize, String)>;

/// What the reply at `one` left: its pieces of before and its own.
fn left(lines: &[Value], one: usize) -> (Names, Names, One) {
    let own = told(&[&file(lines)], "codex", Some(one)).one.unwrap();
    let names = |parts: &[Part]| {
        let names = parts.iter().map(|part| (part.kind, part.name.clone()));
        names.collect::<Vec<_>>()
    };
    (names(&own.begins), names(&own.parts), own)
}

/// Its answer stands before the count of the request it is to, which held nothing of that.
#[test]
fn a_request_of_codex_holds_what_came_before_its_answer() {
    let notes = |name: &str| format!("/home/me/.codex/memories/{name}.md");
    let read = format!("cat {} {}", notes("tides"), notes("winds"));
    let mut lines = vec![
        message(
            10,
            "user",
            "user.text",
            "## Memory issue\nWhen do they turn?",
        ),
        item(11, json!({"type": "reasoning"})),
        script(12, "1"),
        ran(12, "exec-1", &read),
        count(12, 9_000, 9_600),
        printed(14, "1", &"Twice a day. ".repeat(300)),
    ];
    let (begins, parts, _) = left(&lines, 0);
    // What the words of its user are they say themselves, however they begin.
    assert!(
        parts.contains(&(TALK, "You".into())) && begins.len() == 1,
        "{begins:?}"
    );
    assert!(!parts.iter().any(|(kind, _)| *kind == MEMORY), "{parts:?}");
    // The next one has both of what the call read, each with its half.
    lines.extend([
        item(16, json!({"type": "reasoning"})),
        count(17, 11_000, 21_000),
    ]);
    let (_, parts, one) = left(&lines, 0);
    let of = |name: &str| {
        one.parts
            .iter()
            .find(|part| part.name == name)
            .unwrap()
            .size
    };
    assert!(
        of("winds") > 500 && of("tides").abs_diff(of("winds")) < 20,
        "{parts:?}"
    );
    let all: u64 = one
        .begins
        .iter()
        .chain(&one.parts)
        .map(|part| part.size)
        .sum();
    assert!(all.abs_diff(11_000) < 5, "{all}");
}

/// Of several calls at once each has what it ran itself.
#[test]
fn calls_of_codex_at_once_keep_apart() {
    let call = |second, id: &str| {
        let own =
            json!({"type": "function_call", "call_id": id, "name": "shell", "arguments": "{}"});
        item(second, own)
    };
    let result = |second, id: &str, text: &str| {
        let own = json!({"type": "function_call_output", "call_id": id, "output": text});
        item(second, own)
    };
    let lines = [
        message(10, "user", "user.text", "Both."),
        call(11, "read"),
        call(11, "build"),
        count(11, 9_000, 9_600),
        ran(12, "read", "cat /home/me/.codex/memories/tides.md"),
        ran(13, "build", "cargo build"),
        result(13, "build", &"Built. ".repeat(900)),
        result(13, "read", &"Twice. ".repeat(900)),
        count(15, 13_000, 23_000),
    ];
    let (_, parts, _) = left(&lines, 0);
    assert!(parts.contains(&(MEMORY, "tides".into())), "{parts:?}");
    assert!(
        parts.contains(&(COMMANDS, "cargo build".into())),
        "{parts:?}"
    );
}

/// What a compaction left lay there before, and is none of what the next answer is measured by.
#[test]
fn a_compaction_of_codex_brings_no_answer() {
    let history = json!([
        {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "Go on. ".repeat(90)}]},
        {"type": "function_call", "call_id": "1", "name": "shell", "arguments": "ls ".repeat(700)},
        {"type": "function_call_output", "call_id": "1", "output": "a file\n".repeat(400)},
    ]);
    let mut counted = count(70, 5_555, 20_000);
    counted["payload"]["info"]["last_token_usage"]["output_tokens"] = 900.into();
    let lines = [
        message(10, "user", "user.text", "Go on."),
        count(12, 9_000, 9_600),
        payload(
            61,
            "compacted",
            json!({"message": "", "replacement_history": history}),
        ),
        item(
            69,
            json!({"type": "message", "role": "assistant",
            "content": [{"type": "output_text", "text": "Done."}]}),
        ),
        counted,
        item(71, json!({"type": "reasoning"})),
        count(72, 6_600, 28_000),
    ];
    let own = told(&[&file(&lines)], "codex", Some(1));
    assert_eq!(own.replies[1].requests, 2);
    agrees(&own, 1);
}

/// A request its user stopped was never counted: the next one has what it was asked with itself.
#[test]
fn a_request_of_codex_that_was_stopped_is_none() {
    let started = |second| payload(second, "event_msg", json!({"type": "task_started"}));
    let words = "And then the other one. ".repeat(300);
    let lines = [
        started(10),
        message(10, "user", "user.text", "This one."),
        item(11, json!({"type": "reasoning"})),
        started(60),
        message(60, "user", "user.text", &words),
        item(61, json!({"type": "reasoning"})),
        count(62, 10_800, 11_000),
    ];
    let own = told(&[&file(&lines)], "codex", Some(1));
    assert_eq!([own.replies[0].requests, own.replies[1].requests], [0, 1]);
    let parts = &own.one.as_ref().unwrap().parts;
    let said = parts.iter().find(|part| part.name == "You");
    assert!(said.is_some_and(|part| part.size > 1_500), "{parts:?}");
}

/// A turn of Codex, by the name of a line.
fn started(second: i64, name: usize) -> Value {
    let own = json!({"type": "task_started", "turn_id": id(name), "started_at": at(second) / 1000});
    payload(second, "event_msg", own)
}

/// What its user took back is none of a thread's last reply, however soon it came, and whether anybody knows when that
/// ended.
#[test]
fn what_a_chat_of_codex_took_back_is_none_of_its_last_reply() {
    let lines = [
        started(10, 21),
        message(10, "user", "user.text", "First."),
        count(12, 9_000, 9_600),
        started(13, 22),
        message(13, "user", "user.text", "Second."),
        count(14, 9_800, 20_000),
    ];
    let file = file(&lines);
    let requests = |replies: Vec<Own>, is_over: bool| {
        let asked = Question {
            replies,
            is_over,
            one: None,
            ..Question::default()
        };
        let own = tell_of(&[file.path()], Provider::Codex, &asked).unwrap();
        own.replies
            .iter()
            .map(|own| own.requests)
            .collect::<Vec<_>>()
    };
    for ended in [Some(12), Some(13)] {
        assert_eq!(requests(vec![reply(10, ended, &[21])], true), [1]);
        assert_eq!(requests(vec![reply(10, ended, &[])], true), [1]);
    }
    assert_eq!(requests(vec![reply(10, None, &[])], true), [1]);
    // One reply may take several turns, as one toward a goal does.
    assert_eq!(requests(vec![reply(10, Some(12), &[21, 22])], true), [2]);
    // Its replies go by their turns, whatever the clock says.
    let both = vec![reply(10, None, &[21]), reply(300, None, &[22])];
    assert_eq!(requests(both, false), [1, 1]);
}

/// A reply that ended with the app, whose end nobody noted, has nothing of what came after it, which is known to be of
/// others.
#[test]
fn a_reply_of_codex_whose_end_nobody_knows_is_only_its_own() {
    let lines = [
        started(10, 21),
        message(10, "user", "user.text", "First."),
        count(12, 9_000, 9_600),
        started(30, 22),
        message(30, "user", "user.text", "Go on."),
        count(32, 9_800, 20_000),
    ];
    let file = file(&lines);
    let asked = Question {
        replies: vec![reply(10, None, &[21])],
        others: id_of(&id(22)).into_iter().collect(),
        is_over: true,
        ..Question::default()
    };
    let own = tell_of(&[file.path()], Provider::Codex, &asked).unwrap();
    assert_eq!(own.replies[0].requests, 1);
}

/// A compaction its user asked for stands at the end of the reply before it, also once what came after that was taken
/// back, and is gone where it was itself.
#[test]
fn a_compaction_that_was_asked_for_stands_where_it_was() {
    let history = json!([{"type": "message", "role": "user", "content": [{"type": "input_text", "text": "First."}]}]);
    let of_codex = [
        started(10, 1),
        message(10, "user", "user.text", "First."),
        count(12, 9_000, 9_600),
        started(20, 2),
        payload(
            21,
            "compacted",
            json!({"message": "Said.", "replacement_history": history}),
        ),
        started(30, 3),
        message(30, "user", "user.text", "Second."),
        count(32, 5_000, 20_000),
    ];
    let mut asked_for = compacted(20);
    asked_for[0]["compactMetadata"]["trigger"] = "manual".into();
    let [cut, summary] = asked_for;
    let of_claude = chained(
        vec![
            asks(10, "First."),
            answers(12, "a", 9_000, json!([])),
            cut,
            summary,
            tells_it(20, "<command-name>/compact</command-name>"),
            tells_it(20, "<local-command-stdout>Compacted</local-command-stdout>"),
            asks(30, "Second."),
            answers(32, "b", 5_000, json!([])),
        ],
        0,
    );
    // By what each record calls the first reply, what compacted the chat, and the second.
    for (provider, lines, names) in [
        (Provider::Codex, &of_codex[..], [1, 2, 3]),
        (Provider::Claude, &of_claude[..], [1, 5, 7]),
    ] {
        let file = file(lines);
        let tell = |replies: Vec<Own>, others: &[usize], is_over: bool| {
            let asked = Question {
                replies,
                others: others.iter().filter_map(|line| id_of(&id(*line))).collect(),
                is_over,
                ..Question::default()
            };
            let own = tell_of(&[file.path()], provider, &asked).unwrap();
            let replies = own.replies.into_iter();
            replies
                .map(|own| (own.requests, own.cuts.len()))
                .collect::<Vec<_>>()
        };
        let [first, cut, second] = names;
        for is_named in [true, false] {
            // What did nothing but compact the chat counts as something its user told the reply before it.
            let own = |began, ended, lines: &[usize]| Own {
                steers: lines.len() - 1,
                ..reply(began, ended, if is_named { lines } else { &[] })
            };
            let both = vec![own(10, Some(22), &[first, cut]), own(29, None, &[second])];
            assert_eq!(
                tell(both.clone(), &[], false),
                [(1, 1), (1, 0)],
                "{provider:?}"
            );
            // The second one was taken back.
            assert_eq!(
                tell(both[..1].to_vec(), &[second], true),
                [(1, 1)],
                "{provider:?}"
            );
            // So was the compaction.
            let alone = vec![own(10, Some(13), &[first])];
            assert_eq!(tell(alone, &[cut, second], true), [(1, 0)], "{provider:?}");
        }
    }
}

/// The turn right after a copy is none of it, though it says no more of its times than the copy does.
#[test]
fn a_turn_of_codex_right_after_a_copy_has_its_own_time() {
    let late = |mut line: Value, second: i64| {
        line["timestamp"] = stamp(second).into();
        line
    };
    let output = json!({"type": "function_call_output", "call_id": "1", "output": "Done."});
    let call = json!({"type": "function_call", "call_id": "1", "name": "shell", "arguments": "{}"});
    let lines = [
        late(started(10, 21), 300),
        late(message(10, "user", "user.text", "First."), 300),
        late(item(11, output.clone()), 300),
        late(count(12, 9_000, 9_600), 300),
        started(302, 22),
        item(302, call),
        item(303, output),
        count(303, 9_800, 20_000),
    ];
    let own = tell_of(
        &[file(&lines).path()],
        Provider::Codex,
        &asked(&[10, 301], None),
    );
    let own = own.unwrap().replies;
    assert_eq!([own[0].requests, own[1].requests], [1, 1]);
    assert_eq!((own[0].points[0].1, own[1].points[0].1), (0, 2_000));
}

/// A turn of a copy says when it began by the second alone: the first of several a reply took is still that reply's, though
/// what is known of it names the last.
#[test]
fn a_copied_turn_is_of_the_reply_that_began_within_its_second() {
    let ends = |second: i64, turn: usize, all: u64| {
        let mut lines = [started(second, turn), count(second + 2, 9_000, all)];
        for line in &mut lines {
            line["timestamp"] = stamp(300).into();
        }
        lines
    };
    let lines = [ends(5, 21, 1), ends(10, 22, 2), ends(20, 23, 3)].concat();
    let own = |began: i64, turn: usize| Own {
        began: at(0) + began,
        ..reply(0, None, &[turn])
    };
    let asked = Question {
        replies: vec![own(4_900, 21), own(10_360, 23)],
        ..Question::default()
    };
    let own = tell_of(&[file(&lines).path()], Provider::Codex, &asked).unwrap();
    let requests = own.replies.iter().map(|own| own.requests);
    assert_eq!(requests.collect::<Vec<_>>(), [1, 2]);
}

/// A thread that was copied is written at once, and not each line of it says when that was first.
#[test]
fn a_copied_thread_of_codex_keeps_its_replies_apart() {
    let copied = |second: i64, mut line: Value| {
        line["timestamp"] = stamp(300).into();
        let about = json!({"create_time": at(second) as f64 / 1000.});
        line["payload"]["internal_chat_message_metadata_passthrough"] = about;
        line
    };
    let plain = |mut line: Value| {
        line["timestamp"] = stamp(300).into();
        line
    };
    let output =
        |id: &str| json!({"type": "function_call_output", "call_id": id, "output": "Done."});
    let call = |id: &str| json!({"type": "function_call", "call_id": id, "name": "shell", "arguments": "{}"});
    let lines = [
        copied(10, message(10, "user", "user.text", "First.")),
        copied(11, item(11, call("1"))),
        plain(item(12, output("1"))),
        plain(count(12, 9_000, 9_600)),
        copied(60, message(60, "user", "user.text", "Second.")),
        copied(61, item(61, call("2"))),
        plain(item(62, output("2"))),
        plain(count(62, 9_800, 20_000)),
    ];
    let own = told(&[&file(&lines)], "codex", None);
    assert_eq!([own.replies[0].requests, own.replies[1].requests], [1, 1]);
}

/// A picture its user sent takes as much as one a call brought.
#[test]
fn a_picture_sent_to_codex_is_of_its_user() {
    let sent = json!({"type": "message", "role": "user",
        "content": [{"type": "input_image", "image_url": "data:image/png;base64,iVBOR"}]});
    let lines = [item(10, sent), count(12, 9_000, 9_600)];
    let (_, parts, one) = left(&lines, 0);
    assert!(parts.contains(&(TALK, "You".into())), "{parts:?}");
    assert!(one.parts[0].size > 1_000);
}

/// A fork may say how much of the record of another is its own.
#[test]
fn a_fork_of_codex_begins_in_the_record_it_came_from() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("sessions/2026/12/28");
    std::fs::create_dir_all(&folder).unwrap();
    let ids = [1, 2, 3].map(|at| uuid::Uuid::from_u128(at).to_string());
    let writes = |id: &str, lines: &[Value]| {
        let text: Vec<String> = lines.iter().map(|line| format!("{line}\n")).collect();
        let file = folder.join(format!("rollout-2026-12-28T00-00-00-{id}.jsonl"));
        std::fs::write(file, text.concat()).unwrap();
        text.concat().len()
    };
    let prompt = "You are Codex. ".repeat(100);
    let meta = |id: &str, base: Option<(&str, usize)>| {
        let base = base.map(|(thread, end)| {
            json!({"thread_id": thread, "end_byte_offset": end, "end_ordinal_exclusive": 9})
        });
        payload(
            9,
            "session_meta",
            json!({"id": id, "history_mode": "paginated", "history_base": base, "base_instructions": {"text": prompt}}),
        )
    };
    let first = [
        meta(&ids[0], None),
        message(10, "user", "user.text", "First."),
        count(12, 9_000, 9_600),
    ];
    let end = writes(&ids[0], &first);
    // That one went on by itself, which is none of the fork's.
    let on = [
        message(30, "user", "user.text", "Elsewhere."),
        count(31, 90_000, 99_000),
    ];
    writes(&ids[0], &[&first[..], &on].concat());
    let second = [
        meta(&ids[1], Some((&ids[0], end))),
        // It may begin with the last count of the other once more.
        count(59, 9_000, 9_600),
        message(60, "user", "user.text", "Second."),
        count(62, 9_500, 20_000),
    ];
    writes(&ids[1], &second);
    let sessions = [ids[1].clone(), ids[0].clone()];
    let all = records(dir.path(), Provider::Codex, &sessions);
    assert_eq!(
        all.iter().map(|own| own.until).collect::<Vec<_>>(),
        [Some(end as u64), None]
    );
    let own = tells(all, Provider::Codex, &asked(&[10, 60], Some(1)))
        .unwrap()
        .unwrap();
    assert_eq!([own.replies[0].requests, own.replies[1].requests], [1, 1]);
    let one = own.one.unwrap();
    // Its agent's prompt is there once.
    let prompts = one.begins.iter().chain(&one.parts);
    let prompts = prompts.filter(|part| part.name == "System prompt");
    assert_eq!(prompts.map(|part| part.count).sum::<usize>(), 1);
    // So it is where the first one had it as a message, and once where the second has another.
    let prompts = |first: &[Value], second: &str| {
        let end = writes(&ids[0], first);
        let mut meta = meta(&ids[1], Some((&ids[0], end)));
        meta["payload"]["base_instructions"]["text"] = second.into();
        let lines = [
            meta,
            message(60, "user", "user.text", "Second."),
            count(62, 9_500, 20_000),
        ];
        writes(&ids[1], &lines);
        let all = records(dir.path(), Provider::Codex, &sessions);
        let own = tells(all, Provider::Codex, &asked(&[10, 60], Some(1)));
        let one = own.unwrap().unwrap().one.unwrap();
        let prompts = one.begins.into_iter().chain(one.parts);
        let prompts = prompts.filter(|part| part.name == "System prompt");
        prompts
            .map(|part| (part.count, part.size))
            .collect::<Vec<_>>()
    };
    let told = [
        meta(&ids[0], None),
        message(9, "developer", "model.base_instructions", &prompt),
        message(10, "user", "user.text", "First."),
        count(12, 9_000, 9_600),
    ];
    let (same, other) = (prompts(&told, &prompt), prompts(&told, "You are Codex."));
    assert_eq!((same.len(), same[0].0), (1, 1), "{same:?}");
    assert_eq!((other.len(), other[0].0), (1, 1), "{other:?}");
    assert!(other[0].1 < same[0].1 / 3, "{other:?} {same:?}");
    assert_eq!(prompts(&first, &prompt), same);
    // Compacted, the first says nothing of its prompt any more, which goes with every request all the same, once.
    let history = json!([{"type": "message", "role": "user", "content": [{"type": "input_text", "text": "First."}]}]);
    let compacted = payload(
        20,
        "compacted",
        json!({"message": "", "replacement_history": history}),
    );
    let again = [&told[..], &[compacted, count(22, 5_000, 15_000)]].concat();
    assert_eq!(prompts(&again, &prompt), same);
    // One that says it came from another than it begins in goes on from neither.
    let mut wrong = meta(&ids[1], Some((&ids[0], end)));
    wrong["payload"]["forked_from_id"] = ids[2].clone().into();
    writes(&ids[1], &[wrong]);
    assert_eq!(records(dir.path(), Provider::Codex, &sessions).len(), 1);
    // One that names itself ends there.
    writes(&ids[2], &[meta(&ids[2], Some((&ids[2], 1)))]);
    assert_eq!(records(dir.path(), Provider::Codex, &ids[2..]).len(), 1);
    // One that says it is another's is none of it.
    writes(&ids[2], &[meta(&ids[0], None)]);
    assert_eq!(records(dir.path(), Provider::Codex, &ids[2..]), []);
}

#[test]
fn a_thread_of_codex_tells_what_it_held() {
    let prompt = "You are Codex. ".repeat(400);
    let mut lines = vec![
        payload(
            5,
            "session_meta",
            json!({"id": "x", "base_instructions": {"text": prompt}}),
        ),
        message(10, "developer", "model.base_instructions", &prompt),
        message(
            10,
            "user",
            "agents_md.instructions",
            &"# AGENTS.md\nBe kind. ".repeat(200),
        ),
        message(10, "user", "user.text", "When do they turn?"),
        script(12, "1"),
        ran(13, "exec-1", "cat /home/me/.codex/memories/tides.md"),
        count(13, 9_000, 9_600),
        // The same count once more is no request.
        count(14, 9_000, 9_600),
        printed(14, "1", &"Twice a day. ".repeat(300)),
        item(
            16,
            json!({"type": "function_call", "call_id": "2", "name": "shell", "arguments": "{}"}),
        ),
        ran(17, "exec-2", "cargo build"),
        count(17, 10_500, 21_000),
        item(
            18,
            json!({"type": "function_call_output", "call_id": "2", "output": "Built. ".repeat(3_000)}),
        ),
        count(20, 16_000, 37_000),
    ];
    let file = file(&lines);
    let own = told(&[&file], "codex", Some(0));
    assert_eq!((own.window, own.replies[0].requests), (Some(258_400), 3));
    let one = own.one.unwrap();
    let kinds = one.begins.iter().chain(&one.parts);
    let kinds: Vec<_> = kinds.map(|part| (part.kind, part.name.as_str())).collect();
    for part in [
        (AGENT, "System prompt"),
        (INSTRUCTIONS, "AGENTS.md"),
        (TALK, "You"),
        (MEMORY, "tides"),
        (COMMANDS, "cargo build"),
        (TALK, "Thinking"),
    ] {
        assert!(kinds.contains(&part), "{part:?} of {kinds:?}");
    }
    // Compacted, it holds what stands in the line that says so.
    let mut history = vec![message(
        10,
        "user",
        "agents_md.instructions",
        "# AGENTS.md\nBe kind.",
    )];
    history = history
        .into_iter()
        .map(|own| own["payload"].clone())
        .collect();
    history.push(json!({"type": "compaction", "encrypted_content": "gAAAA"}));
    let last = json!({"usage": {"input_tokens": 16_900, "output_tokens": 700}});
    lines.extend([
        payload(
            61,
            "compacted",
            json!({"message": "", "replacement_history": history, "latest_token_usage_record": last}),
        ),
        count(70, 12_000, 60_000),
    ]);
    let file = self::file(&lines);
    let own = told(&[&file], "codex", Some(1));
    let one = own.one.unwrap();
    let summary = one
        .begins
        .iter()
        .find(|part| part.name == "Summary")
        .unwrap();
    assert!((4_000..4_100).contains(&summary.size), "{one:?}");
    // The agent's prompt went with the request after it as with every other, and is none of the summary.
    for name in ["AGENTS.md", "System prompt"] {
        assert!(one.begins.iter().any(|part| part.name == name), "{one:?}");
    }
    let cut = Compacted {
        at: 0.,
        from: 16_900,
        to: Some(12_000),
    };
    assert_eq!(
        (&own.replies[0].cuts, &own.replies[1].cuts),
        (&vec![], &vec![cut])
    );
    assert_eq!(own.replies[1].requests, 1);
}

/// As a window asks for it: with the account that ran the chat, whichever is chosen for the next message, and
/// without what the chat took back before its session hears of that.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_is_told_of_by_the_account_that_ran_it() {
    use crate::{chat_files::WORKSPACE, parts::Chats};
    use std::collections::HashSet;
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().canonicalize().unwrap().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let app = crate::App::headless(&data);
    let here = crate::profiles::installation(&app).unwrap().id;
    let [ran, next, chat] = [11, 12, 13].map(|at| uuid::Uuid::from_u128(at).to_string());
    let accounts = [&ran, &next].map(|id| json!({"id": id, "name": "A", "provider": "claude"}));
    let connections = [&ran, &next]
        .map(|id| json!({"id": id, "environmentId": here, "accountId": id, "profile": "isolated"}));
    let fleet = json!({"computers": [], "environments": [], "accounts": accounts, "connections": connections});
    let rest = json!({"fleet": fleet});
    let writes = |file: PathBuf, text: String| {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    let record: Vec<String> = self::chat()
        .iter()
        .map(|line| format!("{line}\n"))
        .collect();
    let folder = data.join("profiles/claude").join(&ran);
    writes(
        folder.join(format!("projects/C--app/{SESSION}.jsonl")),
        record.concat(),
    );
    let bound = json!({"history_revision": 1, "version": 2, "scope": "s", "account": "a", "location": "l",
        "id": SESSION, "history": ["x"], "instructions": "", "received": true});
    writes(
        data.join(format!("native-sessions/{chat}.json")),
        bound.to_string(),
    );
    let saves = |revision: u64, count: usize| {
        let settings =
            |id: &str| json!({"provider": "claude", "model": "opus", "connectionId": id});
        let reply = |second: i64, line: usize| {
            json!({"id": format!("r{second}"), "role": "assistant", "createdAt": stamp(second),
                "durationMs": 30_000, "settings": settings(&ran), "blocks": [], "runId": id(line)})
        };
        let replies = &[reply(10, 1), reply(60, 9)][..count];
        let own = json!({"id": chat, "title": "Boats", "historyRevision": revision,
            "settings": settings(&next), "messages": replies});
        let own = serde_json::value::RawValue::from_string(own.to_string()).unwrap();
        let (rest, none) = (rest.as_object().unwrap(), HashSet::new());
        let named = [(chat.as_str(), Some(&*own))];
        WORKSPACE
            .save(&data, rest, &named, &Chats::default(), &none)
            .unwrap();
    };
    let asks = |replies: &[i64]| {
        let replies: Vec<i64> = replies.iter().map(|second| at(*second)).collect();
        let request =
            json!({"op": "history", "conversationId": chat, "replies": replies, "one": 0});
        let request = serde_json::from_value(request).unwrap();
        crate::context_files::manage(app.clone(), here.clone(), request)
    };
    let requests = |own: Value| {
        let replies = own["replies"].as_array().unwrap().clone();
        replies
            .iter()
            .map(|own| own["requests"].as_u64().unwrap())
            .collect::<Vec<_>>()
    };
    saves(1, 2);
    assert_eq!(requests(asks(&[10, 60]).await.unwrap()), [3, 3]);
    // The second reply was taken back, and its session goes on from there only with the next message.
    saves(2, 1);
    assert_eq!(requests(asks(&[10]).await.unwrap()), [3]);
    // Of one nobody has a record of nothing is told.
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(asks(&[10]).await.unwrap(), Value::Null);
}

/// A saved chat says who ran its last reply, and until when its record is its own.
#[test]
fn a_chat_that_went_back_says_so_by_its_revision() {
    let of = |own: &str| json!({"provider": "claude", "connectionId": own});
    let reply = |second: i64, more: Value| {
        let mut own = json!({"role": "assistant", "createdAt": stamp(second), "settings": of("ran"),
            "blocks": [{"type": "markdown", "text": "No matter."}]});
        own.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        own
    };
    let chat = |revision: Value, messages: Value| -> Chat {
        serde_json::from_value(
            json!({"id": "x", "historyRevision": revision, "settings": of("next"),
            "location": null, "messages": messages}),
        )
        .unwrap()
    };
    let ended = json!({"durationMs": 9_000.0, "runId": id(1), "steering": [{"id": id(3), "text": "Faster",
        "runId": id(1), "sequence": 1}]});
    let runs = json!({"runId": id(9), "status": "running"});
    let own = chat(
        json!(3),
        json!([{"role": "user"}, reply(10, ended), {"role": "user"}, reply(60, runs)]),
    );
    assert_eq!(own.ran().connection_id.as_deref(), Some("ran"));
    assert_eq!((own.is_back(3), own.is_back(2)), (false, true));
    // Its replies by what their record calls them. Of one that has yet to end nobody knows when it did, and one that is
    // not saved yet has nothing but its time.
    let runs = [(9, 21), (1, 20), (9, 22), (500, 29)];
    let bound = sessions::Bound {
        sessions: Vec::new(),
        revision: 3,
        turns: runs.map(|(run, turn)| (id(run), id(turn))).into(),
        reports: vec![id(9), id(29)],
    };
    let bound = std::slice::from_ref(&bound);
    let of = |provider: Provider, began: &[i64]| {
        let began: Vec<i64> = began.iter().map(|second| at(*second)).collect();
        let (own, others) = own.own(&began, provider, bound);
        // The turn of a run that was taken back is still told of, and a report such a one took over.
        assert_eq!(others, id_of(&id(29)).into_iter().collect());
        own
    };
    // The first was told something meanwhile, or the chat compacted after it, and the second runs.
    let own_reply = |began: i64, ended: Option<i64>, lines: &[usize]| Own {
        runs: began == 60,
        steers: usize::from(began == 10),
        ..self::reply(began, ended, lines)
    };
    assert_eq!(
        of(Provider::Claude, &[10, 60, 90]),
        [
            own_reply(10, Some(19), &[1, 3]),
            own_reply(60, None, &[9]),
            Own {
                is_new: true,
                ..own_reply(90, None, &[])
            }
        ]
    );
    assert_eq!(
        of(Provider::Codex, &[10, 60]),
        [
            own_reply(10, Some(19), &[20]),
            own_reply(60, None, &[21, 22])
        ]
    );
    // One that only compacted the chat stands at the end of the reply before it, by its names too.
    let first = json!({"durationMs": 9_000.0, "runId": id(1)});
    let compacts = json!({"durationMs": 3_000.0, "runId": id(5), "compact": true});
    let runs = json!({"runId": id(9), "status": "running"});
    let own = chat(
        json!(3),
        json!([reply(10, first), {"role": "user"}, reply(30, compacts), reply(60, runs)]),
    );
    let (own, _) = own.own(&[at(10), at(60)], Provider::Claude, bound);
    assert_eq!(
        own,
        [own_reply(10, Some(33), &[1, 5]), own_reply(60, None, &[9])]
    );
    let own = chat(Value::Null, Value::Null);
    assert_eq!(own.ran().connection_id.as_deref(), Some("next"));
    assert!(!own.is_back(0));
}

/// How long the records of the user's own chats take, and what they come to: `AGENT_STUDIO_CONTEXT_PROBE`
/// names the app's data, whose files are only read.
#[test]
#[ignore = "reads the chats of the app data AGENT_STUDIO_CONTEXT_PROBE names"]
fn real_chats_tell_what_they_held() {
    let data = PathBuf::from(std::env::var("AGENT_STUDIO_CONTEXT_PROBE").unwrap());
    let home = PathBuf::from(
        std::env::var("USERPROFILE")
            .or(std::env::var("HOME"))
            .unwrap(),
    );
    let files = std::fs::read_dir(data.join("native-sessions"))
        .unwrap()
        .flatten();
    let mut files: Vec<_> = files
        .filter(|file| file.path().extension().is_some_and(|own| own == "json"))
        .filter_map(|file| Some((file.metadata().ok()?.modified().ok()?, file.path())))
        .collect();
    files.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    let (mut seen, mut slow) = (0, Vec::new());
    for (_, path) in files.iter().take(120) {
        let id = path.file_stem().unwrap().to_string_lossy().into_owned();
        let bound = sessions::bound(&data, &id);
        let Some((bound, mut chat)) = bound.zip(crate::saved::read::<Chat>(&data, &id)) else {
            continue;
        };
        let Some(provider) = Provider::named(&chat.ran().provider) else {
            continue;
        };
        let config = home.join(format!(".{}", provider.name()));
        let records = records(&config, provider, &bound.sessions);
        if records.is_empty() {
            continue;
        }
        let size: u64 = records
            .iter()
            .map(|own| std::fs::metadata(&own.file).unwrap().len())
            .sum();
        let question = Question {
            replies: vec![Own::default()],
            one: Some(0),
            ..Question::default()
        };
        let began = std::time::Instant::now();
        let own = tells(records.clone(), provider, &question).unwrap();
        let took = began.elapsed().as_millis();
        let again = std::time::Instant::now();
        tells(records.clone(), provider, &question).unwrap();
        let Some(own) = own else { continue };
        let again = again.elapsed().as_millis();
        // Its replies as their names have them, whatever the clock said, and as they are told by when they began.
        let is_reply =
            |own: &Message| own.role.as_deref() == Some("assistant") && own.compact != Some(true);
        let all = chat.messages.iter().flatten().enumerate();
        let all = all.filter(|(_, own)| is_reply(own));
        let (places, replies): (Vec<usize>, Vec<i64>) =
            all.filter_map(|(at, own)| Some((at, own.began()?))).unzip();
        let bound = [bound];
        let (named, others) = chat.own(&replies, provider, &bound);
        let of = |change: &dyn Fn(&Own) -> Own| {
            let question = Question {
                replies: named.iter().map(change).collect(),
                others: others.clone(),
                ..Question::default()
            };
            let own = tells(records.clone(), provider, &question).unwrap();
            let replies = own.map(|own| own.replies).unwrap_or_default();
            let requests = replies.iter().map(|own| own.requests);
            requests.collect::<Vec<_>>()
        };
        let by_name = of(&|own| Own {
            began: i64::MAX,
            ..own.clone()
        });
        let by_time = of(&|own| Own {
            names: Vec::new(),
            ..own.clone()
        });
        let both = of(&Own::clone);
        let some = |all: &[usize]| all.iter().filter(|own| **own > 0).count();
        let off = |all: &[usize]| {
            let pairs = both.iter().zip(all.iter().chain(std::iter::repeat(&0)));
            pairs.filter(|(a, b)| a != b).count()
        };
        println!(
            "         {} replies, {} with requests; {} by their names alone; by time {} have others",
            replies.len(),
            some(&both),
            some(&by_name),
            off(&by_time)
        );
        // Taken back to each of its replies, it has just what these had. The chat knows nothing of the others by then.
        let whole = tells(
            records.clone(),
            provider,
            &Question {
                replies: named.clone(),
                others: others.clone(),
                ..Question::default()
            },
        );
        let whole = whole.unwrap().map(|own| own.replies).unwrap_or_default();
        let (mut tried, mut wrong) = (0, [0, 0]);
        let ways = (1..named.len()).filter(|upto| named.len() < 40 || upto % 9 == 0);
        for upto in ways.rev() {
            chat.messages.as_mut().unwrap().truncate(places[upto]);
            let (kept, gone) = chat.own(&replies[..upto], provider, &bound);
            for (at, has_names) in [true, false].into_iter().enumerate() {
                let kept = kept.iter().map(|own| match has_names {
                    true => own.clone(),
                    false => Own {
                        names: Vec::new(),
                        ..own.clone()
                    },
                });
                let question = Question {
                    replies: kept.collect(),
                    others: if has_names {
                        gone.clone()
                    } else {
                        Default::default()
                    },
                    is_over: true,
                    ..Question::default()
                };
                let own = tells(records.clone(), provider, &question).unwrap();
                let own = own.map(|own| own.replies).unwrap_or_default();
                let has = |own: &[Reply]| {
                    let each = own.iter().map(|own| (own.requests, own.cuts.len()));
                    each.collect::<Vec<_>>()
                };
                let (own, wants) = (has(&own), has(&whole[..upto.min(whole.len())]));
                let is_none = own.is_empty() && wants.iter().all(|own| *own == (0, 0));
                if own != wants && !is_none {
                    wrong[at] += 1;
                    if has_names {
                        println!("         back to {upto}: {own:?} for {wants:?}");
                    }
                }
            }
            tried += 1;
        }
        println!(
            "         taken back {tried} times, {} wrong by their names and {} by time",
            wrong[0], wrong[1]
        );
        let reply = &own.replies[0];
        let provider = provider.name();
        let (points, one) = (&reply.points, own.one.unwrap_or_default());
        let end = points.last().map(|(.., held)| *held).unwrap_or_default();
        println!(
            "{} {provider:6} {:6.1} MB {took:5} ms, again {again:3} ms; {:5} requests {:2} cuts; ends {:?}; {} parts",
            &id[..8], size as f64 / 1e6, reply.requests,
            reply.cuts.len(), end.map(|own| own / 1000), one.begins.len() + one.parts.len(),
        );
        slow.push((took, size));
        seen += 1;
    }
    slow.sort_unstable();
    println!(
        "{seen} chats; the slowest {:?}",
        slow.iter().rev().take(5).collect::<Vec<_>>()
    );
    assert!(seen > 0);
}

/// Writes what a real chat held, as its computer answers for it, for a picture that stays there: `CONTEXT_CHAT` names a
/// file with its `id`, `provider` and when its `replies` began, `CONTEXT_OUT` where it goes.
#[test]
#[ignore = "reads the record of a chat of the app data AGENT_STUDIO_CONTEXT_PROBE names"]
fn a_real_chat_tells_what_it_held() {
    let name = |of: &str| std::env::var(of).unwrap_or_else(|_| panic!("{of}"));
    let asked: serde_json::Value =
        serde_json::from_slice(&std::fs::read(name("CONTEXT_CHAT")).unwrap()).unwrap();
    let home = PathBuf::from(name(if cfg!(windows) { "USERPROFILE" } else { "HOME" }));
    let provider = Provider::named(asked["provider"].as_str().unwrap()).unwrap();
    let data = PathBuf::from(name("AGENT_STUDIO_CONTEXT_PROBE"));
    let bound = sessions::bound(&data, asked["id"].as_str().unwrap()).unwrap();
    let replies: Vec<i64> = serde_json::from_value(asked["replies"].clone()).unwrap();
    let config = home.join(format!(".{}", provider.name()));
    let replies = replies.into_iter().map(|began| Own {
        began,
        ..Own::default()
    });
    let replies: Vec<Own> = replies.collect();
    let question = Question {
        one: replies.len().checked_sub(1),
        replies,
        ..Question::default()
    };
    let began = std::time::Instant::now();
    let own = tell(&config, provider, &bound.sessions, &question)
        .unwrap()
        .unwrap();
    let text = serde_json::to_vec(&own).unwrap();
    println!(
        "{} ms, {} KB",
        began.elapsed().as_millis(),
        text.len() / 1000
    );
    std::fs::write(name("CONTEXT_OUT"), text).unwrap();
}
