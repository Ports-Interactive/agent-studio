//! What an agent reads when it asks where time went, of chats saved as the app saves them. What a
//! report holds of any chat is compared with the page's in `differential_tests`.
use super::{answer, tool::NAME};
use crate::{
    protocol::{time_spent::Ledger, RunEvent},
    providers::workflow_calls::{Call, Context},
    reply_record::Records,
    runner::EventSink,
    sends::tests::{answered, chat, said, Theater, ACCOUNT, CHAT, OTHER},
};
use serde_json::{json, Value};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const THIRD: &str = "a0000000-0000-4000-8000-00000000000c";

fn with(mut one: Value, more: Value) -> Value {
    let more = more.as_object().unwrap().clone();
    one.as_object_mut().unwrap().extend(more);
    one
}

/// A reply that took so long, spent so, and ran these commands, each for so many milliseconds.
fn took(ms: u64, spent: Value, commands: &[(&str, u64)]) -> Value {
    let mut blocks = vec![json!({"type": "markdown", "text": "Done."})];
    for (at, (command, ms)) in commands.iter().enumerate() {
        blocks.push(json!({"type": "activity", "text": "Run command", "tool": {
            "id": format!("t{at}"), "revision": 1, "category": "tool", "name": "Run command",
            "status": "complete", "operation": "command", "command": command, "commandRun": true,
            "elapsedMs": ms, "facts": [], "sources": [], "agents": [],
        }}));
    }
    let reply = answered("Done.");
    let run = reply["runId"].clone();
    let more = json!({"durationMs": ms, "blocks": blocks,
        "timeSpent": {"version": 1, "revision": 1, "runId": run, "spent": spent, "requests": 3}});
    with(reply, more)
}

fn titled(id: &str, title: &str, updated: &str, folder: &str, messages: &[Value]) -> Value {
    let place = json!({"computerId": "d0000000-0000-4000-8000-00000000000b",
        "environmentId": "d0000000-0000-4000-8000-00000000000b", "path": folder});
    let more = json!({"title": title, "updatedAt": updated, "location": place});
    with(chat(id, messages), more)
}

/// Two chats that worked and one of Gemini's, whose replies record no time.
fn theater() -> Theater {
    let theater = Theater::open();
    let first = took(
        90_000,
        json!({"commands": 60_000, "thinking": 30_000}),
        &[("npm test", 60_000)],
    );
    let second = took(
        10_000,
        json!({"writing": 10_000}),
        &[("git status", 2000), ("cat C:/work/a.ts", 1500)],
    );
    let gemini = with(answered("Hello."), json!({"durationMs": null}));
    let gemini = {
        let mut gemini = gemini;
        gemini.as_object_mut().unwrap().remove("durationMs");
        gemini
    };
    theater.save(
        &[
            titled(
                CHAT,
                "Fix the login",
                "2026-12-20T14:00:00.000Z",
                "C:/work",
                &[said("## Fix it\nplease"), first, said("Tidy up"), second],
            ),
            titled(
                OTHER,
                "Fix the build",
                "2026-12-22T14:00:00.000Z",
                "C:/work/other",
                &[
                    said("Build it"),
                    took(5000, json!({"commands": 5000}), &[("cargo build", 5000)]),
                ],
            ),
            titled(
                THIRD,
                "A question",
                "2026-12-21T14:00:00.000Z",
                "",
                &[said("Hi"), gemini],
            ),
        ],
        |_| {},
    );
    theater
}

fn call(input: Value) -> Call {
    Call {
        id: uuid::Uuid::new_v4().to_string(),
        run_id: uuid::Uuid::new_v4().to_string(),
        conversation_id: CHAT.into(),
        connection_id: Some(ACCOUNT.into()),
        tool: NAME.into(),
        input,
        mission: None,
    }
}

/// What the agent of the first chat reads.
async fn reads(theater: &Theater, input: Value) -> Result<String, String> {
    let app = theater.app.clone();
    let answered = crate::panics::spawn_blocking_tokio(move || answer(&app, &call(input)));
    answered.await.unwrap()
}

#[tokio::test]
async fn an_agent_reads_where_the_time_of_its_chat_went() {
    let theater = theater();
    let report = reads(&theater, json!({})).await.unwrap();
    assert_eq!(
        report,
        "# Time report: Fix the login\n\n\
         Whole chat, 1m 40s over 2 replies, 6 model requests.\n\n\
         | What the reply waited on | Time | Share |\n\
         | --- | ---: | ---: |\n\
         | Commands | 1m 0s | 60% |\n\
         | Thinking | 30.0s | 30% |\n\
         | Writing | 10.0s | 10% |\n\n\
         ## Reading by kind\n\n\
         | Kind | Time | Calls |\n\
         | --- | ---: | ---: |\n\
         | Git | 2.0s | 1 |\n\
         | Reading files | 1.5s | 1 |\n\n\
         ## Commands by kind\n\n\
         | Kind | Time | Calls |\n\
         | --- | ---: | ---: |\n\
         | Tests | 1m 0s | 1 |\n\n\
         ## Longest calls\n\n\
         | Time | Times | Call |\n\
         | ---: | --- | --- |\n\
         | 1m 0s | once | `npm test` |\n\
         | 2.0s | once | Check Git `git status` |\n\
         | 1.5s | once | Read `a.ts` |\n\n\
         ## Replies\n\n\
         | Reply | Time | Made of |\n\
         | --- | ---: | --- |\n\
         | 1. Fix it | 1m 30s | Model 33%, Commands and tools 67% |\n\
         | 2. Tidy up | 10.0s | Model 100% |\n"
    );
    // Fewer rows say how many they leave out.
    let short = reads(&theater, json!({"rows": 1})).await.unwrap();
    assert!(short.contains("2 more not listed.") && !short.contains("git status"));
}

#[tokio::test]
async fn a_reply_from_before_reading_had_its_time_tells_it_by_its_calls() {
    let theater = theater();
    let commands = [("npm test", 6000), ("cat a.ts", 3000), ("rg -n foo", 1000)];
    let mut before = took(
        20_000,
        json!({"commands": 8000, "thinking": 12_000}),
        &commands,
    );
    for (block, start) in [(1usize, 12_000), (2, 18_000), (3, 5000)] {
        before["blocks"][block]["tool"]["startMs"] = start.into();
    }
    before["timeSpent"]["timeline"] = json!({
        "kinds": ["thinking", "commands"],
        "runs": [0, 5000, 1, 1000, 0, 6000, 1, 5000, 0, 1000, 1, 2000],
    });
    before["timeSpent"]["steps"] =
        json!([{"at": 0, "title": "Look"}, {"at": 11_000, "title": "Test"}]);
    // The same as its computer tells it now, which counts what it tells and asks no call.
    let mut now = before.clone();
    now["timeSpent"]["version"] = 2.into();
    let mut chat = theater.chat(CHAT);
    for (reply, spent) in [
        (
            before,
            "| Thinking | 12.0s | 60% |\n| Commands | 4.8s | 24% |\n| Reading | 3.2s | 16% |\n",
        ),
        (
            now,
            "| Thinking | 12.0s | 60% |\n| Commands | 8.0s | 40% |\n",
        ),
    ] {
        chat["messages"] = json!([said("Look and test"), reply]);
        theater.save(&[chat.clone()], |_| {});
        let report = reads(&theater, json!({})).await.unwrap();
        assert!(report.contains(spent), "{report}");
        let looks = report.contains("| Look | 11.0s | 55% | Model 91%, Reading 9% |");
        assert_eq!(looks, spent.contains("Reading"), "{report}");
    }
}

#[tokio::test]
async fn long_lines_show_their_beginning() {
    let theater = theater();
    let command = format!("node -e \"{}\"", "x".repeat(40_000));
    let asked = format!("Do {}", "this and ".repeat(400));
    let mut chat = theater.chat(CHAT);
    let messages = chat["messages"].as_array_mut().unwrap();
    let more = took(5000, json!({"commands": 5000}), &[(&command, 5000)]);
    messages.extend([said(&asked), more]);
    theater.save(&[chat], |_| {});
    for asks in [json!({}), json!({"reply": 3})] {
        let report = reads(&theater, asks).await.unwrap();
        assert!(report.len() < 2500, "{}", report.len());
        assert!(report.contains("node -e \"xxx") && report.contains("xxx…`"));
        assert!(report.contains("Do this and this") && report.contains("…"));
    }
    // A name cut short still says that its reply goes on.
    let mut chat = theater.chat(CHAT);
    let last = chat["messages"].as_array_mut().unwrap().last_mut().unwrap();
    last["status"] = "running".into();
    theater.save(&[chat], |_| {});
    let report = reads(&theater, json!({})).await.unwrap();
    assert!(report.contains("… (still running) | 5.0s |"), "{report}");
}

#[tokio::test]
async fn it_reads_one_reply_by_its_number() {
    let theater = theater();
    let first = reads(&theater, json!({"reply": 1})).await.unwrap();
    assert!(
        first.contains("\n\nReply 1 of 2 (Fix it), 1m 30s, 3 model requests.\n"),
        "{first}"
    );
    assert!(first.contains("npm test") && !first.contains("git status"));
    let last = reads(&theater, json!({"reply": -1})).await.unwrap();
    assert!(last.contains("Reply 2 of 2 (Tidy up), 10.0s"), "{last}");
    assert!(last.contains("git status") && !last.contains("npm test"));
    assert_eq!(reads(&theater, json!({"reply": -2})).await.unwrap(), first);
    for wrong in [0, 3, -3, i64::MIN, i64::MAX] {
        assert_eq!(
            reads(&theater, json!({"reply": wrong})).await.unwrap_err(),
            "\"Fix the login\" has 2 replies with a recorded time: reply goes from 1 to 2, or from -1 back to -2."
        );
    }
}

#[tokio::test]
async fn it_reads_another_chat_by_name_and_finds_chats_with_their_time() {
    let theater = theater();
    let build = "# Time report: Fix the build\n\nWhole chat, 5.0s, 3 model requests.\n";
    for named in ["Fix the build", "fix THE build", "build", OTHER] {
        let report = reads(&theater, json!({"chat": named})).await.unwrap();
        assert!(report.starts_with(build), "{named}: {report}");
    }
    let named = format!("the chat \"Fix the build\" (id {OTHER})");
    let report = reads(&theater, json!({"chat": named})).await.unwrap();
    assert!(report.starts_with(build));
    let line = |title: &str, id: &str, rest: &str| format!("- \"{title}\" (id {id}){rest}");
    let builds = line(
        "Fix the build",
        OTHER,
        ", C:/work/other, last used 2026-12-22T14:00:00.000Z: 5.0s over 1 reply (Commands and tools 100%)",
    );
    let login = line(
        "Fix the login",
        CHAT,
        ", C:/work, last used 2026-12-20T14:00:00.000Z: 1m 40s over 2 replies (Model 40%, Commands and tools 60%)",
    );
    let question = line(
        "A question",
        THIRD,
        ", last used 2026-12-21T14:00:00.000Z: no time recorded",
    );
    // Several that fit are listed, the last used first.
    assert_eq!(
        reads(&theater, json!({"chat": "fix the"}))
            .await
            .unwrap_err(),
        format!(
            "2 chats fit \"fix the\", the last used first. Name one by its id:\n{builds}\n{login}"
        )
    );
    let none = reads(&theater, json!({"chat": "Nothing"})).await;
    assert!(none
        .unwrap_err()
        .starts_with("No chat is called \"Nothing\"."));
    // Its title says what a text does not find in it.
    assert_eq!(
        reads(&theater, json!({"find": "WORK/other"}))
            .await
            .unwrap(),
        format!("1 chat with \"WORK/other\" in the title or folder:\n{builds}")
    );
    assert_eq!(
        reads(&theater, json!({"find": ""})).await.unwrap(),
        format!("3 chats, the last used first:\n{builds}\n{question}\n{login}")
    );
    assert_eq!(
        reads(&theater, json!({"find": "", "rows": 1}))
            .await
            .unwrap(),
        format!("3 chats, the last used first:\n{builds}\n\n2 more not listed.")
    );
    assert_eq!(
        reads(&theater, json!({"find": "nothing"})).await.unwrap(),
        "There is no chat with \"nothing\" in the title or folder."
    );
    // A chat whose replies recorded none says so.
    for asks in [
        json!({"chat": "A question"}),
        json!({"chat": THIRD, "reply": 1}),
    ] {
        let none = reads(&theater, asks).await.unwrap();
        assert!(none.starts_with("No reply of \"A question\" recorded its time."));
    }
}

#[tokio::test]
async fn the_reply_that_asks_counts_as_far_as_it_got() {
    let theater = theater();
    let run = uuid::Uuid::new_v4().to_string();
    let going = json!({"status": "running", "runId": run, "blocks": []});
    let mut chat = theater.chat(CHAT);
    let messages = chat["messages"].as_array_mut().unwrap();
    messages.extend([said("Read the time report"), with(answered(""), going)]);
    theater.save(&[chat], |_| {});
    // It began two minutes ago, and its run keeps its time as every run does.
    let mut ledger = Ledger::new(&run);
    ledger.begin(Instant::now() - Duration::from_secs(120));
    let ledger = Arc::new(Mutex::new(ledger));
    let records = theater.app.state::<Records>();
    let record = records.open(&theater.app, CHAT, &run);
    record.timed(ledger.clone());
    let last = reads(&theater, json!({"reply": -1})).await.unwrap();
    assert!(
        last.contains("Reply 3 of 3 (Read the time report), 2m 0s so far."),
        "{last}"
    );
    // What it ran since counts before its chat has it saved.
    let line = json!({"type": "assistant", "parent_tool_use_id": null, "message": {"content": [
        {"type": "tool_use", "id": "c", "name": "Bash", "input": {"command": "cargo test"}}]}});
    records.flush(&run).await;
    for event in crate::protocol::Decoder::default().decode_value("claude", &line) {
        if let RunEvent::Tool { mut tool } = event {
            tool.status = "complete".into();
            tool.elapsed_ms = Some(60_000);
            record.event(&RunEvent::Tool { tool });
        }
    }
    let whole = reads(&theater, json!({})).await.unwrap();
    assert!(
        whole.contains("Whole chat, 3m 40s so far over 3 replies, 6 model requests."),
        "{whole}"
    );
    assert!(whole.contains("| 3. Read the time report (still running) | 2m 0s |"));
    assert!(whole.contains("| 1m 0s | once | `cargo test` |"), "{whole}");
    // Once it ended its time is what it saved, and nothing says that it goes on.
    let time_spent = ledger.lock().unwrap().end().unwrap();
    record.event(&RunEvent::TimeSpent { time_spent });
    record.end(&Ok("complete".into())).await;
    let whole = reads(&theater, json!({})).await.unwrap();
    assert!(
        whole.contains("Whole chat, 3m 40s over 3 replies"),
        "{whole}"
    );
    assert!(!whole.contains("still running"));
}

/// The way of an agent's call, from the line its CLI writes to the answer it is sent.
#[tokio::test]
async fn a_call_of_an_agent_is_answered_by_the_app() {
    let theater = theater();
    let questions = theater
        .app
        .state::<crate::providers::questions::Questions>();
    let sink = EventSink::new(|_| Ok(()));
    let run = uuid::Uuid::new_v4().to_string();
    let mut session = questions.open(&run, Some(ACCOUNT.into()), sink).unwrap();
    let app = theater.app.clone();
    session.workflow.attach(Some(Context {
        conversation_id: CHAT.into(),
        connection_id: Some(ACCOUNT.into()),
        mission: None,
        emit: Arc::new(move |call: &Call| crate::workflows::calls::answer(&app, call.clone())),
        is_job: None,
    }));
    let input = json!({"chat": "Fix the build"});
    session.workflow.observe_claude(
        &json!({"type": "assistant", "parent_tool_use_id": null, "message": {"content": [
            {"type": "tool_use", "id": "t1", "name": "mcp__agent_studio__time_report", "input": input}]}}),
    );
    let asked = json!({"type": "control_request", "request_id": "r1", "request": {
        "subtype": "mcp_message", "server_name": "agent_studio", "message": {
            "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": {"name": NAME, "arguments": input}}}});
    assert_eq!(
        session.workflow.claude(&asked),
        Some(None),
        "it is handed on"
    );
    let delivery = tokio::time::timeout(Duration::from_secs(20), session.workflow.rx.recv());
    let delivery = delivery.await.unwrap().unwrap();
    let answer = &delivery.payload["response"]["response"]["mcp_response"]["result"];
    assert_eq!(answer["isError"], false);
    let text = answer["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("# Time report: Fix the build\n"), "{text}");
    session.workflow.delivered(delivery, Ok(()));
}

/// What a real agent asked `asked` in the first chat did: the calls it made to read where time went,
/// and its answer.
async fn a_real_reply(theater: &Theater, agent: Value, asked: &str) -> (Vec<Value>, String) {
    let run = uuid::Uuid::new_v4().to_string();
    let going = json!({"status": "running", "runId": run, "blocks": []});
    let mut chat = theater.chat(CHAT);
    let messages = chat["messages"].as_array_mut().unwrap();
    messages.extend([said(asked), with(answered(""), going)]);
    let others = [theater.chat(OTHER), theater.chat(THIRD)];
    theater.save(&[&[chat][..], &others[..]].concat(), |_| {});
    let provider = agent["provider"].as_str().unwrap().to_owned();
    let request = json!({"runId": run, "conversationId": CHAT, "agent": agent,
        "messages": [{"role": "user", "text": asked}]});
    let request: crate::providers::RunRequest = serde_json::from_value(request).unwrap();
    request.validate().unwrap();
    let runs = theater.app.state::<crate::runner::Runs>();
    let feed = runs.2.open_sent(&run, CHAT.into());
    let profile = crate::profiles::resolve(&theater.app, &provider, None).unwrap();
    let stop = tokio_util::sync::CancellationToken::new();
    let reply = crate::runner::run(theater.app.clone(), request, feed, stop, None);
    let reply = crate::profiles::scope(profile, reply);
    let ended = tokio::time::timeout(Duration::from_secs(300), reply).await;
    // The chat's CLI waits parked for its next reply, which a test's runtime would wait for.
    let pool = theater.app.state::<crate::pool::Pool>();
    pool.shutdown().await;
    assert_eq!(ended.expect("it ended in time"), Ok("complete".into()));
    let messages = theater.messages(CHAT);
    let reply = messages.iter().find(|message| message["runId"] == run);
    let reply = reply.unwrap();
    let blocks = reply["blocks"].as_array().unwrap().iter();
    let calls = blocks.map(|block| block["tool"].clone());
    let calls = calls.filter(|tool| tool["operation"] == "timeReport");
    (
        calls.collect(),
        crate::relay_sync::json::message_text(reply),
    )
}

/// Asked in plain words, it finds the tool, which waits in its CLI's tool search, reads the report of
/// its own chat and answers from it.
async fn a_real_agent_reads_where_its_time_went(agent: Value) {
    let theater = theater();
    let asked = "Where did the time of this chat go? Read its time report, then tell me in one short sentence which command took the longest.";
    let (calls, answer) = a_real_reply(&theater, agent, asked).await;
    eprintln!("{answer}\n{calls:#?}");
    let read = calls.iter().find(|call| call["status"] == "complete");
    let read = read.expect("it read the report");
    assert_eq!(read["name"], "Read the time report");
    assert!(read["output"]["bytes"]
        .as_u64()
        .is_some_and(|bytes| bytes > 500));
    assert!(answer.contains("npm test"), "{answer}");
}

#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_reads_where_its_time_went() {
    let agent = json!({"provider": "claude", "model": "haiku", "instructions": ""});
    a_real_agent_reads_where_its_time_went(agent).await;
}

#[tokio::test]
#[ignore = "Opt-in installed Codex CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_codex_reads_where_its_time_went() {
    let agent = json!({"provider": "codex", "model": "", "reasoning": "low", "instructions": ""});
    a_real_agent_reads_where_its_time_went(agent).await;
}
