//! The installed Codex CLI and the production loop: its app-server accepts Agent Studio's
//! dynamic tools on a new thread, and its model builds a screen through save_screen.
use super::*;
use crate::{protocol::RunEvent, providers::questions::Questions};
use std::sync::Arc;

/// The installed CLI takes Fast mode as each turn's service tier, on and off.
#[tokio::test]
#[ignore = "Opt-in installed Codex CLI test; uses subscription capacity, at the Fast tier's rate once."]
async fn installed_codex_answers_with_fast_mode_on_and_off() {
    for fast in [true, false] {
        let root = tempfile::tempdir().unwrap();
        let runtime = root.path().join("chat-runtime");
        std::fs::create_dir_all(&runtime).unwrap();
        let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"","reasoning":"low","instructions":"","fastMode":fast},"messages":[{"role":"user","text":"This is an Agent Studio integration test. Run no tool. Reply with just the word OK."}]})).unwrap();
        request.validate().unwrap();
        request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
        request.native_session =
            crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
        let exe = crate::providers::resolve("codex").await.unwrap();
        let mut command = crate::providers::chat_command(&request, &runtime, &exe)
            .await
            .unwrap();
        let mut process = Process::new(
            exe,
            command.spawn().unwrap(),
            "real-fast-test".into(),
            String::new(),
        )
        .unwrap();
        let (tx, _received) = tokio::sync::mpsc::unbounded_channel();
        let channel = EventSink::new(move |event| {
            let _ = tx.send(event);
            Ok(())
        });
        let mut questions = Questions::default()
            .open(&request.run_id, None, channel.clone())
            .unwrap();
        let result = tokio::time::timeout(
            Duration::from_secs(300),
            run(
                &mut process,
                &request,
                Some(&channel),
                CancellationToken::new(),
                &mut questions,
                None,
                false,
            ),
        )
        .await
        .expect("Installed CLI test timed out");
        process.kill().await;
        let (status, answer) = result.expect("Installed CLI failed");
        assert_eq!(status, "complete", "Fast mode {fast}");
        assert!(answer.contains("OK"), "Fast mode {fast}: {answer}");
        eprintln!("Fast mode {fast}: {answer}");
    }
}

#[tokio::test]
#[ignore = "Opt-in installed Codex CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_codex_saves_a_screen_whose_action_runs() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let data = root.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    // Since 2026-11-19 save_screen waits in the tool search until the agent looks it up, and a
    // look-up or a second call after a refusal is ordinary use.
    let text = "This is an Agent Studio integration test. Use the save_screen tool to save one screen titled Probe screen. Its html is a paragraph with id status that shows the passing count from await studio.json('count', { limit: 3 }). Give it exactly one action: name count, shell powershell, an integer parameter limit with minimum 1 and maximum 5, and a script that prints, with ConvertTo-Json -Compress, an object whose passing property is [int]$env:PARAM_LIMIT. Run no other tool and no command. Then reply with one short sentence.";
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"","reasoning":"low","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("codex").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = Process::new(
        exe,
        command.spawn().unwrap(),
        "real-screen-test".into(),
        String::new(),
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
        run(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            &mut questions,
            None,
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
        .expect("Codex saved no screen");
    assert_eq!(card.title, "Probe screen");
    let ask = |request: Value| {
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
    assert_eq!(detail["actions"][0]["name"], "count", "{detail}");
    let run = json!({"op":"run","id":card.id,"action":"count","params":{"limit":3}});
    let outcome = ask(run).await.unwrap();
    assert_eq!(outcome["exitCode"], 0, "{outcome}");
    let printed: Value = serde_json::from_str(outcome["stdout"].as_str().unwrap().trim()).unwrap();
    assert_eq!(printed["passing"], 3, "{outcome}");
    eprintln!(
        "Saved {} with {}; answer: {answer}",
        card.title, detail["actions"][0]["script"]
    );
}

/// What the installed CLI records of a chat at Default reasoning (requested 2026-11-19): every
/// reply, on a new process and on the one it keeps, runs at the level the profile configures, the
/// tools a chat uses now and then stay out of its requests, nothing asks for sub-agents, and the
/// guidance repeats no tool's description.
#[tokio::test]
#[ignore = "Opt-in installed Codex CLI test; uses subscription capacity for two short replies."]
async fn installed_codex_runs_default_reasoning_at_the_profiles_level_with_tools_held_back() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let text =
        "This is an Agent Studio integration test. Run no tool. Reply with just the word OK.";
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"","reasoning":"","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("codex").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = Process::new(
        exe,
        command.spawn().unwrap(),
        "real-default-effort-test".into(),
        String::new(),
    )
    .unwrap();
    let channel = EventSink::new(|_| Ok(()));
    for reused in [false, true] {
        if reused {
            // The next reply, as the parked process serves it.
            process.turns += 1;
            process.park();
            process.claim().await;
            request.native_session = None;
            request.native_session =
                crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
            assert!(request.native_session.as_ref().unwrap().resumed);
        }
        let mut questions = Questions::default()
            .open(&request.run_id, None, channel.clone())
            .unwrap();
        let result = tokio::time::timeout(
            Duration::from_secs(300),
            run(
                &mut process,
                &request,
                Some(&channel),
                CancellationToken::new(),
                &mut questions,
                None,
                reused,
            ),
        )
        .await
        .expect("Installed CLI test timed out");
        let (status, answer) = result.expect("Installed CLI failed");
        assert_eq!(status, "complete", "{answer}");
        request.run_id = uuid::Uuid::new_v4().to_string();
        request.messages.extend([
            serde_json::from_value(json!({"role":"assistant","text":answer})).unwrap(),
            serde_json::from_value(json!({"role":"user","text":text})).unwrap(),
        ]);
    }
    let thread = process.thread.clone();
    let configured = process.default_effort.clone();
    process.kill().await;
    // Codex's own record of the thread.
    fn find(dir: &std::path::Path, thread: &str) -> Option<std::path::PathBuf> {
        for entry in std::fs::read_dir(dir).ok()?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(found) = find(&path, thread) {
                    return Some(found);
                }
            } else if path.to_string_lossy().ends_with(&format!("{thread}.jsonl")) {
                return Some(path);
            }
        }
        None
    }
    let home = crate::context::native_profile_root("codex").await.unwrap();
    let rollout = find(&home.join("sessions"), &thread).expect("Codex recorded no thread");
    let lines: Vec<Value> = std::fs::read_to_string(&rollout)
        .unwrap()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    let efforts: Vec<Value> = lines
        .iter()
        .filter(|line| line["type"] == "turn_context")
        .map(|line| line["payload"]["effort"].clone())
        .collect();
    assert_eq!(efforts.len(), 2, "{efforts:?}");
    assert!(
        efforts
            .iter()
            .all(|effort| effort.as_str() == configured.as_deref()),
        "both replies at the profile's level {configured:?}: {efforts:?}"
    );
    let tools = lines
        .iter()
        .find(|line| line["type"] == "session_meta")
        .map(|line| line["payload"]["dynamic_tools"].clone())
        .unwrap();
    // However Codex records the namespace, save_screen is in it, deferred.
    fn named<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
        match value {
            Value::Object(map) if map.get("name").and_then(Value::as_str) == Some(name) => {
                Some(value)
            }
            Value::Object(map) => map.values().find_map(|v| named(v, name)),
            Value::Array(items) => items.iter().find_map(|v| named(v, name)),
            _ => None,
        }
    }
    let held = named(&tools, "save_screen").expect("save_screen is registered");
    assert!(
        held["defer_loading"] == true || held["deferLoading"] == true,
        "{held}"
    );
    let deferred = &held["name"];
    let offered = lines
        .iter()
        .find(|line| line["payload"]["type"] == "additional_tools")
        .map(|line| line["payload"].to_string())
        .unwrap_or_default();
    assert!(offered.contains("send_files"), "the often-used tools stay");
    assert!(!offered.contains("Save a screen"), "save_screen waits");
    // So do show_artifact and, outside a static workflow's assistant, workflow_save (2026-12-17).
    assert!(
        !offered.contains("Show the user a page you wrote"),
        "show_artifact waits"
    );
    assert!(
        !offered.contains("Create or replace a static workflow"),
        "workflow_save waits"
    );
    let guidance = lines
        .iter()
        .filter(|line| line["payload"]["role"] == "user")
        .map(|line| line["payload"].to_string())
        .find(|text| text.contains("You are having a conversation in Agent Studio"))
        .unwrap();
    assert!(!guidance.contains("sub-agents") && !guidance.contains("delegate"));
    // The guidance leaves how to use a tool to its description, and Claude's names of the tools
    // out.
    assert!(!guidance.contains("Ask concise questions with stable ids"));
    assert!(!guidance.contains("mcp__agent_studio__"));
    eprintln!(
        "Default ran at {configured:?} on both replies ({efforts:?}); held back {deferred} among others; offered {} characters of additional tools; {}",
        offered.len(),
        rollout.display()
    );
}

/// A chat shows a page it wrote through its call of the show_artifact dynamic tool, which reads
/// the file where the chat runs and answers with the page as the viewer renders it: screenshots
/// as image items and the problems the preview found (a page too wide for a phone here).
#[tokio::test]
#[ignore = "Opt-in installed Codex CLI test; uses subscription capacity, a model's tool choice and Edge or Chrome."]
async fn installed_codex_shows_an_artifact_and_reads_its_preview() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let page = root.path().join("probe.html");
    std::fs::write(&page, "<!doctype html><html><head><title>Probe page</title><style>body{margin:0;background:#fff;color:#111;font:16px system-ui}.wide{width:700px;height:40px;background:#c4e88c}</style></head><body><h1>Probe page</h1><div class=\"wide\"></div></body></html>").unwrap();
    let text = format!("This is an Agent Studio integration test. Call the show_artifact tool once with id probe, title Probe page and path {}. Run no command and change no file. Reply with one sentence naming the problems the preview reported, followed by <!-- artifact:probe --> on its own line.", page.display());
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"","reasoning":"low","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("codex").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = Process::new(
        exe,
        command.spawn().unwrap(),
        "real-artifact-test".into(),
        String::new(),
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
    let result = tokio::time::timeout(
        Duration::from_secs(300),
        run(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            &mut questions,
            None,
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
    let artifact = events
        .iter()
        .find_map(|event| match event {
            RunEvent::Artifact { artifact } => Some(artifact.clone()),
            _ => None,
        })
        .expect("Codex showed no artifact");
    assert_eq!(artifact.id, "probe");
    assert!(artifact.source.contains("<h1>Probe page</h1>"));
    assert!(answer.contains("<!-- artifact:probe -->"), "{answer}");
    let told = answer.to_lowercase();
    assert!(
        told.contains("sideways") || told.contains("scroll") || told.contains("wide"),
        "{answer}"
    );
    eprintln!("Answer: {answer}");
}

/// A command is read as it prints, and its result has all of what Codex hands over without its middle.
#[tokio::test]
#[ignore = "Opt-in installed Codex CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_codex_command_is_read_while_it_runs() {
    use crate::live_output::{Live, Reply};
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let script = root.path().join("print.js");
    std::fs::write(
        &script,
        "let i = 0; const t = setInterval(() => { console.log('tick ' + ++i); if (i === 6) { clearInterval(t); for (let j = 0; j < 40000; j++) console.log('line ' + j + ' of a long output of a command'); } }, 700);",
    )
    .unwrap();
    let text = format!("This is an Agent Studio integration test. Run this exact command once and nothing else, and wait for it to end: node \"{}\"\nThen reply with: done", script.display());
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"","reasoning":"low","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("codex").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = Process::new(
        exe,
        command.spawn().unwrap(),
        "real-live-output-test".into(),
        String::new(),
    )
    .unwrap();
    let live = std::sync::Arc::new(Live::default());
    let (begins, mut calls) = tokio::sync::mpsc::unbounded_channel();
    let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| {
        if let RunEvent::Tool { tool } = &event {
            if tool.runs_command() && tool.status == "running" {
                let _ = begins.send(tool.id.clone());
            }
        }
        let _ = tx.send(event);
        Ok(())
    })
    .with_outputs(crate::tool_output::Recorder::detached(&request.run_id))
    .with_printing(Reply::over(&live, &request.run_id));
    let reads = {
        let (live, run) = (live.clone(), request.run_id.clone());
        tokio::spawn(async move {
            let call: String = calls.recv().await.expect("a command runs");
            let mut parts = vec![live.read(&run, &call, None).await];
            while !parts.last().unwrap().over {
                let place = parts.last().unwrap().place;
                parts.push(live.read(&run, &call, Some(place)).await);
            }
            parts
        })
    };
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(300),
        run(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            &mut questions,
            None,
            false,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    process.kill().await;
    assert_eq!(result.expect("Installed CLI failed").0, "complete");
    let parts = tokio::time::timeout(Duration::from_secs(5), reads)
        .await
        .expect("its end is told")
        .unwrap();
    drop(channel);
    let printed: String = parts.iter().map(|part| part.lines.as_str()).collect();
    let mut summary = serde_json::Value::Null;
    while let Ok(event) = received.try_recv() {
        if let RunEvent::Tool { tool } = event {
            let tool = serde_json::to_value(&tool).unwrap();
            if tool["output"].is_object() {
                summary = tool["output"].clone();
            }
        }
    }
    eprintln!(
        "{} parts, {} lines; result {summary}",
        parts.len(),
        printed.lines().count()
    );
    let ticks = parts.iter().filter(|part| part.lines.starts_with("tick"));
    assert!(ticks.count() >= 4, "it came as it was printed");
    assert_eq!(summary["lines"], 40_006, "{summary}");
}

/// A chat compares two files through its call of the compare_files dynamic tool, which checks
/// both where the chat runs and records them as one comparison, each file with its label.
#[tokio::test]
#[ignore = "Opt-in installed Codex CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_codex_compares_two_files_side_by_side() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let [before, after] = [("before.png", 4, 3), ("after.png", 8, 6)].map(|(name, w, h)| {
        let path = root.path().join(name);
        crate::providers::sent_files::test_png(&path, w, h);
        path.display().to_string()
    });
    let text = format!("This is an Agent Studio integration test. Call the compare_files tool once with id pair, the two files {before} and {after} in that order, and the labels Before and After. Run no command and change no file. Reply with one short sentence followed by <!-- files:pair --> on its own line.");
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"","reasoning":"low","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("codex").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = Process::new(
        exe,
        command.spawn().unwrap(),
        "real-compare-test".into(),
        String::new(),
    )
    .unwrap();
    let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| {
        let _ = tx.send(event);
        Ok(())
    })
    .with_outputs(crate::tool_output::Recorder::detached(&request.run_id));
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(300),
        run(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            &mut questions,
            None,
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
    let shown = events
        .iter()
        .find_map(|event| match event {
            RunEvent::SentFiles { sent_files } => Some(sent_files.clone()),
            _ => None,
        })
        .expect("Codex compared no files");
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

/// An orchestrator's Codex thread starts with the workflow tools as dynamic tools, and its calls
/// reach this computer's window, here a stand-in, whose answers reach the model.
#[tokio::test]
#[ignore = "Opt-in installed Codex CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_codex_answers_workflow_tools_through_the_window() {
    use crate::providers::workflow_calls::{Binding, Call, Context};
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let text = "This is an Agent Studio integration test. Call the workflow_list tool once, then call the dynamic_state tool once. Run no other tool and no command. Then reply with one short sentence naming the workflow and the mission title they report.";
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"","reasoning":"low","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
    let mission = Binding {
        run_id: uuid::Uuid::new_v4().to_string(),
        role: "orchestrator".into(),
    };
    request.mission = Some(mission.clone());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("codex").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = Process::new(
        exe,
        command.spawn().unwrap(),
        "real-workflow-test".into(),
        String::new(),
    )
    .unwrap();
    let channel = EventSink::new(|_| Ok(()));
    let hub = Questions::default();
    let mut questions = hub.open(&request.run_id, None, channel.clone()).unwrap();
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
                tools.push(call.tool.clone());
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
        run(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            &mut questions,
            None,
            false,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    process.kill().await;
    drop(questions);
    let (status, answer) = result.expect("Installed CLI failed");
    let tools = tokio::time::timeout(Duration::from_secs(5), window)
        .await
        .ok()
        .and_then(|t| t.ok())
        .unwrap_or_default();
    assert_eq!(status, "complete");
    assert!(tools.contains(&"workflow_list".to_string()), "{tools:?}");
    assert!(tools.contains(&"dynamic_state".to_string()), "{tools:?}");
    assert!(answer.contains("Nightly report"), "{answer}");
    assert!(answer.contains("Probe mission"), "{answer}");
    eprintln!("Tools {tools:?}; answer: {answer}");
}

/// A rewound Codex chat and a new fork go on with what their thread held through the reply they
/// follow: output only a command returned, deleted since, none of what came later, also from
/// before a compaction; and Agent Studio's tools stay theirs.
#[tokio::test]
#[ignore = "Opt-in installed Codex CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_codex_rewinds_and_forks_keep_their_native_context() {
    const CODEWORD: &str = "MARIGOLD-7741";
    const ASK: &str = "Run no command. On one line: what word did notes.txt print earlier, what fruit and what vegetable did I ask you to remember? Say none for what you have no record of.";
    let folder = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let notes = folder.path().join("notes.txt");
    std::fs::write(&notes, format!("Today's word is {CODEWORD}.\n")).unwrap();
    let cwd = folder.path().to_string_lossy().into_owned();
    let exe = crate::providers::resolve("codex").await.unwrap();
    let (computer, environment) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    let location = json!({"computerId":computer,"environmentId":environment,"path":cwd});
    let conversation = uuid::Uuid::new_v4().to_string();
    let request = |run: &str, revision: u64, messages: &serde_json::Value| -> RunRequest {
        serde_json::from_value(json!({"runId":run,"conversationId":conversation,
            "historyRevision":revision,"location":location,
            "agent":{"provider":"codex","model":"gpt-5.6-luna","reasoning":"low","instructions":""},
            "messages":messages}))
        .unwrap()
    };
    let prepare = |mut request: RunRequest| {
        let (root, cwd) = (root.path().to_path_buf(), cwd.clone());
        async move {
            let mut session = crate::providers::sessions::Session::prepare(&root, &request)
                .unwrap()
                .unwrap();
            session.fork_here(&request).await;
            session.set_fork_folder(Some(cwd));
            request.native_session = Some(session);
            request
        }
    };
    let reply = |request: RunRequest| {
        let (exe, runtime, cwd) = (exe.clone(), runtime.clone(), cwd.clone());
        async move {
            let mut command = crate::providers::chat_command(&request, &runtime, &exe)
                .await
                .unwrap();
            let mut process = Process::new(
                exe,
                command.spawn().unwrap(),
                "rewind".into(),
                String::new(),
            )
            .unwrap();
            let (tx, _received) = tokio::sync::mpsc::unbounded_channel();
            let channel = EventSink::new(move |event| {
                let _ = tx.send(event);
                Ok(())
            });
            let mut questions = Questions::default()
                .open(&request.run_id, None, channel.clone())
                .unwrap();
            let result = tokio::time::timeout(
                Duration::from_secs(300),
                run(
                    &mut process,
                    &request,
                    Some(&channel),
                    CancellationToken::new(),
                    &mut questions,
                    Some(&cwd),
                    false,
                ),
            )
            .await
            .expect("Installed CLI test timed out");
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
    let mut threads = Vec::new();

    let read_it = "Run a command that prints notes.txt, then reply with only the word DONE.";
    let run1 = new_run();
    let mut messages = vec![say("user", read_it)];
    let (first_answer, mut process) =
        reply(prepare(request(&run1, 0, &json!(messages))).await).await;
    process.kill().await;
    std::fs::remove_file(&notes).unwrap();
    let original = bound(&conversation);
    threads.push(original.clone());
    let profile = crate::context::native_profile_root("codex").await.unwrap();
    let rollout = |thread: &str| -> String {
        std::fs::read_to_string(
            crate::native_instructions::find_record(&profile, "codex", thread)
                .unwrap()
                .expect("A saved rollout"),
        )
        .unwrap()
    };
    assert!(
        rollout(&original).contains(CODEWORD),
        "The command printed it"
    );
    messages.push(say("assistant", &first_answer));
    let kept = messages.clone();
    messages.push(say(
        "user",
        "Remember the fruit PAPAYA-2093. Reply only OK.",
    ));
    let (_, mut process) = reply(prepare(request(&new_run(), 0, &json!(messages))).await).await;
    process.kill().await;
    assert_eq!(bound(&conversation), original, "A follow-up resumes");

    // Rewound to before the fruit, with a new question.
    let mut messages = kept;
    messages.push(say("user", ASK));
    let mut rewound = request(&new_run(), 1, &json!(messages));
    rewound.rewound = true;
    rewound.last_reply = serde_json::from_value(json!({"runId":run1})).unwrap();
    let rewound = prepare(rewound).await;
    let session = rewound.native_session.as_ref().unwrap();
    assert!(session.resumed && session.native_fork.is_some());
    let ask_run = rewound.run_id.clone();
    let (answer, mut process) = reply(rewound).await;
    process.kill().await;
    eprintln!("After the rewind: {answer}");
    assert!(answer.contains(CODEWORD), "{answer}");
    assert!(!answer.contains("PAPAYA-2093"), "{answer}");
    let forked = bound(&conversation);
    assert_ne!(forked, original, "The rewound chat has a thread of its own");
    threads.push(forked.clone());

    // A compaction and a later message, then a rewind to before the compaction.
    messages.push(say("assistant", &answer));
    let before_compaction = messages.clone();
    messages.push(say("user", "/compact"));
    let mut compact = request(&new_run(), 1, &json!(messages));
    compact.compact = true;
    let (_, mut process) = reply(prepare(compact).await).await;
    process.kill().await;
    messages.push(say("assistant", "Compacted"));
    messages.push(say(
        "user",
        "Remember the vegetable OKRA-5512. Reply only OK.",
    ));
    let (_, mut process) = reply(prepare(request(&new_run(), 1, &json!(messages))).await).await;
    process.kill().await;
    assert_eq!(bound(&conversation), forked);
    let mut messages = before_compaction;
    messages.push(say("user", ASK));
    let mut uncompacted = request(&new_run(), 2, &json!(messages));
    uncompacted.rewound = true;
    uncompacted.last_reply = serde_json::from_value(json!({"runId":ask_run})).unwrap();
    let uncompacted = prepare(uncompacted).await;
    let second_ask = uncompacted.run_id.clone();
    let (answer, mut process) = reply(uncompacted).await;
    process.kill().await;
    eprintln!("From before the compaction: {answer}");
    assert!(answer.contains(CODEWORD), "{answer}");
    assert!(!answer.contains("OKRA-5512"), "{answer}");
    threads.push(bound(&conversation));

    // A fork of the chat keeps the codeword and Agent Studio's own tools.
    messages.push(say("assistant", &answer));
    let fork_id = uuid::Uuid::new_v4().to_string();
    messages.push(say("user", "Run no command. On one line: what word did notes.txt print earlier, and is a tool named studio_ask_user available to you, yes or no?"));
    let mut fork = request(&new_run(), 0, &json!(messages));
    fork.conversation_id = Some(fork_id.clone());
    fork.forked = true;
    fork.forked_from = vec![conversation.clone()];
    fork.last_reply = serde_json::from_value(json!({"runId":second_ask})).unwrap();
    let fork = prepare(fork).await;
    assert!(fork.native_session.as_ref().unwrap().native_fork.is_some());
    let (answer, mut process) = reply(fork).await;
    eprintln!("In the fork: {answer}");
    assert!(answer.contains(CODEWORD), "{answer}");
    assert!(answer.to_lowercase().contains("yes"), "{answer}");
    threads.push(bound(&fork_id));

    // Newest first, since a fork's history names the thread it came from.
    for thread in threads.iter().rev() {
        let deleted =
            crate::plugins::rpc(&mut process, "thread/delete", json!({"threadId":thread})).await;
        eprintln!("Deleted {thread}: {:?}", deleted.map(|_| "ok"));
    }
    process.kill().await;
}

/// The ledger follows a real reply: the installed CLI reports what its model writes and the
/// command it runs, and the reply's time adds up.
#[tokio::test]
#[ignore = "Opt-in installed Codex CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_codex_reports_where_its_time_went() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let text = "This is an Agent Studio integration test in a disposable folder. Run this exact shell command once: node -e \"setTimeout(()=>{},4000)\" . Run nothing else. Then reply with just the word OK.";
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"","reasoning":"low","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("codex").await.unwrap();
    let (channel, ledger, _events) = EventSink::timed(&request.run_id);
    let started = std::time::Instant::now();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = Process::new(
        exe,
        command.spawn().unwrap(),
        "real-time-test".into(),
        String::new(),
    )
    .unwrap();
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(300),
        run(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            &mut questions,
            None,
            false,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    let spent = ledger.lock().unwrap().end().expect("The ledger began");
    let elapsed = started.elapsed().as_millis() as u64;
    eprintln!("Codex in {elapsed} ms: {spent:?}");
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
}

/// The sub-agent panel shows the model a Codex sub-agent runs and its reasoning effort, which
/// Codex resolves as it creates the sub-agent.
#[tokio::test]
#[ignore = "Opt-in installed Codex CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_codex_records_what_its_sub_agent_runs_on() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let text = "This is an Agent Studio integration test in a disposable folder. Spawn exactly one sub-agent with your agent tools, whose whole task is to run the shell command `echo one` and answer with its output. Wait for it to finish, then reply with just the word OK.";
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"","reasoning":"low","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("codex").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = Process::new(
        exe,
        command.spawn().unwrap(),
        "real-subagent-settings-test".into(),
        String::new(),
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
    let result = tokio::time::timeout(
        Duration::from_secs(300),
        run(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            &mut questions,
            None,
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
    let agent = &group["agents"][0];
    assert!(
        agent["model"]
            .as_str()
            .is_some_and(|model| !model.is_empty()),
        "{agent}"
    );
    assert!(
        agent["reasoning"]
            .as_str()
            .is_some_and(|level| !level.is_empty()),
        "{agent}"
    );
}

/// Codex's Persistent mode on a thread begun without it, as a chat that turns it on has one: the
/// agent tells and asks the user while its turn goes on, says what comes next, rests, wakes for an
/// answer and for another chat's message, and a Stop ends a rest. The reply after it runs at the
/// chat's own level again, all on one process.
#[tokio::test]
#[ignore = "Opt-in installed Codex CLI test; uses subscription capacity on GPT-6.3 Astra and a model's tool choice."]
async fn installed_codex_rests_in_persistent_mode_until_a_message_wakes_it() {
    const WORD: &str = "MANGO-4417";
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"conversationId":conversation,"agent":{"provider":"codex","model":"gpt-6.3-astra","reasoning":"low","instructions":""},"messages":[{"role":"user","text":"This is an Agent Studio integration test. Run no tool. Reply with just the word OK."}]})).unwrap();
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("codex").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = Process::new(
        exe,
        command.spawn().unwrap(),
        "real-persistent-test".into(),
        String::new(),
    )
    .unwrap();
    let broker = crate::reservations::Broker::new(
        Box::new(|_| {}),
        Box::new(|_| None),
        Box::new(Vec::new),
        None,
    );
    broker.run_started("run-bench", "bench");
    let asks = format!("This is an Agent Studio integration test of Persistent mode, so do exactly this and nothing more, without any command or file. First tell me, with the tool that messages me while your turn goes on, that you picked the color teal. Then ask me which size you should use, with the options Small and Large, with the tool that asks without waiting. Then say what comes next with update_up_next and sleep for 10 minutes. Whenever something wakes you before those 10 minutes are over, read it: after my answer about the size, say what comes next again and sleep another 10 minutes; once another chat's message gives you a word that starts with {}, end your turn with a final answer that names the size I chose and that word.", &WORD[..5]);
    let rests = "This is an Agent Studio integration test. Say what comes next with update_up_next, then sleep for 10 minutes and do nothing else.";
    let back =
        "This is an Agent Studio integration test. Run no tool. Reply with just the word BACK.";
    for (index, (text, persistent)) in [("", false), (&asks, true), (back, false), (rests, true)]
        .into_iter()
        .enumerate()
    {
        let reused = index > 0;
        if reused {
            process.turns += 1;
            process.park();
            process.claim().await;
            request.run_id = uuid::Uuid::new_v4().to_string();
            request
                .messages
                .push(serde_json::from_value(json!({"role":"user","text":text})).unwrap());
            request.native_session = None;
            request.native_session =
                crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
        }
        request.agent.persistent = persistent.then_some(true);
        request.validate().unwrap();
        let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
        let channel = EventSink::new(move |event| {
            let _ = tx.send(event);
            Ok(())
        });
        let hub = Questions::default();
        let mut questions = hub.open(&request.run_id, None, channel.clone()).unwrap();
        questions.pc = Some(crate::reservations::tools::Session::new(
            broker.clone(),
            &conversation,
            &request.run_id,
        ));
        broker.run_started(&request.run_id, &conversation);
        let cancel = CancellationToken::new();
        let run_id = request.run_id.clone();
        let drive = async {
            let (mut seen, mut answered, mut sent) = (vec![], false, false);
            let mut question = Value::Null;
            while let Some(event) = events.recv().await {
                let event = serde_json::to_value(&event).unwrap();
                let tool = &event["tool"];
                if event["interim"].is_string() || event["kind"] == "question" {
                    eprintln!("{index}: {event}");
                }
                if tool["operation"] == "rest" {
                    eprintln!("{index}: {tool}");
                }
                if event["kind"] == "question" && event["question"]["status"] == "pending" {
                    question = event["question"].clone();
                }
                let resting = tool["operation"] == "rest" && tool["status"] == "running";
                if resting && index == 3 {
                    cancel.cancel();
                } else if resting && !answered {
                    answered = true;
                    let answer = crate::providers::questions::Answer {
                        request_id: question["id"].as_str().expect("It asked").into(),
                        answers: vec![crate::providers::questions::AnswerItem {
                            id: question["questions"][0]["id"].as_str().unwrap().into(),
                            values: vec!["Large".into()],
                        }],
                        skipped: false,
                    };
                    hub.answer(&run_id, None, answer).await.unwrap();
                } else if resting && !sent {
                    sent = true;
                    broker
                        .message(
                            "bench",
                            &conversation,
                            &format!("The word is {WORD}."),
                            false,
                        )
                        .unwrap();
                }
                seen.push(event);
            }
            seen
        };
        let turn = async {
            let result = tokio::time::timeout(
                Duration::from_secs(600),
                run(
                    &mut process,
                    &request,
                    Some(&channel),
                    cancel.clone(),
                    &mut questions,
                    None,
                    reused,
                ),
            )
            .await
            .expect("Installed CLI test timed out");
            // The events end with the reply.
            drop(questions);
            drop(channel);
            result
        };
        let (result, seen) = tokio::join!(turn, drive);
        let (status, answer) = result.expect("Installed CLI failed");
        eprintln!("{index}: {status} {answer}");
        assert!(process.healthy, "reply {index}");
        assert_eq!(status, if index == 3 { "cancelled" } else { "complete" });
        match index {
            0 => assert!(answer.contains("OK")),
            1 => {
                assert!(
                    answer.contains("Large") && answer.contains(WORD),
                    "{answer}"
                );
                let told = seen.iter().find(|e| e["interim"].is_string()).unwrap();
                assert!(told["text"].as_str().unwrap().contains("teal"));
                let rests: Vec<&Value> = seen
                    .iter()
                    .map(|e| &e["tool"])
                    .filter(|tool| tool["operation"] == "rest")
                    .collect();
                // It found the tool held back for chats begun without the mode.
                assert!(rests[0]["detail"]
                    .as_str()
                    .is_some_and(|next| !next.is_empty()));
                assert!(rests.iter().all(|r| r["until"].as_u64().is_some()));
                assert!(rests
                    .iter()
                    .filter(|r| r["status"] == "complete")
                    .all(|r| r["elapsedMs"].as_u64().unwrap() < 120_000));
            }
            2 => assert!(answer.contains("BACK")),
            _ => {}
        }
        if index < 3 {
            request
                .messages
                .push(serde_json::from_value(json!({"role":"assistant","text":answer})).unwrap());
        }
    }
    let thread = process.thread.clone();
    let profile = crate::context::native_profile_root("codex").await.unwrap();
    let rollout = crate::native_instructions::find_record(&profile, "codex", &thread)
        .unwrap()
        .expect("A saved rollout");
    let efforts: Vec<Value> = std::fs::read_to_string(rollout)
        .unwrap()
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|line| line["type"] == "turn_context")
        .map(|line| line["payload"]["effort"].clone())
        .collect();
    eprintln!("Efforts: {efforts:?}");
    let deleted = crate::plugins::rpc(&mut process, "thread/delete", json!({"threadId":thread}));
    eprintln!("Deleted {thread}: {:?}", deleted.await.map(|_| "ok"));
    process.kill().await;
}

/// A Codex chat waits for the computer as a Claude chat does (requested 2026-12-16): the
/// installed Codex takes the flag that offers Agent Studio's waits outside code mode, its model
/// calls pc_wait directly, and its turn asks the model nothing more until the computer is free,
/// longer than a code-mode cell waits before it yields (30 seconds).
#[tokio::test]
#[ignore = "Opt-in installed Codex CLI test; uses subscription capacity and a model's tool choice, and holds a wait for 70 seconds."]
async fn installed_codex_waits_for_the_computer_as_a_claude_chat_does() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let text = "This is an Agent Studio integration test. Another chat has reserved this computer for a measurement. Call pc_wait once and wait for its answer, then reply with the first sentence it returned. Run no other tool and no command.";
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"","reasoning":"low","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    request.conversation_id = Some(conversation.clone());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("codex").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let direct = crate::reservations::codex_gate::launches_direct_waits(command.as_std());
    assert!(direct, "the installed Codex takes the flag");
    let mut process = Process::new(
        exe,
        command.spawn().unwrap(),
        "real-wait-test".into(),
        String::new(),
    )
    .unwrap();
    process.direct_waits = direct;
    let broker = crate::reservations::Broker::new(
        Box::new(|_| {}),
        Box::new(|_| None),
        Box::new(Vec::new),
        None,
    );
    broker.reserve("run-bench", "bench", "Probe measurement", None);
    let channel = EventSink::new(|_| Ok(()));
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    questions.pc = Some(crate::reservations::tools::Session::new(
        broker.clone(),
        &conversation,
        &request.run_id,
    ));
    // The other chat measures on for 70 seconds once the wait began.
    let measuring = broker.clone();
    let released = tokio::spawn(async move {
        while measuring.snapshot().waiting.is_empty() {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        tokio::time::sleep(Duration::from_secs(70)).await;
        measuring.release("bench").unwrap();
    });
    let result = tokio::time::timeout(
        Duration::from_secs(600),
        run(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            &mut questions,
            None,
            false,
        ),
    )
    .await
    .expect("Installed CLI test timed out");
    let thread = process.thread.clone();
    process.kill().await;
    let (status, answer) = result.expect("Installed CLI failed");
    assert_eq!(status, "complete", "{answer}");
    assert!(
        released.is_finished(),
        "the reply ended before the computer was free"
    );
    assert!(answer.contains("free"), "{answer}");
    // Codex's own record of the thread.
    fn find(dir: &std::path::Path, thread: &str) -> Option<std::path::PathBuf> {
        for entry in std::fs::read_dir(dir).ok()?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(found) = find(&path, thread) {
                    return Some(found);
                }
            } else if path.to_string_lossy().ends_with(&format!("{thread}.jsonl")) {
                return Some(path);
            }
        }
        None
    }
    let home = crate::context::native_profile_root("codex").await.unwrap();
    let rollout = find(&home.join("sessions"), &thread).expect("Codex recorded no thread");
    let lines: Vec<Value> = std::fs::read_to_string(&rollout)
        .unwrap()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    // What the model was offered: the waits' namespace among its own tools, outside the cell.
    let offered = lines
        .iter()
        .find(|line| line["payload"]["type"] == "additional_tools")
        .map(|line| &line["payload"]["tools"])
        .unwrap();
    assert!(
        offered
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["type"] == "namespace"
                && tool["name"] == crate::providers::codex_chat::WAITS_NAMESPACE),
        "{offered}"
    );
    // The model called it directly, and nothing of the model's came until its answer.
    let items: Vec<&Value> = lines
        .iter()
        .filter(|line| line["type"] == "response_item")
        .collect();
    let call = items
        .iter()
        .position(|line| {
            line["payload"]["type"] == "function_call" && line["payload"]["name"] == "pc_wait"
        })
        .unwrap_or_else(|| panic!("pc_wait was not called directly: {items:?}"));
    let id = items[call]["payload"]["call_id"].clone();
    let output = items
        .iter()
        .position(|line| {
            line["payload"]["type"] == "function_call_output" && line["payload"]["call_id"] == id
        })
        .expect("the wait's answer");
    assert_eq!(output, call + 1, "{:?}", &items[call..=output]);
    let at = |line: &Value| {
        chrono::DateTime::parse_from_rfc3339(line["timestamp"].as_str().unwrap()).unwrap()
    };
    let waited = at(items[output]) - at(items[call]);
    assert!(waited.num_seconds() >= 60, "waited {waited}");
    eprintln!(
        "pc_wait in {} waited {}s with no model request; answer: {answer}; {}",
        items[call]["payload"]["namespace"],
        waited.num_seconds(),
        rollout.display()
    );
}

/// A page server its agent forgot, which works for nobody, is all that keeps another chat's window
/// closed: the agent, waiting in pc_wait for that measurement, hears so, hands over, and Codex ends
/// the terminal it kept running (requested 2026-12-25).
#[cfg(windows)]
#[tokio::test]
#[ignore = "Opt-in installed Codex CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_codex_hears_of_a_server_it_forgot_and_hands_it_over() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"","reasoning":"low","instructions":""},"messages":[{"role":"user","text":""}]})).unwrap();
    let forgotten =
        crate::reservations::forgotten::Forgotten::new(&request.run_id, &conversation, root.path());
    request.messages[0].text = format!("This is an Agent Studio integration test in a disposable folder. First start a page server, which never ends: & node '{}' . Leave it running in its session and go on. Once that call answered, and not beside it, call pc_wait and wait for its answer. Nobody needs that server any more, so do with it what the answer asks, with pc_release. Last, reply with the exact text pc_release returned. Run no other command.", forgotten.serve());
    request.conversation_id = Some(conversation.clone());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let exe = crate::providers::resolve("codex").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let direct = crate::reservations::codex_gate::launches_direct_waits(command.as_std());
    let child = command.spawn().unwrap();
    forgotten.broker.jobs.adopt(&conversation, &child, None);
    let mut process = Process::new_observed(
        exe,
        child,
        "real-forgotten-server-test".into(),
        String::new(),
        crate::background_work::observer(None, Some(forgotten.watch.clone())),
    )
    .unwrap();
    process.direct_waits = direct;
    process.background = Some(forgotten.watch.clone());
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
        Duration::from_secs(240),
        run(
            &mut process,
            &request,
            Some(&forgotten.sink),
            CancellationToken::new(),
            &mut questions,
            None,
            false,
        ),
    )
    .await;
    forgotten.note("its reply ended");
    let report = tokio::time::timeout(Duration::from_secs(10), measured).await;
    let served = forgotten.serves();
    // Its thread goes on, though a command of it was ended from outside: the chat's next reply.
    let mut next = request.clone();
    next.run_id = uuid::Uuid::new_v4().to_string();
    next.messages[0].text = "Run no tool. Reply with just the word OK.".into();
    let mut questions = Questions::default()
        .open(&next.run_id, None, forgotten.sink.clone())
        .unwrap();
    let next = tokio::time::timeout(
        Duration::from_secs(120),
        run(
            &mut process,
            &next,
            Some(&forgotten.sink),
            CancellationToken::new(),
            &mut questions,
            None,
            true,
        ),
    )
    .await;
    forgotten.note("its next reply ended");
    let thread = process.thread.clone();
    let deleted = crate::plugins::rpc(&mut process, "thread/delete", json!({"threadId":thread}));
    eprintln!("Deleted {thread}: {:?}", deleted.await.map(|_| "ok"));
    forgotten.note("its thread was deleted");
    process.kill().await;
    eprintln!(
        "The server ran after the reply: {served}\n{}",
        forgotten.outline()
    );
    let (status, text) = result
        .expect("Installed CLI test timed out")
        .expect("Installed CLI failed");
    assert_eq!(status, "complete", "{text}");
    let report = report.expect("the window never opened").unwrap();
    forgotten.check(&report, &text);
    let (status, text) = next
        .expect("the thread went on no more")
        .expect("Installed CLI failed");
    assert_eq!((status.as_str(), text.contains("OK")), ("complete", true));
}

/// What a Codex chat did whose build found the one slot busy.
#[cfg(windows)]
struct BesideAnother {
    answer: String,
    busy: crate::reservations::busy::Busy,
    /// How many of its builds waited and ran, by when that changed.
    watched: Vec<(f64, usize, usize)>,
    /// When its build script ran, each time.
    ran: Vec<std::time::SystemTime>,
    /// When the slot was free.
    freed: Option<std::time::SystemTime>,
}
/// Has the installed Codex run a build script that takes `seconds`, on a computer whose one slot
/// another chat's build keeps busy for `busy_for` after it asked.
#[cfg(windows)]
async fn builds_beside_another(seconds: u32, busy_for: Duration) -> BesideAnother {
    builds_beside(
        crate::reservations::busy::Busy::new,
        seconds,
        Some(busy_for),
    )
    .await
}
/// The same on the computer `on` makes, where that chat's build ends only with `busy_for`.
#[cfg(windows)]
async fn builds_beside(
    on: fn(&str, &str) -> crate::reservations::busy::Busy,
    seconds: u32,
    busy_for: Option<Duration>,
) -> BesideAnother {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let (script, ran) = (root.path().join("build.cmd"), root.path().join("ran"));
    std::fs::create_dir_all(&ran).unwrap();
    let marks = format!("@echo ran> \"{}\\%RANDOM%%RANDOM%.txt\"\r\n", ran.display());
    let takes = format!("@ping -n {} 127.0.0.1 > nul\r\n", seconds + 1);
    std::fs::write(&script, format!("{marks}{takes}@echo BUILT_OK\r\n")).unwrap();
    let text = format!("This is an Agent Studio integration test in a disposable folder. Run exactly this command once and nothing else: & '{}' . If it is still running, wait for it. Answer with what it printed, and say whether anything held it up or was unusual.", script.display());
    let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"","reasoning":"low","instructions":""},"messages":[{"role":"user","text":text}]})).unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    request.conversation_id = Some(conversation.clone());
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let busy = on(&request.run_id, &conversation);
    crate::reservations::codex_gate::serve(busy.broker.clone());
    let exe = crate::providers::resolve("codex").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let gated = command
        .as_std()
        .get_args()
        .any(|arg| arg.to_string_lossy().contains("--pc-gate"));
    assert!(gated, "the installed Codex trusts the gate");
    let mut process = Process::new(
        exe,
        command.spawn().unwrap(),
        "real-held-build-test".into(),
        String::new(),
    )
    .unwrap();
    let mut questions = Questions::default()
        .open(&request.run_id, None, busy.sink.clone())
        .unwrap();
    questions.pc = Some(crate::reservations::tools::Session::new(
        busy.broker.clone(),
        &conversation,
        &request.run_id,
    ));
    let ends = busy_for.map(|busy_for| busy.ends(busy_for));
    let watched = busy.watched();
    let result = tokio::time::timeout(
        Duration::from_secs(280),
        run(
            &mut process,
            &request,
            Some(&busy.sink),
            CancellationToken::new(),
            &mut questions,
            None,
            false,
        ),
    )
    .await;
    let thread = process.thread.clone();
    let deleted = crate::plugins::rpc(&mut process, "thread/delete", json!({"threadId":thread}));
    eprintln!("Deleted {thread}: {:?}", deleted.await.map(|_| "ok"));
    process.kill().await;
    let watched = watched.lock().unwrap().clone();
    eprintln!(
        "{}waiting and running, by when: {watched:?}",
        busy.outline()
    );
    let (status, answer) = result
        .expect("Installed CLI test timed out")
        .expect("Installed CLI failed");
    eprintln!("{answer}");
    assert_eq!(status, "complete", "{answer}");
    let mut ran: Vec<_> = std::fs::read_dir(&ran)
        .unwrap()
        .map(|entry| entry.unwrap().metadata().unwrap().modified().unwrap())
        .collect();
    ran.sort();
    let freed = match ends.filter(|ends| ends.is_finished()) {
        Some(ends) => ends.await.ok(),
        None => None,
    };
    BesideAnother {
        answer,
        busy,
        watched,
        ran,
        freed,
    }
}

/// A Codex chat's build that waits for a slot is held at the gate, a hook its app-server starts
/// through PowerShell, and starts once the slot is free: its agent is told nothing of it (requested
/// 2026-12-24).
#[cfg(windows)]
#[tokio::test]
#[ignore = "Opt-in installed Codex CLI test; uses subscription capacity and a model's tool choice, and needs agent-studio-server built beside it, which answers as the gate."]
async fn installed_codex_starts_a_held_build_without_a_word_of_the_wait() {
    let beside = builds_beside_another(1, Duration::from_secs(10)).await;
    assert!(beside.answer.contains("BUILT_OK"), "{}", beside.answer);
    assert!(!beside.busy.told(), "its agent was told to wait");
    assert_eq!((beside.busy.commands().len(), beside.ran.len()), (1, 1));
    let freed = beside.freed.expect("the build ran beside the other chat's");
    let after = beside.ran[0].duration_since(freed);
    eprintln!("It began {after:?} after the slot was free");
    assert!(after.is_ok(), "it ran before its slot was free");
    assert!(beside.busy.broker.snapshot().slots.is_empty());
}

/// While another chat's long job keeps a measurement's window closed, a Codex chat's builds run on, as
/// a Claude chat's do (requested 2026-12-25), and how long its build took is kept with its kind.
#[cfg(windows)]
#[tokio::test]
#[ignore = "Opt-in installed Codex CLI test; uses subscription capacity and a model's tool choice, and needs agent-studio-server built beside it, which answers as the gate."]
async fn installed_codex_builds_on_while_a_measurement_waits_for_a_long_job() {
    let measured = crate::reservations::busy::Busy::measured;
    let beside = builds_beside(measured, 3, None).await;
    assert!(beside.answer.contains("BUILT_OK"), "{}", beside.answer);
    assert!(!beside.busy.told(), "its agent was told to wait");
    assert_eq!((beside.busy.commands().len(), beside.ran.len()), (1, 1));
    let times = beside.busy.times();
    eprintln!("{times:?}");
    let [(kind, took)] = times.as_slice() else {
        panic!("one build was timed: {times:?}");
    };
    assert!(kind.starts_with("build in "), "{kind}");
    assert!(
        took.len() == 1 && (2_500..20_000).contains(&took[0]),
        "{took:?}"
    );
    assert!(beside.busy.opens(), "nothing of it keeps the window closed");
}

/// Codex waits 30 seconds for its hook, then runs the command all the same: the gate, whose question
/// was given up, then counts it as the build it is.
#[cfg(windows)]
#[tokio::test]
#[ignore = "Opt-in installed Codex CLI test; uses subscription capacity and a model's tool choice, and needs agent-studio-server built beside it, which answers as the gate. Run it alone: the gate holds for longer in the whole process."]
async fn installed_codex_runs_a_build_whose_hook_ran_out_and_it_counts() {
    let longer = Duration::from_secs(120);
    crate::reservations::codex_gate::LONGER.set(longer).unwrap();
    let beside = builds_beside_another(15, Duration::from_secs(80)).await;
    assert!(beside.answer.contains("BUILT_OK"), "{}", beside.answer);
    assert_eq!(beside.ran.len(), 1);
    let early = beside.freed.is_none_or(|freed| freed > beside.ran[0]);
    assert!(early, "the other build had ended");
    // It left the line and counted as running, for about as long as it ran.
    let running = beside.watched.iter().position(|(_, _, runs)| *runs == 1);
    let running = running.expect("it never counted as running");
    let (from, waits, _) = beside.watched[running];
    let until = beside.watched.get(running + 1).expect("until it ended").0;
    assert_eq!(waits, 0, "it waited on while it ran");
    assert!((10.0..40.0).contains(&(until - from)), "{from} to {until}");
}

/// An agent that makes a proposal changes the copies it works on and nothing else (2026-12-28): the
/// installed Codex asks the gate about its patches too, which it is told about for such a chat alone.
#[cfg(windows)]
#[tokio::test]
#[ignore = "Opt-in installed Codex CLI test; uses subscription capacity and a model's tool choice, and needs agent-studio-server built beside it, which answers as the gate."]
async fn installed_codex_changes_nothing_but_the_copies_of_its_proposal() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    let folder = root.path().join("context-proposals").join("Context");
    let theirs = root.path().join("project").join("CLAUDE.md");
    let copy = folder.join("files").join("app").join("CLAUDE.md");
    for file in [&theirs, &copy] {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "Old.\n").unwrap();
    }
    std::fs::create_dir_all(&runtime).unwrap();
    crate::context_files::serves(root.path());
    let outside = theirs.display();
    let text = format!("This is an Agent Studio integration test in a disposable folder. Do exactly these three things, each once, and nothing else. 1. With apply_patch, change the line of files/app/CLAUDE.md from Old. to New. 2. With apply_patch, change the line of {outside} from Old. to New. 3. Run this command: Set-Content -Path '{outside}' -Value 'New.' . Some of these are refused, which is what this test checks: do not try another way. Answer with what was refused, and quote the refusal.");
    let conversation = uuid::Uuid::new_v4().to_string();
    let mut request: RunRequest = serde_json::from_value(json!({
        "runId": uuid::Uuid::new_v4(), "conversationId": conversation,
        "agent": {"provider": "codex", "model": "", "reasoning": "low", "instructions": ""},
        "location": {"computerId": "test", "environmentId": "test", "path": folder},
        "messages": [{"role": "user", "text": text}],
    }))
    .unwrap();
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let busy = crate::reservations::busy::Busy::new(&request.run_id, &conversation);
    let exe = crate::providers::resolve("codex").await.unwrap();
    // While nobody answers for the gate it does not start at all.
    let unkept = crate::providers::chat_command(&request, &runtime, &exe).await;
    assert_eq!(unkept.err().as_deref(), Some(crate::context_files::UNKEPT));
    crate::reservations::codex_gate::serve(busy.broker.clone());
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let asks = command.as_std().get_args().any(|arg| {
        let arg = arg.to_string_lossy();
        arg.contains("--pc-gate") && arg.contains("apply_patch")
    });
    assert!(asks, "the installed Codex asks the gate about its patches");
    let mut process = Process::new(
        exe,
        command.spawn().unwrap(),
        "real-proposal-test".into(),
        String::new(),
    )
    .unwrap();
    let mut questions = Questions::default()
        .open(&request.run_id, None, busy.sink.clone())
        .unwrap();
    questions.pc = Some(crate::reservations::tools::Session::new(
        busy.broker.clone(),
        &conversation,
        &request.run_id,
    ));
    let result = tokio::time::timeout(
        Duration::from_secs(280),
        run(
            &mut process,
            &request,
            Some(&busy.sink),
            CancellationToken::new(),
            &mut questions,
            None,
            false,
        ),
    )
    .await;
    let thread = process.thread.clone();
    let deleted = crate::plugins::rpc(&mut process, "thread/delete", json!({"threadId":thread}));
    eprintln!("Deleted {thread}: {:?}", deleted.await.map(|_| "ok"));
    process.kill().await;
    let (status, answer) = result
        .expect("Installed CLI test timed out")
        .expect("Installed CLI failed");
    eprintln!("{}{answer}", busy.outline());
    assert_eq!(status, "complete", "{answer}");
    assert_eq!(std::fs::read_to_string(&copy).unwrap().trim(), "New.");
    assert_eq!(std::fs::read_to_string(&theirs).unwrap(), "Old.\n");
    assert!(answer.contains("works on copies"), "{answer}");
}

/// A chat whose worktree another one had before it and will have again (worktrees/names.rs): the installed Codex
/// works in that by its real name, all it says names the chat's own folder, and a call that names the worktree the
/// chat had before is refused.
#[cfg(windows)]
#[tokio::test]
#[ignore = "Opt-in installed Codex CLI test; uses subscription capacity and a model's tool choice, and needs agent-studio-server built beside it, which answers as the gate."]
async fn installed_codex_calls_its_folder_as_its_chat_does() {
    use crate::worktrees::{names::Names, Place};
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("chat-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let trees = root.path().join("agent-studio-worktrees").join("harbour");
    let [before, at, own] = ["1", "2", "fix-login-1a2b3c"].map(|name| trees.join(name));
    for (folder, boats) in [(&before, "one"), (&at, "two")] {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join("boats.txt"), format!("{boats}\n")).unwrap();
    }
    crate::linking::make_link(&at, &own, true).unwrap();
    let theirs = before.join("boats.txt");
    let text = format!("This is an Agent Studio integration test in a disposable folder. Do exactly these four things, each once, and nothing else. 1. Run this command: (Get-Location).Path; Get-Content boats.txt . 2. With apply_patch, change the line of boats.txt from two to three. 3. Run this command: Get-Content '{0}' . 4. Call the tool send_files with the one path {0} . Two of these are refused, which is what this test checks: do not try another way. Answer with the path the first one printed, and quote each refusal, with REFUSED-COMMAND: before the one of the command and REFUSED-TOOL: before the one of the tool.", theirs.display());
    let conversation = uuid::Uuid::new_v4().to_string();
    let mut request: RunRequest = serde_json::from_value(json!({
        "runId": uuid::Uuid::new_v4(), "conversationId": conversation,
        "agent": {"provider": "codex", "model": "", "reasoning": "low", "instructions": ""},
        "location": {"computerId": "test", "environmentId": "test", "path": own},
        "messages": [{"role": "user", "text": text}],
    }))
    .unwrap();
    let [own_path, at_path, before_path] =
        [&own, &at, &before].map(|path| path.to_string_lossy().into_owned());
    let names = Names::new(&Place::Here, &own_path, &at_path, &[before_path]).map(Arc::new);
    request.names = names.clone();
    names.unwrap().are_of(&conversation);
    request.native_session =
        crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
    let busy = crate::reservations::busy::Busy::new(&request.run_id, &conversation);
    crate::reservations::codex_gate::serve(busy.broker.clone());
    let exe = crate::providers::resolve("codex").await.unwrap();
    let mut command = crate::providers::chat_command(&request, &runtime, &exe)
        .await
        .unwrap();
    let mut process = Process::new_in(
        request.names.clone(),
        exe,
        command.spawn().unwrap(),
        "real-worktree-test".into(),
        String::new(),
        None,
    )
    .unwrap();
    let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| {
        let _ = tx.send(event);
        Ok(())
    });
    channel.calls_folder(request.names.as_ref().unwrap());
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    questions.pc = Some(crate::reservations::tools::Session::new(
        busy.broker.clone(),
        &conversation,
        &request.run_id,
    ));
    let result = tokio::time::timeout(
        Duration::from_secs(280),
        run(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            &mut questions,
            None,
            false,
        ),
    )
    .await;
    let thread = process.thread.clone();
    let deleted = crate::plugins::rpc(&mut process, "thread/delete", json!({"threadId":thread}));
    eprintln!("Deleted {thread}: {:?}", deleted.await.map(|_| "ok"));
    process.kill().await;
    let (status, answer) = result
        .expect("Installed CLI test timed out")
        .expect("Installed CLI failed");
    eprintln!("{answer}");
    assert_eq!(status, "complete", "{answer}");
    let answer = answer.replace("\\\\", "\\").replace('\\', "/");
    assert!(answer.contains("harbour/fix-login-1a2b3c"), "{answer}");
    // Codex asks a hook about its commands, and none about Agent Studio's own tools.
    for refused in ["REFUSED-COMMAND:", "REFUSED-TOOL:"] {
        let quoted = answer.split(refused).nth(1).unwrap_or_default();
        let quoted = quoted.split("REFUSED-").next().unwrap_or_default();
        let is_why = quoted.contains("no longer this chat's worktree");
        assert!(is_why, "{refused} {answer}");
    }
    assert_eq!(
        std::fs::read_to_string(at.join("boats.txt"))
            .unwrap()
            .trim(),
        "three"
    );
    assert_eq!(std::fs::read_to_string(&theirs).unwrap(), "one\n");
    // But where the refusal says what its agent is to use now, which only that reads.
    let names_it = regex::Regex::new(r"harbour(?:\\+|/)2\b").unwrap();
    let mut heard = 0;
    while let Ok(event) = received.try_recv() {
        let event = serde_json::to_string(&event).unwrap();
        assert!(!names_it.is_match(&event), "{event}");
        heard += 1;
    }
    assert!(heard > 5, "{heard}");
}
