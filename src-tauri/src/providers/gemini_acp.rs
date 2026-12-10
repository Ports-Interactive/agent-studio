//! Gemini chats over Antigravity's Agent Client Protocol (`agy acp`, requested 2026-12-10): one
//! process and session per reply, which takes the conversation as text with its images as image
//! blocks, reports its context, thoughts and tool calls as it goes, and calls Agent Studio's own
//! tools through a loopback MCP server (`gemini_mcp`). Restricted background work keeps print mode.
use super::sent_files::{FileSender, Staging};
use super::visualize::Visualizer;
use super::RunRequest;
use crate::pool::{Line, Process, INTERRUPT_GRACE};
use crate::protocol::{Decoder, RunEvent};
use crate::runner::EventSink;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

const LOGIN: &str = "Your CLI login needs attention. Open Connections and connect to Gemini before sending a message.";
const ENDED: &str = "Antigravity ended before confirming the response. Try again.";
const SEND_FAILED: &str = "Could not send input to Antigravity.";

/// The request a reply waits for, one at a time, in this order.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Initialize,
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

/// The conversation as text, as print mode took it, then each image as an image block: those of
/// earlier messages each after a line naming its message, then the current message's.
fn prompt(request: &RunRequest) -> Vec<Value> {
    let mut blocks = vec![json!({"type":"text","text":request.prompt()})];
    let current = request.messages.len().saturating_sub(1);
    for (index, message) in request.messages.iter().enumerate() {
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

/// One reply over `agy acp`: initialize, open a session in `cwd`, select accept-edits mode and
/// the model, send the prompt and follow the session until its response.
pub async fn run(
    process: &mut Process,
    request: &RunRequest,
    channel: Option<&EventSink>,
    cancel: CancellationToken,
    cwd: &str,
) -> Result<(String, String), String> {
    let mut decoder = Decoder::default();
    if let Some(began) = channel.and_then(EventSink::began) {
        decoder.time_from(began);
    }
    // Agent Studio's own tools reach a native Antigravity through loopback, which WSL lacks.
    let mut server = if process.exe.wsl.is_none() {
        super::gemini_mcp::Server::start().await.ok()
    } else {
        None
    };
    let mut sender = FileSender::default();
    let mut visualizer = Visualizer::default();
    let staging = Staging::new(&request.run_id, None, channel, cancel.clone());
    let mut session = String::new();
    let mut current: Option<String> = None;
    // The variant `session/set_model` asked for, which a refusal names.
    let mut selected = String::new();
    let mut calls = 0u64;
    let mut pending = Some(
        send(
            process,
            Step::Initialize,
            "initialize",
            json!({"protocolVersion":1,"clientCapabilities":{"fs":{"readTextFile":false,"writeTextFile":false},"terminal":false}}),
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
            Some(call) = async { match server.as_mut() { Some(server) => server.calls.recv().await, None => std::future::pending().await } } => {
                calls += 1;
                let parent = !session.is_empty() && call.conversation.as_deref() == Some(session.as_str());
                let (result, event) = match call.name.as_str() {
                    "visualize" if parent => visualizer.mcp(&call.arguments),
                    "visualize" => (Err("Visualizations must be submitted by the parent conversation.".to_string()), None),
                    _ if !parent => (Err("Files must be sent by the parent conversation.".to_string()), None),
                    name => sender
                        .mcp(name, &call.arguments, &format!("{name}-{calls}"), &staging)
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
                    write(process, agent_request(&value)).await?;
                    continue;
                }
                if let Some(id) = value["id"].as_u64().filter(|_| value.get("method").is_none()) {
                    let Some((_, step)) = pending.filter(|(expected, _)| *expected == id) else { continue };
                    if let Some(error) = value.get("error").filter(|e| !e.is_null()) {
                        if cancelling && step == Step::Prompt {
                            return Ok(("cancelled".into(), decoder.text));
                        }
                        process.healthy = false;
                        if step == Step::Model {
                            if let Some(refused) = refused_model(error, &selected) {
                                return Err(refused);
                            }
                        }
                        return Err(failure(error));
                    }
                    let result = &value["result"];
                    pending = match step {
                        Step::Initialize => {
                            let studio_tools = server.is_some();
                            let mut antigravity = json!({"systemPrompt":{"append":request.gemini_system_prompt(studio_tools)}});
                            if studio_tools {
                                antigravity["eagerMcpServers"] = json!([super::gemini_mcp::NAME]);
                            }
                            let servers: Vec<Value> = server.iter().map(|s| s.definition()).collect();
                            Some(send(process, Step::Session, "session/new", json!({"cwd":cwd,"mcpServers":servers,"_meta":{"antigravity":antigravity}})).await?)
                        }
                        Step::Session => {
                            session = result["sessionId"].as_str().ok_or("Antigravity did not open a session.")?.into();
                            current = result["models"]["currentModelId"].as_str().map(String::from);
                            Some(send(process, Step::Mode, "session/set_mode", json!({"sessionId":session,"modeId":"accept-edits"})).await?)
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
                            let event = decoder.acp_result(result);
                            emit(channel, &cancel, event);
                            let reason = result["stopReason"].as_str().unwrap_or_default();
                            if cancelling || reason == "cancelled" {
                                return Ok(("cancelled".into(), decoder.text));
                            }
                            if reason != "end_turn" {
                                return Err(format!("Antigravity ended the response early ({reason})."));
                            }
                            if decoder.text.trim().is_empty() && !visualizer.has_visuals() && !sender.has_files() {
                                return Err("The CLI finished without a text response. Check Connections or try another model.".into());
                            }
                            emit(channel, &cancel, RunEvent::Text { text: decoder.text.clone() });
                            return Ok(("complete".into(), decoder.text));
                        }
                    };
                    continue;
                }
                if !session.is_empty() && value["method"] == "session/update" && value["params"]["sessionId"] == session.as_str() {
                    for event in decoder.decode_acp(&value["params"]["update"]) { emit(channel, &cancel, event); }
                    let outputs = decoder.take_tool_outputs();
                    if let Some(channel) = channel { channel.outputs(outputs); }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "gemini_acp_tests.rs"]
mod tests;
