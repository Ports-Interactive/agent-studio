//! Exercise the real protocol loop with a controlled child, without a model call
//! or an hour-long wall-clock wait. The child's gate is independent of Tokio time.
#![cfg(windows)]
use super::*;
use crate::{protocol::RunEvent, providers::questions::Questions};
use std::process::Stdio;

const FIXTURE: &str = r#"
$ErrorActionPreference = 'Stop'
$persistent = Join-Path (Split-Path $PSCommandPath) 'persistent'
# For a test that may read the file at any moment: Add-Content, where one does, fails or keeps it out.
function Logs($file, $line) { [IO.File]::AppendAllText($file, $line + "`n") }
function Item($method, $item) { [Console]::WriteLine('{"method":"' + $method + '","params":{"threadId":"fixture","turnId":"turn1","item":' + $item + '}}') }
while ($null -ne ($line = [Console]::ReadLine())) {
    $request = $line | ConvertFrom-Json
    $id = $request.id
    switch ($request.method) {
        'initialize' { [Console]::WriteLine('{"id":' + $id + ',"result":{}}') }
        'account/usage/read' { [Console]::WriteLine('{"id":' + $id + ',"result":{"threadUsage":{"threadId":"fixture","estimatedUsageCreditsMicros":' + ([int]$env:STUDIO_TEST_TURNS * 1250000) + ',"estimatedUsageUsdMicros":250000}}}') }
        'thread/start' {
            [Console]::WriteLine('{"method":"hook/started","params":{"threadId":"fixture","run":{"id":"startup-hook","eventName":"sessionStart","status":"running","entries":[{"text":"PRIVATE_HOOK_OUTPUT"}]}}}')
            [Console]::WriteLine('{"method":"hook/completed","params":{"threadId":"foreign","run":{"id":"foreign-hook","eventName":"sessionStart","status":"completed"}}}')
            [Console]::WriteLine('{"method":"hook/completed","params":{"threadId":"fixture","run":{"id":"startup-hook","eventName":"sessionStart","status":"completed"}}}')
            # The reasoning level the profile configures, which a new thread starts at.
            $configured = Join-Path (Split-Path $PSCommandPath) 'configured-effort'
            if (Test-Path -LiteralPath $configured) {
                $effort = (Get-Content -LiteralPath $configured -Raw).Trim()
                [Console]::WriteLine('{"id":' + $id + ',"result":{"thread":{"id":"fixture"},"model":"fixture-model","reasoningEffort":"' + $effort + '"}}')
            } else {
                [Console]::WriteLine('{"id":' + $id + ',"result":{"thread":{"id":"fixture"},"model":"fixture-model"}}')
            }
        }
        'thread/goal/get' {
            [Console]::WriteLine('{"id":' + $id + ',"result":{"goal":null}}')
        }
        'thread/backgroundTerminals/list' {
            if (Test-Path -LiteralPath (Join-Path (Split-Path $PSCommandPath) 'server')) {
                [Console]::WriteLine('{"id":' + $id + ',"result":{"data":[{"itemId":"srv","processId":"p1","command":"npm run dev","cwd":"C:\\work","osPid":4242,"cpuPercent":0.5,"rssKb":2048}],"nextCursor":null}}')
            } else {
                [Console]::WriteLine('{"id":' + $id + ',"result":{"data":[],"nextCursor":null}}')
            }
        }
        'thread/goal/set' {
            if ($request.params.origin -ne 'user') { exit 8 }
            # Codex goes on with an active goal by itself, a turn at a time, until it is achieved.
            [Console]::WriteLine('{"id":' + $id + ',"result":{"goal":{"threadId":"fixture","objective":"' + $request.params.objective + '","status":"active","tokenBudget":null,"tokensUsed":0,"timeUsedSeconds":0,"createdAt":1,"updatedAt":1}}}')
            [Console]::WriteLine('{"method":"turn/started","params":{"threadId":"fixture","turn":{"id":"goal1"}}}')
            [Console]::WriteLine('{"method":"item/completed","params":{"threadId":"fixture","turnId":"goal1","item":{"type":"agentMessage","id":"g1","text":"Halfway there.","phase":"final_answer"}}}')
            [Console]::WriteLine('{"method":"thread/goal/updated","params":{"threadId":"fixture","turnId":"goal1","goal":{"threadId":"fixture","objective":"Ship","status":"active","tokenBudget":null,"tokensUsed":900,"timeUsedSeconds":20,"createdAt":1,"updatedAt":2}}}')
            [Console]::WriteLine('{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"goal1","status":"completed"}}}')
            Start-Sleep -Milliseconds 300
            [Console]::WriteLine('{"method":"turn/started","params":{"threadId":"fixture","turn":{"id":"goal2"}}}')
            [Console]::WriteLine('{"method":"item/completed","params":{"threadId":"fixture","turnId":"goal2","item":{"type":"agentMessage","id":"g2","text":"Shipped.","phase":"final_answer"}}}')
            [Console]::WriteLine('{"method":"thread/goal/updated","params":{"threadId":"fixture","turnId":"goal2","goal":{"threadId":"fixture","objective":"Ship","status":"complete","tokenBudget":null,"tokensUsed":1800,"timeUsedSeconds":45,"createdAt":1,"updatedAt":3}}}')
            [Console]::WriteLine('{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"goal2","status":"completed"}}}')
        }
        'thread/goal/clear' {
            [Console]::WriteLine('{"id":' + $id + ',"result":{"cleared":true}}')
            [Console]::WriteLine('{"method":"thread/goal/cleared","params":{"threadId":"fixture"}}')
        }
        'review/start' {
            if ($request.params.target.type -ne 'uncommittedChanges' -or $request.params.delivery -ne 'inline') { exit 7 }
            [Console]::WriteLine('{"id":' + $id + ',"result":{"turn":{"id":"review1"},"reviewThreadId":"fixture"}}')
            [Console]::WriteLine('{"method":"turn/started","params":{"threadId":"fixture","turn":{"id":"review1"}}}')
            [Console]::WriteLine('{"method":"item/started","params":{"threadId":"fixture","turnId":"review1","item":{"type":"enteredReviewMode","id":"r","review":"current changes"}}}')
            [Console]::WriteLine('{"method":"item/completed","params":{"threadId":"fixture","turnId":"review1","item":{"type":"exitedReviewMode","id":"r2","review":"No issues found."}}}')
            [Console]::WriteLine('{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"review1","status":"completed"}}}')
        }
        'thread/compact/start' {
            if ($request.params.threadId -ne 'fixture' -or $request.params.input) { exit 9 }
            [Console]::WriteLine('{"id":' + $id + ',"result":{}}')
            [Console]::WriteLine('{"method":"turn/started","params":{"threadId":"fixture","turn":{"id":"compact"}}}')
            if ($env:STUDIO_TEST_QUESTION -ne 'true') {
                [Console]::WriteLine('{"method":"item/completed","params":{"threadId":"fixture","turnId":"compact","item":{"type":"contextCompaction","id":"boundary"}}}')
            }
            [Console]::WriteLine('{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"compact","status":"completed"}}}')
        }
        'turn/start' {
            $efforts = Join-Path (Split-Path $PSCommandPath) 'efforts'
            Logs $efforts ([string]$request.params.effort + '|' + [string]$request.params.collaborationMode.settings.reasoning_effort)
            $env:STUDIO_TEST_TURNS = [string]([int]$env:STUDIO_TEST_TURNS + 1)
            [Console]::WriteLine('{"id":' + $id + ',"result":{"turn":{"id":"turn' + $env:STUDIO_TEST_TURNS + '"}}}')
            $limit = Join-Path (Split-Path $PSCommandPath) 'limit'
            if (Test-Path -LiteralPath $limit) {
                # The account is at its usage limit once: Codex fails the turn, keeping its thread.
                Remove-Item -LiteralPath $limit
                $refusal = '{"message":"You''ve hit your usage limit. Try again at 3:05 PM.","codexErrorInfo":"usageLimitExceeded"}'
                [Console]::WriteLine('{"method":"error","params":{"threadId":"fixture","turnId":"turn' + $env:STUDIO_TEST_TURNS + '","willRetry":false,"error":' + $refusal + '}}')
                [Console]::WriteLine('{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"turn' + $env:STUDIO_TEST_TURNS + '","status":"failed","error":' + $refusal + '}}}')
                continue
            }
            if (Test-Path -LiteralPath (Join-Path (Split-Path $PSCommandPath) 'server')) {
                # A dev server the agent leaves running: its process outlives the turn.
                [Console]::WriteLine('{"method":"item/started","params":{"threadId":"fixture","turnId":"turn' + $env:STUDIO_TEST_TURNS + '","item":{"type":"commandExecution","id":"srv","command":"npm run dev","processId":"p1","status":"inProgress"}}}')
                [Console]::WriteLine('{"method":"item/completed","params":{"threadId":"fixture","turnId":"turn' + $env:STUDIO_TEST_TURNS + '","item":{"type":"agentMessage","id":"done","text":"The server runs.","phase":"final_answer"}}}')
                [Console]::WriteLine('{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"turn' + $env:STUDIO_TEST_TURNS + '","status":"completed"}}}')
                continue
            }
            if (Test-Path -LiteralPath (Join-Path (Split-Path $PSCommandPath) 'tool-progress')) {
                [Console]::WriteLine('{"method":"item/started","params":{"threadId":"fixture","turnId":"turn1","item":{"type":"commandExecution","id":"cmd","status":"inProgress"}}}')
                [Console]::WriteLine('{"method":"item/commandExecution/outputDelta","params":{"threadId":"fixture","turnId":"stale","itemId":"cmd","delta":"PRIVATE_STALE"}}')
                [Console]::WriteLine('{"method":"item/commandExecution/terminalInteraction","params":{"threadId":"fixture","turnId":"turn1","itemId":"cmd","stdin":"PRIVATE_INPUT","processId":"PRIVATE_PROCESS"}}')
                [Console]::WriteLine('{"method":"command/exec/outputDelta","params":{"processId":"PRIVATE_UNOWNED","deltaBase64":"UFJJVkFURQ=="}}')
                Start-Sleep -Milliseconds 2200
                [Console]::WriteLine('{"method":"item/completed","params":{"threadId":"fixture","turnId":"turn1","item":{"type":"commandExecution","id":"cmd","status":"completed","durationMs":2200}}}')
                [Console]::WriteLine('{"method":"item/agentMessage/delta","params":{"threadId":"fixture","turnId":"turn1","itemId":"answer","delta":"Done"}}')
                [Console]::WriteLine('{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"turn1","status":"completed"}}}')
                continue
            }
            if (Test-Path -LiteralPath $persistent) {
                # What Codex 0.178.0 reports of a turn in Persistent mode (probed 2026-12-16).
                $sent = '{"type":"agentMessage","id":"told","text":"Deployed. Now I watch it.","phase":"final_answer","delivery":"async"}'
                Item 'item/started' $sent
                Item 'item/completed' $sent
                $asks = '{"type":"agentMessage","id":"asks","text":"Which region?","phase":"final_answer","delivery":"async","questions":[{"title":"Which region?","options":["Europe","Refuse"]}]}'
                Item 'item/started' $asks
                Item 'item/completed' $asks
                $next = '"tool":"update_up_next","arguments":{"status":"I will check it again."}'
                [Console]::WriteLine('{"id":20,"method":"item/tool/call","params":{"threadId":"fixture","turnId":"turn1","callId":"next",' + $next + '}}')
                Item 'item/completed' ('{"type":"dynamicToolCall","id":"next","status":"completed","success":true,' + $next + '}')
                if (Test-Path -LiteralPath "$persistent-waits") {
                    # Its code mode left this call running in a cell.
                    [Console]::WriteLine('{"id":21,"method":"item/tool/call","params":{"threadId":"fixture","turnId":"turn1","callId":"waits","namespace":"agent_studio","tool":"pc_wait","arguments":{}}}')
                }
                Item 'item/started' '{"type":"sleep","id":"rest1","durationMs":43200000}'
                continue
            }
            if ($request.params.collaborationMode.mode -eq 'plan') {
                [Console]::WriteLine('{"method":"item/plan/delta","params":{"threadId":"fixture","turnId":"old","itemId":"old-plan","delta":"Stale"}}')
                [Console]::WriteLine('{"method":"item/plan/delta","params":{"threadId":"child","turnId":"turn1","itemId":"child-plan","delta":"Child"}}')
                [Console]::WriteLine('{"method":"item/plan/delta","params":{"threadId":"fixture","turnId":"turn1","itemId":"p","delta":"Draft"}}')
                [Console]::WriteLine('{"method":"item/completed","params":{"threadId":"fixture","turnId":"turn1","item":{"type":"plan","id":"p","text":"Final proposal"}}}')
                [Console]::WriteLine('{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"turn1","status":"completed"}}}')
                continue
            }
            [Console]::WriteLine('{"method":"hook/completed","params":{"threadId":"fixture","turnId":"stale-turn","run":{"id":"stale-hook","eventName":"stop","status":"completed"}}}')
            [Console]::WriteLine('{"method":"hook/completed","params":{"threadId":"fixture","turnId":"turn' + $env:STUDIO_TEST_TURNS + '","run":{"id":"current-hook","eventName":"userPromptSubmit","status":"blocked"}}}')
            if ($env:STUDIO_TEST_QUESTION -eq 'true') {
                [Console]::WriteLine('{"id":10,"method":"item/tool/call","params":{"threadId":"fixture","tool":"studio_ask_user","arguments":{"questions":[{"id":"choice","question":"Continue?"}]}}}')
            }
            [Console]::WriteLine('{"method":"item/agentMessage/delta","params":{"threadId":"fixture","itemId":"reply' + $env:STUDIO_TEST_TURNS + '","delta":"READY' + $env:STUDIO_TEST_TURNS + '"}}')
            if ($env:STUDIO_TEST_QUESTION -ne 'true') {
                while (-not (Test-Path -LiteralPath $env:STUDIO_TEST_GATE)) { Start-Sleep -Milliseconds 10 }
                $n = [int]$env:STUDIO_TEST_TURNS
                [Console]::WriteLine('{"method":"thread/tokenUsage/updated","params":{"threadId":"fixture","turnId":"turn' + $n + '","tokenUsage":{"total":{"inputTokens":' + (10 * $n) + ',"cachedInputTokens":' + (4 * $n) + ',"outputTokens":' + (2 * $n) + '},"last":{"inputTokens":10,"cachedInputTokens":4,"outputTokens":2}}}}')
                [Console]::WriteLine('{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"turn' + $env:STUDIO_TEST_TURNS + '","status":"completed"}}}')
            }
        }
        'turn/interrupt' {
            [Console]::WriteLine('{"id":' + $id + ',"result":{}}')
            [Console]::WriteLine('{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"turn' + $env:STUDIO_TEST_TURNS + '","status":"interrupted"}}}')
        }
        'turn/steer' {
            if ($request.params.threadId -ne 'fixture' -or $request.params.expectedTurnId -ne ('turn' + $env:STUDIO_TEST_TURNS)) { exit 9 }
            if (Test-Path -LiteralPath $persistent) {
                $text = $request.params.input[0].text
                if ($text -like '*"answer":"Refuse"*' -or $text -like '*Refuse this*') {
                    Logs (Join-Path (Split-Path $PSCommandPath) 'refused') 'refused'
                    [Console]::WriteLine('{"id":' + $id + ',"error":{"code":-32600,"message":"The turn takes no input now"}}')
                    continue
                }
                Logs $persistent ($text | ConvertTo-Json -Compress)
                [Console]::WriteLine('{"id":' + $id + ',"result":{"turnId":"turn1"}}')
                # Any message ends a rest at once. The first starts another, the second ends the turn.
                $rests = @(Get-Content -LiteralPath $persistent).Count
                Item 'item/completed' ('{"type":"sleep","id":"rest' + $rests + '","durationMs":43200000,"startedAtMs":1000,"completedAtMs":4000}')
                if ($rests -eq 1) { Item 'item/started' '{"type":"sleep","id":"rest2","durationMs":60000}' }
                else { [Console]::WriteLine('{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"turn1","status":"completed"}}}') }
                continue
            }
            $refuses = Join-Path (Split-Path $PSCommandPath) 'refuses'
            if (Test-Path -LiteralPath $refuses) { Logs $refuses 'refused' }
            if ($request.params.input[0].text -eq 'Reject this' -or (Test-Path -LiteralPath $refuses)) {
                [Console]::WriteLine('{"id":' + $id + ',"error":{"code":-32600,"message":"No active turn"}}')
            } else {
                [Console]::WriteLine('{"id":' + $id + ',"result":{"turnId":"turn' + $env:STUDIO_TEST_TURNS + '"}}')
            }
        }
    }
}
"#;

#[tokio::test]
async fn tool_progress_native_loop_ticks_and_rejects_stale_and_unowned_events() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("tool-progress"), "enabled").unwrap();
    let mut process = fixture(root.path(), &root.path().join("unused"), false);
    let request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","instructions":""},"messages":[{"role":"user","text":"Progress"}]})).unwrap();
    let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |e| tx.send(e).map_err(|e| e.to_string()));
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(20),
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
    .unwrap();
    process.kill().await;
    assert_eq!(result.unwrap().0, "complete");
    let mut tools = vec![];
    while let Ok(event) = events.try_recv() {
        let serialized = serde_json::to_string(&event).unwrap();
        assert!(!serialized.contains("PRIVATE"));
        if let RunEvent::Tool { tool } = event {
            if tool.id.ends_with(":cmd") {
                tools.push(serde_json::to_value(tool).unwrap());
            }
        }
    }
    assert!(tools
        .iter()
        .any(|t| t["status"] == "running" && t["elapsedMs"].as_u64().unwrap_or(0) >= 1000));
    assert!(!tools.iter().any(|t| t["progress"]["kind"] == "output"));
    assert_eq!(tools.last().unwrap()["progress"]["kind"], "terminal");
    assert_eq!(tools.last().unwrap()["elapsedMs"], 2200);
    assert_eq!(tools.last().unwrap()["status"], "complete");
}

#[tokio::test]
async fn proposed_plan_only_reply_completes_and_ignores_child_and_stale_items() {
    let root = tempfile::tempdir().unwrap();
    let mut process = fixture(root.path(), &root.path().join("unused"), false);
    let request:RunRequest=serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"","planMode":true,"instructions":""},"messages":[{"role":"user","text":"Plan"}]})).unwrap();
    let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |e| tx.send(e).map_err(|e| e.to_string()));
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(15),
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
    .unwrap()
    .unwrap();
    assert_eq!(result, ("complete".into(), String::new()));
    assert!(process.healthy);
    let mut proposals = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let RunEvent::ProposedPlan { proposed_plan } = event {
            proposals.push(proposed_plan);
        }
    }
    assert_eq!(proposals.len(), 2);
    assert!(proposals.iter().all(|p| p.id == "p"));
    assert_eq!(proposals[1].text, "Final proposal");
    assert!(proposals[1].complete);
    process.kill().await;
}

#[tokio::test]
async fn manual_compaction_waits_for_native_completion_not_the_empty_acknowledgement() {
    for missing in [true, false] {
        let root = tempfile::tempdir().unwrap();
        let mut process = fixture(root.path(), &root.path().join("unused"), missing);
        let request: RunRequest = serde_json::from_value(json!({"compact":true,"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","instructions":""},"messages":[{"role":"user","text":"/compact"}]})).unwrap();
        let channel = EventSink::new(|_| Ok(()));
        let mut questions = Questions::default()
            .open(&request.run_id, None, channel.clone())
            .unwrap();
        let result = tokio::time::timeout(
            Duration::from_secs(15),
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
        .unwrap();
        if missing {
            assert!(result
                .unwrap_err()
                .contains("without confirming compaction"));
        } else {
            assert_eq!(
                result.unwrap(),
                ("complete".into(), "Context compacted.".into())
            );
            assert!(process.alive() && process.healthy);
        }
        process.kill().await;
    }
}

/// Runs one fixture reply of `request`, with what it reported.
async fn fixture_reply(
    request: serde_json::Value,
) -> (
    Result<(String, String), String>,
    Vec<serde_json::Value>,
    bool,
) {
    let root = tempfile::tempdir().unwrap();
    let mut process = fixture(root.path(), &root.path().join("unused"), false);
    let request: RunRequest = serde_json::from_value(request).unwrap();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| events.send(event).map_err(|e| e.to_string()));
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(20),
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
    .unwrap();
    let mut reported = vec![];
    while let Ok(event) = received.try_recv() {
        reported.push(serde_json::to_value(&event).unwrap());
    }
    let healthy = process.alive() && process.healthy;
    let active = process.goal_active;
    process.kill().await;
    assert!(!active, "the goal is no longer active");
    (result, reported, healthy)
}

#[tokio::test]
async fn a_command_codex_keeps_running_after_the_turn_is_left_running_in_the_background() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("server"), "").unwrap();
    let mut process = fixture(root.path(), &root.path().join("unused"), false);
    let request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","instructions":""},"messages":[{"role":"user","text":"Start the server"}]})).unwrap();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| events.send(event).map_err(|e| e.to_string()));
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(20),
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
    .unwrap();
    assert_eq!(
        result.unwrap(),
        ("complete".into(), "The server runs.".into())
    );
    let mut last = None;
    while let Ok(event) = received.try_recv() {
        if let RunEvent::Tool { tool } = event {
            if tool.id == "codex:fixture:srv" {
                last = Some(tool);
            }
        }
    }
    let server = last.expect("the server's call");
    assert!(server.background && server.status == "running");
    assert!(process.alive() && process.healthy);
    process.kill().await;
}

#[tokio::test]
async fn a_goal_reply_follows_the_turns_codex_begins_until_the_goal_is_achieved() {
    let (result, events, healthy) = fixture_reply(json!({"goal":{"action":"set","objective":"Ship"},"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","instructions":""},"messages":[{"role":"user","text":"/goal Ship"}]})).await;
    // Both turns Codex began are the reply's, and its answer is the last turn's.
    assert_eq!(result.unwrap(), ("complete".into(), "Shipped.".into()));
    assert!(healthy);
    let goals: Vec<_> = events
        .iter()
        .filter(|e| e["kind"] == "goal")
        .map(|e| {
            (
                e["goal"]["status"].as_str().unwrap().to_string(),
                e["goal"]["revision"].as_u64().unwrap(),
            )
        })
        .collect();
    // A thread without a goal said nothing of one as it opened.
    assert_eq!(
        goals,
        [
            ("active".to_string(), 1),
            ("active".to_string(), 2),
            ("complete".to_string(), 3)
        ]
    );
    assert!(events
        .iter()
        .any(|e| e["kind"] == "progress" && e["text"] == "Halfway there."));
}

#[tokio::test]
async fn a_goal_cleared_and_a_review_end_as_codex_answers_them() {
    let (result, events, _) = fixture_reply(json!({"goal":{"action":"clear"},"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","instructions":""},"messages":[{"role":"user","text":"/goal clear"}]})).await;
    assert_eq!(result.unwrap(), ("complete".into(), "Goal cleared.".into()));
    assert!(events
        .iter()
        .any(|e| e["kind"] == "goal" && e["goal"]["cleared"] == true));
    let (result, events, healthy) = fixture_reply(json!({"review":{},"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","instructions":""},"messages":[{"role":"user","text":"/review"}]})).await;
    // Codex's rendered findings are the answer.
    assert_eq!(
        result.unwrap(),
        ("complete".into(), "No issues found.".into())
    );
    assert!(healthy);
    assert!(events
        .iter()
        .any(|e| e["kind"] == "activity" && e["text"] == "Reviewing current changes"));
}

#[tokio::test]
async fn steering_ack_rejection_and_stop_use_the_same_native_turn() {
    let folder = tempfile::tempdir().unwrap();
    let mut process = fixture(folder.path(), &folder.path().join("unused"), true);
    let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |e| tx.send(e).map_err(|e| e.to_string()));
    let request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","instructions":""},"messages":[{"role":"user","text":"Wait"}]})).unwrap();
    let hub = Questions::default();
    let mut questions = hub.open(&request.run_id, None, channel.clone()).unwrap();
    let run_id = request.run_id.clone();
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    let task = tokio::spawn(async move {
        let result = run(
            &mut process,
            &request,
            Some(&channel),
            cancel,
            &mut questions,
            None,
            false,
        )
        .await;
        let healthy = process.healthy;
        process.kill().await;
        (result, healthy)
    });
    while let Some(e) = events.recv().await {
        if matches!(e, RunEvent::Progress { .. }) {
            break;
        }
    }
    for text in ["Correction", "Reject this"] {
        let result = hub
            .1
            .send(
                &run_id,
                None,
                crate::providers::steering::Input {
                    id: uuid::Uuid::new_v4().to_string(),
                    text: text.into(),
                },
            )
            .await;
        assert_eq!(result.is_ok(), text == "Correction");
    }
    stop.cancel();
    let (result, healthy) = task.await.unwrap();
    assert_eq!(result.unwrap().0, "cancelled");
    assert!(healthy);
}

/// What Codex does not take in the middle of a turn waits for its next call, and counts as unread until
/// then: a reply that ends without it did not end for it.
#[tokio::test]
async fn a_notice_codex_refuses_is_left_for_its_hook() {
    let folder = tempfile::tempdir().unwrap();
    let refuses = folder.path().join("refuses");
    std::fs::write(&refuses, "").unwrap();
    let mut process = fixture(folder.path(), &folder.path().join("unused"), true);
    let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |e| tx.send(e).map_err(|e| e.to_string()));
    let request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","instructions":""},"messages":[{"role":"user","text":"Work"}]})).unwrap();
    let hub = Questions::default();
    let mut questions = hub.open(&request.run_id, None, channel.clone()).unwrap();
    let broker = crate::reservations::Broker::new(
        Box::new(|_| {}),
        Box::new(|_| None),
        Box::new(Vec::new),
        None,
    );
    let run_id = request.run_id.clone();
    questions.pc = Some(crate::reservations::tools::Session::new(
        broker.clone(),
        "chat",
        &run_id,
    ));
    broker.run_started(&run_id, "chat");
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    let task = tokio::spawn(async move {
        let result = run(
            &mut process,
            &request,
            Some(&channel),
            cancel,
            &mut questions,
            None,
            false,
        )
        .await;
        let healthy = process.healthy;
        process.kill().await;
        (result, healthy)
    });
    while let Some(event) = events.recv().await {
        if matches!(event, RunEvent::Progress { .. }) {
            break;
        }
    }
    assert!(broker.tell_restart("chat", "Save."));
    let asked = || std::fs::read_to_string(&refuses).unwrap().lines().count();
    let until = std::time::Instant::now() + Duration::from_secs(20);
    while asked() == 0 {
        assert!(
            std::time::Instant::now() < until,
            "it was never handed over"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // It is not handed over again and again, which this Codex refuses.
    tokio::time::sleep(Duration::from_millis(2_500)).await;
    assert_eq!(asked(), 1);
    assert!(!broker.ends_for_restart(&run_id));
    assert_eq!(
        broker.deliver("chat").as_deref(),
        Some("Agent Studio: Save.")
    );
    assert!(broker.ends_for_restart(&run_id));
    stop.cancel();
    let (result, healthy) = tokio::time::timeout(Duration::from_secs(20), task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(result.unwrap().0, "cancelled");
    assert!(healthy);
}

/// A reply in Persistent mode rests for hours: only an answer, a message or Stop ends that sooner.
#[tokio::test]
async fn a_persistent_reply_rests_until_an_answer_a_message_or_stop_wakes_it() {
    for stops in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let steers = folder.path().join("persistent");
        std::fs::write(&steers, "").unwrap();
        let mut process = fixture(folder.path(), &folder.path().join("unused"), false);
        let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
        let channel = EventSink::new(move |e| tx.send(e).map_err(|e| e.to_string()));
        let request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","reasoning":"high","instructions":"","persistent":true},"messages":[{"role":"user","text":"Deploy and watch it"}]})).unwrap();
        request.validate().unwrap();
        let hub = Questions::default();
        let mut questions = hub.open(&request.run_id, None, channel.clone()).unwrap();
        let broker = crate::reservations::Broker::new(
            Box::new(|_| {}),
            Box::new(|_| None),
            Box::new(Vec::new),
            None,
        );
        questions.pc = Some(crate::reservations::tools::Session::new(
            broker.clone(),
            "chat",
            &request.run_id,
        ));
        broker.run_started(&request.run_id, "chat");
        broker.run_started("run-bench", "bench");
        let run_id = request.run_id.clone();
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        let task = tokio::spawn(async move {
            let result = run(
                &mut process,
                &request,
                Some(&channel),
                cancel,
                &mut questions,
                None,
                false,
            )
            .await;
            let healthy = process.healthy;
            process.kill().await;
            (result, healthy)
        });
        // It tells the user what it found, asks without waiting, and rests.
        let mut seen = vec![];
        while let Some(event) = events.recv().await {
            let event = serde_json::to_value(&event).unwrap();
            let rests = event["tool"]["operation"] == "rest";
            seen.push(event);
            if rests {
                break;
            }
        }
        let told = seen.iter().find(|e| e["id"] == "told").unwrap();
        assert_eq!(told["kind"], "progress");
        assert_eq!(told["text"], "Deployed. Now I watch it.");
        assert!(told["interim"].as_str().is_some_and(|at| at.ends_with('Z')));
        assert!(!seen.iter().any(|e| e["id"] == "asks"), "{seen:?}");
        let question = &seen.iter().find(|e| e["kind"] == "question").unwrap()["question"];
        assert_eq!(question["nonblocking"], true);
        assert_eq!(question["questions"][0]["question"], "Which region?");
        let rest = &seen.last().unwrap()["tool"];
        assert_eq!(rest["status"], "running");
        assert_eq!(rest["detail"], "I will check it again.");
        assert!(rest["until"].as_u64().unwrap() > crate::protocol::now_ms().unwrap());
        assert!(!seen
            .iter()
            .any(|e| e["tool"]["name"] == crate::protocol::activity::UP_NEXT));
        let efforts = std::fs::read_to_string(folder.path().join("efforts")).unwrap();
        assert_eq!(efforts.trim(), "persistent|persistent");
        let answer = |value: &str| crate::providers::questions::Answer {
            request_id: question["id"].as_str().unwrap().into(),
            answers: vec![crate::providers::questions::AnswerItem {
                id: question["questions"][0]["id"].as_str().unwrap().into(),
                values: vec![value.into()],
            }],
            skipped: false,
        };
        // An answer the turn refuses leaves the question open, to be answered again.
        assert!(hub.answer(&run_id, None, answer("Refuse")).await.is_err());
        hub.answer(&run_id, None, answer("Europe")).await.unwrap();
        let mut answered = false;
        while let Some(event) = events.recv().await {
            let event = serde_json::to_value(&event).unwrap();
            answered |= event["question"]["status"] == "answered";
            if event["tool"]["status"] == "running" {
                break;
            }
        }
        assert!(answered);
        if stops {
            // A message the turn refuses wakes nobody and waits for the next call, handed over once.
            broker
                .message("bench", "chat", "Refuse this.", false)
                .unwrap();
            let refused = folder.path().join("refused");
            let refused = || std::fs::read_to_string(&refused).unwrap().lines().count();
            let until = std::time::Instant::now() + Duration::from_secs(20);
            while refused() < 2 {
                assert!(std::time::Instant::now() < until, "never handed over");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            tokio::time::sleep(Duration::from_millis(2_500)).await;
            assert_eq!(refused(), 2);
            assert_eq!(broker.snapshot().messages.len(), 1);
            stop.cancel();
            let (result, healthy) = task.await.unwrap();
            assert_eq!(result.unwrap().0, "cancelled");
            assert!(healthy);
            continue;
        }
        // Its next rest ends as another chat writes to it, and what it told the user is its answer.
        broker
            .message("bench", "chat", "Main moved.", false)
            .unwrap();
        let (result, healthy) = tokio::time::timeout(Duration::from_secs(20), task)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(result.unwrap(), ("complete".into(), String::new()));
        assert!(healthy);
        assert!(broker.snapshot().messages.is_empty());
        let steers: Vec<String> = std::fs::read_to_string(&steers)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(steers.len(), 2);
        let reply = steers[0]
            .strip_prefix("<send_user_message_question_reply>\n")
            .and_then(|text| text.strip_suffix("\n</send_user_message_question_reply>"))
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(reply).unwrap(),
            json!([{"answer":"Europe","question":"Which region?","questionItemId":"[\"request_user_input_async\",\"asks\",0]"}])
        );
        assert!(
            steers[1].starts_with("A message from another chat (id bench)")
                && steers[1].contains("(not the user): Main moved.")
                && steers[1].ends_with(crate::reservations::tools::WHILE_RESTING),
            "{}",
            steers[1]
        );
        // Each rest's record ends with how long it lasted.
        let rests: Vec<Value> = std::iter::from_fn(|| events.try_recv().ok())
            .map(|event| serde_json::to_value(&event).unwrap())
            .filter(|e| e["tool"]["operation"] == "rest" && e["tool"]["status"] == "complete")
            .collect();
        assert_eq!(rests.len(), 1);
        assert_eq!(rests[0]["tool"]["elapsedMs"], 3000);
    }
}

/// Codex's code mode can leave a call running while the agent rests: its answer ends the rest, and
/// so does another chat waiting for what the resting agent's chat holds.
#[tokio::test]
async fn a_rest_ends_once_a_call_left_running_beside_it_is_answered() {
    let folder = tempfile::tempdir().unwrap();
    let steers = folder.path().join("persistent");
    std::fs::write(&steers, "").unwrap();
    std::fs::write(folder.path().join("persistent-waits"), "").unwrap();
    let mut process = fixture(folder.path(), &folder.path().join("unused"), false);
    let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |e| tx.send(e).map_err(|e| e.to_string()));
    let request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","reasoning":"high","instructions":"","persistent":true},"messages":[{"role":"user","text":"Build once the computer is free"}]})).unwrap();
    let hub = Questions::default();
    let mut questions = hub.open(&request.run_id, None, channel.clone()).unwrap();
    let broker = crate::reservations::Broker::new(
        Box::new(|_| {}),
        Box::new(|_| None),
        Box::new(Vec::new),
        None,
    );
    questions.pc = Some(crate::reservations::tools::Session::new(
        broker.clone(),
        "chat",
        &request.run_id,
    ));
    broker.run_started(&request.run_id, "chat");
    broker.run_started("run-bench", "bench");
    broker.reserve("run-bench", "bench", "Profile", None);
    let task = tokio::spawn(async move {
        let result = run(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            &mut questions,
            None,
            false,
        )
        .await;
        process.kill().await;
        result
    });
    while let Some(event) = events.recv().await {
        if serde_json::to_value(&event).unwrap()["tool"]["operation"] == "rest" {
            break;
        }
    }
    // It waits and rests: nothing reaches it before its answer does.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(broker.snapshot().waiting.len(), 1);
    assert_eq!(std::fs::read_to_string(&steers).unwrap().trim(), "");
    broker.release("bench").unwrap();
    while let Some(event) = events.recv().await {
        let event = serde_json::to_value(&event).unwrap();
        if event["tool"]["operation"] == "rest" && event["tool"]["status"] == "complete" {
            break;
        }
    }
    assert_eq!(
        serde_json::from_str::<String>(std::fs::read_to_string(&steers).unwrap().trim()).unwrap(),
        crate::reservations::tools::ANSWERED_WHILE_RESTING
    );
    // It rests again, with nothing left running: the next message ends the turn.
    broker.message("bench", "chat", "Done.", false).unwrap();
    let result = tokio::time::timeout(Duration::from_secs(20), task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(result.unwrap().0, "complete");
}

fn fixture(folder: &std::path::Path, gate: &std::path::Path, question: bool) -> Process {
    let script = folder.join("provider.ps1");
    std::fs::write(&script, FIXTURE).unwrap();
    let exe = crate::providers::Executable {
        provider: "codex".into(),
        program: "powershell.exe".into(),
        prefix: vec![],
        wsl: None,
    };
    let mut command = exe.command();
    command
        .args(["-NoProfile", "-NonInteractive", "-File"])
        .arg(script)
        .env("STUDIO_TEST_GATE", gate)
        .env("STUDIO_TEST_TURNS", "0")
        .env("STUDIO_TEST_QUESTION", question.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = command.spawn().unwrap();
    Process::new(exe, child, "fixture".into(), String::new()).unwrap()
}

#[tokio::test]
async fn native_run_survives_two_hours_and_still_completes_or_cancels() {
    for waiting_for_answer in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let gate = folder.path().join("finish");
        let mut process = fixture(folder.path(), &gate, waiting_for_answer);
        let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
        let channel = EventSink::new(move |event| events.send(event).map_err(|e| e.to_string()));
        let request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","instructions":""},"messages":[{"role":"user","text":"Controlled timer test"}]})).unwrap();
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        let mut task = tokio::spawn(async move {
            let mut questions = Questions::default()
                .open(&request.run_id, None, channel.clone())
                .unwrap();
            let result = run(
                &mut process,
                &request,
                Some(&channel),
                cancel,
                &mut questions,
                None,
                false,
            )
            .await;
            let alive = process.alive() && process.healthy;
            process.kill().await;
            (result, alive)
        });
        let mut question_pending = false;
        tokio::time::timeout(Duration::from_secs(15), async {
            while let Some(event) = received.recv().await {
                match event {
                    RunEvent::Question { question, .. } => {
                        question_pending = question.status == "pending"
                    }
                    RunEvent::Progress { text, .. } if text == "READY1" => break,
                    _ => {}
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(question_pending, waiting_for_answer);
        tokio::time::pause();
        tokio::time::advance(Duration::from_secs(7200)).await;
        tokio::time::resume();
        tokio::select! {
            result = &mut task => panic!("The native run expired after two simulated hours: {result:?}"),
            _ = tokio::time::sleep(Duration::from_millis(50)) => {}
        }
        if waiting_for_answer {
            stop.cancel();
        } else {
            std::fs::write(gate, "complete").unwrap();
        }
        let (result, alive) = tokio::time::timeout(Duration::from_secs(10), task)
            .await
            .unwrap()
            .unwrap();
        let result = result.unwrap();
        assert_eq!(
            result.0,
            if waiting_for_answer {
                "cancelled"
            } else {
                "complete"
            }
        );
        assert_eq!(result.1, "READY1");
        assert!(
            alive,
            "a confirmed interrupt or completion leaves the process usable for the next reply"
        );
        if !waiting_for_answer {
            let mut usage = None;
            while let Ok(event) = received.try_recv() {
                if let RunEvent::Usage { usage: reading } = event {
                    usage = Some(reading);
                }
            }
            let usage = usage.expect("Billing estimate must survive the native protocol loop");
            assert_eq!(usage.session_credits, Some(1.25));
            // A new thread's first reply used all of it.
            assert_eq!(usage.reply_credits, Some(1.25));
            let own = usage.own.expect("the reply's own tokens");
            assert_eq!((own.input, own.cached_input, own.output), (10, 4, 2));
            assert_eq!(usage.session_cost_usd, Some(0.25));
            assert_eq!(usage.cost_usd, None);
        }
    }
}

#[tokio::test]
async fn a_parked_process_serves_the_next_reply_without_restarting_the_thread() {
    let folder = tempfile::tempdir().unwrap();
    let gate = folder.path().join("finish");
    std::fs::write(&gate, "open").unwrap();
    let mut process = fixture(folder.path(), &gate, false);
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| events.send(event).map_err(|e| e.to_string()));
    let request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","instructions":""},"messages":[{"role":"user","text":"First"}]})).unwrap();
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let first = run(
        &mut process,
        &request,
        Some(&channel),
        CancellationToken::new(),
        &mut questions,
        None,
        false,
    )
    .await
    .unwrap();
    assert_eq!(first, ("complete".into(), "READY1".into()));
    assert_eq!(process.thread, "fixture");
    assert_eq!(process.reported_model.as_deref(), Some("fixture-model"));
    process.turns += 1;
    process.park();
    process.claim().await;
    let mut second_request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","instructions":""},"messages":[{"role":"user","text":"First"},{"role":"assistant","text":"READY1"},{"role":"user","text":"Second"}]})).unwrap();
    second_request.native_session = None;
    let mut questions = Questions::default()
        .open(&second_request.run_id, None, channel.clone())
        .unwrap();
    let second = run(
        &mut process,
        &second_request,
        Some(&channel),
        CancellationToken::new(),
        &mut questions,
        None,
        true,
    )
    .await
    .unwrap();
    assert_eq!(second, ("complete".into(), "READY2".into()));
    assert!(process.alive() && process.healthy);
    let mut models = vec![];
    let mut hooks = vec![];
    let mut readings = vec![];
    while let Ok(event) = received.try_recv() {
        if let RunEvent::Tool { ref tool } = event {
            if tool.category == "hook" {
                hooks.push(tool.clone());
            }
        }
        if let RunEvent::Usage { usage } = event {
            models.push(usage.model.clone());
            if usage.session_credits.is_some() {
                readings.push(usage);
            }
        }
    }
    // Each reply counts only what its own turn added to the thread's running totals.
    let [first, second] = &readings[..] else {
        panic!("one estimate per reply: {readings:?}")
    };
    assert_eq!((first.input, second.input), (Some(10), Some(20)));
    for reading in [first, second] {
        let own = reading.own.as_ref().expect("the reply's own tokens");
        assert_eq!((own.input, own.cached_input, own.output), (10, 4, 2));
        assert_eq!(reading.reply_credits, Some(1.25));
    }
    assert_eq!(second.session_credits, Some(2.5));
    assert!(
        models.iter().all(|m| m.as_deref() == Some("fixture-model")),
        "the reused thread keeps reporting its model: {models:?}"
    );
    assert_eq!(hooks.len(), 4);
    assert_eq!(hooks[0].status, "running");
    assert_eq!(hooks[1].status, "complete");
    assert_eq!(hooks[2].status, "blocked");
    assert_eq!(hooks[3].status, "blocked");
    let metadata = serde_json::to_string(&hooks).unwrap();
    for excluded in ["PRIVATE_HOOK_OUTPUT", "foreign-hook", "stale-hook"] {
        assert!(!metadata.contains(excluded));
    }
    process.kill().await;
}

#[tokio::test]
async fn default_reasoning_runs_every_reply_at_the_level_the_profile_configures() {
    let folder = tempfile::tempdir().unwrap();
    let gate = folder.path().join("finish");
    std::fs::write(&gate, "open").unwrap();
    std::fs::write(folder.path().join("configured-effort"), "low").unwrap();
    let mut process = fixture(folder.path(), &gate, false);
    let channel = EventSink::new(|_| Ok(()));
    let reply = |text: &str, reasoning: &str| -> RunRequest {
        serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","reasoning":reasoning,"instructions":""},"messages":[{"role":"user","text":text}]})).unwrap()
    };
    // Default on a new thread: the level Codex starts it at, the profile's.
    let first = reply("First", "");
    let mut questions = Questions::default()
        .open(&first.run_id, None, channel.clone())
        .unwrap();
    let result = run(
        &mut process,
        &first,
        Some(&channel),
        CancellationToken::new(),
        &mut questions,
        None,
        false,
    )
    .await
    .unwrap();
    assert_eq!(result.0, "complete");
    assert_eq!(process.default_effort.as_deref(), Some("low"));
    // The same process serves the next replies at the same level, unless the chat picks one.
    for (text, reasoning) in [("Second", ""), ("Third", "high")] {
        process.turns += 1;
        process.park();
        process.claim().await;
        let next = reply(text, reasoning);
        let mut questions = Questions::default()
            .open(&next.run_id, None, channel.clone())
            .unwrap();
        let result = run(
            &mut process,
            &next,
            Some(&channel),
            CancellationToken::new(),
            &mut questions,
            None,
            true,
        )
        .await
        .unwrap();
        assert_eq!(result.0, "complete");
    }
    process.kill().await;
    let efforts = std::fs::read_to_string(folder.path().join("efforts")).unwrap();
    assert_eq!(
        efforts.lines().collect::<Vec<_>>(),
        ["low|low", "low|low", "high|high"]
    );
}

#[tokio::test]
async fn a_usage_limit_keeps_the_thread_for_the_reply_after_the_reset() {
    let folder = tempfile::tempdir().unwrap();
    let gate = folder.path().join("finish");
    std::fs::write(&gate, "open").unwrap();
    std::fs::write(folder.path().join("limit"), "once").unwrap();
    let mut process = fixture(folder.path(), &gate, false);
    let (events, _received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| events.send(event).map_err(|e| e.to_string()));
    let request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","instructions":""},"messages":[{"role":"user","text":"First"}]})).unwrap();
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let refused = run(
        &mut process,
        &request,
        Some(&channel),
        CancellationToken::new(),
        &mut questions,
        None,
        false,
    )
    .await;
    assert_eq!(
        refused.unwrap_err(),
        "You've hit your usage limit. Try again at 3:05 PM."
    );
    // Codex refused that turn alone: the server waits with its thread loaded, so it parks.
    assert!(process.alive() && process.healthy && process.limited);
    process.limited = false;
    process.turns += 1;
    process.park();
    process.claim().await;
    let next: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","instructions":""},"messages":[{"role":"user","text":"First"},{"role":"assistant","text":""},{"role":"user","text":"Continue where you left off."}]})).unwrap();
    let mut questions = Questions::default()
        .open(&next.run_id, None, channel.clone())
        .unwrap();
    let continued = run(
        &mut process,
        &next,
        Some(&channel),
        CancellationToken::new(),
        &mut questions,
        None,
        true,
    )
    .await
    .unwrap();
    assert_eq!(continued, ("complete".into(), "READY2".into()));
    assert!(process.alive() && process.healthy && !process.limited);
    process.kill().await;
}
