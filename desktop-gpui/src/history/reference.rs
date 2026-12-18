use super::changes;
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};
use studio_domain::Message;

pub(super) fn reference(cases: &[Value]) -> Vec<Value> {
    let mut process = Command::new("node")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/history/reference.mjs"
        ))
        .env("TZ", "UTC")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Node is required for 1.x reference tests");
    process
        .stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(cases).unwrap())
        .unwrap();
    let result = process.wait_with_output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let values: Vec<Value> = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(values.len(), cases.len());
    values
}
fn message() -> Value {
    json!({"id":"message","role":"assistant","status":"complete","createdAt":"2026-12-17","blocks":[]})
}
fn files(patches: Value) -> Value {
    let mut m = message();
    m["fileChanges"] = json!({"revision":1,"edits":[{"id":"edit","files":patches}]});
    m
}
fn change(path: &str, at: u64, before: &str, after: &str) -> Value {
    json!({"path":path,"kind":"modified","hunks":[{"oldStart":at,"newStart":at,"oldLines":1,"newLines":1,"lines":[format!("-{before}"),format!("+{after}")]}]})
}

#[test]
fn recorded_and_legacy_edits_follow_v1_across_memory_renames_overlap_and_gaps() {
    let patch = |left: &str, right: &str| files(json!([change("src/a.rs", 1, left, right)]));
    let new_file = json!({"path":"empty","kind":"added","hunks":[]});
    let mut old = message();
    old["blocks"] = json!([{"type":"activity","text":"edit","tool":{"name":"edit","operation":"edit","path":"src/a.rs","status":"complete","facts":[{"label":"Files","value":"src/another.rs\ninvalid\u{0000}"}]}}]);
    let mut limited = files(json!([{"path":"CLAUDE.local.md","kind":"modified"}]));
    limited["fileChanges"]["limited"] = json!(true);
    let mut rename = change("dst.txt", 2, "b", "c");
    rename["previousPath"] = json!("src.txt");
    rename["kind"] = json!("renamed");
    let paths = [
        "C:\\Projects\\studio\\src\\a.ts",
        "c:/Projects/studio/docs/new.md",
    ];
    let mut batches = vec![
        vec![old.clone()],
        vec![old, patch("a", "b")],
        vec![limited],
        vec![files(
            json!([new_file,{"path":"empty","kind":"deleted","hunks":[]}]),
        )],
        vec![files(
            json!([new_file,{"path":"empty","kind":"added","hunks":[]}]),
        )],
        vec![files(json!([change("src.txt", 2, "a", "b"), rename]))],
        vec![files(json!([
            change("src.txt", 2, "a", "b"),
            change("dst.txt", 2, "a", "b"),
            rename
        ]))],
        vec![patch("a", "b"), patch("b", "c"), patch("c", "a")],
        vec![patch("a", "b"), patch("new", "c")],
        vec![files(json!([
            change(paths[0], 1, "a", "b"),
            change(paths[1], 2, "b", "c")
        ]))],
        vec![files(json!([
            change(r"D:\demo\a", 1, "a", "b"),
            change("d:/Demo/A", 2, "c", "d")
        ]))],
        vec![files(
            json!([{"path":"src/a","kind":"modified","hunks":[{"oldStart":1,"oldLines":2,"newStart":1,"newLines":2,"lines":[" pre","-last",changes::NO_NEWLINE,"+last"]}]}]),
        )],
        vec![files(
            json!([{"path":"src/a","kind":"modified","hunks":[{"oldStart":1,"oldLines":2,"newStart":2,"newLines":2,"lines":[" pre","-last","+last"]}]}]),
        )],
    ];
    for name in [
        ".claude/agent-memory/first/info.md",
        "profiles/claude/a/agent-memory-local/m/m.txt",
        "/some/projects/-work-sample/memory/record",
        "projects/C--project/memory/MEMORY.md",
        "projects/fake/memory/file",
        "dir/Memories/task",
        "profiles/codex/xx/memories/sub/note",
        "unrelated-folder/CLAUDE.md",
        "dir/.codex/memories/test.txt",
        "dir/not-claude.md",
    ] {
        batches.push(vec![files(json!([change(name, 1, "a", "b")]))]);
    }
    // Mirror 1.x's randomized edit exercise. Compare entire reconstructed hunks and paths.
    let mut seed = 73u32;
    let mut pick = |max: usize| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed as usize % max
    };
    for _ in 0..80 {
        let mut source = vec!["zero", "one", "two", "three", "four", "five"];
        let mut trial = Vec::new();
        for _ in 0..12 {
            let at = pick(source.len() + 1);
            let count = pick(3.min(source.len() - at) + 1);
            let after: Vec<_> = (0..pick(4))
                .map(|_| ["zero", "one", "new", "changed"][pick(4)])
                .collect();
            let before = source
                .splice(at..at + count, after.iter().copied())
                .collect::<Vec<_>>();
            let lines = before
                .iter()
                .map(|row| format!("-{row}"))
                .chain(after.iter().map(|row| format!("+{row}")))
                .collect::<Vec<_>>();
            let hunk = json!({"oldStart":at+usize::from(count>0),"newStart":at+usize::from(!after.is_empty()),"oldLines":count,"newLines":after.len(),"lines":lines});
            trial.push(files(
                json!([{"path":"random.txt","kind":"modified","hunks":[hunk]}]),
            ));
        }
        batches.push(trial);
    }
    let cases = batches
        .iter()
        .map(|messages| json!({"kind":"files","messages":messages}))
        .collect::<Vec<_>>();
    for (i, (batch, expected)) in batches.into_iter().zip(reference(&cases)).enumerate() {
        let items: Vec<Message> = batch
            .into_iter()
            .map(|v| serde_json::from_value(v).unwrap())
            .collect();
        let expected_totals = ["files", "memory"]
            .iter()
            .flat_map(|&key| expected[0][key]["files"].as_array().unwrap())
            .fold((0, 0, 0), |(n, a, r), file| {
                (
                    n + 1,
                    a + file["added"].as_u64().unwrap_or(0),
                    r + file["removed"].as_u64().unwrap_or(0),
                )
            });
        let mut chat = studio_domain::Chat::new(Default::default(), None, 1);
        chat.messages = items.iter().cloned().map(std::sync::Arc::new).collect();
        assert_eq!(super::file_totals(&chat), expected_totals, "comparison {i}");
        let all = changes::summarize(&items);
        let base = all.base(None);
        let paths = all
            .files
            .files
            .iter()
            .chain(&all.memory.files)
            .map(|file| changes::label(&file.path, base.as_deref()))
            .collect::<Vec<_>>();
        assert_eq!(json!([all, base, paths]), expected, "batch {i}");
    }
}

#[test]
fn sparse_coordinates_and_incomplete_edits_do_not_invent_source_or_allocate_unknown_text() {
    let at = 9_007_199_254_740_991;
    let mut duplicate = files(json!([change("f", 1, "a", "b")]));
    let original = duplicate["fileChanges"]["edits"][0].clone();
    duplicate["fileChanges"]["edits"]
        .as_array_mut()
        .unwrap()
        .push(original);
    let items: Vec<Message> = vec![
        files(json!([
            change("wide.txt", at, "a", "b"),
            change("wide.txt", at, "b", "c")
        ])),
        duplicate,
    ]
    .into_iter()
    .map(|v| serde_json::from_value(v).unwrap())
    .collect();
    let all = changes::summarize(&items);
    let files = all.for_scope(false);
    assert_eq!(files.files[0].unavailable, Some(changes::UNAVAILABLE));
    let h = &files.files[1].hunks.as_ref().unwrap()[0];
    assert_eq!(h.old_start, at);
    assert_eq!(h.lines, ["-a", "+c"]);
    assert_eq!(files.totals(), (1, 1));
}

fn call(id: impl std::fmt::Display, custom: Value) -> Value {
    let mut t = json!({"id":id.to_string(),"name":"Tool","revision":1,"category":"tool","status":"complete","agents":[],"facts":[],"sources":[]});
    t.as_object_mut()
        .unwrap()
        .extend(custom.as_object().unwrap().clone());
    t
}
#[test]
fn all_action_tenses_deduplication_and_nested_failures_match_the_v1_grammar() {
    use super::{field, groups, list, live};
    let mut choices = vec![
        json!({"name":"Before","category":"hook"}),
        json!({"name":"After","category":"hook","operation":"hookContext","detail":"setup"}),
        json!({"name":"Read","path":"C:\\Studio\\src\\hello.rs","facts":[{"label":"Also read","value":"C:/STUDIO/src/a.rs\nC:/Studio/src/HELLO.rs"}]}),
        json!({"name":"Read","path":"c:/studio/src/hello.rs"}),
        json!({"name":"Write","operation":"edit","path":"C:/Studio/src/hello.rs","facts":[{"label":"Files","value":" C:/Studio/src/a.rs \nC:/Studio/src/HELLO.rs\n"}]}),
        json!({"name":"Glob","query":"*.ts","path":"c:/studio/code"}),
        json!({"operation":"grep","path":"C:/Studio/src"}),
        json!({"name":"Bash","command":"git status\npreview"}),
        json!({"name":"Run command","detail":"Command"}),
        json!({"category":"search","name":"Web search","query":"value"}),
        json!({"category":"search","name":"Open web page","detail":"https://example.invalid"}),
        json!({"category":"agent","agents":[{"id":"a","name":"Alpha","status":"complete"},{"id":"b","name":"Beta","status":"complete"}]}),
        json!({"category":"agent","agents":[{"id":"c","agentId":"a","name":"Alpha","status":"complete"}]}),
        json!({"category":"agent","agents":[{"id":"d","name":"Delta","status":"running","background":true}]}),
        json!({"name":"Bash","command":"build","background":true}),
        json!({"operation":"sendMessage","detail":"Beta"}),
        json!({"operation":"receivedMessage","detail":"Beta"}),
        json!({"operation":"listAgents"}),
        json!({"name":"Skill: QA","category":"skill"}),
        json!({"name":"view_image","path":"fake.png"}),
        json!({"operation":"generateImage","detail":"sample"}),
        json!({"name":"Artifact","operation":"artifact:publish","detail":"A","facts":[{"label":"Link","value":"safe"}]}),
        json!({"name":"Artifact","operation":"artifact:publish","detail":"B","facts":[{"label":"Link","value":"safe"}]}),
        json!({"operation":"rest","detail":"Next sample","until":0}),
        json!({"name":"mcp__custom__check"}),
        json!({"name":"Connected tool: execute","facts":[{"label":"Connection","value":"sample"}]}),
        json!({"name":"AskUserQuestion"}),
        json!({"name":"Monitor","command":"process"}),
        json!({"name":"TodoWrite"}),
        json!({"name":"ToolSearch","query":"deferred"}),
        json!({"name":"Workflow"}),
        json!({"name":"mcp__agent_studio__visualize"}),
    ];
    for op in [
        "list",
        "list_types",
        "describe_type",
        "quickstart",
        "list_files",
        "read_file",
        "open",
        "read",
        "delete",
        "pin",
        "unpin",
        "comments",
        "reply",
        "resolve",
        "read_db",
        "write_db",
    ] {
        choices
            .push(json!({"name":"Artifact","operation":format!("artifact:{op}"),"detail":"Doc"}));
    }
    for name in [
        "Write",
        "Find files",
        "List files",
        "EnterPlanMode",
        "ExitPlanMode",
        "Check the computer",
        "Reserve the computer",
        "Wait for the computer",
        "Release the computer",
        "Stop a chat's programs",
        "List workflows",
        "Read a workflow",
        "Save a workflow",
        "Run a workflow",
        "Check a workflow run",
        "Wait for a workflow run",
        "Start a dynamic workflow",
    ] {
        choices.push(json!({"name":name}));
    }
    let children = vec![
        call("child1", json!({"parentId":"a","status":"blocked"})),
        call("child2", json!({"parentId":"d","status":"running"})),
        call("child3", json!({"parentId":"b","status":"error"})),
        call(
            "child4",
            json!({"parentId":"b","agents":[{"id":"nested","status":"error"}]}),
        ),
    ];
    let mut cases = Vec::new();
    for reply in ["running", "complete", "error", "cancelled"] {
        for state in [
            "running",
            "complete",
            "error",
            "unknown",
            "blocked",
            "cancelled",
        ] {
            let options = json!({"folder":"c:/studio","now":1000,"writing":state=="running","newFile":state=="cancelled"});
            let all = choices
                .iter()
                .cloned()
                .enumerate()
                .map(|(index, p)| {
                    let mut tool = call(index, p);
                    tool["status"] = json!(state);
                    tool
                })
                .collect::<Vec<_>>();
            for tools in [
                all.as_slice(),
                &all[0..2],
                &all[2..5],
                &all[7..10],
                &all[11..13],
                &all[13..14],
                &all[14..15],
                &all[21..23],
            ] {
                cases.push(json!({"kind":"calls","reply":reply,"tools":tools,"children":children,"options":options}));
            }
        }
    }
    let varied = vec![
        call("file", json!({"name":"Read","status":"complete"})),
        call("cmd", json!({"operation":"command","status":"blocked"})),
        call("write", json!({"name":"Edit","status":"unknown"})),
        call("more", json!({"name":"Write","status":"error"})),
    ];
    cases
        .push(json!({"kind":"calls","reply":"complete","tools":varied,"children":[],"options":{}}));
    for (test, expected) in cases.iter().zip(reference(&cases)) {
        let status = serde_json::from_value(test["reply"].clone()).unwrap();
        let calls = list(test, "tools").iter().collect::<Vec<_>>();
        let all = groups::Calls::new(
            &calls
                .iter()
                .copied()
                .chain(list(test, "children"))
                .collect::<Vec<_>>(),
        );
        let summary = groups::summarize(&calls, status, &all);
        let options = &test["options"];
        let rows = calls
            .iter()
            .map(|t| {
                live::label(
                    t,
                    groups::Outcome::tool(t, status),
                    options["folder"].as_str(),
                    options["newFile"] == true,
                    options["writing"] == true,
                    1000,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            json!(summary),
            expected[0],
            "{} {}",
            field(test, "reply"),
            field(calls[0], "status")
        );
        assert_eq!(json!(groups::icon(&calls)), expected[1]);
        for (index, row) in rows.iter().enumerate() {
            assert_eq!(json!(row), expected[2][index], "call {}", calls[index]);
        }
    }
}
#[test]
fn folded_calls_remain_reachable_after_reactivation_and_open_rows_are_preserved() {
    use super::{
        list,
        live::{Memory, Row},
    };
    let mut memory = Memory::default();
    let mut frames = Vec::new();
    let mut calls = vec![call(0, json!({"status":"running"}))];
    frames.push(json!({"calls":calls,"last":true}));
    calls[0]["status"] = json!("complete");
    calls.push(call(1, json!({"status":"running"})));
    frames.push(json!({"calls":calls,"last":true,"opened":["0"]}));
    frames.push(json!({"calls":calls,"last":true,"opened":[]}));
    calls[0]["status"] = json!("running");
    calls[0]["revision"] = json!(2);
    frames.push(json!({"calls":calls,"last":false}));
    calls.extend((2..19).map(|id| call(id, json!({"status":"running"}))));
    frames.push(json!({"calls":calls,"last":true}));
    frames.push(json!({"calls":calls,"last":false,"expanded":true}));
    let expected = reference(&[json!({"kind":"fold","frames":frames})]);
    for (i, f) in frames.iter().enumerate() {
        let calls = list(f, "calls").iter().collect::<Vec<_>>();
        let rows = memory.rows(
            "key",
            &calls,
            f["last"] == true,
            f["expanded"] == true,
            |id| list(f, "opened").iter().any(|v| v == id),
        );
        let actual = rows
            .into_iter()
            .map(|r| match r {
                Row::Summary(id, calls) => json!([
                    format!("call:{id}"),
                    calls.iter().map(|c| &c["id"]).collect::<Vec<_>>()
                ]),
                Row::More(n) => json!(["more", n]),
                Row::Call { again, call } => json!([
                    format!(
                        "{}:{}",
                        if again { "again" } else { "call" },
                        call["id"].as_str().unwrap()
                    ),
                    call["id"]
                ]),
            })
            .collect::<Vec<_>>();
        assert_eq!(json!(actual), expected[0][i], "frame {i}");
    }
}

#[test]
fn steering_and_compaction_count_hidden_entries_and_interim_messages_split_work() {
    use super::timeline::{Group, Timeline};
    let mut m = message();
    m["blocks"] = json!([
        {"type":"activity","text":"Starting the provider CLI"},
        {"type":"reasoning","id":"m:1","revision":1,"text":"A"},
        {"type":"reasoning","id":"m:2","revision":1,"text":"A"},
        {"type":"activity","text":"read","tool":call(1,json!({"operation":"read"}))},
        {"type":"activity","text":"tool","tool":call(2,json!({}))},
        {"type":"activity","text":"Using tool"},
        {"type":"activity","text":"An update","progress":{"id":"update","revision":1}},
        {"type":"activity","text":"Using legacy tool","tool":call("activity-limit",json!({}))},
        {"type":"activity","text":"Final","progress":{"id":"last","revision":1}},
    ]);
    m["images"] = json!([{"id":"image-one"},{"id":"image-two"}]);
    let mut cases = Vec::new();
    for compact in [false, true] {
        for status in ["running", "complete"] {
            for n in 0..11 {
                let mut v = m.clone();
                v["compact"] = json!(compact);
                v["status"] = json!(status);
                v["interim"] = json!([{"id":"update","at":"morning"}]);
                if n == 1 {
                    v["interim"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({"id":"last"}));
                }
                if n == 2 {
                    v["blocks"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({"type":"markdown","text":"Final"}));
                }
                if n == 3 {
                    v["proposedPlans"] = json!([{"text":"Later"}]);
                }
                v["steering"] = json!([{"id":"a","text":"unplaced"},{"id":"b","text":"placed"},{"id":"c","text":"earlier"}]);
                v["steeringPlaces"] = json!([{"id":"b","after":n,"images":["image-two"],"at":"noon"},{"id":"c","after":2}]);
                v["compactions"] = json!([{"id":"first","after":n},{"id":"second"}]);
                cases.push(json!({"kind":"chronology","message":v}));
            }
        }
    }
    for test in [m.clone(), {
        m["interim"] = json!([{"id":"last","at":"evening"}]);
        m
    }] {
        cases.push(json!({"kind":"chronology","message":test}));
    }
    for (i, (case, expect)) in cases.iter().zip(reference(&cases)).enumerate() {
        let m: Message = serde_json::from_value(case["message"].clone()).unwrap();
        let timeline = Timeline::read(&m);
        let sections = timeline
            .sections
            .iter()
            .map(|s| {
                let groups = s
                    .groups
                    .iter()
                    .map(|g| match g {
                        Group::Calls(tools) => {
                            json!(tools.iter().map(|t| &t["id"]).collect::<Vec<_>>())
                        }
                        Group::Thought { id, text, .. } => json!(["thought", id, text]),
                        Group::Note { text, progress, .. } => json!(["note", progress, text]),
                        Group::Compaction(c) => json!(["compact", c["id"]]),
                    })
                    .collect::<Vec<_>>();
                json!([
                    s.key,
                    s.steer.as_ref().map(|s| &s.text),
                    s.steer.as_ref().map_or(&[][..], |s| s.images.as_slice()),
                    s.sent.as_ref().map(|s| &s.text),
                    s.since,
                    groups
                ])
            })
            .collect::<Vec<_>>();
        assert_eq!(json!([timeline.answer, sections]), expect, "case {i}");
    }
}

#[test]
fn nested_conversations_and_background_handoffs_follow_v1_with_cycle_guards() {
    use super::{
        agents::{Conversation, Handovers, running},
        background::Snapshot,
        field, list,
        timeline::Group,
    };
    use std::sync::Arc;
    let fixture = |id: &str, status: &str, previous: Option<&str>, calls: Vec<Value>| {
        let mut m = message();
        m["id"] = json!(id);
        m["runId"] = json!(format!("{id}run"));
        m["status"] = json!(status);
        if let Some(p) = previous {
            m["tookOver"] = json!(p);
        }
        m["createdAt"] = json!("2026-10-16T00:00:00.000Z");
        m["blocks"] = json!(
            calls
                .into_iter()
                .map(|tool| json!({"type":"activity","text":tool["name"],"tool":tool}))
                .collect::<Vec<_>>()
        );
        m
    };
    let agent_data = json!([
        {"id":"a","name":"Reader","status":"complete","model":"claude-haiku-4-5-20251001","reasoning":"xhigh","messages":[{"id":"0","text":"Test","after":1,"complete":true},{"id":"next","text":"Summary","complete":true},{"id":"many","text":"Approach","after":0,"complete":true}],"result":"internal\n[Subagent hand-back] report\n  Summary\nagentId: hidden"},
        {"id":"b","name":"Writer","status":"running","parentId":"a","reasoning":"fresh","messages":[{"id":"still","text":"In flight","complete":false}]},
        {"id":"c","name":"Checker","status":"blocked","parentId":"a","result":"<persisted-output>","messages":[{"id":"res","text":"Checked","complete":false}]},
        {"id":"d","name":"Follow","status":"running","background":true,"parentId":"b","result":"<truncated-output>","messages":[{"id":"past","text":"This is a report.","complete":true}]},
        {"id":"e","name":"Quoted","status":"unknown","result":"[Subagent hand-back]\n  not a real wrapper"},
    ]);
    let mut first = fixture(
        "first",
        "complete",
        Some("second"),
        vec![
            call(
                "claude:agents",
                json!({"category":"agent","agents":agent_data}),
            ),
            call("a1", json!({"parentId":"a"})),
            call("a2", json!({"parentId":"a"})),
            call("b1", json!({"parentId":"b"})),
            call("b2", json!({"parentId":"b","status":"running"})),
            call("d1", json!({"parentId":"d"})),
            call(
                "w",
                json!({"background":true,"operation":"monitor","status":"running","startMs":1700}),
            ),
            call(
                "f",
                json!({"background":true,"operation":"command","status":"running","command":"private argument"}),
            ),
        ],
    );
    let second = fixture(
        "second",
        "complete",
        Some("first"),
        vec![call(
            "second-task",
            json!({"background":true,"status":"running"}),
        )],
    );
    let now = 1_792_160_000_000u64;
    let host = json!({"kind":"snapshot","conversationId":"chat","monitored":false,"runs":[
        {"id":"unowned","kind":"monitor","label":"Watch","runId":"external","elapsedMs":1800},
        {"id":"runner","kind":"command","label":"New","runId":"lastrun","elapsedMs":600},
        {"id":"second-task","kind":"command","label":"Old","runId":"secondrun","elapsedMs":5000},
        {"id":"running","kind":"command","label":"Active","runId":"lastrun","elapsedMs":2700},
    ]});
    let mut cases = Vec::new();
    for status in ["running", "complete", "error"] {
        for parent in [Some("second"), None, Some("missing")] {
            let last = fixture(
                "last",
                status,
                parent,
                vec![call(
                    "running",
                    json!({"status":"running","background":true,"elapsedMs":6100,"detail":"Live"}),
                )],
            );
            cases.push(json!({"kind":"delegation","messages":[first,second,last],"options":{"snapshot":host,"at":now-590,"now":now}}));
        }
    }
    first["blocks"][0]["tool"]["agents"][1]["status"] = json!("cancelled");
    cases.push(json!({"kind":"delegation","messages":[first,second],"options":{"snapshot":host,"at":now-590,"now":now}}));
    for (case, expected) in cases.iter().zip(reference(&cases)) {
        let messages: Vec<Arc<Message>> = serde_json::from_value(case["messages"].clone()).unwrap();
        let snapshot = Snapshot::read(&host, now - 590).unwrap().1;
        assert!(snapshot.monitored);
        let takeovers = Handovers::read(&messages);
        for (index, m) in messages.iter().enumerate() {
            let earlier = takeovers.earlier(index, &messages);
            let taken = takeovers.carried(index);
            let runs = snapshot.rows(m, &earlier, takeovers.latest == Some(index), taken, now);
            assert!(runs.iter().all(|r| !r.label.contains("private")));
            let workers = running(m, &earlier);
            let mut agents = Vec::new();
            for id in m
                .blocks
                .iter()
                .filter_map(|b| b.tool())
                .flat_map(|t| list(t, "agents"))
                .map(|a| field(a, "id"))
            {
                let v = Conversation::find(m, id, taken).unwrap();
                let mut timeline = Vec::new();
                for g in v.groups() {
                    match g {
                        Group::Note { text, .. } => timeline.push(text.to_owned()),
                        Group::Calls(tools) => timeline
                            .extend(tools.iter().map(|t| format!("call:{}", field(t, "id")))),
                        _ => panic!("Unexpected subagent content"),
                    }
                }
                let key = format!("claude:agents:{id}");
                let tools = v.tools();
                let nested = tools.iter().find(|t| t["id"] == key).map(|t| &t["status"]);
                agents.push(json!([
                    v.agent["id"],
                    v.parent.map(|p| &p["id"]),
                    nested,
                    v.live,
                    v.result,
                    v.interrupted,
                    v.model,
                    v.reasoning,
                    timeline
                ]));
            }
            let actual = json!([
                taken,
                earlier.iter().map(|m| &m.id).collect::<Vec<_>>(),
                runs.iter()
                    .map(|r| json!([r.id, r.label, r.monitor, r.elapsed]))
                    .collect::<Vec<_>>(),
                workers
                    .iter()
                    .map(|w| json!([
                        w.id,
                        w.message,
                        w.calls,
                        w.latest.map(|t| &t["id"]),
                        w.name,
                        w.background
                    ]))
                    .collect::<Vec<_>>(),
                agents
            ]);
            assert_eq!(actual, expected[index], "message {index}");
        }
    }
    assert!(Snapshot::read(&json!({"kind":"tool","conversationId":"c","runs":[]}), now).is_none());
    assert!(
        Snapshot::read(
            &json!({"kind":"snapshot","conversationId":"c","runs":[],"monitored":true}),
            now
        )
        .unwrap()
        .1
        .monitored
    );
}

#[test]
fn collapsed_replies_leave_large_work_unbuilt_with_matching_answer_and_eligibility() {
    use super::timeline::{Closed, Timeline};
    use std::sync::Arc;
    let variants = [
        json!({"type":"activity","text":"Connected to Claude"}),
        json!({"type":"activity","text":"Using the tool"}),
        json!({"type":"activity","text":"done","progress":{"id":"p","revision":1}}),
        json!({"type":"activity","text":"other","progress":{"id":"q","revision":1}}),
        json!({"type":"reasoning","text":"note","revision":1,"id":"thought"}),
        json!({"type":"activity","text":"Tool","tool":call(1,json!({"operation":"edit"}))}),
        json!({"type":"markdown","text":""}),
        json!({"type":"markdown","text":"done"}),
    ];
    for a in &variants {
        for b in &variants {
            for c in &variants {
                let mut m = message();
                m["blocks"] = json!([a, b, c]);
                let mut item = Arc::new(serde_json::from_value::<Message>(m).unwrap());
                assert!(Closed::eligible(&item));
                let folded = Closed::read(&item);
                let fast = folded.timeline(&item);
                let full = Timeline::read(&item);
                assert_eq!(fast.answer, full.answer);
                assert_eq!(fast.sections[0].folded, !full.sections[0].groups.is_empty());
                assert!(fast.sections[0].groups.is_empty() && fast.tools.is_empty());
                Arc::make_mut(&mut item).blocks.clear();
                assert!(!folded.current(&item));
            }
        }
    }
    let mut many = message();
    let sample =
        json!({"type":"activity","text":"Read","tool":call(1,json!({"operation":"read"}))});
    many["blocks"] = json!(vec![sample; 5000]);
    let item = Arc::new(serde_json::from_value::<Message>(many).unwrap());
    let fast = Closed::read(&item).timeline(&item);
    assert!(fast.sections[0].folded && fast.sections[0].groups.is_empty() && fast.tools.is_empty());
}

#[test]
fn conversation_takeovers_react_to_the_owner_without_rebuilding_for_each_chunk() {
    use super::agents::Handovers;
    use std::sync::Arc;
    use studio_domain::{Block, Status};
    let mut messages = (0..20)
        .map(|i| {
            let mut m = message();
            m["id"] = json!(format!("m{i}"));
            if i == 19 {
                m["status"] = json!("running");
                m["tookOver"] = json!("m5");
            }
            Arc::new(serde_json::from_value::<Message>(m).unwrap())
        })
        .collect::<Vec<_>>();
    let handovers = Handovers::read(&messages);
    assert!(handovers.carried(5) && handovers.current(&messages, 5));
    let last = messages.last_mut().unwrap();
    Arc::make_mut(last)
        .blocks
        .push(Arc::new(Block::markdown("More…".into())));
    assert!(handovers.current(&messages, 19));
    Arc::make_mut(&mut messages[5]).status = Status::Running;
    assert!(!handovers.current(&messages, 19));
    let handovers = Handovers::read(&messages);
    assert!(!handovers.carried(5));
    messages.swap(4, 5);
    assert!(!handovers.current(&messages, 4));
}
