use super::*;

const PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aX1sAAAAASUVORK5CYII=";

fn request() -> RunRequest {
    let image = |name: &str| json!({"id":uuid::Uuid::new_v4(),"name":name,"mediaType":"image/png","data":PNG});
    serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"gemini","model":"gemini-4-neon","reasoning":"low","instructions":""},"messages":[
        {"role":"user","text":"Earlier","images":[image("earlier.png")]},
        {"role":"assistant","text":"Seen"},
        {"role":"user","text":"What color?","images":[image("now.png")]}
    ]}))
    .unwrap()
}

#[test]
fn the_prompt_is_the_conversation_then_its_images_as_image_blocks() {
    let request = request();
    request.validate().unwrap();
    let blocks = prompt(&request);
    let kinds: Vec<_> = blocks.iter().map(|b| b["type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["text", "text", "image", "image"]);
    assert_eq!(blocks[0]["text"], request.prompt());
    assert!(!blocks[0]["text"].as_str().unwrap().contains(PNG));
    assert!(blocks[1]["text"]
        .as_str()
        .unwrap()
        .contains("conversation message 1"));
    assert_eq!(
        blocks[2],
        json!({"type":"image","mimeType":"image/png","data":PNG})
    );
    // Restricted background work never takes images.
    let mut background = request.clone();
    background.conversation_only = true;
    assert!(background.validate().is_err());
}

#[test]
fn the_model_is_selected_as_antigravity_names_its_variants() {
    let mut request = request();
    assert_eq!(
        model_id(&request, Some("gemini-4-neon-high")).as_deref(),
        Some("gemini-4-neon-low")
    );
    request.agent.model = "gemini-4-carbon-medium".into();
    assert_eq!(
        model_id(&request, None).as_deref(),
        Some("gemini-4-carbon-medium")
    );
    // Default model: the session's own, at the chosen level, or left alone.
    request.agent.model.clear();
    assert_eq!(
        model_id(&request, Some("gemini-4-hydrogen-high")).as_deref(),
        Some("gemini-4-hydrogen-low")
    );
    request.agent.reasoning.clear();
    assert_eq!(model_id(&request, Some("gemini-4-hydrogen-high")), None);
    assert_eq!(base_model("gemini-4-neon-xhigh"), "gemini-4-neon");
    assert_eq!(base_model("gemini-4-neon"), "gemini-4-neon");
}

#[test]
fn every_agent_request_is_answered_and_failures_name_a_login_that_needs_attention() {
    let permission = agent_request(
        &json!({"jsonrpc":"2.0","id":9,"method":"session/request_permission","params":{"options":[{"optionId":"no","kind":"reject_once"},{"optionId":"yes","kind":"allow_once"}]}}),
    );
    assert_eq!(
        permission["result"]["outcome"],
        json!({"outcome":"selected","optionId":"yes"})
    );
    let none = agent_request(
        &json!({"id":"a","method":"session/request_permission","params":{"options":[{"optionId":"no","kind":"reject_once"}]}}),
    );
    assert_eq!(none["result"]["outcome"]["outcome"], "cancelled");
    let unknown = agent_request(&json!({"id":10,"method":"fs/read_text_file","params":{}}));
    assert_eq!(unknown["id"], 10);
    assert_eq!(unknown["error"]["code"], -32601);
    assert_eq!(
        failure(&json!({"code":-32000,"message":"Authentication required"})),
        LOGIN
    );
    assert_eq!(
        failure(&json!({"code":-32602,"message":"Unknown model\u{7}"})),
        "Antigravity could not complete the reply: Unknown model"
    );
    // `agy acp` 1.5.28 on a Starter account, asked for the 3.8 Flash it does not list.
    assert_eq!(
        refused_model(
            &json!({"code":-32602,"message":"Unknown model ID: gemini-3.8-flash-medium"}),
            "gemini-3.8-flash-medium"
        )
        .as_deref(),
        Some("Antigravity does not offer gemini-3.8-flash-medium to this account. Choose another model.")
    );
    assert_eq!(
        refused_model(
            &json!({"code":-32603,"message":"Internal error"}),
            "gemini-4-neon-low"
        ),
        None
    );
}

/// A fake Antigravity that speaks ACP as `agy acp` did when probed, by `STUDIO_TEST_MODE`.
#[cfg(windows)]
mod fixture {
    use super::*;
    use std::process::Stdio;

    const AGENT: &str = r#"
$ErrorActionPreference = 'Stop'
$dir = Split-Path $PSCommandPath
$mode = $env:STUDIO_TEST_MODE
$sid = if ($env:STUDIO_TEST_SESSION) { $env:STUDIO_TEST_SESSION } else { 's1' }
function Say($text) { [Console]::Out.WriteLine($text); [Console]::Out.Flush() }
function Update($update) { Say ('{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"' + $sid + '","update":' + $update + '}}') }
function Finish { Say ('{"jsonrpc":"2.0","id":' + $promptId + ',"result":{"stopReason":"end_turn","usage":{"inputTokens":100,"outputTokens":20,"cachedReadTokens":50,"cachedWriteTokens":0,"thoughtTokens":5,"totalTokens":170}}}') }
$seen = @{}
$promptId = 0
while ($null -ne ($line = [Console]::ReadLine())) {
    $m = $line | ConvertFrom-Json
    if ($null -eq $m.method) {
        Add-Content -LiteralPath (Join-Path $dir 'responses') -Value $line
        $seen[[string]$m.id] = $true
        if ([string]$m.id -eq '80') {
            Update '{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Answered."},"messageId":"step-9"}'
            Finish
            continue
        }
        if ($seen['90'] -and $seen['91']) {
            Update '{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Done."},"messageId":"step-4"}'
            Finish
        }
        continue
    }
    $id = $m.id
    switch ($m.method) {
        'initialize' { Say ('{"jsonrpc":"2.0","id":' + $id + ',"result":{"protocolVersion":1}}') }
        'session/new' {
            Set-Content -LiteralPath (Join-Path $dir 'session.json') -Value $line
            Add-Content -LiteralPath (Join-Path $dir 'calls') -Value 'new'
            if ($mode -eq 'auth') { Say ('{"jsonrpc":"2.0","id":' + $id + ',"error":{"code":-32000,"message":"Authentication required"}}'); continue }
            Say ('{"jsonrpc":"2.0","id":' + $id + ',"result":{"sessionId":"' + $sid + '","models":{"currentModelId":"gemini-4-neon-high"}}}')
            Update '{"sessionUpdate":"usage_update","used":0,"size":1048576}'
        }
        'session/resume' {
            Set-Content -LiteralPath (Join-Path $dir 'session.json') -Value $line
            Add-Content -LiteralPath (Join-Path $dir 'calls') -Value ('resume ' + $m.params.sessionId)
            if ($mode -eq 'missing') { Say ('{"jsonrpc":"2.0","id":' + $id + ',"error":{"code":-32002,"message":"Session not found"}}'); continue }
            Say ('{"jsonrpc":"2.0","id":' + $id + ',"result":{"sessionId":"' + $m.params.sessionId + '","models":{"currentModelId":"gemini-4-neon-high"}}}')
        }
        'session/set_mode' {
            Add-Content -LiteralPath (Join-Path $dir 'calls') -Value ('mode ' + $m.params.modeId)
            Say ('{"jsonrpc":"2.0","id":' + $id + ',"result":{}}')
        }
        'session/set_model' {
            Add-Content -LiteralPath (Join-Path $dir 'calls') -Value ('model ' + $m.params.modelId)
            if ($mode -eq 'error') { Say ('{"jsonrpc":"2.0","id":' + $id + ',"error":{"code":-32602,"message":"Unknown model gemini-9"}}'); continue }
            Say ('{"jsonrpc":"2.0","id":' + $id + ',"result":{}}')
        }
        'session/prompt' {
            if ($mode -eq 'steer' -and $promptId -ne 0) {
                Add-Content -LiteralPath (Join-Path $dir 'calls') -Value ('steer ' + $m.params.prompt[0].text)
                Say ('{"jsonrpc":"2.0","id":' + $promptId + ',"result":{"stopReason":"end_turn","usage":{"inputTokens":40,"outputTokens":4,"cachedReadTokens":0,"cachedWriteTokens":0,"thoughtTokens":1,"totalTokens":44}}}')
                $promptId = $id
                Update '{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Steered."},"messageId":"step-8"}'
                Finish
                continue
            }
            $promptId = $id
            Add-Content -LiteralPath (Join-Path $dir 'calls') -Value ('prompt ' + (($m.params.prompt | ForEach-Object { $_.type }) -join ','))
            Set-Content -LiteralPath (Join-Path $dir 'prompt.json') -Value (ConvertTo-Json -InputObject @($m.params.prompt) -Depth 6 -Compress)
            if ($mode -eq 'exit') { exit 0 }
            if ($mode -eq 'steer') {
                Update '{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Working."},"messageId":"step-7"}'
                continue
            }
            if ($mode -eq 'question') {
                Say ('{"jsonrpc":"2.0","id":80,"method":"elicitation/create","params":{"sessionId":"' + $sid + '","toolCallId":"q","mode":"form","message":"The agent has a question.","requestedSchema":{"type":"object","properties":{"q1":{"type":"string","title":"Red or blue?","oneOf":[{"const":"1","title":"red"},{"const":"2","title":"blue"}]},"q1_other":{"type":"string","title":"Other","description":"Optional free-form answer"}}}}}')
                continue
            }
            if ($mode -eq 'plan') {
                Update '{"sessionUpdate":"tool_call","toolCallId":"p1","name":"write_file","rawInput":{"ArtifactMetadata":{"RequestFeedback":true,"Summary":"Plan","UserFacing":true},"Content":"Plan\\n1. Write notes.txt","Path":"C:\\\\brain\\\\implementation_plan.md"},"status":"in_progress","kind":"edit"}'
                Update '{"sessionUpdate":"tool_call_update","toolCallId":"p1","name":"write_file","rawInput":{"ArtifactMetadata":{"RequestFeedback":true,"Summary":"Plan","UserFacing":true},"Content":"Plan\\n1. Write notes.txt","Path":"C:\\\\brain\\\\implementation_plan.md"},"status":"completed","kind":"edit"}'
                Update '{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Review the plan."},"messageId":"step-6"}'
                Finish
                continue
            }
            if ($mode -eq 'quota') { Say ('{"jsonrpc":"2.0","id":' + $id + ',"error":{"code":-32603,"message":"You have exhausted your quota on this model."}}'); continue }
            Update '{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"Think."},"messageId":"step-1"}'
            Update '{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Looking."},"messageId":"step-2"}'
            Update '{"sessionUpdate":"tool_call","toolCallId":"c1","name":"run_command","args":{"CommandLine":"dir","toolSummary":"List"},"status":"in_progress","kind":"execute"}'
            Update '{"sessionUpdate":"tool_call_update","toolCallId":"c1","name":"run_command","args":{"CommandLine":"dir"},"status":"completed","kind":"execute","rawOutput":{"output":"listing","exit_code":0}}'
            Update '{"sessionUpdate":"usage_update","used":1200,"size":1048576}'
            if ($mode -eq 'cancel') { continue }
            if ($mode -eq 'silent') { Finish; continue }
            if ($mode -eq 'mcp') {
                $server = (Get-Content -LiteralPath (Join-Path $dir 'session.json') -Raw | ConvertFrom-Json).params.mcpServers[0]
                foreach ($conversation in @($sid, 'sub-agent')) {
                    $body = '{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"_meta":{"antigravity.google/conversation_id":"' + $conversation + '"},"name":"visualize","arguments":{"id":"chart","title":"Chart","html":"<p>x</p>","toolSummary":"Draw"}}}'
                    $response = Invoke-WebRequest -UseBasicParsing -Method Post -Uri $server.url -Headers @{ Authorization = $server.headers[0].value } -ContentType 'application/json' -Body $body
                    Add-Content -LiteralPath (Join-Path $dir 'mcp') -Value $response.Content
                }
                Update '{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"<!-- visualize:chart -->"},"messageId":"step-5"}'
                Finish
                continue
            }
            Say '{"jsonrpc":"2.0","id":90,"method":"session/request_permission","params":{"sessionId":"s1","options":[{"optionId":"allow-once","kind":"allow_once"}]}}'
            Say '{"jsonrpc":"2.0","id":91,"method":"fs/read_text_file","params":{"sessionId":"s1","path":"x"}}'
        }
        'session/cancel' { Say ('{"jsonrpc":"2.0","id":' + $promptId + ',"result":{"stopReason":"cancelled"}}') }
    }
}
"#;

    struct Run {
        folder: tempfile::TempDir,
        result: Result<(String, String), String>,
        events: Vec<RunEvent>,
        healthy: bool,
    }
    impl Run {
        fn file(&self, name: &str) -> String {
            std::fs::read_to_string(self.folder.path().join(name)).unwrap_or_default()
        }
    }

    /// Runs a reply against the fake, stopping it once `stop_after` progress text arrived.
    async fn reply(mode: &str, stop_after: Option<&str>) -> Run {
        reply_to(mode, stop_after, request(), "s1").await.0
    }

    /// What a test does while its reply runs, as the window would: steer it with a text once a
    /// progress comment arrived, or answer the first question it asks with form values.
    #[derive(Clone)]
    enum Act {
        Nothing,
        Steer(&'static str, &'static str),
        Answer(Value),
    }

    /// `reply` for `request`, whose session the fake names `session`; the request comes back with
    /// its native session, whose lock it holds until dropped.
    async fn reply_to(
        mode: &str,
        stop_after: Option<&str>,
        request: RunRequest,
        session: &str,
    ) -> (Run, RunRequest) {
        act_on(mode, stop_after, request, session, Act::Nothing).await
    }

    /// `reply_to`, doing `act` while the reply runs.
    async fn act_on(
        mode: &str,
        stop_after: Option<&str>,
        mut request: RunRequest,
        session: &str,
        act: Act,
    ) -> (Run, RunRequest) {
        let folder = tempfile::tempdir().unwrap();
        let script = folder.path().join("agent.ps1");
        std::fs::write(&script, AGENT).unwrap();
        let exe = crate::providers::Executable {
            provider: "gemini".into(),
            program: "powershell.exe".into(),
            prefix: vec![],
            wsl: None,
        };
        let mut command = exe.command();
        command
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&script)
            .env("STUDIO_TEST_MODE", mode)
            .env("STUDIO_TEST_SESSION", session)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut process =
            Process::new(exe, command.spawn().unwrap(), String::new(), String::new()).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let channel = EventSink::new(move |event| tx.send(event).map_err(|e| e.to_string()));
        let cancel = CancellationToken::new();
        let cwd = folder.path().to_string_lossy().into_owned();
        let stop = cancel.clone();
        let mut events = vec![];
        let hub = crate::providers::questions::Questions::default();
        let mut questions = hub.open(&request.run_id, None, channel.clone()).unwrap();
        let run_id = request.run_id.clone();
        let mut acted = None;
        let result = {
            let run = run(
                &mut process,
                &mut request,
                Some(&channel),
                cancel,
                &mut questions,
                &cwd,
            );
            tokio::pin!(run);
            tokio::time::timeout(Duration::from_secs(60), async {
                loop {
                    tokio::select! {
                        result = &mut run => break result,
                        Some(event) = rx.recv() => {
                            if let (Some(text), RunEvent::Progress { text: progress, .. }) = (stop_after, &event) {
                                if progress == text { stop.cancel(); }
                            }
                            match (&act, &event) {
                                (Act::Steer(after, steer), RunEvent::Progress { text: progress, .. }) if progress == after && acted.is_none() => {
                                    let (hub, run_id, input) = (hub.clone(), run_id.clone(), crate::providers::steering::Input { id: uuid::Uuid::new_v4().to_string(), text: steer.to_string() });
                                    acted = Some(tokio::spawn(async move { hub.1.send(&run_id, None, input).await }));
                                }
                                (Act::Answer(content), RunEvent::Elicitation { elicitation }) if elicitation.status == "pending" && acted.is_none() => {
                                    let (hub, run_id, input) = (hub.clone(), run_id.clone(), crate::providers::elicitation::Input { request_id: elicitation.id.clone(), action: Some("accept".into()), content: Some(content.clone()) });
                                    acted = Some(tokio::spawn(async move { hub.2.manage(&run_id, None, input).await.map(|_| ()) }));
                                }
                                _ => {}
                            }
                            events.push(event);
                        }
                    }
                }
            })
            .await
            .expect("the fake Antigravity timed out")
        };
        if let Some(acted) = acted {
            acted.await.unwrap().expect("the act was refused");
        }
        drop(questions);
        drop(channel);
        while let Ok(event) = rx.try_recv() {
            events.push(event);
        }
        let healthy = process.healthy;
        process.kill().await;
        (
            Run {
                folder,
                result,
                events,
                healthy,
            },
            request,
        )
    }

    /// A chat bound to a native session in `root`: one message, or the earlier ones and a new one.
    fn chat(root: &std::path::Path, conversation: &str, messages: &[(&str, &str)]) -> RunRequest {
        let messages: Vec<_> = messages
            .iter()
            .map(|(role, text)| json!({"role":role,"text":text}))
            .collect();
        let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"conversationId":conversation,"agent":{"provider":"gemini","model":"gemini-4-neon","reasoning":"low","instructions":""},"messages":messages})).unwrap();
        request.native_session =
            crate::providers::sessions::Session::prepare(root, &request).unwrap();
        request
    }
    fn sent(run: &Run) -> String {
        run.file("prompt.json")
    }

    #[tokio::test]
    async fn a_chat_resumes_its_session_and_sends_only_what_the_session_lacks() {
        let root = tempfile::tempdir().unwrap();
        let conversation = uuid::Uuid::new_v4().to_string();
        let session = "5b8d2f61-3c4a-4e1b-9f7d-2a6c8e0b1d34";
        let first = chat(root.path(), &conversation, &[("user", "Name a colour")]);
        assert!(!first.native_session.as_ref().unwrap().resumed);
        let (run, first) = reply_to("silent", None, first, session).await;
        assert_eq!(run.result.as_ref().unwrap().0, "complete");
        assert!(run.file("calls").starts_with("new"));
        assert!(sent(&run).contains("Name a colour"));
        drop(first);
        // The next reply resumes that session and sends it the new message alone.
        let second = chat(
            root.path(),
            &conversation,
            &[
                ("user", "Name a colour"),
                ("assistant", "Looking."),
                ("user", "Another one"),
            ],
        );
        let native = second.native_session.as_ref().unwrap();
        assert!(native.resumed);
        assert_eq!(native.id(), session);
        let (run, _) = reply_to("silent", None, second, session).await;
        assert_eq!(run.result.as_ref().unwrap().0, "complete");
        assert!(run.file("calls").starts_with(&format!("resume {session}")));
        assert!(!run.file("calls").contains("new"));
        let prompt = sent(&run);
        assert!(prompt.contains("Another one"));
        assert!(!prompt.contains("Name a colour"), "{prompt}");
        assert!(!run
            .events
            .iter()
            .any(|e| matches!(e, RunEvent::Progress { id, .. } if id == "studio-session-missing")));
    }

    #[tokio::test]
    async fn a_session_antigravity_no_longer_resumes_gives_way_to_one_with_the_saved_messages() {
        let root = tempfile::tempdir().unwrap();
        let conversation = uuid::Uuid::new_v4().to_string();
        let session = "0e7a4c1d-9b2f-4d8a-a6e3-5f1c2b9d7e40";
        let first = chat(root.path(), &conversation, &[("user", "Name a colour")]);
        let (_, first) = reply_to("silent", None, first, session).await;
        drop(first);
        let second = chat(
            root.path(),
            &conversation,
            &[
                ("user", "Name a colour"),
                ("assistant", "Looking."),
                ("user", "Another one"),
            ],
        );
        let (run, second) = reply_to(
            "missing",
            None,
            second,
            "6a1f0b3e-2d4c-4e9b-8f7a-1c3d5e7f9a20",
        )
        .await;
        assert_eq!(run.result.as_ref().unwrap().0, "complete");
        let calls = run.file("calls");
        assert!(calls.starts_with(&format!("resume {session}")), "{calls}");
        assert!(calls.contains("new"), "{calls}");
        assert!(run
            .events
            .iter()
            .any(|e| matches!(e, RunEvent::Progress { id, text, .. } if id == "studio-session-missing" && text == SESSION_MISSING)));
        // The new session takes the saved messages, and the binding follows it.
        let prompt = sent(&run);
        assert!(
            prompt.contains("Name a colour") && prompt.contains("Another one"),
            "{prompt}"
        );
        drop(second);
        let third = chat(
            root.path(),
            &conversation,
            &[
                ("user", "Name a colour"),
                ("assistant", "Looking."),
                ("user", "Another one"),
                ("assistant", "Looking."),
                ("user", "A third"),
            ],
        );
        assert_eq!(
            third.native_session.as_ref().unwrap().id(),
            "6a1f0b3e-2d4c-4e9b-8f7a-1c3d5e7f9a20"
        );
    }

    /// A chat that has another worktree says that it goes on with all its session holds once Antigravity took that on.
    #[tokio::test]
    async fn a_chat_says_where_its_session_goes_on_once_it_does() {
        use crate::worktrees::{names::Names, Place};
        let (own, one, two) = ("C:/trees/app/fix", "C:/trees/app/1", "C:/trees/app/2");
        let session = "7c2d9e10-4b3a-4f6c-8d1e-2a5b7c9d0e13";
        for (mode, says) in [
            ("silent", "studio-moved"),
            ("missing", "studio-session-missing"),
        ] {
            let root = tempfile::tempdir().unwrap();
            let app = crate::App::headless(root.path());
            let conversation = uuid::Uuid::new_v4().to_string();
            let works_at = |at: &str, messages: &[(&str, &str)]| {
                let messages = messages.iter();
                let messages = messages.map(|(role, text)| json!({"role": role, "text": text}));
                let request = json!({"runId": uuid::Uuid::new_v4(), "conversationId": conversation,
                    "agent": {"provider": "gemini", "model": "gemini-4-neon", "instructions": ""},
                    "messages": messages.collect::<Vec<_>>()});
                let mut request: RunRequest = serde_json::from_value(request).unwrap();
                let place = json!({"computerId": "pc", "environmentId": "pc", "path": own});
                request.location = serde_json::from_value(place).ok();
                let names = Names::new(&Place::Here, own, at, &[one.into()]);
                request.names = names.map(std::sync::Arc::new);
                let session = crate::providers::sessions::Session::prepare(root.path(), &request);
                request.native_session = session.unwrap();
                request
            };
            let asked = ("user", "Name a colour");
            let first = works_at(one, &[asked]);
            drop(reply_to("silent", None, first, session).await);
            let mut second = works_at(two, &[asked, ("assistant", "Blue."), ("user", "More")]);
            let mut native = second.native_session.take().unwrap();
            native.prepare_transfer(&app, &second).await.unwrap();
            assert!(native.resumed && native.took_another());
            second.native_session = Some(native);
            let (run, _) =
                reply_to(mode, None, second, "8d3e0f21-5c4b-4a7d-9e2f-3b6c8d0e1f24").await;
            let told = run.events.iter().filter_map(|event| match event {
                RunEvent::Progress { id, .. } if id.starts_with("studio-") => Some(id.as_str()),
                _ => None,
            });
            assert_eq!(told.collect::<Vec<_>>(), [says]);
        }
    }

    #[tokio::test]
    async fn a_reply_opens_its_session_selects_its_model_and_answers_after_its_last_call() {
        let run = reply("answer", None).await;
        assert_eq!(
            run.result.as_ref().unwrap(),
            &("complete".to_string(), "Done.".to_string())
        );
        assert!(run.healthy);
        let session: Value = serde_json::from_str(&run.file("session.json")).unwrap();
        assert_eq!(
            session["params"]["cwd"],
            run.folder.path().to_string_lossy().as_ref()
        );
        // Agent Studio's tools, loaded with the session, and their guidance as system text.
        assert_eq!(session["params"]["mcpServers"][0]["type"], "http");
        assert_eq!(
            session["params"]["_meta"]["antigravity"]["eagerMcpServers"],
            json!(["agent_studio"])
        );
        let system = session["params"]["_meta"]["antigravity"]["systemPrompt"]["append"]
            .as_str()
            .unwrap();
        assert!(system.contains(crate::providers::sent_files::GUIDANCE));
        assert!(system.contains(crate::console::GUIDANCE));
        assert_eq!(
            run.file("calls").lines().collect::<Vec<_>>(),
            [
                "new",
                "mode accept-edits",
                "model gemini-4-neon-low",
                "prompt text,text,image,image"
            ]
        );
        // The permission request took its allowing option; anything else was refused.
        let responses: Vec<Value> = run
            .file("responses")
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(
            responses[0]["result"]["outcome"],
            json!({"outcome":"selected","optionId":"allow-once"})
        );
        assert_eq!(responses[1]["error"]["code"], -32601);
        // Thoughts, the comment before the call, the call, the context and the answer.
        assert!(run
            .events
            .iter()
            .any(|e| matches!(e, RunEvent::Reasoning { text, .. } if text == "Think.")));
        assert!(run
            .events
            .iter()
            .any(|e| matches!(e, RunEvent::Progress { text, .. } if text == "Looking.")));
        assert!(run.events.iter().any(
            |e| matches!(e, RunEvent::Tool { tool } if tool.status == "complete" && tool.command() == Some("dir"))
        ));
        assert!(run.events.iter().any(|e| matches!(e, RunEvent::Usage { usage } if usage.context_input == Some(1200) && usage.context_window == Some(1048576) && usage.model.as_deref() == Some("gemini-4-neon"))));
        assert!(run.events.iter().any(|e| matches!(e, RunEvent::Usage { usage } if usage.input == Some(100) && usage.cached_input == Some(50) && usage.output == Some(20) && usage.context_input == Some(1200))));
        assert!(matches!(run.events.last(), Some(RunEvent::Text { text }) if text == "Done."));
    }

    #[tokio::test]
    async fn the_parent_session_alone_shows_a_visual_through_agent_studios_server() {
        let run = reply("mcp", None).await;
        assert_eq!(run.result.as_ref().unwrap().0, "complete");
        let answers: Vec<Value> = run
            .file("mcp")
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(answers[0]["result"]["isError"], false);
        assert!(answers[0]["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("<!-- visualize:chart -->"));
        assert_eq!(answers[1]["result"]["isError"], true);
        assert!(answers[1]["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("parent conversation"));
        let visuals: Vec<_> = run
            .events
            .iter()
            .filter(|e| matches!(e, RunEvent::Visualization { .. }))
            .collect();
        assert_eq!(visuals.len(), 1);
    }

    #[tokio::test]
    async fn a_turn_that_ends_on_a_call_answers_with_its_last_text() {
        let run = reply("silent", None).await;
        assert_eq!(
            run.result.unwrap(),
            ("complete".to_string(), "Looking.".to_string())
        );
        assert!(matches!(run.events.last(), Some(RunEvent::Text { text }) if text == "Looking."));
    }

    #[tokio::test]
    async fn stop_cancels_the_session_in_band_and_keeps_the_process_well() {
        let run = reply("cancel", Some("Looking.")).await;
        assert_eq!(run.result.unwrap().0, "cancelled");
        assert!(run.healthy);
    }

    #[tokio::test]
    async fn a_question_antigravity_asks_waits_for_the_users_answer_in_its_form() {
        let (run, _) = act_on(
            "question",
            None,
            request(),
            "s1",
            Act::Answer(json!({"q1":"2"})),
        )
        .await;
        assert_eq!(run.result.as_ref().unwrap().0, "complete");
        let statuses: Vec<_> = run
            .events
            .iter()
            .filter_map(|e| match e {
                RunEvent::Elicitation { elicitation } => Some((
                    elicitation.status.as_str(),
                    elicitation.server_name.as_str(),
                )),
                _ => None,
            })
            .collect();
        assert_eq!(
            statuses,
            [("pending", "Antigravity"), ("accepted", "Antigravity")]
        );
        // Antigravity receives the answer as the form values, by the request it asked with.
        let answer: Value = run
            .file("responses")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .find(|value| value["id"] == 80)
            .unwrap();
        assert_eq!(
            answer["result"],
            json!({"action":"accept","content":{"q1":"2"}})
        );
        assert!(run.file("calls").contains("prompt "));
    }

    #[tokio::test]
    async fn a_steer_goes_as_a_prompt_the_running_turn_takes_and_their_counts_add_up() {
        let (run, _) = act_on(
            "steer",
            None,
            request(),
            "s1",
            Act::Steer("Working.", "Also say hi"),
        )
        .await;
        assert_eq!(run.result.as_ref().unwrap().0, "complete");
        assert!(run.file("calls").contains("steer Also say hi"));
        assert!(run.events.iter().any(
            |e| matches!(e, RunEvent::Steering { steering, .. } if steering.text == "Also say hi" && steering.sequence == 1)
        ));
        // Both prompts' counts make the reply's, as Antigravity reports each apart.
        let usage = run
            .events
            .iter()
            .rev()
            .find_map(|e| match e {
                RunEvent::Usage { usage } if usage.input.is_some() => Some(usage.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!((usage.input, usage.output), (Some(140), Some(24)));
        assert!(
            matches!(run.events.last(), Some(RunEvent::Text { text }) if text.contains("Steered."))
        );
    }

    #[tokio::test]
    async fn plan_mode_plans_in_antigravitys_mode_and_shows_its_plan_for_review() {
        let mut planning = request();
        planning.agent.plan_mode = true;
        planning.validate().unwrap();
        let (run, _) = act_on("plan", None, planning, "s1", Act::Nothing).await;
        assert_eq!(run.result.as_ref().unwrap().0, "complete");
        assert!(run.file("calls").lines().any(|line| line == "mode plan"));
        let plans: Vec<_> = run
            .events
            .iter()
            .filter_map(|e| match e {
                RunEvent::ProposedPlan { proposed_plan } => Some(proposed_plan.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(plans.len(), 2);
        assert!(!plans[0].complete && plans[1].complete);
        assert!(plans[1].text.contains("1. Write notes.txt"));
        assert!(
            matches!(run.events.last(), Some(RunEvent::Text { text }) if text == "Review the plan.")
        );
    }

    #[tokio::test]
    async fn a_turn_stopped_at_the_quota_shows_antigravitys_line_as_its_limit() {
        let run = reply("quota", None).await;
        let line = "You have exhausted your quota on this model.";
        assert_eq!(run.result.unwrap_err(), line);
        assert!(run.events.iter().any(
            |e| matches!(e, RunEvent::UsageLimit { usage_limit } if usage_limit.text == line)
        ));
    }

    #[tokio::test]
    async fn an_agent_that_ends_or_refuses_fails_the_reply() {
        let ended = reply("exit", None).await;
        assert_eq!(ended.result.unwrap_err(), ENDED);
        assert!(!ended.healthy);
        // A model the account's plan does not list is named with what to do.
        let refused = reply("error", None).await;
        assert_eq!(
            refused.result.unwrap_err(),
            "Antigravity does not offer gemini-4-neon-low to this account. Choose another model."
        );
        let login = reply("auth", None).await;
        assert_eq!(login.result.unwrap_err(), LOGIN);
    }
}

/// The installed Antigravity and the production loop: it sees an attached image, reports its
/// context, and shows a file it made through Agent Studio's server without being told to.
#[tokio::test]
#[ignore = "Opt-in real Antigravity replies using the existing login; uses subscription capacity."]
async fn installed_antigravity_sees_an_image_reports_context_and_shows_a_file_unprompted() {
    const BLUE: &str = "iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAlC+aJAAAAeElEQVR4nO3PQQkAMAzAwAqbf1uriD2OQSACLjPn/p0XNKAFDWhBA1rQgBY0oAUNaEEDWtCAFjSgBQ1oQQNa0IAWNKAFDWhBA1rQgBY0oAUNaEEDWtCAFjSgBQ1oQQNa0IAWNKAFDWhBA1rQgBY0oAUNaEEDWvDWAhVesR5F9DxlAAAAAElFTkSuQmCC";
    let reply = |text: &str, image: bool| {
        let mut message = json!({"role":"user","text":text});
        if image {
            message["images"] = json!([{"id":uuid::Uuid::new_v4(),"name":"square.png","mediaType":"image/png","data":BLUE}]);
        }
        let request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"gemini","model":"gemini-4-hydrogen","reasoning":"low","instructions":""},"messages":[message]})).unwrap();
        request.validate().unwrap();
        request
    };
    async fn answer(mut request: RunRequest) -> (Result<(String, String), String>, Vec<RunEvent>) {
        let root = tempfile::tempdir().unwrap();
        let exe = crate::providers::resolve("gemini").await.unwrap();
        let mut command = crate::providers::chat_command(&request, root.path(), &exe)
            .await
            .unwrap();
        let cwd = command
            .as_std()
            .get_current_dir()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let mut process =
            Process::new(exe, command.spawn().unwrap(), String::new(), String::new()).unwrap();
        let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
        let channel = EventSink::new(move |event| {
            let _ = tx.send(event);
            Ok(())
        })
        .with_outputs(crate::tool_output::Recorder::detached(&request.run_id));
        let mut questions = crate::providers::questions::Questions::default()
            .open(&request.run_id, None, channel.clone())
            .unwrap();
        let result = tokio::time::timeout(
            Duration::from_secs(300),
            run(
                &mut process,
                &mut request,
                Some(&channel),
                CancellationToken::new(),
                &mut questions,
                &cwd,
            ),
        )
        .await
        .expect("Installed Antigravity test timed out");
        process.kill().await;
        drop(channel);
        let mut events = vec![];
        while let Ok(event) = received.try_recv() {
            events.push(event);
        }
        (result, events)
    }
    let (result, events) = answer(reply(
        "This is an Agent Studio integration test. Run no tool. In one word, what color is the attached image?",
        true,
    ))
    .await;
    let (status, text) = result.expect("Antigravity failed");
    assert_eq!(status, "complete");
    assert!(text.to_lowercase().contains("blue"), "{text}");
    assert!(events.iter().any(|e| matches!(e, RunEvent::Usage { usage } if usage.context_input.is_some() && usage.context_window.is_some())));
    let (result, events) = answer(reply(
        "Make a small PNG of a red circle in the current folder with PowerShell and show it to me.",
        false,
    ))
    .await;
    assert_eq!(result.expect("Antigravity failed").0, "complete");
    assert!(
        events
            .iter()
            .any(|e| matches!(e, RunEvent::SentFiles { .. })),
        "The reply showed no file"
    );
}

/// The installed Antigravity and the production loop across replies: a chat's next reply resumes
/// its session and sends it only the new message, so what it recalls came from the session, and a
/// reply stopped at its first call is cancelled in-band with its process well.
#[tokio::test]
#[ignore = "Opt-in real Antigravity replies using the existing login; uses subscription capacity."]
async fn installed_antigravity_resumes_its_session_and_stops_in_band() {
    let bindings = tempfile::tempdir().unwrap();
    let runtime = tempfile::tempdir().unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let chat = |messages: &[(&str, &str)]| -> RunRequest {
        let messages: Vec<_> = messages
            .iter()
            .map(|(role, text)| json!({"role":role,"text":text}))
            .collect();
        let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"conversationId":conversation,"agent":{"provider":"gemini","model":"gemini-4-hydrogen","reasoning":"low","instructions":""},"messages":messages})).unwrap();
        request.validate().unwrap();
        request.native_session =
            crate::providers::sessions::Session::prepare(bindings.path(), &request).unwrap();
        request
    };
    async fn reply(
        mut request: RunRequest,
        runtime: &std::path::Path,
        stop_at_call: bool,
    ) -> (Result<(String, String), String>, Vec<RunEvent>, bool) {
        let exe = crate::providers::resolve("gemini").await.unwrap();
        let mut command = crate::providers::chat_command(&request, runtime, &exe)
            .await
            .unwrap();
        let cwd = command
            .as_std()
            .get_current_dir()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let mut process =
            Process::new(exe, command.spawn().unwrap(), String::new(), String::new()).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let channel = EventSink::new(move |event| {
            let _ = tx.send(event);
            Ok(())
        })
        .with_outputs(crate::tool_output::Recorder::detached(&request.run_id));
        let mut questions = crate::providers::questions::Questions::default()
            .open(&request.run_id, None, channel.clone())
            .unwrap();
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        let mut events = vec![];
        let result = {
            let run = run(
                &mut process,
                &mut request,
                Some(&channel),
                cancel,
                &mut questions,
                &cwd,
            );
            tokio::pin!(run);
            tokio::time::timeout(Duration::from_secs(300), async {
                loop {
                    tokio::select! {
                        result = &mut run => break result,
                        Some(event) = rx.recv() => {
                            if stop_at_call && matches!(event, RunEvent::Tool { .. }) { stop.cancel(); }
                            events.push(event);
                        }
                    }
                }
            })
            .await
            .expect("Installed Antigravity test timed out")
        };
        let healthy = process.healthy;
        process.kill().await;
        drop(questions);
        drop(channel);
        while let Ok(event) = rx.try_recv() {
            events.push(event);
        }
        (result, events, healthy)
    }
    let remember = "This is an Agent Studio integration test. Run no tool. Remember the word MAPLE for later, and reply with only OK.";
    let (result, _, _) = reply(chat(&[("user", remember)]), runtime.path(), false).await;
    assert_eq!(result.expect("Antigravity failed").0, "complete");
    let recall = "Run no tool. Which word did I ask you to remember? Reply with only that word.";
    let second = chat(&[("user", remember), ("assistant", "OK"), ("user", recall)]);
    assert!(second.native_session.as_ref().unwrap().resumed);
    let (result, events, _) = reply(second, runtime.path(), false).await;
    let (status, text) = result.expect("Antigravity failed");
    assert_eq!(status, "complete");
    assert!(text.to_uppercase().contains("MAPLE"), "{text}");
    assert!(!events
        .iter()
        .any(|e| matches!(e, RunEvent::Progress { id, .. } if id == "studio-session-missing")));
    let wait = "Run the shell command ping -n 30 127.0.0.1 and wait for it to finish, then reply with only DONE.";
    let third = chat(&[
        ("user", remember),
        ("assistant", "OK"),
        ("user", recall),
        ("assistant", "MAPLE"),
        ("user", wait),
    ]);
    let (result, _, healthy) = reply(third, runtime.path(), true).await;
    assert_eq!(result.expect("Antigravity failed").0, "cancelled");
    assert!(
        healthy,
        "Antigravity did not confirm the cancel within five seconds"
    );
}
