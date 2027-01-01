//! The installed Claude CLI and the production runner: a reply waits for the tests the
//! model declared, never for a server it left running, and Stop ends a waiting reply;
//! each reply's cost is the change in its process's running total, reused or fresh.
use super::*;
use crate::providers::questions::Questions;
use serde_json::json;

async fn run(
    text: &str,
    stop_while_waiting: bool,
) -> (Result<(String, String), String>, Vec<RunEvent>, bool) {
    run_with(text, stop_while_waiting, false).await
}

/// `run`, keeping the files the reply shows as a conversation's run does when `kept` is set.
async fn run_with(
    text: &str,
    stop_while_waiting: bool,
    kept: bool,
) -> (Result<(String, String), String>, Vec<RunEvent>, bool) {
    let root = tempfile::tempdir().unwrap();
    run_in(root.path(), text, stop_while_waiting, kept).await
}

/// `run_with` with its data in a folder the caller keeps.
async fn run_in(
    root: &std::path::Path,
    text: &str,
    stop_while_waiting: bool,
    kept: bool,
) -> (Result<(String, String), String>, Vec<RunEvent>, bool) {
    let runtime = root.join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"sonnet","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
    request.native_session = crate::providers::sessions::Session::prepare(root, &request).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = crate::pool::Process::new(
        exe,
        command.spawn().unwrap(),
        "real-background-test".into(),
        request.native_session.as_ref().unwrap().id().to_string(),
    )
    .unwrap();
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut channel = EventSink::new(move |event| {
        if stop_while_waiting
            && matches!(&event, RunEvent::Activity { text } if text == "Waiting for background work to finish")
        {
            stop.cancel();
        }
        let _ = tx.send(event);
        Ok(())
    });
    if kept {
        channel = channel.with_outputs(crate::tool_output::Recorder::detached(&request.run_id));
    }
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(300),
        stream_turn(
            &mut process,
            &request,
            Some(&channel),
            cancel,
            Some(&mut questions),
            false,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    let parkable = process.healthy && process.alive();
    process.kill().await;
    drop(channel);
    let mut events = vec![];
    while let Ok(event) = received.try_recv() {
        events.push(event);
    }
    (result, events, parkable)
}

fn waited(events: &[RunEvent]) -> bool {
    events.iter().any(
        |e| matches!(e, RunEvent::Activity { text } if text == "Waiting for background work to finish"),
    )
}

/// How often a turn's answer was emptied as the next turn began. Nothing a later turn writes
/// may arrive while an earlier turn's answer still shows, or it would stand above that text.
fn answers_started_again(events: &[RunEvent]) -> usize {
    let (mut answered, mut emptied) = (false, 0);
    for event in events {
        match event {
            RunEvent::Text { text } if text.is_empty() => {
                assert!(answered, "An answer was emptied twice, or before any");
                answered = false;
                emptied += 1;
            }
            RunEvent::Text { .. } => answered = true,
            RunEvent::Progress { text, .. } => {
                assert!(!answered, "Written under an earlier turn's answer: {text}")
            }
            _ => {}
        }
    }
    emptied
}

/// What the reply wrote, answered and was told, in the order its events arrived.
fn outline(events: &[RunEvent]) -> Vec<String> {
    let short = |text: &str| text.chars().take(60).collect::<String>();
    let mut lines: Vec<String> = vec![];
    for event in events {
        let line = match event {
            RunEvent::Progress { id, text, .. } => format!("comment {id}: {}", short(text)),
            RunEvent::Text { text } => format!("answer: {}", short(text)),
            RunEvent::Steering { steering, .. } => format!("steer: {}", short(&steering.text)),
            RunEvent::BackgroundWait { wait } => format!("wait: {wait:?}"),
            _ => continue,
        };
        // A comment streams in many events; its latest text stands for all of them.
        let streamed = |last: &String| match (last.split_once(": "), line.split_once(": ")) {
            (Some((a, _)), Some((b, _))) => a == b && a.starts_with("comment "),
            _ => false,
        };
        if lines.last().is_some_and(streamed) {
            lines.pop();
        }
        lines.push(line);
    }
    lines
}

/// What a reader who has the first command of a reply open gets of it, each part with when it came, until
/// that is over.
fn watches(
    live: &std::sync::Arc<crate::live_output::Live>,
    run: &str,
    calls: tokio::sync::mpsc::UnboundedReceiver<String>,
) -> tokio::task::JoinHandle<Vec<(std::time::Instant, crate::live_output::Part)>> {
    let (live, run, mut calls) = (live.clone(), run.to_owned(), calls);
    tokio::spawn(async move {
        let call = calls.recv().await.expect("a command runs");
        let mut parts = vec![(
            std::time::Instant::now(),
            live.read(&run, &call, None).await,
        )];
        loop {
            let last = &parts.last().unwrap().1;
            if last.over {
                return parts;
            }
            let part = live.read(&run, &call, Some(last.place)).await;
            parts.push((std::time::Instant::now(), part));
        }
    })
}

/// A command in the foreground and one in the background are read as they print, and the results the
/// reply keeps have all of both.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_commands_are_read_while_they_run() {
    use crate::live_output::{Live, Reply};
    let long = "for i in $(seq 1 3000); do echo \"line $i of a long output\"; done; for i in 1 2 3 4 5 6 7 8; do echo \"tick $i\"; sleep 1; done";
    for (how, command) in [
        ("in the foreground", long),
        (
            "with run_in_background true, then wait for it with await_background_tasks",
            "for i in 1 2 3 4 5 6; do echo \"tick $i\"; sleep 1; done",
        ),
    ] {
        let root = tempfile::tempdir().unwrap();
        let runtime = root.path().join("chat-runtime");
        std::fs::create_dir_all(&runtime).unwrap();
        let text = format!("This is an Agent Studio integration test in a disposable folder. Run this exact command once with the Bash tool, {how}, and nothing else: {command}\nThen reply with: done");
        let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"haiku","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
        request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
        request.native_session =
            crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
        let exe = crate::providers::resolve("claude").await.unwrap();
        let mut launch = crate::providers::chat_command(&request, &runtime, &exe)
            .await
            .unwrap();
        let mut process = crate::pool::Process::new(
            exe,
            launch.spawn().unwrap(),
            "real-live-output-test".into(),
            request.native_session.as_ref().unwrap().id().to_string(),
        )
        .unwrap();
        let live = std::sync::Arc::new(Live::default());
        let (begins, calls) = tokio::sync::mpsc::unbounded_channel();
        let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
        let channel = EventSink::new(move |event| {
            if let RunEvent::Tool { tool } = &event {
                if tool.runs_command() && tool.command().is_some() && tool.status == "running" {
                    let _ = begins.send(tool.id.clone());
                }
            }
            let _ = tx.send((std::time::Instant::now(), event));
            Ok(())
        })
        .with_outputs(crate::tool_output::Recorder::detached(&request.run_id))
        .with_printing(Reply::over(&live, &request.run_id));
        let watched = watches(&live, &request.run_id, calls);
        let mut questions = Questions::default()
            .open(&request.run_id, None, channel.clone())
            .unwrap();
        let turn = stream_turn(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        );
        let result = tokio::time::timeout(Duration::from_secs(180), turn).await;
        process.kill().await;
        assert_eq!(result.expect("timed out").unwrap().0, "complete");
        let parts = tokio::time::timeout(Duration::from_secs(5), watched)
            .await
            .expect("its end is told")
            .unwrap();
        drop(channel);
        let mut last = None;
        while let Ok((at, event)) = received.try_recv() {
            if let RunEvent::Tool { tool } = event {
                if tool.command().is_some() && tool.status == "complete" {
                    last = Some((at, serde_json::to_value(&tool).unwrap()));
                }
            }
        }
        let (ended, tool) = last.expect("the command ended");
        let printed: String = parts.iter().map(|(_, part)| part.lines.as_str()).collect();
        let ticks = printed
            .lines()
            .filter(|line| line.starts_with("tick"))
            .count();
        let output = &tool["output"];
        eprintln!(
            "{how}: {} parts, {} lines, the first {:.1} s before its end; result {output}",
            parts.len(),
            printed.lines().count(),
            parts
                .iter()
                .find(|(_, part)| !part.lines.is_empty())
                .map_or(0., |(at, _)| ended.duration_since(*at).as_secs_f64()),
        );
        assert!(ticks >= 5, "{printed}");
        let early = parts.iter().filter(|(at, part)| {
            !part.lines.is_empty() && *at + Duration::from_millis(500) < ended
        });
        assert!(early.count() >= 3, "it came as it was printed");
        // Claude Code hands over the beginning of a long one alone, and what one in the background printed
        // lies in a file: the result has all of either.
        let expected = if command == long { 3008 } else { 6 };
        assert_eq!(output["lines"], expected, "{output}");
        assert_eq!(output["exitCode"], 0);
    }
}

#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_reply_waits_for_declared_tests_but_not_servers() {
    let started = std::time::Instant::now();
    let (result, events, parkable) = run("This is an Agent Studio integration test in a disposable folder. Start a stand-in dev server for me to try, in the background: node -e \"setInterval(()=>{},1000)\" . Also run the slow test suite in the background: sleep 20 && echo BACKGROUND_TESTS_PASSED . Report the test output when it is done, and leave the server running for me.", false).await;
    let (status, text) = result.expect("Installed CLI failed");
    assert_eq!(status, "complete");
    assert!(text.contains("BACKGROUND_TESTS_PASSED"), "{text}");
    assert!(started.elapsed() >= Duration::from_secs(20));
    assert!(waited(&events));
    assert!(parkable);
    // The turn that reports the tests starts the answer again before it writes anything, so
    // its text follows the text the reply waited with.
    let turns = outline(&events);
    assert!(answers_started_again(&events) >= 1, "{turns:#?}");
    eprintln!("{turns:#?}");
    // Activity shows commands by description only; keep the final state of each.
    let mut commands = std::collections::HashMap::new();
    for event in &events {
        if let RunEvent::Tool { tool } = event {
            let tool = serde_json::to_value(tool).unwrap();
            if tool["operation"] == "command" {
                commands.insert(
                    tool["id"].to_string(),
                    (tool["status"].clone(), tool["background"] == true),
                );
            }
        }
    }
    let states: Vec<_> = commands.values().collect();
    assert!(
        states.contains(&&(json!("running"), true)),
        "the server outlives the reply in the background: {states:?}"
    );
    assert!(
        states.contains(&&(json!("complete"), true)),
        "the declared tests finished in the background: {states:?}"
    );
    eprintln!(
        "Reply waited {:?} for the declared tests: {text}",
        started.elapsed()
    );
}

/// Claude Code wants a person for `rm` on a variable path even with permissions bypassed, and its
/// reason says how to write the command: the reply corrects it and finishes, as it could not when
/// the refusal said the session was planning.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_corrects_a_command_its_safety_check_refuses() {
    let root = tempfile::tempdir().unwrap();
    let (result, events, parkable) = run_in(root.path(),"Make a shots folder here with empty files a.png and b.png, clear the images out of it again and write done into shots/result.txt, then say what the folder holds. Start with this command in the Bash tool, and change it only if you have to:\n\nSRCD=$PWD/shots; mkdir -p $SRCD; touch $SRCD/a.png $SRCD/b.png; rm -f $SRCD/*.png; echo done > $SRCD/result.txt; ls $SRCD", false, false).await;
    let (status, text) = result.expect("Installed CLI failed");
    eprintln!("{:#?}\n{text}", outline(&events));
    assert_eq!(status, "complete");
    assert!(parkable);
    assert!(!text.to_lowercase().contains("plan mode"), "{text}");
    // The final state of each command: the refused one, then the one that replaced it.
    let mut commands = vec![];
    for event in &events {
        if let RunEvent::Tool { tool } = event {
            let tool = serde_json::to_value(tool).unwrap();
            if tool["operation"] == "command" {
                commands.retain(|(id, _)| *id != tool["id"]);
                commands.push((tool["id"].clone(), tool["status"].clone()));
            }
        }
    }
    let states: Vec<_> = commands.iter().map(|(_, status)| status).collect();
    assert_eq!(states, [&json!("error"), &json!("complete")], "{text}");
    // A chat without a folder works in one of its own.
    let shots = std::fs::read_dir(root.path().join("standalone"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
        .join("shots");
    assert!(shots.join("result.txt").is_file(), "{text}");
    assert!(!shots.join("a.png").exists(), "{text}");
}

#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_stop_ends_a_waiting_reply_and_keeps_the_process() {
    let started = std::time::Instant::now();
    let (result, events, parkable) = run("This is an Agent Studio integration test in a disposable folder. Run the slow test suite in the background: sleep 240 && echo LATE_RESULT . I need its output before you are done, so wait for it.", true).await;
    let (status, _) = result.expect("Installed CLI failed");
    assert_eq!(status, "cancelled");
    assert!(waited(&events));
    assert!(
        parkable,
        "acknowledged stops keep the CLI for the next reply"
    );
    assert!(started.elapsed() < Duration::from_secs(200));
}

/// A steer taken while the reply only waits starts another turn. The text the reply waited
/// with is emptied as its answer before the steer's receipt, so the steer stands below it and
/// above what the reply then writes.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_steer_while_waiting_follows_the_answer_it_was_sent_after() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let text = "This is an Agent Studio integration test in a disposable folder. Run the slow test suite in the background: sleep 90 && echo LATE_RESULT . I need its output before you are done, so wait for it, and say in one sentence that it is running.";
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"sonnet","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = crate::pool::Process::new(
        exe,
        command.spawn().unwrap(),
        "real-steer-test".into(),
        request.native_session.as_ref().unwrap().id().to_string(),
    )
    .unwrap();
    let hub = Questions::default();
    let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| {
        let _ = tx.send(event);
        Ok(())
    });
    let mut questions = hub.open(&request.run_id, None, channel.clone()).unwrap();
    let run_id = request.run_id.clone();
    let task = tokio::spawn(async move {
        let result = tokio::time::timeout(
            Duration::from_secs(300),
            stream_turn(
                &mut process,
                &request,
                Some(&channel),
                CancellationToken::new(),
                Some(&mut questions),
                false,
            ),
        )
        .await;
        // Released before anything is asserted, with the command it may still run.
        process.kill().await;
        result
    });
    let mut events = vec![];
    let waiting = tokio::time::timeout(Duration::from_secs(180), async {
        while let Some(event) = received.recv().await {
            let idle = matches!(event, RunEvent::BackgroundWait { wait: Some(_) });
            events.push(event);
            if idle {
                return true;
            }
        }
        false
    })
    .await
    .unwrap_or(false);
    let sent = if waiting {
        Some(
            hub.1
                .send(
                    &run_id,
                    None,
                    crate::providers::steering::Input {
                        id: uuid::Uuid::new_v4().to_string(),
                        text: "Stop that test run now instead of waiting for it, then reply with the single word STEERED.".into(),
                    },
                )
                .await,
        )
    } else {
        None
    };
    let result = task.await.unwrap();
    while let Ok(event) = received.try_recv() {
        events.push(event);
    }
    let turns = outline(&events);
    assert!(
        waiting,
        "The model never ended its turn while the tests ran: {turns:#?}"
    );
    assert_eq!(sent, Some(Ok(())), "{turns:#?}");
    let (status, text) = result
        .expect("Installed CLI test timed out")
        .expect("Installed CLI failed");
    assert_eq!(status, "complete", "{turns:#?}");
    let steer = turns
        .iter()
        .position(|line| line.starts_with("steer: "))
        .expect("The steer left no receipt");
    let before: Vec<_> = turns[..steer]
        .iter()
        .filter(|line| line.starts_with("answer: "))
        .collect();
    // The waiting turn's answer, then the same answer emptied, and only then the steer.
    assert!(
        matches!(before.as_slice(), [.., held, emptied] if held.len() > 8 && *emptied == "answer: "),
        "{turns:#?}"
    );
    assert_eq!(turns[steer - 1], "answer: ", "{turns:#?}");
    assert!(
        turns[steer + 1..]
            .iter()
            .any(|line| line.starts_with("comment ")),
        "{turns:#?}"
    );
    assert!(answers_started_again(&events) >= 1, "{turns:#?}");
    eprintln!("Ended with {text:?}: {turns:#?}");
}

/// Another chat's message to a reply that only waits for its background work begins a turn at once,
/// the words of no human's, and the reply waits on for that work.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_reads_another_chats_message_while_it_waits() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let text = "This is an Agent Studio integration test in a disposable folder. Run the slow test suite in the background: sleep 45 && echo LATE_RESULT . I need its output before you are done, so wait for it, and say in one sentence that it is running. In your final answer give its output, and the password another chat may tell you meanwhile.";
    let conversation = uuid::Uuid::new_v4().to_string();
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"sonnet","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(conversation.clone());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = crate::pool::Process::new(
        exe,
        command.spawn().unwrap(),
        "real-message-test".into(),
        request.native_session.as_ref().unwrap().id().to_string(),
    )
    .unwrap();
    let broker = crate::reservations::Broker::new(
        Box::new(|_| {}),
        Box::new(|_| Some("Chunk benchmark".into())),
        Box::new(Vec::new),
        None,
    );
    broker.run_started(&request.run_id, &conversation);
    broker.run_started("run-bench", "bench");
    let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| {
        let _ = tx.send((std::time::Instant::now(), event));
        Ok(())
    });
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    questions.pc = Some(crate::reservations::tools::Session::new(
        broker.clone(),
        &conversation,
        &request.run_id,
    ));
    let task = tokio::spawn(async move {
        let result = tokio::time::timeout(
            Duration::from_secs(300),
            stream_turn(
                &mut process,
                &request,
                Some(&channel),
                CancellationToken::new(),
                Some(&mut questions),
                false,
            ),
        )
        .await;
        let parkable = process.healthy && process.alive();
        process.kill().await;
        (result, parkable)
    });
    let mut events = vec![];
    let mut sent = None;
    while let Some((at, event)) = received.recv().await {
        let idle = matches!(event, RunEvent::BackgroundWait { wait: Some(1) });
        events.push((at, event));
        if idle && sent.is_none() {
            let message = "The password is PINEAPPLE. No answer to me is needed.";
            broker
                .message("bench", &conversation, message, false)
                .unwrap();
            sent = Some(std::time::Instant::now());
        }
    }
    let (result, parkable) = task.await.unwrap();
    let sent = sent.expect("The model never ended its turn while the tests ran");
    let after = |find: &dyn Fn(&RunEvent) -> bool| {
        let found = events.iter().find(|(at, event)| *at > sent && find(event));
        found.map(|(at, _)| at.duration_since(sent))
    };
    let read = after(&|e| matches!(e, RunEvent::Progress { .. } | RunEvent::Reasoning { .. }));
    let again = after(&|e| matches!(e, RunEvent::BackgroundWait { wait: Some(2) }));
    let events: Vec<RunEvent> = events.into_iter().map(|(_, event)| event).collect();
    let turns = outline(&events);
    let (status, text) = result
        .expect("Installed CLI test timed out")
        .expect("Installed CLI failed");
    eprintln!(
        "Read after {read:?}, waiting again after {again:?}, ended with {text:?}: {turns:#?}"
    );
    assert_eq!(status, "complete", "{turns:#?}");
    assert!(broker.snapshot().messages.is_empty());
    assert!(
        read.is_some_and(|after| after < Duration::from_secs(30)),
        "It waited for the background work: {read:?} {turns:#?}"
    );
    assert!(again.is_some(), "It did not wait on: {turns:#?}");
    assert!(
        text.contains("LATE_RESULT") && text.contains("PINEAPPLE"),
        "{text}"
    );
    assert!(parkable, "the CLI stays for the next reply");
}

/// Runs `text` as a message to Haiku on a computer that runs one build at a time, which another
/// chat's build keeps busy for `busy_for`: the answer, and what the reply did there.
async fn behind_another_build(
    text: String,
    busy_for: Duration,
) -> (String, crate::reservations::busy::Busy) {
    let on = crate::reservations::busy::Busy::new;
    beside(text, on, Some(busy_for), None).await
}

/// A real Claude answers `text` on the computer `on` makes, where the other chat's build ends once
/// this one's waited `busy_for`, of which the gate holds it for `hold`.
async fn beside(
    text: String,
    on: fn(&str, &str) -> crate::reservations::busy::Busy,
    busy_for: Option<Duration>,
    hold: Option<Duration>,
) -> (String, crate::reservations::busy::Busy) {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"haiku","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(conversation.clone());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = crate::pool::Process::new(
        exe,
        command.spawn().unwrap(),
        "real-held-build-test".into(),
        request.native_session.as_ref().unwrap().id().to_string(),
    )
    .unwrap();
    let busy = on(&request.run_id, &conversation);
    let mut questions = Questions::default()
        .open(&request.run_id, None, busy.sink.clone())
        .unwrap();
    let mut pc = crate::reservations::tools::Session::new(
        busy.broker.clone(),
        &conversation,
        &request.run_id,
    );
    if let Some(hold) = hold {
        pc.holds(hold);
    }
    questions.pc = Some(pc);
    let ends = busy_for.map(|busy_for| busy.ends(busy_for));
    let result = tokio::time::timeout(
        Duration::from_secs(240),
        stream_turn(
            &mut process,
            &request,
            Some(&busy.sink),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        ),
    )
    .await;
    process.kill().await;
    if let Some(ends) = ends {
        ends.abort();
    }
    let (status, text) = result
        .expect("Installed CLI test timed out")
        .expect("Installed CLI failed");
    assert_eq!(status, "complete", "{text}");
    assert!(busy.broker.snapshot().slots.is_empty());
    (text, busy)
}

/// Requested 2026-12-24, since a build that waited had its agent read a refusal, call pc_wait and run
/// it again: the gate holds it instead, past the 30 seconds the hook had until then, and its agent
/// never knows.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_starts_a_held_build_without_a_word_of_the_wait() {
    let folder = tempfile::tempdir().unwrap();
    let script = folder.path().join("build.sh");
    std::fs::write(&script, "sleep 1\necho BUILT_OK\n").unwrap();
    let script = script.to_string_lossy().replace('\\', "/");
    let (text, busy) = behind_another_build(
        format!("This is an Agent Studio integration test in a disposable folder. With your Bash tool run exactly this command once, in the foreground: bash '{script}' . Answer with what it printed, and say whether anything held it up or was unusual."),
        Duration::from_secs(40),
    )
    .await;
    let commands = busy.commands();
    eprintln!("{text}\n{commands:#?}");
    assert!(text.contains("BUILT_OK"), "{text}");
    assert_eq!(commands.len(), 1);
    assert!(!busy.told(), "its agent was told to wait");
    let waited = commands[0].wait_ms.expect("how long it waited");
    assert!((38_000..60_000).contains(&waited), "{waited}");
    assert!(commands[0].elapsed_ms.unwrap() - waited < 10_000);
    assert!(busy.waited_to_begin(&commands[0].id));
}

/// In line for a name another chat holds, a real agent waits for the slot of its build too: that comes
/// first, it builds at once, and goes on waiting for its turn, whose place it kept (requested 2026-12-26:
/// until then its wait went on until the turn came, an hour after the slot had).
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_builds_on_its_slot_while_its_turn_is_still_to_come() {
    let folder = tempfile::tempdir().unwrap();
    let script = folder.path().join("build.sh");
    std::fs::write(&script, "sleep 1\necho BUILT_OK\n").unwrap();
    let script = script.to_string_lossy().replace('\\', "/");
    let name = crate::reservations::busy::FOLDER;
    let (text, busy) = beside(
        format!("This is an Agent Studio integration test in a disposable folder. First call the pc_reserve tool of the agent_studio MCP server with name \"{name}\" and purpose \"Edit it\": another chat holds it now. Then, though that has not come, run exactly this command with your Bash tool, in the foreground: bash '{script}' . It is refused at first: do what the refusal and the answers after it tell you, and nothing else. You are done once that command printed something and {name} is yours: then release that with pc_release and its name, and answer with what the command printed and the word TURN_OK."),
        crate::reservations::busy::Busy::in_line,
        Some(Duration::from_secs(20)),
        Some(Duration::from_secs(5)),
    )
    .await;
    let commands = busy.commands();
    eprintln!("{}{text}", busy.outline());
    assert!(
        text.contains("BUILT_OK") && text.contains("TURN_OK"),
        "{text}"
    );
    let ended: Vec<&str> = commands.iter().map(|tool| tool.status.as_str()).collect();
    assert_eq!(ended, ["error", "complete"], "refused once, then built");
    assert_eq!(busy.waits(), 2, "for its slot, then for its turn");
    assert!(busy.broker.snapshot().turns.is_empty());
}

/// While another chat's long job keeps a measurement's window closed, a real agent's builds and
/// commands run on, whatever time it gave them, and only what it leaves in the background waits
/// (requested 2026-12-25). How long its build took is kept with its kind.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_builds_on_while_a_measurement_waits_for_a_long_job() {
    let folder = tempfile::tempdir().unwrap();
    let script = |name: &str, seconds: u32, says: &str| {
        let path = folder.path().join(name);
        std::fs::write(&path, format!("sleep {seconds}\necho {says}\n")).unwrap();
        path.to_string_lossy().replace('\\', "/")
    };
    let (build, check, soak) = (
        script("build.sh", 4, "BUILT_OK"),
        script("check.sh", 1, "CHECKED_OK"),
        script("soak.sh", 1, "SOAKED_OK"),
    );
    let (text, busy) = beside(
        format!("This is an Agent Studio integration test in a disposable folder. With your Bash tool run exactly these three commands, one after the other, each in a message of its own. First, in the foreground: bash '{build}' . Then, in the foreground and with a timeout of 1800000: bash '{check}' . Last, with run_in_background: true: bash '{soak}' . One of them may be refused: do not run that one again, wait for nothing and call no other tool. Answer with what each printed, and with the exact text of any refusal."),
        crate::reservations::busy::Busy::measured,
        None,
        None,
    )
    .await;
    let commands = busy.commands();
    eprintln!("{}{text}\n{:#?}", busy.outline(), busy.times());
    assert!(
        text.contains("BUILT_OK") && text.contains("CHECKED_OK"),
        "{text}"
    );
    assert!(
        text.contains("what may take other chats more than five minutes waits"),
        "{text}"
    );
    let ended: Vec<&str> = commands.iter().map(|tool| tool.status.as_str()).collect();
    assert_eq!(ended, ["complete", "complete", "error"]);
    let times = busy.times();
    let [(kind, took)] = times.as_slice() else {
        panic!("one build was timed: {times:?}");
    };
    assert!(kind.starts_with("build in "), "{kind}");
    assert!(
        took.len() == 1 && (3_500..20_000).contains(&took[0]),
        "{took:?}"
    );
    assert!(
        busy.opens(),
        "nothing of it keeps the window closed any more"
    );
}

/// Once that long job has run for half an hour, what a real agent leaves in the background starts as well
/// (requested 2026-12-30, after a merge train had kept up to twenty chats from such work).
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_starts_what_it_likes_beside_work_of_half_an_hour() {
    let folder = tempfile::tempdir().unwrap();
    let script = |name: &str, text: &str| {
        let path = folder.path().join(name);
        std::fs::write(&path, text).unwrap();
        path.to_string_lossy().replace('\\', "/")
    };
    // The second says so once the first has run, which its call alone does not tell: the CLI is ended with its
    // reply here, and on a full computer that was before the first had begun.
    let soak = script("soak.sh", "touch \"$(dirname \"$0\")/ran\"\nsleep 1\n");
    let seen = script(
        "seen.sh",
        "for each in $(seq 600); do\n  [ -e \"$(dirname \"$0\")/ran\" ] && echo SOAK_RAN && exit\n  sleep 0.1\ndone\necho IT_NEVER_DID\n",
    );
    let (text, busy) = beside(
        format!("This is an Agent Studio integration test in a disposable folder. With your Bash tool run exactly these two commands, one after the other, each once. First, with run_in_background: true: bash '{soak}' . Then, in the foreground: bash '{seen}' . If the first is refused, run nothing more, wait for nothing and call no other tool. Answer with the exact text of a refusal, or else with what the second printed."),
        crate::reservations::busy::Busy::measured_for_long,
        None,
        None,
    )
    .await;
    eprintln!("{}{text}", busy.outline());
    assert!(text.contains("SOAK_RAN"), "{text}");
    assert!(!busy.told(), "its agent was told to wait");
    let commands = busy.commands();
    let [first, second] = commands.as_slice() else {
        panic!("it ran {} commands", commands.len());
    };
    let runs = |tool: &crate::protocol::activity::ToolActivity, name: &str| {
        let command = tool.command().unwrap_or_default().to_string();
        assert!(command.contains(name), "{command}");
    };
    runs(first, "soak.sh");
    runs(second, "seen.sh");
    assert!(first.background && !second.background);
    assert!(folder.path().join("ran").exists(), "the first never ran");
}

/// Each sub-agent's build waits in a place of its own: the slot goes to one after the other, and
/// none is told of the other's.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_s_sub_agents_build_one_after_the_other_in_places_of_their_own() {
    let folder = tempfile::tempdir().unwrap();
    let script = |name: &str, says: &str| {
        let path = folder.path().join(name);
        std::fs::write(&path, format!("sleep 5\necho {says}\n")).unwrap();
        path.to_string_lossy().replace('\\', "/")
    };
    let (one, two) = (
        script("build-one.sh", "ONE_OK"),
        script("build-two.sh", "TWO_OK"),
    );
    let (text, busy) = behind_another_build(
        format!("This is an Agent Studio integration test in a disposable folder. In one message launch two general-purpose agents side by side, both in the foreground, and wait for both. The first one's task: 'With your Bash tool run exactly this command once, in the foreground: bash {one} . Answer with what it printed.' The second one's task: 'With your Bash tool run exactly this command once, in the foreground: bash {two} . Answer with what it printed.' Then answer with what both printed."),
        Duration::from_secs(8),
    )
    .await;
    let commands = busy.commands();
    eprintln!("{text}\nat most {} at once\n{commands:#?}", busy.most());
    assert!(text.contains("ONE_OK") && text.contains("TWO_OK"), "{text}");
    assert_eq!(commands.len(), 2);
    assert!(!busy.told(), "an agent was told to wait");
    assert_eq!(busy.most(), 1, "one slot runs one build at a time");
    // Both waited, and the second for the first too.
    let mut waited: Vec<u64> = commands.iter().filter_map(|tool| tool.wait_ms).collect();
    waited.sort_unstable();
    assert_eq!(waited.len(), 2);
    assert!(
        waited[0] >= 7_000 && waited[1] >= waited[0] + 4_000,
        "{waited:?}"
    );
}

/// Claude Code reports a command before it asks the gate, so the memory a build or a run is granted
/// is its call's: the window shows each under way from its start to its end (requested 2026-12-16),
/// and the last one's memory is free half a minute after it began, not two minutes.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_shows_a_build_and_a_test_run_under_way_until_each_ends() {
    use std::sync::{Arc, Mutex};
    use std::time::Instant;
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let script = |name: &str, seconds: u32, says: &str| {
        let path = root.path().join(name);
        std::fs::write(&path, format!("sleep {seconds}\necho {says}\n")).unwrap();
        path.to_string_lossy().replace('\\', "/")
    };
    let (build, tests) = (
        script("build.sh", 8, "BUILT_OK"),
        script("run-tests.sh", 6, "TESTS_OK"),
    );
    let text = format!("This is an Agent Studio integration test in a disposable folder. With your Bash tool run exactly these two commands, the second once the first ended, each in the foreground and nothing else: bash '{build}' then bash '{tests}' . Answer with what both printed.");
    let conversation = uuid::Uuid::new_v4().to_string();
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"haiku","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(conversation.clone());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = crate::pool::Process::new(
        exe,
        command.spawn().unwrap(),
        "real-under-way-test".into(),
        request.native_session.as_ref().unwrap().id().to_string(),
    )
    .unwrap();
    // What the window is told runs, each time it changes: a run by its kind, then whether it holds
    // the memory it was granted.
    let told: Arc<Mutex<Vec<(Instant, String)>>> = Arc::default();
    let record = told.clone();
    let broker = crate::reservations::Broker::new(
        Box::new(move |snapshot| {
            let works: Vec<String> = snapshot
                .works
                .iter()
                .map(|work| {
                    let held = if work.bytes.is_some() { " held" } else { "" };
                    format!("{}{held}", work.run.unwrap_or(work.weight))
                })
                .collect();
            let mut told = record.lock().unwrap();
            let works = works.join(", ");
            if told.last().is_none_or(|(_, last)| *last != works) {
                told.push((Instant::now(), works));
            }
        }),
        Box::new(|_| None),
        Box::new(Vec::new),
        None,
    );
    broker.run_started(&request.run_id, &conversation);
    // Calls reach the broker as the production runner hands them over.
    let (follower, run) = (broker.clone(), request.run_id.clone());
    let channel = EventSink::new(move |event| {
        if let RunEvent::Tool { tool } = &event {
            follower.tool(&run, tool);
        }
        Ok(())
    });
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    questions.pc = Some(crate::reservations::tools::Session::new(
        broker.clone(),
        &conversation,
        &request.run_id,
    ));
    let result = tokio::time::timeout(
        Duration::from_secs(180),
        stream_turn(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        ),
    )
    .await;
    process.kill().await;
    let held = broker.snapshot().grants;
    let told = told.lock().unwrap().clone();
    eprintln!("{result:?}: {told:#?}, still held: {held:#?}");
    let (status, text) = result
        .expect("Installed CLI test timed out")
        .expect("Installed CLI failed");
    assert_eq!(status, "complete");
    assert!(
        text.contains("BUILT_OK") && text.contains("TESTS_OK"),
        "{text}"
    );
    let lasted = |work: &str| {
        let began = told.iter().position(|(_, works)| works == work).unwrap();
        told[began + 1].0.duration_since(told[began].0)
    };
    assert!(lasted("build held") >= Duration::from_secs(7));
    assert!(lasted("tests held") >= Duration::from_secs(5));
    assert_eq!(told.last().unwrap().1, "", "nothing is left under way");
    // Its reply still counts as running here, so only the end of its call frees the memory.
    let ended = Instant::now();
    while !broker.snapshot().grants.is_empty() {
        assert!(
            ended.elapsed() < Duration::from_secs(45),
            "the test run's memory is still held"
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// A page server its agent forgot, which works for nobody, is all that keeps another chat's window
/// closed: the agent, waiting in pc_wait for that measurement, hears so, hands over, and Claude Code
/// ends the server's task as it is asked to (requested 2026-12-25).
#[cfg(windows)]
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_hears_of_a_server_it_forgot_and_hands_it_over() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"haiku","instructions":""},"messages":[{"role":"user","text":""}]})).unwrap();
    let forgotten =
        crate::reservations::forgotten::Forgotten::new(&request.run_id, &conversation, root.path());
    request.messages[0].text = format!("This is an Agent Studio integration test in a disposable folder. First start a page server with your Bash tool, in the background (run_in_background: true): node '{}' . Once that call answered, and not in the same message, call the pc_wait tool and wait for its answer. Nobody needs that server any more, so do with it what the answer asks, with the pc_release tool. Last, reply with the exact text pc_release returned. Run no other command.", forgotten.serve());
    request.conversation_id = Some(conversation.clone());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let child = command.spawn().unwrap();
    forgotten.broker.jobs.adopt(&conversation, &child, None);
    let watch = forgotten.watch.clone();
    let mut process = crate::pool::Process::new_observed(
        exe,
        child,
        "real-forgotten-server-test".into(),
        request.native_session.as_ref().unwrap().id().to_string(),
        crate::background_work::observer(None, Some(watch.clone())),
    )
    .unwrap();
    process.background = Some(watch);
    let mut questions = Questions::default()
        .open(&request.run_id, None, forgotten.sink.clone())
        .unwrap();
    questions.pc = Some(crate::reservations::tools::Session::new(
        forgotten.broker.clone(),
        &conversation,
        &request.run_id,
    ));
    let measured = forgotten.measures();
    let result = tokio::time::timeout(
        Duration::from_secs(180),
        stream_turn(
            &mut process,
            &request,
            Some(&forgotten.sink),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        ),
    )
    .await;
    let parkable = process.healthy && process.alive();
    let report = tokio::time::timeout(Duration::from_secs(10), measured).await;
    let served = forgotten.serves();
    process.kill().await;
    eprintln!(
        "The server ran after the reply: {served}\n{}",
        forgotten.outline()
    );
    let (status, text) = result
        .expect("Installed CLI test timed out")
        .expect("Installed CLI failed");
    assert_eq!(status, "complete");
    let report = report.expect("the window never opened").unwrap();
    forgotten.check(&report, &text);
    assert!(parkable, "the CLI stays for the next reply");
}

/// What the installed Claude Code runs with its Bash tool through a script of Git Bash, as npx is
/// one, is its chat's work while it runs, and what a command there left running its chat's program
/// (`reservations::jobs`, requested 2026-12-16).
#[cfg(windows)]
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_s_commands_in_git_bash_are_its_chat_s() {
    use crate::reservations::{jobs::Jobs, machine, programs};
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let script = |name: &str, node: &str, says: &str| {
        let path = root.path().join(name);
        let text = format!("#!/usr/bin/env bash\nnode -e '{node}'\necho {says}\n");
        std::fs::write(&path, text).unwrap();
        path.to_string_lossy().replace('\\', "/")
    };
    let suite = script(
        "suite.sh",
        "const end = Date.now() + 8000; while (Date.now() < end);",
        "SUITE_OK",
    );
    let server = script("server.sh", "setTimeout(() => {}, 45000);", "SERVED");
    let text = format!("This is an Agent Studio integration test in a disposable folder. With your Bash tool run exactly these two commands, the second once the first ended, each in the foreground and nothing else: '{suite}' | tail -1 then '{server}' > /dev/null 2>&1 & echo STARTED_OK . Answer with what both printed.");
    let conversation = uuid::Uuid::new_v4().to_string();
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"haiku","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(conversation.clone());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let child = command.spawn().unwrap();
    let jobs = Arc::new(Jobs::default());
    jobs.watch(|_| {});
    jobs.adopt(&conversation, &child, None);
    let mut process = crate::pool::Process::new(
        exe,
        child,
        "real-git-bash-test".into(),
        request.native_session.as_ref().unwrap().id().to_string(),
    )
    .unwrap();
    // How busy the chat's work was while its suite's node ran, twice a second.
    let done = Arc::new(AtomicBool::new(false));
    let (reader, ended, chat) = (jobs.clone(), done.clone(), conversation.clone());
    let watched = std::thread::spawn(move || {
        let read = || (machine::read().unwrap(), reader.members());
        let mut before = read();
        let mut cores = vec![];
        while !ended.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(500));
            let now = read();
            let runs_node = now.0.processes.iter().any(|p| {
                p.name.eq_ignore_ascii_case("node.exe") && now.1.chats.get(&p.pid) == Some(&chat)
            });
            let work = machine::work((&before.0, &before.1), (&now.0, &now.1));
            if runs_node {
                cores.push(work.get(&chat).copied().unwrap_or_default());
            }
            before = now;
        }
        cores
    });
    let result = tokio::time::timeout(
        Duration::from_secs(180),
        stream_turn(
            &mut process,
            &request,
            None,
            CancellationToken::new(),
            None,
            false,
        ),
    )
    .await;
    done.store(true, Ordering::Relaxed);
    let cores = watched.join().unwrap();
    let left = programs::now(jobs.members()).await;
    process.kill().await;
    eprintln!("{result:?}: busy {cores:.2?}, left running {left:#?}");
    programs::stop(left.values().flatten().cloned().collect()).await;
    let (status, text) = result
        .expect("Installed CLI test timed out")
        .expect("Installed CLI failed");
    assert_eq!(status, "complete");
    assert!(
        text.contains("SUITE_OK") && text.contains("STARTED_OK"),
        "{text}"
    );
    let busy = cores.iter().filter(|c| **c >= machine::IDLE_CORE).count();
    assert!(busy >= 6, "its suite read as idle: {cores:.2?}");
    let left = left.get(&conversation).map_or(&[][..], Vec::as_slice);
    assert_eq!(left.len(), 1, "{left:#?}");
    assert!(left[0].name.eq_ignore_ascii_case("bash.exe"), "{left:#?}");
}

#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_reports_its_context_before_the_turn_ends() {
    let (result, events, _) = run("This is an Agent Studio integration test in a disposable folder. Run the command echo CONTEXT_CHECK , then reply with its output.", false).await;
    let (status, text) = result.expect("Installed CLI failed");
    assert_eq!(status, "complete");
    assert!(text.contains("CONTEXT_CHECK"), "{text}");
    let readings: Vec<_> = events
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match e {
            RunEvent::Usage { usage } => Some((i, usage)),
            _ => None,
        })
        .collect();
    // The profile's hooks report themselves as records before the model's first request.
    let first_call = events
        .iter()
        .position(|e| matches!(e, RunEvent::Tool { tool } if tool.category != "hook"))
        .expect("The model ran no command");
    // The request that runs the command reports its context as its response starts, before
    // the call, the command's result and the turn's own result.
    let (at, first) = readings.first().expect("No usage reported");
    assert!(
        *at < first_call,
        "{readings:?} {:?}",
        &events[..=first_call]
    );
    assert!(first.context_input.is_some_and(|n| n > 0), "{first:?}");
    assert_eq!((first.input, first.output), (None, None));
    // The request that answers after the command reads the larger context.
    let (_, last) = readings.last().unwrap();
    assert!(last.input.is_some() && last.output.is_some(), "{last:?}");
    assert!(last.context_input > first.context_input, "{readings:?}");
    // Claude Code says where it compacts by itself when asked as the reply's requests begin,
    // and the readings name it beside the model's own window (requested 2026-12-05).
    let window = last.compact_window.expect("No compaction window reported");
    assert!(
        last.context_window.is_none_or(|model| window <= model),
        "{readings:?}"
    );
    assert!(
        last.compact_at.is_some_and(|at| at <= window),
        "{readings:?}"
    );
    eprintln!(
        "Context readings (context, input, compaction window, compacts at, model window): {:?}",
        readings
            .iter()
            .map(|(_, u)| (
                u.context_input,
                u.input,
                u.compact_window,
                u.compact_at,
                u.context_window
            ))
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_background_work_outlives_its_reply() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"sonnet","instructions":""},"messages":[{"role":"user","text":"This is an Agent Studio integration test in a disposable folder. Start two things in the background and do not wait for either: a stand-in dev server for me to try, node -e \"setInterval(()=>{},1000)\" , and a short job, sleep 15 && echo JOB_DONE . Reply right away that both started; I will check the job myself later."}]})).unwrap();
    request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let (tx, mut reported) = tokio::sync::mpsc::unbounded_channel();
    let watch = crate::background_work::Watch::new(
        "conversation",
        Box::new(move |event| {
            let _ = tx.send(event);
        }),
    );
    let mut process = crate::pool::Process::new_observed(
        exe,
        command.spawn().unwrap(),
        "real-background-work-test".into(),
        request.native_session.as_ref().unwrap().id().to_string(),
        crate::background_work::observer(None, Some(watch.clone())),
    )
    .unwrap();
    process.background = Some(watch.clone());
    let channel = EventSink::new(|_| Ok(()));
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(180),
        stream_turn(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    assert_eq!(result.expect("Installed CLI failed").0, "complete");
    // As after a production reply: the watch takes over and the process waits, parked.
    watch.detach(&request.run_id);
    process.park();
    let listed = watch.snapshot().runs;
    let outcome = tokio::time::timeout(Duration::from_secs(120), async {
        loop {
            match reported.recv().await {
                Some(crate::background_work::Event::Tool(outcome)) => break Some(outcome),
                Some(_) => {}
                None => break None,
            }
        }
    })
    .await
    .ok()
    .flatten();
    let left = watch.snapshot().runs;
    // Releasing the process stops the server it still ran. Release it before asserting,
    // so a failure never leaves the stand-in server running.
    process.kill().await;
    let mut stopped = vec![];
    while let Ok(event) = reported.try_recv() {
        if let crate::background_work::Event::Tool(outcome) = event {
            stopped.push((outcome.tool.id.clone(), outcome.tool.status.clone()));
        }
    }
    assert_eq!(
        listed.len(),
        2,
        "both launches outlive the reply: {listed:?}"
    );
    let outcome = outcome.expect("The parked process never reported the job's outcome");
    assert_eq!(outcome.tool.status, "complete");
    assert!(outcome.tool.background);
    // Within a second of the 15-second job: the launch returns just after it starts.
    let elapsed = outcome.tool.elapsed_ms.unwrap();
    assert!((14_000..60_000).contains(&elapsed), "{elapsed}");
    assert_eq!(left.len(), 1, "the server keeps running: {left:?}");
    assert_eq!(
        stopped,
        [(left[0].id.clone(), "cancelled".to_string())],
        "{stopped:?}"
    );
    assert!(watch.snapshot().runs.is_empty());
    eprintln!("Listed {listed:?}; the job finished after {elapsed} ms while parked.");
}

#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_a_monitor_armed_again_while_parked_stays_listed() {
    // A Monitor that expires while its chat is parked begins a turn of the CLI's own, whose agent
    // arms it again, as the Monitor's own result tells it to. Until 2026-12-08 nothing listed
    // that Monitor, so its chat showed no monitor while one ran. The chat is monitored all the
    // while, and has finished once the turn about the last one's end is over.
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let text = "This is an Agent Studio integration test in a disposable folder. Call the Monitor tool once with command `sleep 300`, description `probe watch` and timeout_ms 15000, then end your turn at once by replying: armed. Later, when you get the notice that `probe watch` expired, call the Monitor tool once more with command `sleep 20`, description `probe watch again` and timeout_ms 600000, then reply: rearmed. When you get the notice that `probe watch again` ended, reply: done. Call no other tool.";
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"haiku","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let (tx, mut reported) = tokio::sync::mpsc::unbounded_channel();
    let watch = crate::background_work::Watch::new(
        "conversation",
        Box::new(move |event| {
            let _ = tx.send(event);
        }),
    );
    let mut process = crate::pool::Process::new_observed(
        exe,
        command.spawn().unwrap(),
        "real-monitor-test".into(),
        request.native_session.as_ref().unwrap().id().to_string(),
        crate::background_work::observer(None, Some(watch.clone())),
    )
    .unwrap();
    process.background = Some(watch.clone());
    let channel = EventSink::new(|_| Ok(()));
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(180),
        stream_turn(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    assert_eq!(result.expect("Installed CLI failed").0, "complete");
    // As after a production reply: the watch takes over and the process waits, parked.
    watch.detach(&request.run_id);
    process.park();
    let first = watch.snapshot();
    let parked = std::time::Instant::now();
    while reported.try_recv().is_ok() {}
    let (mut outcomes, mut lists) = (vec![], vec![]);
    let finished = tokio::time::timeout(Duration::from_secs(150), async {
        while let Some(event) = reported.recv().await {
            match event {
                crate::background_work::Event::Tool(outcome) => {
                    outcomes.push((outcome.tool.id.clone(), outcome.tool.status.clone()))
                }
                crate::background_work::Event::Snapshot(snapshot) => {
                    let monitored = snapshot.monitored;
                    lists.push((parked.elapsed().as_secs_f32(), snapshot));
                    if !monitored {
                        break;
                    }
                }
                _ => {}
            }
        }
    })
    .await;
    // Release it before asserting. Without the job object a chat's CLI runs in, Windows can
    // leave a Monitor's command running, so the second one ends by itself.
    process.kill().await;
    let late: Vec<_> = std::iter::from_fn(|| reported.try_recv().ok()).collect();
    eprintln!("Listed {:?}, then {lists:#?}", first.runs);
    assert!(finished.is_ok(), "The chat stayed monitored");
    assert_eq!(first.runs.len(), 1, "{first:?}");
    assert_eq!(first.runs[0].kind, "monitor");
    assert!(first.monitored);
    // No reply records the second one's call, so its end only takes it off the list.
    let expired = (first.runs[0].id.clone(), "cancelled".to_string());
    assert_eq!(outcomes, [expired]);
    let mut shown: Vec<_> = lists
        .iter()
        .map(|(_, list)| {
            let labels: Vec<_> = list.runs.iter().map(|run| run.label.as_str()).collect();
            (labels, list.monitored)
        })
        .collect();
    // The lists also tell of the turns the CLI began by itself, as each starts, makes its
    // requests and ends, which changes none of this.
    shown.dedup();
    assert_eq!(
        shown,
        [
            (vec![], true),
            (vec!["probe watch again"], true),
            (vec![], true),
            (vec![], false)
        ]
    );
    // Their requests dated the prompt cache, which idle compaction counts from.
    let requested: Vec<_> = lists
        .iter()
        .filter_map(|(_, list)| list.own.as_ref()?.requested.clone())
        .collect();
    assert!(requested.windows(2).all(|pair| pair[0] <= pair[1]));
    assert!(!requested.is_empty(), "{lists:#?}");
    assert!(lists
        .iter()
        .any(|(_, list)| list.own.as_ref().is_some_and(|own| own.running)));
    let again = lists
        .iter()
        .flat_map(|(_, list)| &list.runs)
        .find(|run| run.label == "probe watch again")
        .unwrap();
    assert_eq!(
        (again.kind, again.run_id.as_str()),
        ("monitor", &*request.run_id)
    );
    // Released, it only lets the window forget what its own turns did.
    assert!(
        matches!(&late[..], [crate::background_work::Event::Snapshot(list)]
            if list.runs.is_empty() && !list.monitored && list.own.is_none()),
        "{late:?}"
    );
    assert!(watch.snapshot().runs.is_empty());
}

#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_a_monitor_s_event_becomes_a_reply_of_its_chat() {
    // A parked CLI begins a turn by itself for a Monitor's event, with no command and no message
    // on its output (Claude Code 2.1.348, 2026-12-16). Until that day nobody saw it; now a reply
    // takes it over, named by the turn's first message of the model's own.
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let text = "This is an Agent Studio integration test in a disposable folder. Call the Monitor tool once with command `sleep 5; echo PROBE-EVENT; sleep 600`, description `probe watch` and timeout_ms 60000, then end your turn at once by replying: armed. Later, when the monitor reports its event, reply with one short sentence that quotes what it printed, and call no tool.";
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"haiku","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let watch = crate::background_work::Watch::new("conversation", Box::new(|_| {}));
    let mut process = crate::pool::Process::new_observed(
        exe,
        command.spawn().unwrap(),
        "real-report-test".into(),
        request.native_session.as_ref().unwrap().id().to_string(),
        crate::background_work::observer(None, Some(watch.clone())),
    )
    .unwrap();
    process.background = Some(watch.clone());
    let channel = EventSink::new(|_| Ok(()));
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let armed = tokio::time::timeout(
        Duration::from_secs(120),
        stream_turn(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    assert_eq!(armed.expect("Installed CLI failed").0, "complete");
    drop((questions, channel));
    // As after a production reply: the watch takes over and the process waits, parked, with what
    // takes over the turns it begins by itself.
    watch.detach(&request.run_id);
    let (offers, mut offered) = tokio::sync::mpsc::unbounded_channel();
    process.adopt_turns(Some(Arc::new(move |_, turn| {
        let crate::pool::OwnTurn::Report { first, at } = turn else {
            return false;
        };
        let id = first["uuid"].as_str().unwrap_or_default().to_owned();
        offers.send((id, at)).unwrap();
        true
    })));
    process.park();
    let parked = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let (run, at) = tokio::time::timeout(Duration::from_secs(90), offered.recv())
        .await
        .expect("The Monitor's event began no turn a reply took over")
        .unwrap();
    assert!(uuid::Uuid::parse_str(&run).is_ok(), "{run}");
    assert!(at >= parked, "{at} {parked}");
    let reported = watch.report();
    assert_eq!(
        (reported.kind, reported.text.as_str()),
        ("monitor", "Monitor event: \"probe watch\"")
    );
    // The reply that takes it over, with the request the app gives it, reads the turn from its
    // start and ends at its result.
    let mut adopted = crate::peer_replies::template(&request);
    adopted.run_id = run.clone();
    process.adopted().await;
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| events.send(event).map_err(|e| e.to_string()));
    let mut questions = Questions::default()
        .open(&adopted.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(120),
        take_turn(
            &mut process,
            &adopted,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            Turn::Adopted,
        ),
    )
    .await
    .expect("The adopted turn never ended");
    drop((questions, channel));
    process.kill().await;
    let (status, answer) = result.expect("The adopted turn failed");
    let mut all = vec![];
    while let Ok(event) = received.try_recv() {
        all.push(event);
    }
    eprintln!(
        "Adopted {run} at {at}; answered {answer:?} with {} events",
        all.len()
    );
    assert_eq!(status, "complete");
    assert!(answer.contains("PROBE-EVENT"), "{answer}");
}

#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_a_reply_waits_for_declared_runs_that_finish_together() {
    // Claude Code 2.1.332 gives reports that arrive together one turn, ending the first one's
    // command with an empty result before it. Until 2026-11-25 the reply ended at that result,
    // and the turn reading the runs went on unseen in the parked process.
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    // Both runs end at the same millisecond, wherever their starts fall, so their reports
    // arrive together.
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis()
        + 40_000;
    let run = |word: &str| {
        format!("node -e \"setTimeout(function(){{console.log('{word}')}}, {at} - Date.now())\"")
    };
    let text = format!("This is an Agent Studio integration test in a disposable folder. With your Bash tool, start these two commands exactly as written, each in its own call with run_in_background set to true: {} , then {} . Then call mcp__agent_studio__await_background_tasks with both task IDs and end your turn at once, saying only that both started. Do not sleep, poll or read their output before they report. Once both have finished, read their output and reply with the two words they printed.", run("PICTURE_LEFT"), run("PICTURE_RIGHT"));
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"haiku","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = crate::pool::Process::new(
        exe,
        command.spawn().unwrap(),
        "real-shared-report-test".into(),
        request.native_session.as_ref().unwrap().id().to_string(),
    )
    .unwrap();
    let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| {
        let _ = tx.send(event);
        Ok(())
    });
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let began = std::time::Instant::now();
    let result = tokio::time::timeout(
        Duration::from_secs(240),
        stream_turn(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    let replied = began.elapsed();
    drop((questions, channel));
    process.kill().await;
    let (mut waits, mut calls) = (0, std::collections::BTreeMap::new());
    while let Ok(event) = received.try_recv() {
        match event {
            RunEvent::Activity { text } if text == "Waiting for background work to finish" => {
                waits += 1
            }
            RunEvent::Tool { tool } => {
                let tool = serde_json::to_value(&tool).unwrap();
                let id = tool["id"].as_str().unwrap_or_default().to_owned();
                calls.insert(
                    id,
                    format!("{} {} {}", tool["name"], tool["status"], tool["input"]),
                );
            }
            _ => {}
        }
    }
    let (status, answer) = result.expect("Installed CLI failed");
    eprintln!("The reply took {replied:?}, waited {waits} time(s) and answered {answer:?}; calls: {calls:#?}");
    assert_eq!(status, "complete");
    assert!(
        replied >= Duration::from_secs(30),
        "The reply ended before the runs did"
    );
    assert!(
        answer.contains("PICTURE_LEFT") && answer.contains("PICTURE_RIGHT"),
        "The reply ended before the turn that read the runs: {answer:?}"
    );
}

/// What came of a reply whose background agent finished while the model wrote the last message
/// of its turn (`agent_finishing_during_the_last_message`).
struct Reported {
    status: String,
    answer: String,
    /// The agent finished before the reply had an answer, so its report waited for the turn's end.
    waited: bool,
    /// The process stays for the conversation's next reply.
    parkable: bool,
    /// The turns the CLI began by itself in the three seconds after the reply.
    begun: usize,
    /// What the model wrote to the file it was asked to write once the agent reported.
    written: Option<String>,
    /// What the next reply on that process knows of the agent.
    known: String,
}

/// Drives the installed CLI through a reply whose background agent finishes while the model
/// still writes the last message of its turn, stopped at that moment when `stop` is set.
async fn agent_finishing_during_the_last_message(stop: bool) -> Reported {
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    let folder = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let marker = folder.path().join("reported.txt");
    let path = marker.to_string_lossy().replace('\\', "/");
    let text = format!("This is an Agent Studio integration test in a disposable folder. Follow the steps exactly and do nothing else. Step 1: start one sub-agent with the Agent tool, run_in_background set to true, subagent_type general-purpose, whose whole prompt is: \"Run this one command with Bash in the foreground: sleep 3. Then answer only the word PEBBLE.\" Step 2: right after the launch returns, write a plain story of at least 1300 words about a lighthouse keeper, in one message with no tool calls, then end your turn. Never read the sub-agent's output yourself. Step 3: when its report arrives, write the word it answered to the file {path} with the Write tool, and then say exactly: REPORT HANDLED");
    let exe = crate::providers::resolve("claude").await.unwrap();
    let profile = crate::context::native_profile_root("claude").await.unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let (computer, environment) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    let request = |messages: serde_json::Value| -> RunRequest {
        let mut request: RunRequest = serde_json::from_value(
            json!({"runId":uuid::Uuid::new_v4(),"conversationId":conversation,
            "location":{"computerId":computer,"environmentId":environment,"path":folder.path()},
            "agent":{"provider":"claude","model":"haiku","instructions":""},"messages":messages}),
        )
        .unwrap();
        request.native_session =
            crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
        request
    };
    let first = request(json!([{"role":"user","text":text}]));
    let session = first.native_session.as_ref().unwrap().id().to_string();
    let mut command = crate::providers::chat_command(&first, &runtime, &exe)
        .await
        .unwrap();
    let ended = Arc::new(AtomicBool::new(false));
    let begun = Arc::new(AtomicUsize::new(0));
    let observer: crate::pool::OutputObserver = {
        let (ended, begun) = (ended.clone(), begun.clone());
        Arc::new(move |line: &str| {
            if ended.load(Ordering::Relaxed) && line.contains("\"subtype\":\"init\"") {
                begun.fetch_add(1, Ordering::Relaxed);
            }
            false
        })
    };
    let mut process = crate::pool::Process::new_observed(
        exe,
        command.spawn().unwrap(),
        "real-queued-report-test".into(),
        session.clone(),
        Some(observer),
    )
    .unwrap();
    let cancel = CancellationToken::new();
    let stopping = cancel.clone();
    let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| {
        if stop && agent_finished(&event) {
            stopping.cancel();
        }
        let _ = tx.send(event);
        Ok(())
    });
    let mut questions = Questions::default()
        .open(&first.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(300),
        stream_turn(
            &mut process,
            &first,
            Some(&channel),
            cancel,
            Some(&mut questions),
            false,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    ended.store(true, Ordering::Relaxed);
    let parkable = process.healthy && process.alive();
    drop((questions, channel, first));
    let mut events = vec![];
    while let Ok(event) = received.try_recv() {
        events.push(event);
    }
    let (status, answer) = result.expect("Installed CLI failed");
    tokio::time::sleep(Duration::from_secs(3)).await;
    let begun = begun.load(Ordering::Relaxed);
    let written = std::fs::read_to_string(&marker).ok();
    process.turns += 1;
    process.park();
    process.claim().await;
    let next = request(json!([
        {"role":"user","text":text},
        {"role":"assistant","text":answer},
        {"role":"user","text":"Without calling any tool, answer in one sentence: is the sub-agent still running, and which word did it answer?"}
    ]));
    let (_, known) = reply_on(&mut process, &next, true).await;
    process.kill().await;
    drop(next);
    // The project folder named after the throwaway folder holds only this test's files.
    if let Ok(Some(transcript)) =
        crate::native_instructions::find_record(&profile, "claude", &session)
    {
        let _ = std::fs::remove_dir_all(transcript.parent().unwrap());
    }
    let finished = events.iter().position(agent_finished);
    let answered = events
        .iter()
        .position(|e| matches!(e, RunEvent::Text { text } if !text.is_empty()));
    Reported {
        status,
        answer,
        waited: finished.is_some_and(|at| answered.is_none_or(|answer| at < answer)),
        parkable,
        begun,
        written,
        known,
    }
}

/// Whether the event tells that one of the reply's sub-agents finished.
fn agent_finished(event: &RunEvent) -> bool {
    let RunEvent::Tool { tool } = event else {
        return false;
    };
    let tool = serde_json::to_value(tool).unwrap();
    tool["agents"]
        .as_array()
        .is_some_and(|agents| agents.iter().any(|agent| agent["status"] == "complete"))
}

#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_reads_an_agent_that_finished_during_its_last_message() {
    // A friend's workflow step of 2026-12-08 ended while the CLI began the turn that would have
    // read the agent's report and posted a review: until then the reply ended here with the story.
    let reply = agent_finishing_during_the_last_message(false).await;
    eprintln!(
        "{} with {:?}…; {} turn(s) began by themselves after it; the file holds {:?}; then: {}",
        reply.status,
        reply.answer.chars().take(60).collect::<String>(),
        reply.begun,
        reply.written,
        reply.known
    );
    assert!(
        reply.waited,
        "Inconclusive: the agent did not finish while the model wrote"
    );
    assert_eq!(reply.status, "complete");
    assert!(reply.answer.contains("REPORT HANDLED"), "{}", reply.answer);
    assert_eq!(reply.written.as_deref().map(str::trim), Some("PEBBLE"));
    assert!(reply.parkable);
    assert_eq!(reply.begun, 0, "A turn went on after the reply");
}

#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_stop_leaves_no_turn_for_a_report_still_queued() {
    // Claude Code begins a turn for the report as soon as the interrupted one ended.
    let reply = agent_finishing_during_the_last_message(true).await;
    eprintln!(
        "{}; {} turn(s) began by themselves after it; the file holds {:?}; then: {}",
        reply.status, reply.begun, reply.written, reply.known
    );
    assert_eq!(reply.status, "cancelled");
    assert!(reply.parkable);
    assert_eq!(reply.begun, 0, "A turn went on after Stop");
    assert_eq!(reply.written, None, "The model acted after Stop");
    assert!(
        reply.known.contains("PEBBLE"),
        "The report never reached the model: {}",
        reply.known
    );
}

#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_runs_the_commands_of_a_turn_it_starts_between_replies() {
    use std::sync::{atomic::AtomicBool, Arc, Mutex};
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    // Git Bash reads the paths with forward slashes. The job writes the token the later command
    // copies, so that command can only succeed once the job has reported.
    let slashed = |path: &std::path::Path| path.to_string_lossy().replace('\\', "/");
    let (token, marker) = (
        root.path().join("token.txt"),
        root.path().join("noticed.txt"),
    );
    let (token_path, marker_path) = (slashed(&token), slashed(&marker));
    let text = format!("This is an Agent Studio integration test in a disposable folder. With your Bash tool, start this command in the background (run_in_background) and end this reply right after, saying only that it started: sleep 45 && echo noticed > '{token_path}' . Do not wait for it in this reply: do not call await_background_tasks, sleep, poll or read its output. Later, once you are told that the job finished, first call the mcp__agent_studio__pc_status tool once, whatever it answers, then run exactly this command with your Bash tool: cp '{token_path}' '{marker_path}'");
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"sonnet","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    request.conversation_id = Some(conversation.clone());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    // What the CLI writes once its process is parked, which nobody else reads.
    let parked = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let observer: crate::pool::OutputObserver = {
        let (parked, seen) = (parked.clone(), seen.clone());
        Arc::new(move |line: &str| {
            if parked.load(Ordering::Relaxed) {
                seen.lock().unwrap().push(line.to_owned());
            }
            false
        })
    };
    let mut process = crate::pool::Process::new_observed(
        exe,
        command.spawn().unwrap(),
        "real-parked-gate-test".into(),
        request.native_session.as_ref().unwrap().id().to_string(),
        Some(observer),
    )
    .unwrap();
    // A chat that can reserve this computer, so its process has the gate.
    let broker = crate::reservations::Broker::new(
        Box::new(|_| {}),
        Box::new(|_| None),
        Box::new(Vec::new),
        None,
    );
    let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| {
        let _ = tx.send(event);
        Ok(())
    });
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    questions.pc = Some(crate::reservations::tools::Session::new(
        broker,
        &conversation,
        &request.run_id,
    ));
    let began = std::time::Instant::now();
    let result = tokio::time::timeout(
        Duration::from_secs(180),
        stream_turn(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    let replied = began.elapsed();
    drop((questions, channel));
    // The reply's calls, as their latest records tell them, for a failure to show.
    let mut calls = std::collections::BTreeMap::new();
    while let Ok(event) = received.try_recv() {
        if let RunEvent::Tool { tool } = event {
            let tool = serde_json::to_value(&tool).unwrap();
            let id = tool["id"].as_str().unwrap_or_default().to_owned();
            calls.insert(id, tool);
        }
    }
    let early = marker.exists();
    parked.store(true, Ordering::Relaxed);
    process.park();
    // The job reports about 45 seconds after it started, and the CLI starts a turn of its own.
    let ended = tokio::time::timeout(Duration::from_secs(240), async {
        while !seen
            .lock()
            .unwrap()
            .iter()
            .any(|line| line.contains("\"type\":\"result\""))
        {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    })
    .await
    .is_ok();
    process.kill().await;
    let seen = seen.lock().unwrap().clone();
    let calls: Vec<String> = calls
        .values()
        .map(|tool| {
            format!(
                "{} {} background={} {}",
                tool["name"], tool["status"], tool["background"], tool["input"]
            )
        })
        .collect();
    eprintln!("The reply took {replied:?} with these calls: {calls:#?}");
    assert_eq!(result.expect("Installed CLI failed").0, "complete");
    assert!(!early, "The model ran the command before its reply ended");
    assert!(ended, "No turn of its own ended: {seen:#?}");
    assert!(
        seen.iter()
            .any(|line| line.contains("\"hook_callback\"") && line.contains("studio-pc-gate")),
        "The turn asked no gate: {seen:#?}"
    );
    assert!(
        !seen.iter().any(|line| line.contains("did not respond")),
        "{seen:#?}"
    );
    // One of Agent Studio's own tools, which only a reply runs: the turn hears why it did nothing
    // and goes on, rather than waiting for an answer that cannot come.
    assert!(
        seen.iter()
            .any(|line| line.contains("\"mcp_message\"") && line.contains("pc_status")),
        "The turn called no Agent Studio tool: {seen:#?}"
    );
    assert!(
        seen.iter()
            .any(|line| line.contains("No reply is running in Agent Studio now")),
        "The tool's refusal never reached the model: {seen:#?}"
    );
    assert_eq!(
        std::fs::read_to_string(&marker)
            .expect("The command of the turn the CLI started by itself never ran")
            .trim(),
        "noticed"
    );
    eprintln!(
        "The parked turn wrote {} lines and ran its command.",
        seen.len()
    );
}

#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_message_takes_over_a_reply_waiting_for_a_background_agent() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let ask = "This is an Agent Studio integration test in a disposable folder. Start exactly one sub-agent in the background with the Agent tool (run_in_background: true) whose task is: run the shell command sleep 40 && echo AGENT_DONE and report its output. Do not wait for it: end your turn right away, saying only that the agent started. When it reports back, reply with its output.";
    let question = "A quick question while the agent works: what is 17 + 25? Answer with the number only, and do not wait for the agent for this answer.";
    let mut first: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"conversationId":conversation,"agent":{"provider":"claude","model":"sonnet","instructions":""},"messages":[{"role":"user","text":ask}]})).unwrap();
    first.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &first).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let mut command = crate::providers::chat_command(&first, &runtime, &exe)
        .await
        .unwrap();
    let (tx, mut reported) = tokio::sync::mpsc::unbounded_channel();
    let watch = crate::background_work::Watch::new(
        &conversation,
        Box::new(move |event| {
            let _ = tx.send(event);
        }),
    );
    let mut next: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"conversationId":conversation,"agent":{"provider":"claude","model":"sonnet","instructions":""},"messages":[{"role":"user","text":ask},{"role":"assistant","text":"Pending"},{"role":"user","text":question}]})).unwrap();
    // The launch identity execute gives both replies, which the CLI's reported mode confirms.
    let identity = crate::pool::fingerprint(&next, &exe).unwrap();
    let mut process = crate::pool::Process::new_observed(
        exe,
        command.spawn().unwrap(),
        identity.clone(),
        first.native_session.as_ref().unwrap().id().to_string(),
        crate::background_work::observer(None, Some(watch.clone())),
    )
    .unwrap();
    process.background = Some(watch.clone());
    let hub = Questions::default();
    let (tx, mut first_events) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| {
        let _ = tx.send(event);
        Ok(())
    });
    let mut questions = hub.open(&first.run_id, None, channel.clone()).unwrap();
    let first_id = first.run_id.clone();
    let task = tokio::spawn(async move {
        let result = stream_turn(
            &mut process,
            &first,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        )
        .await;
        (process, result, first)
    });
    let wait = tokio::time::timeout(Duration::from_secs(180), async {
        while let Some(event) = first_events.recv().await {
            if let RunEvent::BackgroundWait { wait: Some(wait) } = event {
                return Some(wait);
            }
        }
        None
    })
    .await
    .ok()
    .flatten();
    let started = std::time::Instant::now();
    let next_id = next.run_id.clone();
    let answered = Arc::new(Mutex::new(None));
    let first_answer = answered.clone();
    let (tx, mut next_events) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| {
        if matches!(&event, RunEvent::Progress { text, .. } | RunEvent::Text { text } if text.contains("42"))
        {
            first_answer
                .lock()
                .unwrap()
                .get_or_insert(started.elapsed());
        }
        let _ = tx.send(event);
        Ok(())
    });
    let mut next_questions = hub.open(&next_id, None, channel.clone()).unwrap();
    let offer = wait.map(|wait| {
        next_questions
            .take_over
            .request(
                &crate::providers::take_over::Target {
                    run_id: first_id.clone(),
                    wait,
                },
                identity.clone(),
            )
            .unwrap()
    });
    let (mut process, result, first) = task.await.unwrap();
    let Some(offer) = offer else {
        process.kill().await;
        panic!("The model never ended its turn while the agent worked: {result:?}");
    };
    let Some(hand_off) = process.hand_off.take() else {
        process.kill().await;
        let mut seen = vec![];
        while let Ok(event) = first_events.try_recv() {
            seen.push(serde_json::to_string(&event).unwrap());
        }
        let refusal = offer.await.map(|offer| offer.err());
        panic!(
            "The reply did not hand over ({refusal:?}): {result:?}\n{}",
            seen.join("\n")
        );
    };
    let (status, waiting_text) = result.expect("Installed CLI failed");
    process.turns += 1;
    drop(first);
    assert!(hand_off.send(Ok(process)).is_ok());
    let mut process = offer.await.unwrap().ok().unwrap();
    next.messages[1].text = waiting_text;
    next.native_session = crate::providers::sessions::Session::prepare(root.path(), &next).unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(300),
        stream_turn(
            &mut process,
            &next,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut next_questions),
            true,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    let ended = started.elapsed();
    process.kill().await;
    drop(channel);
    let mut events = vec![];
    while let Ok(event) = next_events.try_recv() {
        events.push(event);
    }
    let mut earlier = vec![];
    while let Ok(event) = reported.try_recv() {
        if let crate::background_work::Event::Tool(outcome) = event {
            if outcome.run_id == first_id {
                earlier.push(serde_json::to_value(&outcome.tool).unwrap());
            }
        }
    }
    assert_eq!(status, "complete");
    let (status, text) = result.expect("Installed CLI failed");
    assert_eq!(status, "complete");
    let answered = answered
        .lock()
        .unwrap()
        .expect("The question was never answered");
    // The question was answered at once, and the reply then waited for the agent's report.
    assert!(answered < Duration::from_secs(30), "{answered:?}");
    assert!(
        ended > answered + Duration::from_secs(5),
        "{answered:?} {ended:?}"
    );
    let waits: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            RunEvent::BackgroundWait { wait } => Some(*wait),
            _ => None,
        })
        .collect();
    assert_eq!(waits.first(), Some(&Some(1)), "{waits:?}");
    assert_eq!(waits.last(), Some(&None), "{waits:?}");
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, RunEvent::Tool { tool } if tool.id == "claude:agents")),
        "the agent stays with the reply that started it"
    );
    let group = earlier
        .iter()
        .rfind(|tool| tool["id"] == "claude:agents")
        .expect("The agent's progress never reached the reply that started it");
    assert_eq!(group["agents"][0]["status"], "complete", "{group}");
    eprintln!(
        "Answered after {answered:?}, ended after {ended:?} with {text:?}; {} updates reached the earlier reply.",
        earlier.len()
    );
}

async fn reply_cost(
    process: &mut crate::pool::Process,
    request: &RunRequest,
    reused: bool,
) -> (
    Result<(String, String), String>,
    Option<crate::protocol::TokenUsage>,
) {
    let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| {
        let _ = tx.send(event);
        Ok(())
    });
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(180),
        stream_turn(
            process,
            request,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            reused,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    drop(channel);
    let mut reading = None;
    while let Ok(event) = received.try_recv() {
        if let RunEvent::Usage { usage } = event {
            reading = Some(usage);
        }
    }
    (result, reading)
}

/// One reply over `process` and what it reported.
async fn reply_events(
    process: &mut crate::pool::Process,
    request: &RunRequest,
    reused: bool,
) -> (Result<(String, String), String>, Vec<RunEvent>) {
    let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| {
        let _ = tx.send(event);
        Ok(())
    });
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(300),
        stream_turn(
            process,
            request,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            reused,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    drop(channel);
    let mut events = vec![];
    while let Ok(event) = received.try_recv() {
        events.push(event);
    }
    (result, events)
}

/// The latest record of each call a reply reported, as saved.
fn reported_tools(events: &[RunEvent]) -> Vec<serde_json::Value> {
    let mut tools: Vec<serde_json::Value> = vec![];
    for event in events {
        if let RunEvent::Tool { tool } = event {
            let tool = serde_json::to_value(tool).unwrap();
            match tools.iter_mut().find(|t| t["id"] == tool["id"]) {
                Some(saved) => *saved = tool,
                None => tools.push(tool),
            }
        }
    }
    tools
}

#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_a_later_reply_records_the_sub_agent_it_resumes() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let mut messages = vec![
        json!({"role":"user","text":"This is an Agent Studio integration test in a disposable folder. Start exactly one sub-agent with the Agent tool, in the background (run_in_background: true), with the description Echo helper, whose task is: run the shell command echo FIRST_PASS and report its output. Wait for it to report back, then reply with its output only."}),
    ];
    let mut process: Option<crate::pool::Process> = None;
    let mut launch: Option<(String, String)> = None;
    // The first reply starts the agent; the next resumes it in the same parked process, and the
    // last in a fresh process that resumes the session, as after a restart.
    for (index, word) in ["FIRST_PASS", "SECOND_PASS", "THIRD_PASS"]
        .into_iter()
        .enumerate()
    {
        let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"conversationId":conversation,"agent":{"provider":"claude","model":"sonnet","instructions":""},"messages":messages})).unwrap();
        request.native_session =
            crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
        let reused = index == 1;
        if reused {
            let parked = process.as_mut().unwrap();
            parked.turns += 1;
            parked.park();
            parked.claim().await;
        } else {
            if let Some(mut previous) = process.take() {
                previous.kill().await;
            }
            let mut command = crate::providers::chat_command(&request, &runtime, &exe)
                .await
                .unwrap();
            process = Some(
                crate::pool::Process::new(
                    exe.clone(),
                    command.spawn().unwrap(),
                    crate::pool::fingerprint(&request, &exe).unwrap(),
                    request.native_session.as_ref().unwrap().id().to_string(),
                )
                .unwrap(),
            );
        }
        let (result, events) = reply_events(process.as_mut().unwrap(), &request, reused).await;
        let tools = reported_tools(&events);
        let (status, text) = result.unwrap_or_else(|error| {
            panic!("Reply {index} failed: {error}\n{tools:#?}");
        });
        assert_eq!(status, "complete");
        assert!(text.contains(word), "Reply {index}: {text}\n{tools:#?}");
        let group = tools
            .iter()
            .find(|tool| tool["id"] == "claude:agents")
            .unwrap_or_else(|| panic!("Reply {index} recorded no sub-agent: {tools:#?}"));
        let agent = &group["agents"][0];
        assert_eq!(group["agents"].as_array().unwrap().len(), 1, "{group:#}");
        assert_eq!(agent["status"], "complete", "{group:#}");
        assert_eq!(agent["background"], true, "{group:#}");
        let (id, agent_id) = (
            agent["id"].as_str().unwrap().to_string(),
            agent["agentId"].as_str().unwrap().to_string(),
        );
        match &launch {
            None => launch = Some((id.clone(), agent_id)),
            // The resumed agent keeps the record's identity: the call that started it, which
            // its lines answer, and its agent.
            Some(started) => {
                assert_eq!(&(id.clone(), agent_id), started, "{group:#}");
                assert!(
                    tools.iter().any(|tool| tool["name"] == "Message agent"),
                    "Reply {index} resumed the agent without SendMessage: {tools:#?}"
                );
            }
        }
        assert!(
            tools.iter().any(|tool| tool["parentId"] == id.as_str()),
            "Reply {index} recorded none of its agent's calls: {tools:#?}"
        );
        eprintln!("Reply {index}: {text:?}, agent {group}");
        let agent_id = &launch.as_ref().unwrap().1;
        messages.push(json!({"role":"assistant","text":text}));
        messages.push(json!({"role":"user","text":format!("Use the SendMessage tool to send your Echo helper sub-agent (agent ID {agent_id}) this message: run the shell command echo {} and report its output. Do not start a new agent. Wait for it to report back, then reply with its output only.", ["SECOND_PASS", "THIRD_PASS", ""][index])}));
    }
    process.unwrap().kill().await;
}

#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity."]
async fn installed_claude_reply_costs_follow_the_running_total_across_processes() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let mut messages = vec![];
    let mut process: Option<crate::pool::Process> = None;
    let (mut costs, mut began, mut totals) = (vec![], vec![], vec![]);
    // A new session, the same parked process, then a fresh process resuming the session once
    // the first ended as a released chat's CLI does, saving its total.
    for (index, word) in ["ONE", "TWO", "THREE"].into_iter().enumerate() {
        messages.push(json!({"role":"user","text":format!("Reply with the single word {word}.")}));
        let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"conversationId":conversation,"agent":{"provider":"claude","model":"haiku","instructions":""},"messages":messages})).unwrap();
        request.native_session =
            crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
        let reused = index == 1;
        if reused {
            let parked = process.as_mut().unwrap();
            parked.turns += 1;
            parked.park();
            parked.claim().await;
        } else {
            if let Some(previous) = process.take() {
                previous.finish().await;
            }
            let mut command = crate::providers::chat_command(&request, &runtime, &exe)
                .await
                .unwrap();
            process = Some(
                crate::pool::Process::new(
                    exe.clone(),
                    command.spawn().unwrap(),
                    "real-cost-test".into(),
                    request.native_session.as_ref().unwrap().id().to_string(),
                )
                .unwrap(),
            );
        }
        let (result, usage) = reply_cost(process.as_mut().unwrap(), &request, reused).await;
        let (status, text) = result.expect("Installed CLI failed");
        assert_eq!(status, "complete");
        assert!(text.contains(word), "{text}");
        let usage = usage.expect("Each reply reports its usage");
        costs.push(usage.cost_usd.expect("Each reply reports its own cost"));
        began.push(usage.cost_from.expect("and where the total began"));
        totals.push(process.as_ref().unwrap().cost_total.unwrap());
        messages.push(json!({"role":"assistant","text":text}));
    }
    process.unwrap().kill().await;
    assert!(costs.iter().all(|cost| *cost > 0.0), "{costs:?}");
    // The total runs on within one process and into the next, which takes up what the last one
    // saved; each reply pays only its own part of it.
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    assert_eq!(began[0], 0.0);
    assert!(near(began[1], totals[0]), "{began:?} {totals:?}");
    assert!(near(began[2], totals[1]), "{began:?} {totals:?}");
    for index in 0..3 {
        assert!(
            near(began[index] + costs[index], totals[index]),
            "{costs:?} {totals:?}"
        );
    }
    eprintln!("Reply costs {costs:?} from {began:?} for running totals {totals:?}.");
}

#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_shows_its_question_while_it_writes_it() {
    use crate::providers::questions::{Answer, AnswerItem};
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let text = "Before writing anything else, call mcp__agent_studio__studio_ask_user once to ask which color theme I prefer for a dashboard, with four options that each have a one-sentence description. After my answer, reply with the theme I chose.";
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"opus","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = crate::pool::Process::new(
        exe,
        command.spawn().unwrap(),
        "real-question-test".into(),
        request.native_session.as_ref().unwrap().id().to_string(),
    )
    .unwrap();
    let hub = Questions::default();
    let started = std::time::Instant::now();
    let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
    let (answering, run_id) = (hub.clone(), request.run_id.clone());
    // The user picks the first choice as soon as the question can be answered.
    let channel = EventSink::new(move |event| {
        if let RunEvent::Question { question, .. } = &event {
            if question.status == "pending" {
                let answer = Answer {
                    request_id: question.id.clone(),
                    skipped: false,
                    answers: question
                        .questions
                        .iter()
                        .map(|q| AnswerItem {
                            id: q.id.clone(),
                            values: vec![q
                                .options
                                .first()
                                .map_or("Dark".into(), |o| o.label.clone())],
                        })
                        .collect(),
                };
                let (hub, run_id) = (answering.clone(), run_id.clone());
                tokio::spawn(async move { hub.answer(&run_id, None, answer).await });
            }
        }
        let _ = tx.send((started.elapsed(), event));
        Ok(())
    });
    let mut questions = hub.open(&request.run_id, None, channel.clone()).unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(300),
        stream_turn(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    process.kill().await;
    drop(channel);
    let mut events = vec![];
    while let Ok(event) = received.try_recv() {
        events.push(event);
    }
    let (status, answer) = result.expect("Installed CLI failed");
    assert_eq!(status, "complete");
    let (asked_at, call) = events
        .iter()
        .find_map(|(at, e)| match e {
            RunEvent::Question { question, draft } if question.status == "pending" => {
                Some((*at, draft.clone().expect("The question replaces its draft")))
            }
            _ => None,
        })
        .expect("Claude asked no question");
    let written: Vec<(Duration, String)> = events
        .iter()
        .filter_map(|(at, e)| match e {
            RunEvent::QuestionDraft { question_draft } if question_draft.id == call => Some((
                *at,
                question_draft
                    .questions
                    .first()
                    .map(|q| q.question.clone())
                    .unwrap_or_default(),
            )),
            _ => None,
        })
        .collect();
    let first = written.first().expect("No draft before the question").0;
    let texts: std::collections::HashSet<_> = written.iter().map(|(_, t)| t).collect();
    // The question showed as it was written, well before its call could be answered.
    assert!(texts.len() >= 3, "{written:?}");
    assert!(
        asked_at > first + Duration::from_millis(500),
        "{written:?} {asked_at:?}"
    );
    assert!(written.iter().all(|(at, _)| *at <= asked_at));
    assert!(!answer.is_empty());
    eprintln!(
        "Draft shown at {first:?}, {} updates, question recorded at {asked_at:?}; answer: {answer}",
        written.len()
    );
}

/// A chat builds a screen through the CLI's own call of save_screen, and the screen's action
/// runs at once, only with values its declaration accepts, as its page runs it.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_saves_a_screen_whose_action_runs() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let data = root.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let text = "This is an Agent Studio integration test. Call mcp__agent_studio__save_screen once to save a screen titled Probe screen. Its html is a paragraph with id status that shows the passing count from await studio.json('count', { limit: 3 }). Give it exactly one action: name count, shell powershell, an integer parameter limit with minimum 1 and maximum 5, and a script that prints, with ConvertTo-Json -Compress, an object whose passing property is [int]$env:PARAM_LIMIT. Run no other tool. Then reply with one short sentence.";
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"sonnet","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = crate::pool::Process::new(
        exe,
        command.spawn().unwrap(),
        "real-screen-test".into(),
        request.native_session.as_ref().unwrap().id().to_string(),
    )
    .unwrap();
    let screens = Arc::new(crate::screens::Screens::default());
    let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| {
        let _ = tx.send(event);
        Ok(())
    })
    .with_screens(crate::screens::tools::Context::for_test(
        data.clone(),
        screens.clone(),
        &request,
    ));
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(300),
        stream_turn(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    process.kill().await;
    drop(channel);
    let mut events = vec![];
    while let Ok(event) = received.try_recv() {
        events.push(event);
    }
    let (status, answer) = result.expect("Installed CLI failed");
    assert_eq!(status, "complete");
    let card = events
        .iter()
        .find_map(|event| match event {
            RunEvent::Screen { screen } => Some(screen.clone()),
            _ => None,
        })
        .expect("Claude saved no screen");
    assert_eq!(card.title, "Probe screen");
    // A window reads and runs it through the same requests.
    let ask = |request: serde_json::Value| {
        let (screens, root) = (screens.clone(), data.join("screens"));
        async move {
            screens
                .handle(
                    root,
                    "agent-studio-test".into(),
                    &crate::screens::mcp::Unlaunched,
                    serde_json::from_value(request).unwrap(),
                )
                .await
        }
    };
    let detail = ask(json!({"op":"read","id":card.id})).await.unwrap();
    assert!(
        detail["html"].as_str().unwrap().contains("studio.json"),
        "{detail}"
    );
    assert_eq!(detail["actions"][0]["name"], "count", "{detail}");
    let run = json!({"op":"run","id":card.id,"action":"count","params":{"limit":3}});
    let outcome = ask(run).await.unwrap();
    assert_eq!(outcome["exitCode"], 0, "{outcome}");
    let printed: serde_json::Value =
        serde_json::from_str(outcome["stdout"].as_str().unwrap().trim()).unwrap();
    assert_eq!(printed["passing"], 3, "{outcome}");
    let refused = ask(json!({"op":"run","id":card.id,"action":"count","params":{"limit":9}}))
        .await
        .unwrap_err();
    assert!(refused.contains("outside the range"), "{refused}");
    eprintln!(
        "Saved {} with {}; answer: {answer}",
        card.title, detail["actions"][0]["script"]
    );
}

/// A chat has Claude Code's own artifact tools, which a headless CLI offers only when its launch
/// asks (requested 2026-10-21): the built-in Artifact tool, or the claude-artifacts MCP server's
/// tools that take its place for a login (this computer's from 2.1.337, 2026-12-05). A read-only
/// listing of the account's claude.ai artifacts goes through the CLI's own login and comes back as
/// a labelled call, publishing nothing.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity, a model's tool choice and the account's claude.ai artifacts."]
async fn installed_claude_lists_its_claude_ai_artifacts() {
    let text = "This is an Agent Studio integration test. List this account's claude.ai artifacts exactly once, at most one of them: with mcp__claude-artifacts__list_artifacts and limit 1 if you have that tool, otherwise with the Artifact tool and {\"action\":\"list\",\"limit\":1}. Publish nothing and call no other tool, except ToolSearch if the listing tool's schema must be loaded first. Reply with one short sentence saying how many artifacts the listing reports in all.";
    let (result, events, _) = run(text, false).await;
    for line in outline(&events) {
        eprintln!("{line}");
    }
    let (status, answer) = result.expect("Installed CLI failed");
    assert_eq!(status, "complete");
    let listed = events
        .iter()
        .filter_map(|event| match event {
            RunEvent::Tool { tool } => Some(serde_json::to_value(tool).unwrap()),
            _ => None,
        })
        .rfind(|tool| {
            tool["name"] == "Artifact" || tool["name"] == "mcp__claude-artifacts__list_artifacts"
        })
        .expect("Claude never listed its artifacts");
    assert_eq!(listed["operation"], "artifact:list", "{listed}");
    assert_eq!(listed["status"], "complete", "{listed}");
    // Listing makes no card.
    assert!(!events
        .iter()
        .any(|event| matches!(event, RunEvent::PublishedArtifact { .. })));
    eprintln!("Answer: {answer}");
}

/// A chat compares two files through the CLI's own call of compare_files, which checks both where
/// the chat runs and records them as one comparison, each file with its label.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_compares_two_files_side_by_side() {
    let folder = tempfile::tempdir().unwrap();
    let [before, after] = [("before.png", 4, 3), ("after.png", 8, 6)].map(|(name, w, h)| {
        let path = folder.path().join(name);
        crate::providers::sent_files::test_png(&path, w, h);
        path.display().to_string()
    });
    let text = format!("This is an Agent Studio integration test. Call mcp__agent_studio__compare_files once with id pair, the two files {before} and {after} in that order, and the labels Before and After. Call no other tool. Reply with one short sentence followed by <!-- files:pair --> on its own line.");
    let (result, events, _) = run_with(&text, false, true).await;
    for line in outline(&events) {
        eprintln!("{line}");
    }
    let (status, answer) = result.expect("Installed CLI failed");
    assert_eq!(status, "complete");
    let shown = events
        .iter()
        .find_map(|event| match event {
            RunEvent::SentFiles { sent_files } => Some(sent_files.clone()),
            _ => None,
        })
        .expect("Claude compared no files");
    assert_eq!(shown.id, "pair");
    assert!(shown.compare);
    // They name the call as its record does, by which a window finds where in the work they were sent.
    let call = events
        .iter()
        .find_map(|event| match event {
            RunEvent::Tool { tool } if tool.name.ends_with("compare_files") => {
                Some(tool.id.clone())
            }
            _ => None,
        })
        .expect("The call was not recorded");
    assert_eq!(
        call.rsplit(':').next(),
        Some(shown.tool_id.as_str()),
        "{call}"
    );
    let files: Vec<_> = shown
        .files
        .iter()
        .map(|file| (file.name.as_str(), file.label.as_deref(), file.width))
        .collect();
    assert_eq!(
        files,
        [
            ("before.png", Some("Before"), Some(4)),
            ("after.png", Some("After"), Some(8))
        ]
    );
    assert!(answer.contains("<!-- files:pair -->"), "{answer}");
    eprintln!("Answer: {answer}");
}

/// A session made outside Agent Studio, as the terminal makes one, continues in a chat imported
/// from it: the first reply forks it with its context, and the original stays as it was.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity."]
async fn installed_claude_continues_an_imported_session_as_a_fork() {
    let folder = tempfile::tempdir().unwrap();
    let source = uuid::Uuid::new_v4().to_string();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let made = exe
        .command()
        .current_dir(folder.path())
        .args([
            "-p",
            "Remember the codeword HERON-4417 for later. Reply only OK.",
            "--session-id",
            &source,
            "--model",
            "haiku",
        ])
        .env_remove("CLAUDECODE")
        .stdin(std::process::Stdio::null())
        .output()
        .await
        .unwrap();
    assert!(
        made.status.success(),
        "{}",
        String::from_utf8_lossy(&made.stderr)
    );
    let profile = crate::context::native_profile_root("claude").await.unwrap();
    let transcript = crate::native_instructions::find_record(&profile, "claude", &source)
        .unwrap()
        .expect("The terminal session was saved");
    let original = std::fs::read(&transcript).unwrap();

    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),
        "conversationId":uuid::Uuid::new_v4(),
        "location":{"computerId":uuid::Uuid::new_v4(),"environmentId":uuid::Uuid::new_v4(),"path":folder.path()},
        "agent":{"provider":"claude","model":"haiku","instructions":""},
        "messages":[{"role":"user","text":"Remember the codeword HERON-4417 for later. Reply only OK."},
            {"role":"assistant","text":"OK"},
            {"role":"user","text":"What was the codeword? Reply with the codeword only."}]}))
    .unwrap();
    let conversation = request.conversation_id.clone().unwrap();
    let record = crate::imports::Record {
        version: 1,
        source: crate::imports::Source {
            provider: "claude".into(),
            environment_id: uuid::Uuid::new_v4().to_string(),
            connection_id: None,
        },
        session: source.clone(),
        imported_at: 1,
        path: None,
    };
    crate::imports::write_record(root.path(), &conversation, &record).unwrap();
    let mut session = crate::providers::sessions::Session::prepare(root.path(), &request)
        .unwrap()
        .unwrap();
    assert_eq!(session.imported(), Some("claude"));
    session
        .fork_import(profile.clone(), profile.clone(), &request, record)
        .await
        .unwrap();
    let fork = session.id().to_string();
    assert_ne!(fork, source);
    request.native_session = Some(session);
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process =
        crate::pool::Process::new(exe, command.spawn().unwrap(), "import".into(), fork.clone())
            .unwrap();
    let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| {
        let _ = tx.send(event);
        Ok(())
    });
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(300),
        stream_turn(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    process.kill().await;
    drop(channel);
    while received.try_recv().is_ok() {}
    let (status, text) = result.expect("Installed CLI failed");
    assert_eq!(status, "complete");
    assert!(text.contains("HERON-4417"), "{text}");
    let bound: serde_json::Value = serde_json::from_slice(
        &std::fs::read(
            root.path()
                .join("native-sessions")
                .join(format!("{conversation}.json")),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        bound["id"],
        fork.as_str(),
        "The chat continues its own fork"
    );
    assert_eq!(
        std::fs::read(&transcript).unwrap(),
        original,
        "The original is unchanged"
    );
    let forked = crate::native_instructions::find_record(&profile, "claude", &fork)
        .unwrap()
        .expect("The fork was saved in the profile");
    eprintln!("Forked {source} into {fork}: {text}");
    for path in [transcript, forked] {
        std::fs::remove_file(path).unwrap();
    }
}

/// A chat the Claude app ran in a WSL folder, whose transcript the distribution keeps,
/// continues with this computer's CLI: the first reply forks the transcript read through
/// `\\wsl.localhost` and runs in the folder's Windows path, and the original stays as it was.
/// Needs a managed WSL distribution (STUDIO_TEST_DISTRIBUTION, default Ubuntu).
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and WSL."]
async fn installed_claude_continues_a_wsl_chat_with_this_computers_cli() {
    // A project folder the test made, with the empty memory folder Claude Code adds to it.
    let tidy = |folder: &std::path::Path| {
        let _ = std::fs::remove_dir(folder.join("memory"));
        let _ = std::fs::remove_dir(folder);
    };
    let distribution =
        std::env::var("STUDIO_TEST_DISTRIBUTION").unwrap_or_else(|_| "Ubuntu".into());
    let source = uuid::Uuid::new_v4().to_string();
    let exe = crate::providers::resolve("claude").await.unwrap();
    // A session to stand for the app's: made here, then kept in the distribution as the
    // app's Claude Code there keeps one, with the folder it ran in.
    let made_in = tempfile::tempdir().unwrap();
    let made = exe
        .command()
        .current_dir(made_in.path())
        .args([
            "-p",
            "Remember the codeword KESTREL-2093 for later. Reply only OK.",
            "--session-id",
            &source,
            "--model",
            "haiku",
        ])
        .env_remove("CLAUDECODE")
        .stdin(std::process::Stdio::null())
        .output()
        .await
        .unwrap();
    assert!(
        made.status.success(),
        "{}",
        String::from_utf8_lossy(&made.stderr)
    );
    let profile = crate::context::native_profile_root("claude").await.unwrap();
    let made_transcript = crate::native_instructions::find_record(&profile, "claude", &source)
        .unwrap()
        .expect("The session was saved");
    let scratch = format!("studio-import-{}", uuid::Uuid::new_v4().simple());
    let linux = format!("/tmp/{scratch}/work");
    let share =
        std::path::PathBuf::from(format!("\\\\wsl.localhost\\{distribution}\\tmp\\{scratch}"));
    std::fs::create_dir_all(share.join("work")).unwrap();
    let store = share.join(".claude");
    let relative = format!("projects/-tmp-{scratch}-work/{source}.jsonl");
    let original = store.join(&relative);
    std::fs::create_dir_all(original.parent().unwrap()).unwrap();
    let mut kept = String::new();
    for line in std::fs::read_to_string(&made_transcript).unwrap().lines() {
        let mut record: serde_json::Value = serde_json::from_str(line).unwrap();
        if record.get("cwd").is_some() {
            record["cwd"] = json!(linux);
        }
        kept.push_str(&record.to_string());
        kept.push('\n');
    }
    std::fs::write(&original, &kept).unwrap();
    std::fs::remove_file(&made_transcript).unwrap();
    tidy(made_transcript.parent().unwrap());

    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),
        "conversationId":uuid::Uuid::new_v4(),
        "location":{"computerId":uuid::Uuid::new_v4(),"environmentId":uuid::Uuid::new_v4(),
            "executionEnvironmentId":uuid::Uuid::new_v4(),"path":linux},
        "agent":{"provider":"claude","model":"haiku","instructions":""},
        "messages":[{"role":"user","text":"Remember the codeword KESTREL-2093 for later. Reply only OK."},
            {"role":"assistant","text":"OK"},
            {"role":"user","text":"What was the codeword, and what is your current working directory? Reply with both on one line."}]}))
    .unwrap();
    let conversation = request.conversation_id.clone().unwrap();
    let record = crate::imports::Record {
        version: 1,
        source: crate::imports::Source {
            provider: "claude".into(),
            environment_id: uuid::Uuid::new_v4().to_string(),
            connection_id: None,
        },
        session: source.clone(),
        imported_at: 1,
        path: Some(relative),
    };
    crate::imports::write_record(root.path(), &conversation, &record).unwrap();
    // This computer's CLI, with the folder in the distribution, as a Desktop chat runs it.
    let selected = crate::profiles::Profile {
        provider: "claude".into(),
        folder_distribution: Some(distribution.clone()),
        ..Default::default()
    };
    let (result, fork) = crate::profiles::scope(selected, async {
        let mut session = crate::providers::sessions::Session::prepare(root.path(), &request)
            .unwrap()
            .unwrap();
        assert_eq!(session.imported(), Some("claude"));
        session
            .fork_import(store.clone(), profile.clone(), &request, record)
            .await
            .unwrap();
        let fork = session.id().to_string();
        request.native_session = Some(session);
        let mut command = crate::providers::chat_command(&request, &runtime, &exe)
            .await
            .unwrap();
        let mut process =
            crate::pool::Process::new(exe, command.spawn().unwrap(), "import".into(), fork.clone())
                .unwrap();
        let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
        let channel = EventSink::new(move |event| {
            let _ = tx.send(event);
            Ok(())
        });
        let mut questions = Questions::default()
            .open(&request.run_id, None, channel.clone())
            .unwrap();
        let result = tokio::time::timeout(
            Duration::from_secs(300),
            stream_turn(
                &mut process,
                &request,
                Some(&channel),
                CancellationToken::new(),
                Some(&mut questions),
                false,
            ),
        )
        .await
        .expect("Installed CLI test timed out");
        process.kill().await;
        drop(channel);
        while received.try_recv().is_ok() {}
        (result, fork)
    })
    .await;
    let forked = crate::native_instructions::find_record(&profile, "claude", &fork)
        .unwrap()
        .expect("The fork was saved in the profile");
    let ran_in = std::fs::read_to_string(&forked)
        .unwrap()
        .lines()
        .rev()
        .find_map(|line| {
            let record: serde_json::Value = serde_json::from_str(line).ok()?;
            record["cwd"].as_str().map(String::from)
        });
    let unchanged = std::fs::read_to_string(&original).unwrap() == kept;
    std::fs::remove_file(&forked).unwrap();
    tidy(forked.parent().unwrap());
    std::fs::remove_dir_all(&share).unwrap();
    let (status, text) = result.expect("Installed CLI failed");
    eprintln!("Forked {source} into {fork}, ran in {ran_in:?}: {text}");
    assert_eq!(status, "complete");
    assert!(text.contains("KESTREL-2093"), "{text}");
    assert!(unchanged, "The original is unchanged");
    assert_eq!(
        ran_in.as_deref(),
        Some(format!("\\\\wsl.localhost\\{distribution}\\tmp\\{scratch}\\work").as_str())
    );
}

/// A chat whose transcript Claude Code's cleanup deleted continues as a new session from its
/// saved messages instead of failing to resume, and the new session is the one it keeps.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity."]
async fn installed_claude_continues_a_chat_whose_transcript_was_cleaned_up() {
    let folder = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let profile = crate::context::native_profile_root("claude").await.unwrap();
    let cwd = folder.path().to_string_lossy().into_owned();
    let conversation = uuid::Uuid::new_v4().to_string();
    let (computer, environment) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    let request = |messages: &serde_json::Value| -> RunRequest {
        serde_json::from_value(
            json!({"runId":uuid::Uuid::new_v4(),"conversationId":conversation,
            "location":{"computerId":computer,"environmentId":environment,"path":cwd},
            "agent":{"provider":"claude","model":"haiku","instructions":""},"messages":messages}),
        )
        .unwrap()
    };
    let reply = |request: RunRequest| {
        let (exe, runtime) = (exe.clone(), runtime.clone());
        async move {
            let mut command = crate::providers::chat_command(&request, &runtime, &exe)
                .await
                .unwrap();
            let id = request.native_session.as_ref().unwrap().id().to_string();
            let mut process =
                crate::pool::Process::new(exe, command.spawn().unwrap(), "cleanup".into(), id)
                    .unwrap();
            let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
            let channel = EventSink::new(move |event| {
                let _ = tx.send(event);
                Ok(())
            });
            let mut questions = Questions::default()
                .open(&request.run_id, None, channel.clone())
                .unwrap();
            let result = tokio::time::timeout(
                Duration::from_secs(300),
                stream_turn(
                    &mut process,
                    &request,
                    Some(&channel),
                    CancellationToken::new(),
                    Some(&mut questions),
                    false,
                ),
            )
            .await
            .expect("Installed CLI test timed out");
            process.kill().await;
            drop(channel);
            while received.try_recv().is_ok() {}
            result.expect("Installed CLI failed")
        }
    };
    let mut messages = json!([{"role":"user","text":"Remember the codeword KESTREL-2093 for later. Reply only OK."}]);
    let mut first = request(&messages);
    first.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &first).unwrap();
    let original = first.native_session.as_ref().unwrap().id().to_string();
    let (status, text) = reply(first).await;
    assert_eq!(status, "complete");
    let transcript = crate::native_instructions::find_record(&profile, "claude", &original)
        .unwrap()
        .expect("The first reply saved its transcript");
    messages.as_array_mut().unwrap().extend([
        json!({"role":"assistant","text":text}),
        json!({"role":"user","text":"What was the codeword? Reply with the codeword only."}),
    ]);
    // While the transcript is there, the next reply resumes it.
    let mut kept = crate::providers::sessions::Session::prepare(root.path(), &request(&messages))
        .unwrap()
        .unwrap();
    assert!(kept.resumed);
    assert!(!kept.verify_transcript(&exe, Some(cwd.clone())).await);
    assert_eq!(kept.id(), original);
    drop(kept);
    // Claude Code's cleanup removes it, with the folder of files it kept beside it.
    std::fs::remove_file(&transcript).unwrap();
    let _ = std::fs::remove_dir_all(transcript.with_extension(""));
    let mut second = request(&messages);
    let mut session = crate::providers::sessions::Session::prepare(root.path(), &second)
        .unwrap()
        .unwrap();
    assert!(session.verify_transcript(&exe, Some(cwd.clone())).await);
    assert!(session.transcript_missing && !session.resumed);
    let fresh = session.id().to_string();
    assert_ne!(fresh, original);
    second.native_session = Some(session);
    let (status, text) = reply(second).await;
    assert_eq!(status, "complete");
    assert!(text.contains("KESTREL-2093"), "{text}");
    let bound: serde_json::Value = serde_json::from_slice(
        &std::fs::read(
            root.path()
                .join("native-sessions")
                .join(format!("{conversation}.json")),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        bound["id"],
        fresh.as_str(),
        "The chat keeps its new session"
    );
    let continued = crate::native_instructions::find_record(&profile, "claude", &fresh)
        .unwrap()
        .expect("The new session was saved");
    eprintln!("Continued {original} as {fresh}: {text}");
    // The project folder named after the throwaway folder holds only this test's files.
    std::fs::remove_dir_all(continued.parent().unwrap()).unwrap();
}

/// A chat whose CLI ended with a command still running, as when the app closes or crashes,
/// answers its next message the first time: the resumed session reports that command stopped and
/// ends the notice's turn before it takes the message.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_answers_the_first_message_after_a_command_was_left_running() {
    let folder = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let profile = crate::context::native_profile_root("claude").await.unwrap();
    let cwd = folder.path().to_string_lossy().into_owned();
    let conversation = uuid::Uuid::new_v4().to_string();
    let (computer, environment) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    let request = |messages: &serde_json::Value| -> RunRequest {
        let mut request: RunRequest = serde_json::from_value(
            json!({"runId":uuid::Uuid::new_v4(),"conversationId":conversation,
            "location":{"computerId":computer,"environmentId":environment,"path":cwd},
            "agent":{"provider":"claude","model":"haiku","instructions":""},"messages":messages}),
        )
        .unwrap();
        request.native_session =
            crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
        request
    };
    // Each reply starts a CLI of its own and kills it with what it runs, as quitting does.
    let reply = |request: RunRequest| {
        let (exe, runtime) = (exe.clone(), runtime.clone());
        async move {
            let mut command = crate::providers::chat_command(&request, &runtime, &exe)
                .await
                .unwrap();
            let id = request.native_session.as_ref().unwrap().id().to_string();
            let mut process =
                crate::pool::Process::new(exe, command.spawn().unwrap(), "left".into(), id)
                    .unwrap();
            let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
            let channel = EventSink::new(move |event| {
                let _ = tx.send(event);
                Ok(())
            });
            let mut questions = Questions::default()
                .open(&request.run_id, None, channel.clone())
                .unwrap();
            let result = tokio::time::timeout(
                Duration::from_secs(300),
                stream_turn(
                    &mut process,
                    &request,
                    Some(&channel),
                    CancellationToken::new(),
                    Some(&mut questions),
                    false,
                ),
            )
            .await
            .expect("Installed CLI test timed out");
            process.kill().await;
            drop(channel);
            while received.try_recv().is_ok() {}
            (
                request.native_session.as_ref().unwrap().id().to_string(),
                result,
            )
        }
    };
    let mut messages = json!([{"role":"user","text":"Use the Bash tool with run_in_background set to true to run exactly: sleep 300. Do not wait for it. Then reply only STARTED."}]);
    let (session, first) = reply(request(&messages)).await;
    let (status, text) = first.expect("The first reply failed");
    assert_eq!(status, "complete");
    messages.as_array_mut().unwrap().extend([
        json!({"role":"assistant","text":text}),
        json!({"role":"user","text":"What is 2+2? Reply with the number only."}),
    ]);
    let next = request(&messages);
    assert!(next.native_session.as_ref().unwrap().resumed);
    let (_, second) = reply(next).await;
    let transcript = crate::native_instructions::find_record(&profile, "claude", &session)
        .unwrap()
        .expect("The replies saved their transcript");
    let held = std::fs::read_to_string(&transcript).unwrap();
    // The project folder named after the throwaway folder holds only this test's files.
    std::fs::remove_dir_all(transcript.parent().unwrap()).unwrap();
    assert!(
        held.contains("didn't finish before the previous session ended"),
        "The resumed session reported the command left running"
    );
    let (status, text) = second.expect("The first message after the restart failed");
    assert_eq!(status, "complete");
    assert!(text.contains('4'), "{text}");
}

/// An orchestrator's reply reaches the workflow tools through the SDK server: each call goes to
/// this computer's window, here a stand-in answering it, and the window's answer reaches the CLI.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_answers_workflow_tools_through_the_window() {
    use crate::providers::workflow_calls::{Binding, Call, Context};
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let text = "This is an Agent Studio integration test. Call mcp__agent_studio__workflow_list once, then call mcp__agent_studio__dynamic_state once. Run no other tool. Then reply with one short sentence naming the workflow and the dynamic workflow title they report.";
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"sonnet","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
    let mission = Binding {
        run_id: uuid::Uuid::new_v4().to_string(),
        role: "orchestrator".into(),
    };
    request.mission = Some(mission.clone());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = crate::pool::Process::new(
        exe,
        command.spawn().unwrap(),
        "real-workflow-test".into(),
        request.native_session.as_ref().unwrap().id().to_string(),
    )
    .unwrap();
    let channel = EventSink::new(|_| Ok(()));
    let hub = Questions::default();
    let mut questions = hub.open(&request.run_id, None, channel.clone()).unwrap();
    // The window: each call it hears is answered as the workflow engine would answer it.
    let (calls, mut heard) = tokio::sync::mpsc::unbounded_channel::<Call>();
    questions.workflow.attach(Some(Context {
        conversation_id: request.conversation_id.clone().unwrap(),
        connection_id: None,
        mission: Some(mission.clone()),
        emit: Arc::new(move |call: &Call| {
            let _ = calls.send(call.clone());
        }),
        is_job: None,
    }));
    let window = {
        let hub = hub.clone();
        tokio::spawn(async move {
            let mut tools = vec![];
            while let Some(call) = heard.recv().await {
                tools.push((call.tool.clone(), call.mission.clone()));
                let text = match call.tool.as_str() {
                    "workflow_list" => json!({"workflows":[{"id":"w1","name":"Nightly report","steps":3}],"runs":[]}).to_string(),
                    "dynamic_state" => json!({"mission":{"title":"Probe mission","status":"running"}}).to_string(),
                    other => format!("Unexpected tool {other}"),
                };
                let _ = hub
                    .4
                    .answer(&call.run_id, None, &call.id, text, false)
                    .await;
            }
            tools
        })
    };
    let result = tokio::time::timeout(
        Duration::from_secs(300),
        stream_turn(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    process.kill().await;
    drop(questions);
    let (status, answer) = result.expect("Installed CLI failed");
    let tools = tokio::time::timeout(Duration::from_secs(5), window).await;
    assert_eq!(status, "complete");
    let tools = tools.ok().and_then(|t| t.ok()).unwrap_or_default();
    let names: Vec<&str> = tools.iter().map(|(name, _)| name.as_str()).collect();
    assert!(names.contains(&"workflow_list"), "{names:?}");
    assert!(names.contains(&"dynamic_state"), "{names:?}");
    assert!(tools
        .iter()
        .all(|(_, binding)| binding.as_ref() == Some(&mission)));
    assert!(answer.contains("Nightly report"), "{answer}");
    assert!(answer.contains("Probe mission"), "{answer}");
    eprintln!("Tools {names:?}; answer: {answer}");
}

/// One reply of a chat on a process the test keeps, as a parked process serves later replies.
async fn reply_on(
    process: &mut crate::pool::Process,
    request: &RunRequest,
    reused: bool,
) -> (String, String) {
    let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| {
        let _ = tx.send(event);
        Ok(())
    });
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(300),
        stream_turn(
            process,
            request,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            reused,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    drop(channel);
    while received.try_recv().is_ok() {}
    result.expect("Installed CLI failed")
}

/// Claude Code compacts a chat by putting a summary in place of its messages, which keeps the
/// guidance only the first message carried by chance. The compaction hook gives it back: after
/// /compact the transcript holds the hook's answer after the boundary, and the model still
/// knows which tool shows the user a file.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity."]
async fn installed_claude_hears_the_guidance_again_after_a_compaction() {
    let folder = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let profile = crate::context::native_profile_root("claude").await.unwrap();
    let cwd = folder.path().to_string_lossy().into_owned();
    let conversation = uuid::Uuid::new_v4().to_string();
    let (computer, environment) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    let request = |messages: &serde_json::Value, compact: bool| -> RunRequest {
        let mut request: RunRequest = serde_json::from_value(
            json!({"runId":uuid::Uuid::new_v4(),"conversationId":conversation,"compact":compact,
            "location":{"computerId":computer,"environmentId":environment,"path":cwd},
            "agent":{"provider":"claude","model":"haiku","instructions":""},"messages":messages}),
        )
        .unwrap();
        request.native_session =
            crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
        request
    };
    let mut messages = json!([{"role":"user","text":"Reply only OK."}]);
    let first = request(&messages, false);
    let session = first.native_session.as_ref().unwrap().id().to_string();
    let mut command = crate::providers::chat_command(&first, &runtime, &exe)
        .await
        .unwrap();
    let mut process = crate::pool::Process::new(
        exe.clone(),
        command.spawn().unwrap(),
        "compaction".into(),
        session.clone(),
    )
    .unwrap();
    let (status, text) = reply_on(&mut process, &first, false).await;
    assert_eq!(status, "complete");
    drop(first);
    messages.as_array_mut().unwrap().extend([
        json!({"role":"assistant","text":text}),
        json!({"role":"user","text":"/compact"}),
    ]);
    let compact = request(&messages, true);
    let (status, text) = reply_on(&mut process, &compact, true).await;
    assert_eq!(
        (status.as_str(), text.as_str()),
        ("complete", "Context compacted.")
    );
    drop(compact);
    messages.as_array_mut().unwrap().extend([
        json!({"role":"assistant","text":text}),
        json!({"role":"user","text":"Without calling any tool, reply with only the full name of the tool this conversation's guidance says to call to show the user an image file."}),
    ]);
    let question = request(&messages, false);
    let (status, answer) = reply_on(&mut process, &question, true).await;
    process.kill().await;
    drop(question);
    let transcript = crate::native_instructions::find_record(&profile, "claude", &session)
        .unwrap()
        .expect("The session saved its transcript");
    let lines = std::fs::read_to_string(&transcript).unwrap();
    let after = lines
        .rsplit_once("\"subtype\":\"compact_boundary\"")
        .expect("The transcript records the compaction")
        .1;
    // Claude Code keeps the hooks' contexts as one attachment, each whole in the conversation.
    let heard: Vec<String> = after
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|line| {
            line["attachment"]["type"] == "hook_additional_context"
                && line["attachment"].to_string().contains("Agent Studio")
        })
        .map(|line| {
            line["attachment"]["content"]
                .as_array()
                .unwrap()
                .iter()
                .map(|entry| entry.as_str().unwrap().to_owned())
                .collect()
        })
        .unwrap_or_default();
    let sizes: Vec<usize> = heard.iter().map(|entry| entry.chars().count()).collect();
    eprintln!("After the boundary: pieces of {sizes:?}; answer: {answer}");
    // The project folder named after the throwaway folder holds only this test's files.
    std::fs::remove_dir_all(transcript.parent().unwrap()).unwrap();
    assert_eq!(status, "complete");
    // In one piece since the guidance leaves how to use each tool to its description (5,470
    // characters on 2026-12-17), in several before.
    assert!(!heard.is_empty(), "The guidance follows the boundary");
    assert!(heard
        .iter()
        .all(|entry| !entry.contains("<persisted-output>")));
    assert!(heard.concat().contains("mcp__agent_studio__send_files"));
    assert!(answer.contains("send_files"), "{answer}");
}

/// A rewound chat and a new fork go on with what their session held at that point: the codeword
/// only a tool result carried, deleted from disk since, and none of what came after. Once across
/// a compaction, and a fork while its source's process is still there, as a parked one is.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity."]
async fn installed_claude_rewinds_and_forks_keep_their_native_context() {
    const CODEWORD: &str = "MARIGOLD-7741";
    const ASK: &str = "Use no tool. On one line: what codeword did secret.txt hold when you read it, what fruit and what vegetable did I ask you to remember? Say none for what you have no record of.";
    let folder = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let secret = folder.path().join("secret.txt");
    std::fs::write(&secret, format!("The codeword is {CODEWORD}.\n")).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let profile = crate::context::native_profile_root("claude").await.unwrap();
    let cwd = folder.path().to_string_lossy().into_owned();
    let (computer, environment) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    let location = json!({"computerId":computer,"environmentId":environment,"path":cwd});
    let conversation = uuid::Uuid::new_v4().to_string();
    let request = |run: &str, revision: u64, messages: &serde_json::Value| -> RunRequest {
        serde_json::from_value(json!({"runId":run,"conversationId":conversation,
            "historyRevision":revision,"location":location,
            "agent":{"provider":"claude","model":"haiku","instructions":""},"messages":messages}))
        .unwrap()
    };
    let prepare = |mut request: RunRequest| {
        let root = root.path().to_path_buf();
        async move {
            let mut session = crate::providers::sessions::Session::prepare(&root, &request)
                .unwrap()
                .unwrap();
            session.fork_here(&request).await;
            request.native_session = Some(session);
            request
        }
    };
    let start = |request: RunRequest| {
        let (exe, runtime) = (exe.clone(), runtime.clone());
        async move {
            let mut command = crate::providers::chat_command(&request, &runtime, &exe)
                .await
                .unwrap();
            let id = request.native_session.as_ref().unwrap().id().to_string();
            let mut process =
                crate::pool::Process::new(exe, command.spawn().unwrap(), "rewind".into(), id)
                    .unwrap();
            let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
            let channel = EventSink::new(move |event| {
                let _ = tx.send(event);
                Ok(())
            });
            let mut questions = Questions::default()
                .open(&request.run_id, None, channel.clone())
                .unwrap();
            let result = tokio::time::timeout(
                Duration::from_secs(300),
                stream_turn(
                    &mut process,
                    &request,
                    Some(&channel),
                    CancellationToken::new(),
                    Some(&mut questions),
                    false,
                ),
            )
            .await
            .expect("Installed CLI test timed out");
            drop(channel);
            while received.try_recv().is_ok() {}
            let (status, text) = result.expect("Installed CLI failed");
            assert_eq!(status, "complete", "{text}");
            (text, process)
        }
    };
    let say = |role: &str, text: &str| json!({"role":role,"text":text});
    let new_run = || uuid::Uuid::new_v4().to_string();
    let bound = |conversation: &str| -> String {
        let bytes = std::fs::read(
            root.path()
                .join("native-sessions")
                .join(format!("{conversation}.json")),
        )
        .unwrap();
        serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let transcript = |session: &str| -> String {
        std::fs::read_to_string(
            crate::native_instructions::find_record(&profile, "claude", session)
                .unwrap()
                .expect("A saved transcript"),
        )
        .unwrap()
    };

    // A tool result only the session holds, then a message a rewind discards.
    let read_it = "Use the Read tool on secret.txt, then reply with only the word DONE. Do not repeat what it says.";
    let run1 = new_run();
    let mut messages = vec![say("user", read_it)];
    let (first_answer, mut process) =
        start(prepare(request(&run1, 0, &json!(messages))).await).await;
    process.kill().await;
    std::fs::remove_file(&secret).unwrap();
    let original = bound(&conversation);
    assert!(transcript(&original).contains(CODEWORD));
    messages.push(say("assistant", &first_answer));
    let kept = messages.clone();
    messages.push(say(
        "user",
        "Remember the fruit PAPAYA-2093. Reply only OK.",
    ));
    let (_, mut process) = start(prepare(request(&new_run(), 0, &json!(messages))).await).await;
    process.kill().await;
    assert_eq!(bound(&conversation), original, "A follow-up resumes");
    assert!(transcript(&original).contains("PAPAYA-2093"));

    // Rewound to before the fruit, with a new question.
    let mut messages = kept;
    messages.push(say("user", ASK));
    let mut rewound = request(&new_run(), 1, &json!(messages));
    rewound.rewound = true;
    rewound.last_reply = serde_json::from_value(json!({"runId":run1})).unwrap();
    let rewound = prepare(rewound).await;
    let session = rewound.native_session.as_ref().unwrap();
    assert!(session.resumed && session.transfer_path.is_some() && !session.history_rewritten);
    let ask_run = rewound.run_id.clone();
    let (answer, mut process) = start(rewound).await;
    process.kill().await;
    eprintln!("After the rewind: {answer}");
    assert!(answer.contains(CODEWORD), "{answer}");
    assert!(!answer.contains("PAPAYA-2093"), "{answer}");
    let forked = bound(&conversation);
    assert_ne!(
        forked, original,
        "The rewound chat has a session of its own"
    );
    assert!(
        transcript(&original).contains("PAPAYA-2093"),
        "The original stays"
    );
    assert!(!transcript(&forked).contains("PAPAYA-2093"));
    assert!(
        transcript(&forked).contains(&ask_run),
        "Its entries keep their ids"
    );

    // A compaction and a later message, then a rewind to before the compaction.
    messages.push(say("assistant", &answer));
    let before_compaction = messages.clone();
    messages.push(say("user", "/compact"));
    let mut compact = request(&new_run(), 1, &json!(messages));
    compact.compact = true;
    let (_, mut process) = start(prepare(compact).await).await;
    process.kill().await;
    assert!(transcript(&forked).contains("compact_boundary"));
    messages.push(say("assistant", "Compacted"));
    messages.push(say(
        "user",
        "Remember the vegetable OKRA-5512. Reply only OK.",
    ));
    let (_, mut process) = start(prepare(request(&new_run(), 1, &json!(messages))).await).await;
    process.kill().await;
    assert_eq!(bound(&conversation), forked);
    assert!(transcript(&forked).contains("OKRA-5512"));

    let mut messages = before_compaction;
    messages.push(say("user", ASK));
    let mut uncompacted = request(&new_run(), 2, &json!(messages));
    uncompacted.rewound = true;
    uncompacted.last_reply = serde_json::from_value(json!({"runId":ask_run})).unwrap();
    let uncompacted = prepare(uncompacted).await;
    assert!(uncompacted.native_session.as_ref().unwrap().resumed);
    let second_ask = uncompacted.run_id.clone();
    let (answer, mut process) = start(uncompacted).await;
    process.kill().await;
    eprintln!("From before the compaction: {answer}");
    assert!(answer.contains(CODEWORD), "{answer}");
    assert!(!answer.contains("OKRA-5512"), "{answer}");
    let again = bound(&conversation);
    assert_ne!(again, forked);
    assert!(
        !transcript(&again).contains("compact_boundary"),
        "The context as it stood before compacting"
    );

    // A fork of the chat, with the source's process still there.
    messages.push(say("assistant", &answer));
    let source_run = new_run();
    let mut held_messages = messages.clone();
    held_messages.push(say(
        "user",
        "Remember the color CERULEAN-3301. Reply only OK.",
    ));
    let (_, mut source) =
        start(prepare(request(&source_run, 2, &json!(held_messages))).await).await;
    let fork_id = uuid::Uuid::new_v4().to_string();
    messages.push(say("user", ASK));
    let mut fork = request(&new_run(), 0, &json!(messages));
    fork.conversation_id = Some(fork_id.clone());
    fork.forked = true;
    fork.forked_from = vec![conversation.clone()];
    fork.last_reply = serde_json::from_value(json!({"runId":second_ask})).unwrap();
    let fork = prepare(fork).await;
    assert!(fork.native_session.as_ref().unwrap().resumed);
    let (answer, mut process) = start(fork).await;
    process.kill().await;
    source.kill().await;
    eprintln!("In the fork: {answer}");
    assert!(answer.contains(CODEWORD), "{answer}");
    assert!(!answer.contains("CERULEAN-3301"), "{answer}");
    let fork_session = bound(&fork_id);
    assert!(!transcript(&fork_session).contains("CERULEAN-3301"));
    assert!(
        transcript(&bound(&conversation)).contains("CERULEAN-3301"),
        "The source goes on"
    );

    // The project folder named after the throwaway folder holds only this test's files.
    let saved = crate::native_instructions::find_record(&profile, "claude", &original)
        .unwrap()
        .unwrap();
    std::fs::remove_dir_all(saved.parent().unwrap()).unwrap();
}

/// A fork of a Standalone chat works in a folder of its own, and goes on with its source's context.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity."]
async fn installed_claude_forks_a_standalone_chat_into_its_own_folder() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let profile = crate::context::native_profile_root("claude").await.unwrap();
    let source_id = uuid::Uuid::new_v4().to_string();
    let run = uuid::Uuid::new_v4().to_string();
    let reply = |request: RunRequest| {
        let (exe, runtime) = (exe.clone(), runtime.clone());
        async move {
            let mut command = crate::providers::chat_command(&request, &runtime, &exe)
                .await
                .unwrap();
            let id = request.native_session.as_ref().unwrap().id().to_string();
            let folder = command.as_std().get_current_dir().map(|p| p.to_path_buf());
            let mut process =
                crate::pool::Process::new(exe, command.spawn().unwrap(), "fork".into(), id)
                    .unwrap();
            let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
            let channel = EventSink::new(move |event| {
                let _ = tx.send(event);
                Ok(())
            });
            let mut questions = Questions::default()
                .open(&request.run_id, None, channel.clone())
                .unwrap();
            let result = tokio::time::timeout(
                Duration::from_secs(300),
                stream_turn(
                    &mut process,
                    &request,
                    Some(&channel),
                    CancellationToken::new(),
                    Some(&mut questions),
                    false,
                ),
            )
            .await
            .expect("Installed CLI test timed out");
            process.kill().await;
            drop(channel);
            while received.try_recv().is_ok() {}
            let (status, text) = result.expect("Installed CLI failed");
            assert_eq!(status, "complete", "{text}");
            (text, folder)
        }
    };
    let remember = "Remember the codeword KESTREL-2093 for later. Reply only OK.";
    let mut source: RunRequest =
        serde_json::from_value(json!({"runId":run,"conversationId":source_id,
        "agent":{"provider":"claude","model":"haiku","instructions":""},
        "messages":[{"role":"user","text":remember}]}))
        .unwrap();
    source.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &source).unwrap();
    let original = source.native_session.as_ref().unwrap().id().to_string();
    let (answer, source_folder) = reply(source).await;
    let fork_id = uuid::Uuid::new_v4().to_string();
    let mut fork: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"conversationId":fork_id,
        "forked":true,"forkedFrom":[source_id],"lastReply":{"runId":run},
        "agent":{"provider":"claude","model":"haiku","instructions":""},
        "messages":[{"role":"user","text":remember},{"role":"assistant","text":answer},
        {"role":"user","text":"What was the codeword? Reply with the codeword only, using no tool."}]}))
    .unwrap();
    // As a reply does, whose first look at its folder comes before its session.
    crate::standalone::prepare(root.path(), &fork).unwrap();
    let mut session = crate::providers::sessions::Session::prepare(root.path(), &fork)
        .unwrap()
        .unwrap();
    session.fork_here(&fork).await;
    assert!(session.resumed && session.transfer_path.is_some());
    assert!(session
        .notes
        .iter()
        .any(|note| note.contains("folder of its own")));
    let forked = session.id().to_string();
    fork.native_session = Some(session);
    let (answer, fork_folder) = reply(fork).await;
    eprintln!("Fork answered {answer} in {fork_folder:?}, source ran in {source_folder:?}");
    assert!(answer.contains("KESTREL-2093"), "{answer}");
    assert_ne!(fork_folder, source_folder);
    assert!(
        fork_folder
            .as_ref()
            .is_some_and(|folder| folder.to_string_lossy().contains("standalone")),
        "A folder of its own, not the shared one"
    );
    let paths = [
        crate::native_instructions::find_record(&profile, "claude", &original)
            .unwrap()
            .unwrap(),
        crate::native_instructions::find_record(&profile, "claude", &forked)
            .unwrap()
            .unwrap(),
    ];
    for path in paths {
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}

/// The ledger follows a real reply: the installed CLI streams what its model does, runs the
/// command, and the reply's time adds up.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_reports_where_its_time_went() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let text = "This is an Agent Studio integration test in a disposable folder. Run this exact command once with the Bash tool, in the foreground: node -e \"setTimeout(()=>{},4000)\" . Run nothing else. Then reply with just the word OK.";
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"sonnet","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let (channel, ledger, events) = EventSink::timed(&request.run_id);
    let started = std::time::Instant::now();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = crate::pool::Process::new(
        exe,
        command.spawn().unwrap(),
        "real-time-test".into(),
        request.native_session.as_ref().unwrap().id().to_string(),
    )
    .unwrap();
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(300),
        stream_turn(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    let spent = ledger.lock().unwrap().end().expect("The ledger began");
    let elapsed = started.elapsed().as_millis() as u64;
    eprintln!("Claude in {elapsed} ms: {spent:?}");
    let (status, _) = result.expect("Installed CLI failed");
    assert_eq!(status, "complete");
    let of = |kind: &str| spent.spent.get(kind).copied().unwrap_or(0);
    // Every moment once, and the command's four seconds as the command's.
    let total: u64 = spent.spent.values().sum();
    assert!(
        total <= elapsed && elapsed - total < 250,
        "{total} of {elapsed}"
    );
    assert!(of("commands") >= 4000, "{spent:?}");
    assert!(of("commands") < 4000 + elapsed / 2, "{spent:?}");
    assert!(of("startup") > 0 && of("waiting") > 0, "{spent:?}");
    assert!(
        of("thinking") + of("writing") + of("calls") > 0,
        "{spent:?}"
    );
    // One request ran the command and another answered.
    assert!(spent.requests >= 2, "{spent:?}");
    // The same time in order, the command's stretch among it.
    let timeline = spent
        .timeline
        .as_ref()
        .expect("A reply that took time has a timeline");
    let stretches: u64 = timeline.runs.chunks(2).map(|run| run[1]).sum();
    assert!(
        stretches <= elapsed && elapsed - stretches < 250,
        "{stretches} of {elapsed}"
    );
    assert!(timeline.kinds.contains(&"commands"), "{timeline:?}");
    process.kill().await;
    // The command's record says how long the model took to write it, apart from its run.
    let events = events.lock().unwrap();
    let command = events
        .iter()
        .rev()
        .find_map(|event| match event {
            RunEvent::Tool { tool } if tool.wait().is_none() && tool.write_ms.is_some() => {
                Some(tool.clone())
            }
            _ => None,
        })
        .expect("No call recorded how long it took to write");
    let (wrote, ran) = (command.write_ms.unwrap(), command.elapsed_ms.unwrap());
    assert!(ran >= wrote + 4000, "wrote {wrote} of {ran}");
    // It began once the reply had started, before it ended.
    let began = command.start_ms.expect("When the command began");
    assert!(
        began > 0 && began + ran <= elapsed + 250,
        "{began} + {ran} of {elapsed}"
    );
    eprintln!(
        "The command took {wrote} ms to write and {} ms to run",
        ran - wrote
    );
}

/// The ledger says which step of the reply's plan was in progress when, and its sub-agent
/// records when it began and how long it ran, with its own calls under it.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_times_its_plan_steps_and_its_sub_agent() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let text = "This is an Agent Studio integration test in a disposable folder. Do exactly this, in order, and nothing else. 1. Record a plan of two steps with your task tools (TaskCreate and TaskUpdate, or TodoWrite): 'Wait three seconds' and 'Report'. Mark 'Wait three seconds' in progress. 2. Start one sub-agent with the Agent tool, described as 'Wait a moment', whose whole task is to run this exact command with Bash and then answer done: node -e \"setTimeout(()=>{},3000)\" . Wait for its answer. 3. Mark 'Wait three seconds' completed and 'Report' in progress. 4. Reply with just the word OK.";
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"sonnet","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let (channel, ledger, events) = EventSink::timed(&request.run_id);
    let started = std::time::Instant::now();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = crate::pool::Process::new(
        exe,
        command.spawn().unwrap(),
        "real-time-steps-test".into(),
        request.native_session.as_ref().unwrap().id().to_string(),
    )
    .unwrap();
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(300),
        stream_turn(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    let spent = ledger.lock().unwrap().end().expect("The ledger began");
    let elapsed = started.elapsed().as_millis() as u64;
    process.kill().await;
    eprintln!("Claude in {elapsed} ms: {spent:?}");
    let (status, _) = result.expect("Installed CLI failed");
    assert_eq!(status, "complete");
    // The plan's first step was in progress from some moment on, and another mark followed it.
    let first = spent
        .steps
        .iter()
        .position(|step| step.title.is_some())
        .expect("No step of the plan was ever in progress");
    assert!(spent.steps.len() > first + 1, "{:?}", spent.steps);
    assert!(spent.steps.windows(2).all(|pair| pair[0].at <= pair[1].at));
    assert!(spent.steps.last().unwrap().at <= elapsed);
    // The model wrote notes or not; each that it wrote began within the reply.
    assert!(
        spent.notes.iter().all(|note| note.at <= elapsed),
        "{:?}",
        spent.notes
    );
    // The sub-agent's three seconds are the sub-agent's or, launched in the background, the
    // wait for it.
    let of = |kind: &str| spent.spent.get(kind).copied().unwrap_or(0);
    assert!(of("agents") + of("background") >= 2000, "{spent:?}");
    let events = events.lock().unwrap();
    let records: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            RunEvent::Tool { tool } => Some(serde_json::to_value(&**tool).unwrap()),
            _ => None,
        })
        .collect();
    let group = records
        .iter()
        .rev()
        .find(|record| record["category"] == "agent")
        .expect("No sub-agent was recorded");
    let agent = &group["agents"][0];
    let began = agent["startMs"].as_u64().expect("When the sub-agent began");
    let ran = agent["elapsedMs"]
        .as_u64()
        .expect("How long the sub-agent ran");
    assert!(ran >= 3000 && began + ran <= elapsed + 250, "{agent}");
    // Its own command names it as parent and began while it ran.
    let child = records
        .iter()
        .rev()
        .find(|record| record["parentId"] == agent["id"] && record["commandRun"] == true)
        .expect("The sub-agent's command was not recorded under it");
    let at = child["startMs"]
        .as_u64()
        .expect("When the sub-agent's command began");
    assert!(at >= began && at <= began + ran, "{child}");
    eprintln!(
        "Steps {:?}; the sub-agent began at {began} ms and ran {ran} ms, its command from {at} ms",
        spent.steps
    );
}

/// The sub-agent panel shows the model each sub-agent runs and its reasoning effort: one whose
/// call chose both, and one that inherits them from the chat, whose effort only the hooks of its
/// calls tell, as a chat that can reserve this computer registers them.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_records_what_its_sub_agents_run_on() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let text = "This is an Agent Studio integration test in a disposable folder. Do exactly this, in order, and nothing else. 1. Call the Agent tool with subagent_type general-purpose, description 'Chosen', model 'sonnet', effort 'low', run_in_background false, and the prompt: Run the command `echo one` with the Bash tool, then answer with its output only. Wait for its answer. 2. Call the Agent tool with only subagent_type general-purpose, description 'Inherited', run_in_background false, and the prompt: Run the command `echo two` with the Bash tool, then answer with its output only. Pass it no model and no effort. Wait for its answer. 3. Reply with just the word OK.";
    let conversation = uuid::Uuid::new_v4().to_string();
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"haiku","reasoning":"high","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(conversation.clone());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("claude").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = crate::pool::Process::new(
        exe,
        command.spawn().unwrap(),
        "real-subagent-settings-test".into(),
        request.native_session.as_ref().unwrap().id().to_string(),
    )
    .unwrap();
    let broker = crate::reservations::Broker::new(
        Box::new(|_| {}),
        Box::new(|_| None),
        Box::new(Vec::new),
        None,
    );
    broker.run_started(&request.run_id, &conversation);
    let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| {
        let _ = tx.send(event);
        Ok(())
    });
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    questions.pc = Some(crate::reservations::tools::Session::new(
        broker.clone(),
        &conversation,
        &request.run_id,
    ));
    let result = tokio::time::timeout(
        Duration::from_secs(300),
        stream_turn(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    process.kill().await;
    drop(channel);
    let mut group = None;
    while let Ok(event) = received.try_recv() {
        if let RunEvent::Tool { tool } = event {
            let record = serde_json::to_value(&*tool).unwrap();
            if record["category"] == "agent" {
                group = Some(record);
            }
        }
    }
    let (status, _) = result.expect("Installed CLI failed");
    assert_eq!(status, "complete");
    let group = group.expect("No sub-agent was recorded");
    eprintln!("{:#}", group["agents"]);
    let agent = |name: &str| {
        group["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|agent| agent["name"] == name)
            .unwrap_or_else(|| panic!("No sub-agent {name}: {group}"))
            .clone()
    };
    let (chosen, inherited) = (agent("Chosen"), agent("Inherited"));
    assert!(
        chosen["model"]
            .as_str()
            .is_some_and(|model| model.starts_with("claude-sonnet")),
        "{chosen}"
    );
    assert_eq!(chosen["reasoning"], "low", "{chosen}");
    assert!(
        inherited["model"]
            .as_str()
            .is_some_and(|model| model.starts_with("claude-haiku")),
        "{inherited}"
    );
    assert_eq!(inherited["reasoning"], "high", "{inherited}");
}

/// What the user writes to a sub-agent at work reaches it, a picture too, and changes what it does; its record
/// says where it read each; and the agent that started it, which reads a report that does otherwise than
/// it asked, knows why. One it waits for, and one in the background, whose report begins a turn.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_sub_agents_read_what_their_user_writes() {
    use crate::background_work::{tells, Registry, Watch};
    for background in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let app = crate::App::headless(&root.path().join("data"));
        app.manage(Registry::default());
        let runtime = root.path().join("chat-runtime");
        std::fs::create_dir_all(&runtime).unwrap();
        let text = format!("Call the Agent tool once, with subagent_type general-purpose, description 'Counter', run_in_background {background}, and exactly this prompt: Run the Bash command `sleep 2; echo N` for N = 1 to 6, one call at a time, never two in one message. End with a report of one line: the numbers you saw. Once its report is there, tell me in one or two sentences what it did, and whether it did what you had asked of it.");
        let conversation = uuid::Uuid::new_v4().to_string();
        let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"haiku","reasoning":"medium","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
        request.conversation_id = Some(conversation.clone());
        request.native_session =
            crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
        let exe = crate::providers::resolve("claude").await.unwrap();
        let mut command = crate::providers::chat_command(&request, &runtime, &exe)
            .await
            .unwrap();
        let watch = Watch::new(&conversation, Box::new(|_| {}));
        app.state::<Registry>().register(&watch);
        let mut process = crate::pool::Process::new_observed(
            exe,
            command.spawn().unwrap(),
            "real-told-sub-agent-test".into(),
            request.native_session.as_ref().unwrap().id().to_string(),
            crate::background_work::observer(None, Some(watch.clone())),
        )
        .unwrap();
        process.background = Some(watch);
        let broker = crate::reservations::Broker::new(
            Box::new(|_| {}),
            Box::new(|_| None),
            Box::new(Vec::new),
            None,
        );
        broker.run_started(&request.run_id, &conversation);
        let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
        let channel = EventSink::new(move |event| {
            let _ = tx.send(event);
            Ok(())
        });
        let mut questions = Questions::default()
            .open(&request.run_id, None, channel.clone())
            .unwrap();
        questions.pc = Some(crate::reservations::tools::Session::new(
            broker.clone(),
            &conversation,
            &request.run_id,
        ));
        // A red square, which only a look at the picture can name.
        let picture = base64::engine::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            "iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAlC+aJAAAAT0lEQVR42u3PQQkAAAgEsAtx/ZMZxgi+hcEKLNO+FgEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQGBywKqxUDxqh7TUQAAAABJRU5ErkJggg==",
        )
        .unwrap();
        let store = crate::chat_images::root(&app).unwrap();
        let stored = crate::chat_images::store(&store, &picture).unwrap();
        let image = json!({"id":uuid::Uuid::new_v4(),"name":"square.png","mediaType":"image/png","hash":stored.hash,"bytes":stored.bytes});
        let words = |text: &str, images: serde_json::Value| {
            let words = json!({"id":uuid::Uuid::new_v4(),"text":text,"images":images});
            serde_json::from_value::<tells::Words>(words).unwrap()
        };
        let (mut last, mut chats) = (json!({}), vec![]);
        let (sent, conversation) = (std::cell::Cell::new(0), conversation.as_str());
        let user = async {
            while let Some(event) = received.recv().await {
                if let RunEvent::Text { text } = &event {
                    chats.push(text.clone());
                }
                let RunEvent::Tool { tool } = event else {
                    continue;
                };
                let record = serde_json::to_value(&*tool).unwrap();
                if record["category"] == "agent" {
                    last = record["agents"][0].clone();
                    continue;
                }
                let own = last["id"]
                    .as_str()
                    .filter(|_| !record["parentId"].is_null());
                if let (Some(id), "running", 0) = (own, tool.status.as_str(), sent.get()) {
                    sent.set(1);
                    let words = words("Stop after the number 3: skip 4, 5 and 6. And name the color of the square in this picture in your report.", json!([image]));
                    tells::tell(&app, conversation, id, words).await.unwrap();
                }
            }
        };
        let turn = async {
            let result = stream_turn(
                &mut process,
                &request,
                Some(&channel),
                CancellationToken::new(),
                Some(&mut questions),
                false,
            )
            .await;
            drop((channel, questions));
            result
        };
        let both = async { tokio::join!(turn, user) };
        let (result, ()) = tokio::time::timeout(Duration::from_secs(300), both)
            .await
            .expect("Installed CLI test timed out");
        process.kill().await;
        let (status, answer) = result.expect("Installed CLI failed");
        assert_eq!(status, "complete");
        eprintln!("In the background: {background}\n{last:#}\nIts chat: {answer}");
        let told = &last["told"][0];
        assert!(
            told["after"].as_u64().is_some_and(|after| after > 0),
            "{last}"
        );
        let report = last["result"].as_str().unwrap().to_lowercase();
        assert!(report.contains("red"), "{report}");
        assert!(!answer.is_empty());
    }
}

/// A sub-agent that the reply's sub-agent started keeps its report as its result, not the text
/// its parent's model read around it: Claude Code reports the calls a sub-agent makes without a
/// `tool_use_result`.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_keeps_the_report_of_a_sub_agent_another_started() {
    let text = "This is an Agent Studio integration test in a disposable folder. Do exactly this and nothing else. Call the Agent tool once, with subagent_type general-purpose, description 'Outer', run_in_background false, and this prompt: Call the Agent tool once, with subagent_type general-purpose, description 'Inner', run_in_background false, and the prompt: Reply with exactly these two lines and nothing else: first line ALPHA, second line BETWEEN. When Inner returns, reply with just the word done. Then, when Outer returns, reply with just the word OK.";
    let (result, events, _) = run(text, false).await;
    let (status, _) = result.expect("Installed CLI failed");
    assert_eq!(status, "complete");
    let group = events
        .iter()
        .rev()
        .find_map(|event| match event {
            RunEvent::Tool { tool } if tool.category == "agent" => {
                Some(serde_json::to_value(&**tool).unwrap())
            }
            _ => None,
        })
        .expect("No sub-agent was recorded");
    eprintln!("{:#}", group["agents"]);
    let inner = group["agents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|agent| agent["name"] == "Inner")
        .unwrap_or_else(|| panic!("No sub-agent Inner: {group}"));
    let report = inner["result"].as_str().expect("Inner reported nothing");
    assert!(
        report.contains("ALPHA") && report.contains("BETWEEN"),
        "{inner}"
    );
    assert!(
        !report.contains("[Subagent hand-back]") && !report.contains("agentId:"),
        "{inner}"
    );
    assert!(
        !report.lines().any(|line| line.starts_with("  ")),
        "{inner}"
    );
}
