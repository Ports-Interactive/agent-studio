//! Gemini chats over Antigravity's Agent Client Protocol (`agy acp`, pull request #6): one process
//! per reply, which opens the chat's session (`session/new`) or, once the chat has one, resumes it
//! (`session/resume`, bound host-locally by `sessions`), sends what the session lacks with images
//! as image blocks, reports its context, thoughts, plan and tool calls as it goes, and calls Agent
//! Studio's own tools through a loopback MCP server (`gemini_mcp`). Restricted background work
//! keeps print mode, which takes text alone: no images, no session and none of our tools.
use super::sent_files::{FileSender, Staging};
use super::visualize::Visualizer;
use super::RunRequest;
use crate::pool::{Line, Process, INTERRUPT_GRACE};
use crate::protocol::{Decoder, RunEvent};
use crate::runner::EventSink;
use serde_json::{json, Value};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const LOGIN: &str = "Your CLI login needs attention. Open Connections and connect to Gemini before sending a message.";
const ENDED: &str = "Antigravity ended before confirming the response. Try again.";
const SEND_FAILED: &str = "Could not send input to Antigravity.";
/// What the reply says when Antigravity no longer resumes the chat's session.
const SESSION_MISSING: &str = "Antigravity no longer has this chat's earlier session on this computer, so this reply continues from the saved messages. Earlier tool details are not carried over.";

/// The request a reply waits for, one at a time, in this order.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Initialize,
    /// `session/resume` of the chat's bound session, which a refusal turns into `Session`.
    Resume,
    Session,
    Mode,
    Model,
    Prompt,
}

async fn write(process: &mut Process, message: Value) -> Result<(), String> {
    process
        .stdin
        .write_all(format!("{message}\n").as_bytes())
        .await
        .map_err(|_| SEND_FAILED.to_string())
}
async fn send(
    process: &mut Process,
    step: Step,
    method: &str,
    params: Value,
) -> Result<(u64, Step), String> {
    let id = process.next_id;
    process.next_id += 1;
    write(
        process,
        json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),
    )
    .await?;
    Ok((id, step))
}
fn emit(channel: Option<&EventSink>, cancel: &CancellationToken, event: RunEvent) {
    if let Some(channel) = channel {
        if channel.send(event).is_err() {
            cancel.cancel();
        }
    }
}

/// What the session takes: in a chat bound to a native session, what that session lacks (the
/// earlier messages when the session is new, else only what changed since its last reply) and the
/// current message, as Claude's and Codex's sessions take it; otherwise the conversation as text,
/// as print mode took it. The images of every message the session has not seen follow as image
/// blocks, those of earlier messages each after a line naming its message.
fn prompt(request: &RunRequest) -> Vec<Value> {
    let mut blocks = vec![];
    if request.native_session.is_some() {
        if let Some(context) = request.native_context() {
            blocks.push(json!({"type":"text","text":context}));
        }
        blocks.push(json!({"type":"text","text":request.native_user_text()}));
    } else {
        blocks.push(json!({"type":"text","text":request.prompt()}));
    }
    let current = request.messages.len().saturating_sub(1);
    for (index, message) in request.messages.iter().enumerate() {
        if !request.native_image_message(index) {
            continue;
        }
        for (image_index, image) in message.images.iter().enumerate() {
            if index != current {
                blocks.push(json!({"type":"text","text":image.label(index, image_index)}));
            }
            blocks.push(json!({"type":"image","mimeType":image.media_type,"data":image.base64()}));
        }
    }
    blocks
}

/// The model variant to select, if any: the chat's model at its level, or with Default model the
/// session's own model at the chosen level. `current` is the session's model.
fn model_id(request: &RunRequest, current: Option<&str>) -> Option<String> {
    let model = request.agent.model.trim();
    if !model.is_empty() {
        return Some(super::gemini_model(model, &request.agent.reasoning));
    }
    if request.agent.reasoning.is_empty() {
        return None;
    }
    let (base, _) = crate::models::gemini_effort(current?)?;
    Some(format!("{base}-{}", request.agent.reasoning))
}
/// A model as the reply names it: without the level of its variant.
fn base_model(id: &str) -> &str {
    crate::models::gemini_effort(id).map_or(id, |(base, _)| base)
}

/// Answers a request of the agent, so that a turn never waits on Agent Studio. Build mode is full
/// access, so a permission request takes its first allowing option; nothing else is offered.
fn agent_request(value: &Value) -> Value {
    if value["method"] == "session/request_permission" {
        let option = value["params"]["options"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|o| o["kind"].as_str().is_some_and(|k| k.starts_with("allow")))
            .and_then(|o| o["optionId"].as_str());
        let outcome = match option {
            Some(id) => json!({"outcome":"selected","optionId":id}),
            None => json!({"outcome":"cancelled"}),
        };
        return json!({"jsonrpc":"2.0","id":value["id"],"result":{"outcome":outcome}});
    }
    json!({"jsonrpc":"2.0","id":value["id"],"error":{"code":-32601,"message":"Agent Studio does not offer this to Antigravity."}})
}

/// What a refused model selection means: the account's plan does not list that variant, as a
/// Starter account refuses `gemini-3.8-flash-medium` (`-32602 Unknown model ID`, 2026-12-10).
fn refused_model(error: &Value, model: &str) -> Option<String> {
    let message = error["message"].as_str().unwrap_or_default().to_lowercase();
    (error["code"] == -32602 || message.contains("unknown model")).then(|| {
        format!("Antigravity does not offer {model} to this account. Choose another model.")
    })
}
/// Antigravity's line when a refused prompt stopped at the account's quota, from the error's
/// message or its data.
fn quota(error: &Value) -> Option<String> {
    [&error["message"], &error["data"], &error["data"]["message"]]
        .into_iter()
        .filter_map(Value::as_str)
        .find_map(crate::protocol::usage_limit::gemini)
}
/// What a refused request means for the reply.
fn failure(error: &Value) -> String {
    let message: String = error["message"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    let lower = message.to_lowercase();
    // ACP's code for "Authentication required".
    if error["code"] == -32000
        || ["auth", "login", "sign in", "credential"]
            .iter()
            .any(|word| lower.contains(word))
    {
        LOGIN.into()
    } else if message.trim().is_empty() {
        "Antigravity could not complete the reply. Check its login, model access and CLI version."
            .into()
    } else {
        format!("Antigravity could not complete the reply: {message}")
    }
}

/// Adds the token counts of one prompt's response to those of the prompts before it in a reply a
/// steer carried on, which Antigravity reports apart.
fn add_usage(total: &mut Value, usage: &Value) {
    for key in [
        "inputTokens",
        "outputTokens",
        "cachedReadTokens",
        "cachedWriteTokens",
        "thoughtTokens",
        "totalTokens",
    ] {
        if let Some(count) = usage[key].as_u64() {
            total[key] = json!(total[key].as_u64().unwrap_or(0) + count);
        }
    }
}

/// Records the chat's session in its host-local binding (`sessions`), once opened and again once it
/// took this reply's message, as Claude's and Codex's are recorded.
fn bind(request: &RunRequest, session: &str, received: bool) -> Result<(), String> {
    match &request.native_session {
        Some(native) => native.bind(session, received),
        None => Ok(()),
    }
}

/// One reply over `agy acp`: initialize, open a session in `cwd` or resume the chat's own, select
/// accept-edits mode and the model, send the prompt and follow the session until its response.
pub async fn run(
    process: &mut Process,
    request: &mut RunRequest,
    channel: Option<&EventSink>,
    cancel: CancellationToken,
    questions: &mut super::questions::Session,
    cwd: &str,
) -> Result<(String, String), String> {
    let mut decoder = Decoder::default();
    if let Some(began) = channel.and_then(EventSink::began) {
        decoder.time_from(began);
    }
    // Agent Studio's own tools reach a native Antigravity through loopback, and one in WSL, whose
    // loopback is not this computer's, through this program relaying them (`relayed_definition`).
    let mut server = super::gemini_mcp::Server::start().await.ok();
    let mut sender = FileSender::default();
    let mut visualizer = Visualizer::default();
    let staging = Staging::new(&request.run_id, None, channel, cancel.clone());
    let mut session = String::new();
    let mut current: Option<String> = None;
    // The variant `session/set_model` asked for, which a refusal names.
    let mut selected = String::new();
    // Whether the session took this reply's message, which its binding then records.
    let mut received = false;
    let mut calls = 0u64;
    // What `session/new` and `session/resume` carry. A resumed session keeps the guidance it began
    // with: Antigravity ignores a resume's `systemPrompt` (probed with agy 1.5.28).
    let servers: Vec<Value> = server
        .iter()
        .filter_map(|s| match &process.exe.wsl {
            None => Some(s.definition()),
            Some(_) => std::env::current_exe()
                .ok()
                .and_then(|program| crate::reservations::codex_gate::linux_program(&program))
                .map(|program| s.relayed_definition(&program)),
        })
        .collect();
    let studio_tools = !servers.is_empty();
    let mut antigravity =
        json!({"systemPrompt":{"append":request.gemini_system_prompt(studio_tools)}});
    if studio_tools {
        antigravity["eagerMcpServers"] = json!([super::gemini_mcp::NAME]);
    }
    let opening = json!({"cwd":cwd,"mcpServers":servers,"_meta":{"antigravity":antigravity}});
    // Steers sent as prompts of their own while the turn runs, in order, until it takes each.
    let mut steers = std::collections::VecDeque::new();
    // The token counts of the prompts a steered reply went through, added up.
    let mut spent = json!({});
    // Announcing form support makes Antigravity send its questions and MCP forms as
    // `elicitation/create`, which the reply asks the user, rather than asking in chat.
    let mut pending = Some(
        send(
            process,
            Step::Initialize,
            "initialize",
            json!({"protocolVersion":1,"clientCapabilities":{"fs":{"readTextFile":false,"writeTextFile":false},"terminal":false,"elicitation":{"form":{}}}}),
        )
        .await?,
    );
    let mut tool_tick = tokio::time::interval(Duration::from_secs(1));
    tool_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let deadline = tokio::time::sleep(INTERRUPT_GRACE);
    tokio::pin!(deadline);
    let mut cancelling = false;
    loop {
        tokio::select! {
            biased;
            _ = tool_tick.tick() => {
                for event in decoder.tool_tick() { emit(channel, &cancel, event); }
            }
            _ = cancel.cancelled(), if !cancelling => {
                questions.elicitation.close();
                questions.steering.ready(false);
                // Before the prompt there is nothing to interrupt: the process ends.
                if !matches!(pending, Some((_, Step::Prompt))) {
                    process.healthy = false;
                    return Ok(("cancelled".into(), decoder.text));
                }
                cancelling = true;
                if write(process, json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":session}})).await.is_err() {
                    process.healthy = false;
                    return Ok(("cancelled".into(), decoder.text));
                }
                deadline.as_mut().reset(tokio::time::Instant::now() + INTERRUPT_GRACE);
            }
            _ = &mut deadline, if cancelling => {
                // The cancel was never confirmed; the process is ended.
                process.healthy = false;
                return Ok(("cancelled".into(), decoder.text));
            }
            // The user's answer to a question or form Antigravity asked.
            Some(delivery) = questions.elicitation.rx.recv(), if !cancelling => {
                let result = if questions.elicitation.can_deliver(&delivery) {
                    write(process, delivery.payload.clone()).await
                } else {
                    Err("This question is no longer waiting.".into())
                };
                questions.elicitation.delivered(delivery, result);
            }
            // A steer goes as a prompt of its own, which Antigravity takes into the running turn:
            // the prompt before it then answers at once, and this one carries the turn on.
            Some(delivery) = questions.steering.rx.recv(), if !cancelling && matches!(pending, Some((_, Step::Prompt))) => {
                let text = delivery.said("gemini");
                match send(process, Step::Prompt, "session/prompt", json!({"sessionId":session,"prompt":[{"type":"text","text":text}]})).await {
                    Ok((id, _)) => steers.push_back((id, delivery)),
                    Err(error) => {
                        questions.steering.delivered(delivery, Err(error.clone()));
                        process.healthy = false;
                        return Err(error);
                    }
                }
            }
            Some(call) = async { match server.as_mut() { Some(server) => server.calls.recv().await, None => std::future::pending().await } } => {
                calls += 1;
                let parent = !session.is_empty() && call.conversation.as_deref() == Some(session.as_str());
                let arguments = request.said(call.arguments);
                // One that names a worktree the chat worked in before would show another chat's files.
                let (names, cwd) = (request.names.as_ref(), request.folder());
                let refused = names.and_then(|names| names.refuses(&arguments, cwd.as_deref()));
                let (result, event) = match call.name.as_str() {
                    _ if refused.is_some() => (Err(refused.unwrap_or_default()), None),
                    "visualize" if parent => visualizer.mcp(&arguments),
                    "visualize" => (Err("Visualizations must be submitted by the parent conversation.".to_string()), None),
                    _ if !parent => (Err("Files must be sent by the parent conversation.".to_string()), None),
                    name => sender
                        .mcp(name, &arguments, &format!("{name}-{calls}"), &staging)
                        .await
                        .unwrap_or_else(|| (Err(format!("Agent Studio has no tool named {name}.")), None)),
                };
                if let Some(event) = event { emit(channel, &cancel, event); }
                let _ = call.answer.send(match result {
                    Ok(text) => (text, false),
                    Err(error) => (error, true),
                });
            }
            line = process.lines.recv() => {
                let Some(line) = line else {
                    process.healthy = false;
                    return Err(ENDED.into());
                };
                let line = match line {
                    Line::Out(line) => line,
                    Line::Err(line) => {
                        if line.trim().to_lowercase().starts_with("authentication required") {
                            process.healthy = false;
                            return Err(LOGIN.into());
                        }
                        continue;
                    }
                };
                let Ok(value) = serde_json::from_str::<Value>(&line) else { continue };
                if value.get("id").is_some() && value["method"].is_string() {
                    // A question or form the chat's session asks waits for the user's answer.
                    if let Some(answer) = questions.elicitation.acp(&value, &session, !cancelling) {
                        if let Some(response) = answer {
                            write(process, response).await?;
                        }
                        continue;
                    }
                    write(process, agent_request(&value)).await?;
                    continue;
                }
                if let Some(id) = value["id"].as_u64().filter(|_| value.get("method").is_none()) {
                    let Some((_, step)) = pending.filter(|(expected, _)| *expected == id) else { continue };
                    if let Some(error) = value.get("error").filter(|e| !e.is_null()) {
                        if cancelling && step == Step::Prompt {
                            return Ok(("cancelled".into(), decoder.text));
                        }
                        // A session Antigravity no longer resumes gives way to a new one, which
                        // takes the saved messages.
                        if step == Step::Resume {
                            if let Some(native) = request.native_session.as_mut() {
                                native.resume_refused();
                            }
                            emit(channel, &cancel, RunEvent::Progress { id: "studio-session-missing".into(), revision: 1, text: SESSION_MISSING.into() });
                            pending = Some(send(process, Step::Session, "session/new", opening.clone()).await?);
                            continue;
                        }
                        process.healthy = false;
                        if step == Step::Model {
                            if let Some(refused) = refused_model(error, &selected) {
                                return Err(refused);
                            }
                        }
                        // A turn stopped at the account's quota fails with Antigravity's line,
                        // which the reply's limit card shows.
                        if step == Step::Prompt {
                            if let Some(text) = quota(error) {
                                if let Some(event) = decoder.acp_limit(text.clone()) { emit(channel, &cancel, event); }
                                return Err(text);
                            }
                        }
                        return Err(failure(error));
                    }
                    let result = &value["result"];
                    pending = match step {
                        Step::Initialize => match request.native_session.as_ref().filter(|s| s.resumed) {
                            Some(native) => {
                                let mut resume = opening.clone();
                                resume["sessionId"] = json!(native.id());
                                Some(send(process, Step::Resume, "session/resume", resume).await?)
                            }
                            None => Some(send(process, Step::Session, "session/new", opening.clone()).await?),
                        },
                        Step::Resume | Step::Session => {
                            session = match result["sessionId"].as_str() {
                                Some(id) => id.into(),
                                // A resume may answer without naming the session it resumed.
                                None if step == Step::Resume => request.native_session.as_ref().map(|s| s.id().to_string()).unwrap_or_default(),
                                None => return Err("Antigravity did not open a session.".into()),
                            };
                            if step == Step::Resume {
                                let native = request.native_session.as_ref();
                                let says = native.and_then(|own| own.says(request.messages.len()));
                                if let Some((id, text)) = says {
                                    emit(channel, &cancel, RunEvent::Progress { id: id.into(), revision: 1, text });
                                }
                            }
                            current = result["models"]["currentModelId"].as_str().map(String::from);
                            if let Err(error) = bind(request, &session, false) {
                                process.healthy = false;
                                return Err(error);
                            }
                            // Plan mode writes Antigravity's plan for review and changes nothing.
                            let mode = if request.agent.plan_mode { "plan" } else { "accept-edits" };
                            Some(send(process, Step::Mode, "session/set_mode", json!({"sessionId":session,"modeId":mode})).await?)
                        }
                        Step::Mode => {
                            let model = model_id(request, current.as_deref());
                            decoder.reported_model(model.as_deref().or(current.as_deref()).map(base_model));
                            match model {
                                Some(model) => {
                                    selected.clone_from(&model);
                                    Some(send(process, Step::Model, "session/set_model", json!({"sessionId":session,"modelId":model})).await?)
                                }
                                None => Some(send(process, Step::Prompt, "session/prompt", json!({"sessionId":session,"prompt":prompt(request)})).await?),
                            }
                        }
                        Step::Model => Some(send(process, Step::Prompt, "session/prompt", json!({"sessionId":session,"prompt":prompt(request)})).await?),
                        Step::Prompt => {
                            if !received {
                                received = true;
                                bind(request, &session, true)?;
                            }
                            add_usage(&mut spent, &result["usage"]);
                            let reason = result["stopReason"].as_str().unwrap_or_default();
                            // A steer took the turn over: the prompt before it answered, and the
                            // steer's prompt carries the reply on.
                            let steer = if !cancelling && reason == "end_turn" { steers.pop_front() } else { None };
                            if let Some((steered, delivery)) = steer {
                                questions.steering.delivered(delivery, Ok(()));
                                Some((steered, Step::Prompt))
                            } else {
                            questions.steering.ready(false);
                            let event = decoder.acp_result(&json!({"stopReason":reason,"usage":spent}));
                            emit(channel, &cancel, event);
                            if cancelling || reason == "cancelled" {
                                return Ok(("cancelled".into(), decoder.text));
                            }
                            if reason != "end_turn" {
                                if let Some(text) = crate::protocol::usage_limit::gemini(&decoder.text) {
                                    if let Some(event) = decoder.acp_limit(text.clone()) { emit(channel, &cancel, event); }
                                    return Err(text);
                                }
                                return Err(format!("Antigravity ended the response early ({reason})."));
                            }
                            if decoder.text.trim().is_empty() && !visualizer.has_visuals() && !sender.has_files() {
                                return Err("The CLI finished without a text response. Check Connections or try another model.".into());
                            }
                            emit(channel, &cancel, RunEvent::Text { text: decoder.text.clone() });
                            return Ok(("complete".into(), decoder.text));
                            }
                        }
                    };
                    // While a prompt runs the user may steer it.
                    if matches!(pending, Some((_, Step::Prompt))) {
                        questions.steering.ready(true);
                    }
                    continue;
                }
                if !session.is_empty() && value["method"] == "session/update" && value["params"]["sessionId"] == session.as_str() {
                    // What the session reports once the prompt went out shows it took the message.
                    if !received && matches!(pending, Some((_, Step::Prompt))) {
                        received = true;
                        bind(request, &session, true)?;
                    }
                    let events = decoder.decode_acp(&value["params"]["update"]);
                    if let Some(channel) = channel { channel.takes(&mut decoder); }
                    for event in events { emit(channel, &cancel, event); }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "gemini_acp_tests.rs"]
mod tests;
