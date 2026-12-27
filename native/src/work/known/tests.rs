use super::*;
use serde_json::{Value, json};

const FOLDER: &str = "C:\\work\\app";
/// The memories of a chat in that folder, as its account has them.
const KEPT: &str = "C:\\Users\\me\\.claude\\projects\\C--work-app\\memory";

fn with(mut fields: Value, more: Value) -> Value {
    let more = more.as_object().cloned().unwrap_or_default();
    fields.as_object_mut().unwrap().extend(more);
    fields
}

fn call(id: &str, start: u64, more: Value) -> Value {
    let tool = json!({ "id": id, "revision": 1, "category": "tool", "name": "Tool",
        "status": "complete", "startMs": start });
    json!({ "type": "activity", "text": "", "tool": with(tool, more) })
}

fn ran(id: &str, start: u64, command: &str) -> Value {
    let run = json!({ "name": "Run command", "operation": "command", "commandRun": true,
        "command": command, "shell": "bash" });
    call(id, start, run)
}

fn read(id: &str, start: u64, path: &str) -> Value {
    let read = json!({ "name": "Read", "operation": "read", "path": path });
    call(id, start, read)
}

fn patch(path: &str, kind: &str, lines: [&str; 2]) -> Value {
    let [less, more] = lines;
    let old = u64::from(!less.is_empty());
    let mut lines = vec![];
    if !less.is_empty() {
        lines.push(format!("-{less}"));
    }
    lines.push(format!("+{more}"));
    json!({ "path": path, "kind": kind, "hunks": [{ "oldStart": old, "oldLines": old,
        "newStart": 1, "newLines": 1, "lines": lines }] })
}

fn reply(provider: &str, blocks: Vec<Value>, more: Value) -> Message {
    let reply = json!({ "id": "reply", "role": "assistant", "status": "complete", "runId": "run",
        "createdAt": "2026-12-27T10:00:00.000Z", "blocks": blocks,
        "settings": { "provider": provider, "model": "x", "reasoning": "", "instructions": "" } });
    serde_json::from_value(with(reply, more)).unwrap()
}

fn within(root: Option<&str>) -> Place {
    Place {
        folder: Some(FOLDER.into()),
        root: root.map(|root| root.to_owned().into()),
    }
}

fn known(message: &Message) -> Known {
    Known::of(message, &within(None), || {
        given_to(std::slice::from_ref(message), 0)
    })
}

fn names(memories: &[Memory]) -> Vec<&str> {
    memories.iter().map(|own| own.name.as_ref()).collect()
}

fn memory(given: Value, wrote: Value) -> Value {
    json!({ "memory": { "version": 1, "revision": 1, "runId": "run", "given": given, "wrote": wrote } })
}

#[test]
fn a_skill_counts_once_however_it_was_used() {
    let skill = |name: &str| json!({ "category": "skill", "name": format!("Skill: {name}") });
    let file = |path: &str| json!({ "category": "skill", "name": "Read skill file", "operation": "read", "path": path });
    let blocks = vec![
        call("a", 6_000, skill("tools:draw")),
        call("b", 7_000, file("C:\\skills\\draw\\SKILL.md")),
        call("c", 8_000, file("/skills/review/SKILL.md")),
        call("d", 9_000, skill("review")),
        // Two plugins may each have one of that name.
        call("h", 9_200, skill("other:draw")),
        call(
            "e",
            9_500,
            with(skill("gone"), json!({ "status": "error" })),
        ),
        call(
            "f",
            9_900,
            json!({ "category": "skill", "name": "Load skill" }),
        ),
    ];
    let mut more = memory(json!([]), json!([]));
    more["memory"]["named"] = json!([{ "name": "asked", "path": "/skills/asked/SKILL.md" }]);
    let known = known(&reply("claude", blocks, more));
    let told: Vec<_> = known
        .skills
        .iter()
        .map(|own| (own.name.as_ref(), own.path.as_deref(), own.at))
        .collect();
    assert_eq!(
        told,
        [
            ("asked", Some("/skills/asked/SKILL.md"), None),
            (
                "tools:draw",
                Some("C:\\skills\\draw\\SKILL.md"),
                Some(6_000)
            ),
            ("review", Some("/skills/review/SKILL.md"), Some(8_000)),
            ("other:draw", None, Some(9_200)),
        ]
    );
    assert!(known.is_named() && known.read.is_empty());
}

#[test]
fn the_memories_it_opened() {
    let bash = KEPT.replace("C:", "/c").replace('\\', "/");
    let blocks = vec![
        read("a", 100, &format!("{KEPT}\\MEMORY.md")),
        ran(
            "b",
            200,
            &format!("cat \"{bash}/one.md\" && sed -n 1,20p \"{bash}/two.md\""),
        ),
        // The same by another of its names, a file that is no memory, and what only a shell can name.
        read("c", 300, &format!("{KEPT}\\one.md")),
        read("d", 400, "C:\\work\\app\\README.md"),
        ran("e", 500, &format!("cat \"{bash}\"/*.md")),
        ran("f", 600, &format!("grep -rn word \"{bash}\"")),
        // One that was not there, alone and beside others: which of these were nobody can tell.
        with_status(read("g", 700, &format!("{KEPT}\\gone.md")), "error"),
        with_status(
            ran(
                "h",
                800,
                &format!("cat \"{bash}/three.md\" \"{bash}/four.md\""),
            ),
            "error",
        ),
    ];
    let claude = known(&reply("claude", blocks.clone(), json!({})));
    assert_eq!(names(&claude.read), ["one", "two"]);
    assert_eq!(claude.read[0].at, Some(200));
    assert!(!claude.is_named() && !claude.is_empty());
    // Codex looks its list up itself.
    let codex = known(&reply("codex", blocks, json!({})));
    assert_eq!(names(&codex.read), ["MEMORY.md", "one", "two"]);
}

#[test]
fn all_that_the_replies_of_a_chat_knew() {
    let by = |id: &str, account: &str, blocks: Vec<Value>| {
        let mut own = reply("claude", blocks, json!({ "id": id }));
        own.settings.as_mut().unwrap().connection_id = Some(account.to_owned().into());
        own
    };
    let skill = |id: &str, name: &str| {
        let more = json!({ "category": "skill", "name": format!("Skill: {name}") });
        call(id, 1, more)
    };
    let first = by(
        "first",
        "windows",
        vec![skill("a", "draw"), read("b", 2, &format!("{KEPT}\\one.md"))],
    );
    let last = by(
        "last",
        "wsl",
        vec![
            skill("a", "tools:draw"),
            read("b", 2, &format!("{KEPT}\\one.md")),
            read("c", 3, &format!("{KEPT}\\two.md")),
        ],
    );
    let (of_last, of_first) = (known(&last), known(&first));
    let whole = Whole::of([(&last, &of_last), (&first, &of_first)].into_iter());
    let told = |name: &SharedString, own: (&SharedString, &Option<SharedString>, usize)| {
        let account = own.1.as_deref().unwrap_or_default().to_owned();
        (name.to_string(), own.0.to_string(), account, own.2)
    };
    let of = |own: &Used<Memory>| told(&own.own.name, (&own.reply, &own.account, own.replies));
    let read: Vec<_> = whole.read.iter().map(of).collect();
    let by_last = |name: &str, replies| (name.into(), "last".into(), "wsl".into(), replies);
    assert_eq!(read, [by_last("one", 2), by_last("two", 1)]);
    let skills = whole.skills.iter();
    let skills = skills.map(|own| told(&own.own.name, (&own.reply, &own.account, own.replies)));
    assert_eq!(skills.collect::<Vec<_>>(), [by_last("tools:draw", 2)]);
    assert_eq!((whole.wrote.len(), whole.memories()), (0, 2));

    // Two accounts that keep to themselves each have one of that name.
    let alone = |message: &Message, root: &str| Known::of(message, &within(Some(root)), Vec::new);
    let (of_last, of_first) = (alone(&last, "a"), alone(&first, "b"));
    let whole = Whole::of([(&last, &of_last), (&first, &of_first)].into_iter());
    let read: Vec<_> = whole.read.iter().map(|own| own.replies).collect();
    assert_eq!(read, [1, 1, 1]);
    // A reply counts once for a skill, by whichever of its names it is told.
    let both = |id: &str, names: &[&str]| {
        let blocks = names.iter().enumerate();
        let blocks = blocks.map(|(at, name)| skill(&format!("s{at}"), name));
        by(id, "own", blocks.collect())
    };
    let (last, first) = (
        both("last", &["draw"]),
        both("first", &["a:draw", "b:draw"]),
    );
    let (of_last, of_first) = (known(&last), known(&first));
    let whole = Whole::of([(&last, &of_last), (&first, &of_first)].into_iter());
    let skills = whole.skills.iter();
    let skills: Vec<_> = skills
        .map(|own| (own.own.name.as_ref(), own.replies))
        .collect();
    assert_eq!(skills, [("draw", 2), ("b:draw", 1)]);
}

#[test]
fn a_command_reads_the_files_of_skills() {
    let blocks = vec![
        ran(
            "a",
            10,
            "cat .claude/skills/draw/SKILL.md ~/.codex/skills/build/SKILL.md",
        ),
        ran("b", 20, "ls .claude/skills/other"),
        ran("d", 25, "cat .claude/skills/*/SKILL.md"),
        with_status(ran("c", 30, "cat .claude/skills/gone/SKILL.md"), "error"),
    ];
    let known = known(&reply("claude", blocks, json!({})));
    let told = known.skills.iter();
    let told: Vec<_> = told
        .map(|own| (own.name.as_ref(), own.path.as_deref().unwrap(), own.at))
        .collect();
    assert_eq!(
        told,
        [
            (
                "draw",
                "C:\\work\\app/.claude/skills/draw/SKILL.md",
                Some(10)
            ),
            ("build", "~/.codex/skills/build/SKILL.md", Some(10)),
        ]
    );
    // They are no memories.
    assert!(known.read.is_empty());
}

#[test]
fn a_file_is_one_by_whichever_of_its_names() {
    let place = within(None);
    for alike in [
        [
            "~/.codex/memories/a.md",
            "$HOME/.codex/memories/a.md",
            "C:\\Users\\me\\.codex\\memories\\A.md",
        ],
        [
            ".claude/agent-memory/reviewer/a.md",
            "./.claude/agent-memory/reviewer/a.md",
            "C:\\work\\app\\.claude\\agent-memory\\reviewer\\a.md",
        ],
        [
            "~/.claude/CLAUDE.md",
            "c:/users/me/.claude/claude.md",
            "C:\\Users\\me\\.claude\\CLAUDE.md",
        ],
    ] {
        let keys = alike.map(|path| place.key(path));
        assert!(keys.iter().all(|key| *key == keys[0]), "{keys:?}");
    }
    // What a sub-agent keeps in the project is there for every account, and what Claude keeps of one not.
    let [one, other] = ["a", "b"].map(|root| within(Some(root)));
    let project = "C:\\work\\app\\.claude\\agent-memory\\reviewer\\a.md";
    assert_eq!(one.key(project), other.key(project));
    let kept = format!("{KEPT}\\a.md");
    assert_ne!(one.key(&kept), other.key(&kept));
}

#[test]
fn what_it_wrote_lies_in_the_chats_folder() {
    let edits = json!({ "fileChanges": { "revision": 1, "edits": [{ "id": "a", "files": [
        patch("CLAUDE.md", "modified", ["1", "2"]),
        patch(".claude/agent-memory/reviewer/note.md", "added", ["", "x"]),
    ] }] } });
    let known = known(&reply("claude", vec![], edits));
    let paths = known.wrote.iter().map(|own| own.memory.path.as_ref());
    let whole = ["CLAUDE.md", ".claude/agent-memory/reviewer/note.md"];
    let whole = whole.map(|path| format!("{FOLDER}/{path}"));
    assert_eq!(paths.collect::<Vec<_>>(), whole);
}

fn with_status(mut block: Value, status: &str) -> Value {
    block["tool"]["status"] = status.into();
    block
}

#[test]
fn instructions_count_only_where_its_model_did_not_have_them() {
    let blocks = vec![
        ran("a", 1, "cat CLAUDE.md && cat docs/CLAUDE.md"),
        read("b", 2, "D:\\other\\CLAUDE.md"),
        read("c", 3, "C:\\Users\\me\\.claude\\CLAUDE.md"),
        read("d", 4, "C:\\work\\app\\.claude\\rules\\a.md"),
    ];
    // Of an older reply nobody knows what it had, but Claude Code gives it those of its folder and above.
    let older = known(&reply("claude", blocks.clone(), json!({})));
    assert_eq!(names(&older.read), ["docs/CLAUDE.md", "other/CLAUDE.md"]);
    assert_eq!(older.read[0].path, "C:\\work\\app/docs/CLAUDE.md");
    let codex = known(&reply("codex", blocks.clone(), json!({})));
    assert_eq!(codex.read.len(), 4);
    let had = json!([{ "path": "C:\\work\\app\\CLAUDE.md" }, { "path": "D:\\other\\CLAUDE.md" }]);
    let told = known(&reply("claude", blocks, memory(had, json!([]))));
    assert_eq!(names(&told.read), ["docs/CLAUDE.md", ".claude/CLAUDE.md"]);
}

#[test]
fn the_memories_it_wrote_by_its_edits_and_its_commands() {
    let bash = KEPT.replace("C:", "/c").replace('\\', "/");
    let edits = json!({ "fileChanges": { "revision": 2, "edits": [
        { "id": "a", "files": [patch(&format!("{KEPT}\\one.md"), "modified", ["1", "2"])] },
        { "id": "b", "files": [patch("C:\\work\\app\\src\\a.rs", "added", ["", "x"])] },
        { "id": "d", "files": [
            patch(&format!("{KEPT}\\one.md"), "modified", ["3", "4"]),
            patch(&format!("{KEPT}\\MEMORY.md"), "modified", ["- a", "- b"]),
        ] },
    ] } });
    let wrote = json!([
        { "id": "c", "at": 3_000, "file": patch(&format!("{bash}/one.md"), "modified", ["2", "3"]) },
        { "id": "e", "at": 5_000, "file": patch(&format!("{bash}/new.md"), "added", ["", "hi"]) },
    ]);
    let blocks = vec![
        read("r", 500, &format!("{KEPT}\\one.md")),
        read("s", 600, &format!("{KEPT}\\seen.md")),
        call("a", 1_000, json!({ "operation": "edit" })),
        call("b", 2_000, json!({ "operation": "edit" })),
        ran("c", 3_000, "node change.mjs"),
        call("d", 4_000, json!({ "operation": "edit" })),
        ran("e", 5_000, "node change.mjs"),
    ];
    let message = reply("claude", blocks, with(edits, memory(json!([]), wrote)));
    let known = known(&message);
    let told: Vec<_> = known
        .wrote
        .iter()
        .map(|own| (own.memory.name.as_ref(), own.file.counts, own.memory.at))
        .collect();
    // The command's step stands between the two edits, so that the three are one change.
    assert_eq!(
        told,
        [
            ("one", Some((1, 1)), Some(1_000)),
            ("new", Some((1, 0)), Some(5_000)),
        ]
    );
    assert_eq!(*known.wrote[0].file.hunks[0].lines, ["-1", "+4"]);
    assert_eq!(names(&known.read), ["seen"]);
    assert_eq!(known.lists.len(), 1);
    // The list is named only where nothing else was written.
    let named: Vec<_> = known.named().map(|own| own.memory.name.as_ref()).collect();
    assert_eq!(named, ["one", "new"]);
    let list = Known {
        wrote: Vec::new(),
        ..known
    };
    let named: Vec<_> = list.named().map(|own| own.memory.name.as_ref()).collect();
    assert_eq!(named, ["MEMORY.md"]);

    // Undoing the reply's edits leaves what its commands did.
    let undone = Message {
        files_undone: true,
        ..message
    };
    let undone = super::tests::known(&undone);
    let named: Vec<_> = undone.named().map(|own| own.memory.name.as_ref()).collect();
    assert!(named.contains(&"new") && !named.contains(&"MEMORY.md"));
}

#[test]
fn names_that_are_alike_are_told_apart() {
    let paths = [
        "C:\\work\\app\\CLAUDE.md",
        "C:\\work\\app\\native\\CLAUDE.md",
        "/home/me/.claude/CLAUDE.md",
        "/rules/work.md",
    ];
    assert_eq!(
        called(&paths),
        [
            "app/CLAUDE.md",
            "native/CLAUDE.md",
            ".claude/CLAUDE.md",
            "work.md"
        ]
    );
    // The user's own instructions are not called by the id of the account that has them.
    let profile = "C:\\Users\\me\\AppData\\Local\\studio\\profiles\\claude\\38b7-06ab\\CLAUDE.md";
    assert_eq!(
        called(&[profile, paths[0]]),
        [".claude/CLAUDE.md", "app/CLAUDE.md"]
    );
    // The same path twice ends with all of it.
    assert_eq!(called(&["/a/b.md", "/a/b.md"]), ["a/b.md", "a/b.md"]);
}

fn given_in(messages: &[Message]) -> Vec<String> {
    let files = given_to(messages, messages.len() - 1).into_iter();
    files.map(|file| file_name(&file.path).to_owned()).collect()
}

#[test]
fn what_a_model_was_given_stays_until_its_context_is_compacted() {
    let base = |tokens: u64| json!([{ "path": "/w/CLAUDE.md", "tokens": tokens }]);
    let came = |name: &str, at: u64| json!({ "path": format!("/w/.claude/rules/{name}.md"), "by": "/w/a.rs", "at": at });
    let of = |provider: &str, blocks: Vec<Value>, given: Value| {
        reply(provider, blocks, memory(given, json!([])))
    };
    let mut first = base(9);
    first.as_array_mut().unwrap().push(came("a", 50));
    let first = of("claude", vec![], first);
    let second = of("claude", vec![], json!([came("b", 10), came("a", 20)]));
    let messages = [first.clone(), second.clone()];
    assert_eq!(given_in(&messages), ["CLAUDE.md", "a.md", "b.md"]);

    // One compacted on the way has what came after that, with what its session begins with again.
    let mut later = base(12);
    let more = later.as_array_mut().unwrap();
    more.extend([came("c", 100), came("d", 900)]);
    let mut third = of(
        "claude",
        vec![ran("x", 90, "ls"), ran("y", 800, "ls")],
        later,
    );
    third.compactions = serde_json::from_value(json!([{ "id": "k", "revision": 2,
        "status": "complete", "trigger": "auto", "after": 1 }]))
    .unwrap();
    let messages = [first.clone(), second.clone(), third.clone()];
    assert_eq!(given_in(&messages), ["CLAUDE.md", "d.md"]);
    assert_eq!(given_to(&messages, 2)[0].tokens, Some(12));
    // Nothing came after a compaction that is a reply of its own.
    third.compact = true;
    assert_eq!(given_in(&[first.clone(), third]), ["CLAUDE.md"]);

    // Another agent begins with its own.
    let codex = of("codex", vec![], json!([{ "path": "/w/AGENTS.md" }]));
    assert_eq!(given_in(&[first.clone(), codex]), ["AGENTS.md"]);
    let older = reply("codex", vec![], json!({}));
    assert!(given_in(&[first, older]).is_empty());
}

/// What the replies of the user's own chats knew, how long that takes to tell, and names that say something
/// was taken for a memory that is none. `REAL_CHATS` names the app's data, or a copy, of which this only reads.
#[test]
#[ignore = "reads the user's chats, which REAL_CHATS names"]
fn what_the_replies_of_real_chats_knew() {
    use crate::model::read;
    use std::{collections::BTreeMap, fs, path::PathBuf, time::Instant};
    #[derive(serde::Deserialize)]
    struct Saved {
        messages: Vec<Box<serde_json::value::RawValue>>,
        #[serde(default)]
        location: Value,
    }
    let folder = std::env::var("REAL_CHATS").expect("REAL_CHATS names the app's data");
    let many = std::env::var("REAL_CHATS_MANY")
        .ok()
        .and_then(|own| own.parse().ok());
    let files = fs::read_dir(PathBuf::from(folder).join("chats")).unwrap();
    // The app that has them may save one meanwhile, whose file is another then.
    let files = files.filter_map(|file| {
        let path = file.ok()?.path();
        Some((fs::metadata(&path).ok()?.modified().ok()?, path))
    });
    let mut files: Vec<_> = files.collect();
    files.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    files.truncate(many.unwrap_or(200));
    let (mut replies, mut named, mut only_read, mut longest) = (0, 0, 0, (0., 0., 0));
    let (mut odd, mut seen) = (BTreeMap::new(), BTreeMap::new());
    for (_, file) in &files {
        let text = fs::read_to_string(file).unwrap_or_default();
        let Some(saved) = read::json::<Saved>(&text) else {
            continue;
        };
        let own = saved.messages.iter();
        let messages: Vec<Message> = own.filter_map(|own| read::json(own.get())).collect();
        let place = Place {
            folder: saved.location["path"]
                .as_str()
                .map(|path| path.to_owned().into()),
            root: None,
        };
        let tell = || {
            let began = Instant::now();
            let all = messages
                .iter()
                .enumerate()
                .filter(|(_, own)| own.is_reply());
            let all = all.map(|(at, own)| Known::of(own, &place, || given_to(&messages, at)));
            let all: Vec<Known> = all.collect();
            (began.elapsed().as_secs_f64() * 1000., all)
        };
        let (first, _) = tell();
        let (again, all) = tell();
        if first > longest.0 {
            longest = (first, again, all.len());
        }
        for known in &all {
            replies += 1;
            named += usize::from(known.is_named());
            only_read += usize::from(!known.is_named() && !known.read.is_empty());
            let wrote = known.wrote.iter().map(|own| &own.memory);
            for own in known.read.iter().chain(wrote) {
                *seen.entry(own.name.clone()).or_insert(0) += 1;
                let plain = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
                if !own.name.chars().all(plain) {
                    *odd.entry((own.name.clone(), own.path.clone())).or_insert(0) += 1;
                }
            }
            for own in &known.skills {
                *seen
                    .entry(format!("skill {}", own.name).into())
                    .or_insert(0) += 1;
            }
        }
    }
    println!(
        "{} chats, {replies} replies: {named} name something, {only_read} only read",
        files.len()
    );
    println!(
        "the longest took {:.1} ms at first and {:.2} ms again, over {} replies",
        longest.0, longest.1, longest.2
    );
    let mut most: Vec<_> = seen.into_iter().collect();
    most.sort_by_key(|(_, times)| std::cmp::Reverse(*times));
    println!("most: {:?}", &most[..most.len().min(24)]);
    let skills: Vec<_> = most
        .iter()
        .filter(|(name, _)| name.starts_with("skill "))
        .collect();
    println!("skills: {:?}", &skills[..skills.len().min(24)]);
    for ((name, path), times) in odd {
        println!("odd {times} {name} | {path}");
    }
}
