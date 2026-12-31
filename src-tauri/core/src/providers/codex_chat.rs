//! CLI-owned persistent threads, resumed by host-local conversation bindings.
//! Legacy callers without a conversation identity retain ephemeral execution.
//! One app-server process serves a conversation's replies in turn until it is released.
//!
//! Not `codex exec --json`, which titles still use: it left out what sub-agents do (`subAgentActivity`,
//! seen with 0.153.4), and tells neither how much context a request took nor which model answered.
use super::RunRequest;
use crate::pool::{Line, Process, INTERRUPT_GRACE};
use crate::protocol::{activity::UP_NEXT, Decoder};
use crate::runner::EventSink;
use serde_json::{json, Value};
use std::{collections::HashMap, time::Duration};
use tokio_util::sync::CancellationToken;

fn plan_tool() -> Value {
    json!({"type":"function","name":"studio_update_plan","deferLoading":false,
        "description":"Update the plan and progress panel for this conversation. For multi-step work, report the complete ordered plan before starting and update statuses as work progresses. Mark only finished steps completed. This tool only displays progress; it does not execute work.",
        "inputSchema":{"type":"object","properties":{
            "explanation":{"type":"string"},
            "plan":{"type":"array","items":{"type":"object","properties":{
                "step":{"type":"string","minLength":1},
                "status":{"type":"string","enum":["pending","inProgress","completed"]}
            },"required":["step","status"],"additionalProperties":false}}
        },"required":["plan"],"additionalProperties":false}})
}
fn plan_response(
    value: &Value,
    root: &str,
    decoder: &mut Decoder,
) -> Option<(Value, Vec<crate::protocol::RunEvent>)> {
    let params = &value["params"];
    if value["method"] != "item/tool/call" || params["tool"] != "studio_update_plan" {
        return None;
    }
    let args = &params["arguments"];
    let valid = !root.is_empty()
        && params["threadId"] == root
        && params["namespace"].is_null()
        && args["plan"].as_array().is_some_and(|steps| {
            steps.iter().all(|s| {
                s["step"]
                    .as_str()
                    .is_some_and(|title| !title.trim().is_empty())
                    && matches!(
                        s["status"].as_str(),
                        Some("pending" | "inProgress" | "completed")
                    )
            })
        })
        && (args.get("explanation").is_none() || args["explanation"].is_string());
    let events = if valid {
        // Normalize the actual model tool call through the same revisioned plan decoder.
        let mut update = args.clone();
        update["threadId"] = json!(root);
        decoder.decode_codex_server(&json!({"method":"turn/plan/updated","params":update}), root)
    } else {
        vec![]
    };
    Some((
        json!({"id":value["id"],"result":{"success":valid,"contentItems":[{"type":"inputText","text":if valid {"Plan updated."} else {"Plan rejected. Report named steps with pending, inProgress, or completed status in the parent conversation."}}]}}),
        events,
    ))
}

/// Agent Studio's tools a chat uses now and then, which Codex leaves out of its requests until the
/// agent finds one with its tool search (`deferLoading`) (requested 2026-11-19): every request
/// carried all of them, about 28,000 characters of a code-mode model's tool description, and every
/// sub-agent inherited them. The chat's guidance still names each. Codex 0.170 accepts a deferred
/// dynamic tool only in a namespace (`NAMESPACE`), whose calls name it.
const HELD_BACK: &[&str] = &[
    "compare_files",
    // A page now and then, whose description says how to make one (`artifacts::page_guidance`).
    "show_artifact",
    "save_screen",
    "list_screens",
    "read_screen",
    "list_mcp_tools",
    "call_mcp_tool",
    "pc_status",
    "pc_reserve",
    // pc_wait stays loaded, a command the gate refuses names it (reservations/codex_gate.rs), in
    // a namespace of its own where its Codex offers it outside code mode (`WAITS_NAMESPACE`).
    "pc_release",
    "pc_land",
    "pc_stop",
    "chat_message",
    "chat_start",
    "chat_read",
    "chat_stop",
    "chat_accounts",
    crate::time_report::tool::NAME,
    // Loaded in a chat that begins in Persistent mode, whose agent calls it before every rest.
    UP_NEXT,
];
/// chat_wait is held back with them where the thread calls it from a cell: a thread that calls
/// Agent Studio's waits directly has it loaded beside pc_wait (`WAITS_NAMESPACE`).
const HELD_BACK_UNLESS_DIRECT: &str = super::chat_calls::WAIT;
/// The workflow tools held back too, except for an orchestrator, whose work they are.
const HELD_BACK_WORKFLOW: &[&str] = &[
    "workflow_list",
    "workflow_run",
    "workflow_status",
    "workflow_control",
    "dynamic_start",
];
/// The two a static workflow's assistant uses before every change, held back from every other
/// chat but an orchestrator (requested 2026-12-17: "Defer more tools, especially workflow creation
/// outside workflow conversations"): workflow_save's schema alone is some 7,000 characters.
const HELD_BACK_UNLESS_ASSISTANT: &[&str] = &["workflow_read", "workflow_save"];
/// The namespace of the tools held back, as Claude Code names Agent Studio's MCP server.
pub const NAMESPACE: &str = "agent_studio";
const NAMESPACE_DESCRIPTION: &str = "Agent Studio's tools for showing the user a page as an artifact, comparing images and 3D models side by side, saving and opening screens, calling the MCP servers of this computer's other places, reserving this computer for performance measurements and coordinating with the other chats on it, starting chats with other agents, models and accounts, building and running workflows, reading where the time of a chat went, and telling the user what comes next while you sleep in Persistent mode.";

/// The namespace of Agent Studio's waits, which a Codex that takes the flag offers outside code
/// mode (`codex_gate::direct_waits_flag`): its model calls them as tools of their own, and its
/// turn waits for the answer, as a Claude chat's does (requested 2026-12-16). A thread keeps the
/// tools it started with, so a chat begun before calls `pc_wait` from a cell as it did.
pub const WAITS_NAMESPACE: &str = "agent_studio_waits";
const WAITS_DESCRIPTION: &str = "Agent Studio's waits, for this computer and for chats you started, which return once what they wait for comes, however long that takes.";

/// Whether a dynamic tool call comes from a tool Agent Studio registered: one of its own, or one
/// in `NAMESPACE` or `WAITS_NAMESPACE`. A chat begun before 2026-11-19 keeps its tools outside
/// the namespaces.
pub fn own_namespace(namespace: &Value) -> bool {
    namespace.is_null() || namespace == NAMESPACE || namespace == WAITS_NAMESPACE
}

/// What a Codex chat's guidance says of the tools it holds back. Code mode lets a script call a
/// tool it found in `ALL_TOOLS` without reading its declaration, and a model that did so guessed a
/// field name of save_screen and stopped at the refusal (2026-11-19).
pub fn held_back_guidance(request: &RunRequest) -> String {
    let names: Vec<String> = dynamic_tools(request, false)
        .iter()
        .filter(|tool| tool["type"] == "namespace" && tool["name"] == NAMESPACE)
        .flat_map(|tool| tool["tools"].as_array().cloned().unwrap_or_default())
        .filter_map(|tool| tool["name"].as_str().map(String::from))
        // Loaded where the thread calls it directly, and named by chat_start where it is not.
        .filter(|name| name != HELD_BACK_UNLESS_DIRECT)
        .collect();
    match names.split_last() {
        None => String::new(),
        Some((last, [])) => format!("{last} waits in your tool search, under {NAMESPACE}, until you look it up: read its description there before its first call, since its field names are exact."),
        Some((last, rest)) => format!("{} and {last} wait in your tool search, under {NAMESPACE}, until you look them up: read the description of the one you need there before its first call, since its field names are exact.", rest.join(", ")),
    }
}

/// The tools Agent Studio itself answers in a Codex chat. With `direct_waits`, its app-server
/// offers `WAITS_NAMESPACE` outside code mode, where `pc_wait` and `chat_wait` go.
fn dynamic_tools(request: &RunRequest, direct_waits: bool) -> Vec<Value> {
    let mut tools = vec![
        plan_tool(),
        super::visualize::codex_tool(),
        super::questions::codex_tool(),
        super::sent_files::codex_tool(),
        super::sent_files::codex_compare_tool(),
        super::artifact_tool::codex_tool(),
        super::up_next::codex_tool(),
    ];
    tools.extend(crate::screens::tools::codex_tools());
    // A saved conversation can reserve this computer for a measurement (reservations.rs).
    if request.conversation_id.is_some() && request.tools_enabled() {
        tools.extend(crate::reservations::tools::codex_tools(direct_waits));
    }
    let orchestrator = request.mission.is_some();
    tools.extend(super::workflow_calls::codex_tools(
        request.workflow_tools(),
        orchestrator,
    ));
    let waits: Vec<Value> = if direct_waits {
        let direct = [crate::reservations::tools::WAIT, HELD_BACK_UNLESS_DIRECT];
        let (waits, mut others): (Vec<Value>, Vec<Value>) = tools
            .into_iter()
            .partition(|tool| direct.contains(&tool["name"].as_str().unwrap_or_default()));
        for tool in &mut others {
            if tool["name"] == super::chat_calls::START {
                let said = tool["description"].as_str().unwrap_or_default();
                let all = format!("{said}{}", super::chat_calls::CODEX_DIRECT_WAIT);
                tool["description"] = json!(all);
            }
        }
        tools = others;
        waits
    } else {
        vec![]
    };
    let assistant = request.workflow_assistant || orchestrator;
    let (held, mut tools): (Vec<Value>, Vec<Value>) = tools.into_iter().partition(|tool| {
        let name = tool["name"].as_str().unwrap_or_default();
        let used_often = name == UP_NEXT && request.agent.persists();
        (HELD_BACK.contains(&name) && !used_often)
            || name == HELD_BACK_UNLESS_DIRECT
            || (!orchestrator && HELD_BACK_WORKFLOW.contains(&name))
            || (!assistant && HELD_BACK_UNLESS_ASSISTANT.contains(&name))
    });
    let held: Vec<Value> = held
        .into_iter()
        .map(|mut tool| {
            tool["deferLoading"] = json!(true);
            tool
        })
        .collect();
    if !waits.is_empty() {
        tools.push(json!({"type":"namespace","name":WAITS_NAMESPACE,"description":WAITS_DESCRIPTION,"tools":waits}));
    }
    if !held.is_empty() {
        tools.push(json!({"type":"namespace","name":NAMESPACE,"description":NAMESPACE_DESCRIPTION,"tools":held}));
    }
    tools
}
/// The parameters of the thread a reply starts, resumes or forks. `direct_waits`: whether the
/// process offers Agent Studio's waits outside code mode (`Process::direct_waits`).
fn start_params(request: &RunRequest, direct_waits: bool) -> Value {
    // `never` also silently declines MCP user input inside Codex. Allow only
    // that interaction category, keeping ordinary execution approvals disabled.
    let mut params = json!({"approvalPolicy":{"granular":{"sandbox_approval":false,"rules":false,"skill_approval":false,"request_permissions":false,"mcp_elicitations":true}},"sandbox":"danger-full-access","ephemeral":true,"dynamicTools":dynamic_tools(request, direct_waits)});
    if !request.agent.model.is_empty() {
        params["model"] = json!(request.agent.model);
    }
    // A thread started, resumed or forked takes them again; Codex keeps the change, not copies.
    if let Some(text) = &request.codex_developer {
        params["developerInstructions"] = json!(text);
    }
    if let Some(session) = &request.native_session {
        params["ephemeral"] = json!(false);
        if session.resumed {
            params.as_object_mut().unwrap().remove("ephemeral");
            params.as_object_mut().unwrap().remove("dynamicTools");
            params["threadId"] = json!(session.transfer_id().unwrap_or(session.id()));
            params["excludeTurns"] = json!(true);
            if let Some(cwd) = &session.moved_to {
                params["cwd"] = json!(cwd);
            }
            // A rewound chat or a new fork goes on from the turn of the reply it follows.
            if let Some(fork) = &session.native_fork {
                params["threadId"] = json!(fork.thread);
                params["lastTurnId"] = json!(fork.turn);
                if let Some(cwd) = &fork.cwd {
                    params["cwd"] = json!(cwd);
                }
            }
        }
    }
    params
}
fn thread_method(request: &RunRequest) -> &'static str {
    match request.native_session.as_ref() {
        Some(s) if s.transfer_path.is_some() || s.native_fork.is_some() => "thread/fork",
        Some(s) if s.resumed => "thread/resume",
        _ => "thread/start",
    }
}
fn turn_params(request: &RunRequest, thread: &str) -> Value {
    // Keep the visible slash spelling in history; only the current invocation
    // becomes a native skill input. Earlier skills must not execute again.
    let mut current = request.clone();
    let skills = request
        .messages
        .last()
        .map(|m| m.skills.as_slice())
        .unwrap_or_default();
    if let (Some(skill), Some(message)) = (skills.first(), current.messages.last_mut()) {
        let trimmed = message.text.trim_start();
        if let Some(rest) = trimmed.strip_prefix(&format!("/{}", skill.name)) {
            message.text = format!("${}{}", skill.name, rest);
        }
    }
    let mut params = json!({"threadId":thread,"input":[],"summary":"auto"});
    let input = params["input"].as_array_mut().expect("input is an array");
    if current.native_session.is_some() {
        if let Some(context) = current.native_context() {
            input.push(json!({"type":"text","text":context,"text_elements":[]}));
        }
        input.push(json!({"type":"text","text":current.native_user_text(),"text_elements":[]}));
    } else {
        input.push(json!({"type":"text","text":current.prompt(),"text_elements":[]}));
    }
    for skill in skills {
        if current.native_session.as_ref().is_some_and(|s| s.retry) {
            break;
        }
        input.push(json!({"type":"skill","name":skill.name,"path":skill.path}));
    }
    // Historical references remain portable metadata, never repeated invocations.
    if !current.native_session.as_ref().is_some_and(|s| s.retry) {
        if let Some(message) = request.messages.last() {
            for mention in &message.mentions {
                input.push(json!({"type":"mention","name":mention.name,"path":mention.path}));
            }
        }
    }
    for (message_index, message) in request.messages.iter().enumerate() {
        if !request.native_image_message(message_index) {
            continue;
        }
        for (image_index, image) in message.images.iter().enumerate() {
            input.push(json!({"type":"text","text":image.label(message_index, image_index),"text_elements":[]}));
            input.push(json!({"type":"image","url":image.data_url()}));
        }
    }
    // Persistent mode is an effort to Codex: the next turn without it names the chat's own again.
    let effort = if request.agent.persists() {
        crate::models::PERSISTENT
    } else {
        request.agent.reasoning.as_str()
    };
    if !effort.is_empty() {
        params["effort"] = json!(effort);
    }
    // Fast mode is this turn's service tier, never the thread's, so a turn without the
    // setting runs at the speed the CLI profile configures. Codex takes `fast` for its Fast
    // tier (`priority`) and omits a tier the model does not offer.
    if let Some(fast) = request.agent.fast_mode {
        params["serviceTierForTurn"] = json!(if fast { "fast" } else { "default" });
    }
    if !request.compact {
        if let Some(schema) = &request.agent.output_schema {
            // RunRequest::validate checked syntax and bounds before process launch.
            params["outputSchema"] = serde_json::from_str(schema).expect("validated output schema");
        }
    }
    if !request.agent.model.is_empty() {
        params["collaborationMode"] = json!({"mode":if request.agent.plan_mode {"plan"} else {"default"},
            "settings":{"model":request.agent.model,"reasoning_effort":if effort.is_empty() {Value::Null} else {json!(effort)},"developer_instructions":null}});
    }
    params
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Init,
    /// Signing in with the Windows login a separate WSL profile borrows (`lending`).
    Login,
    Config,
    Models,
    Thread,
    Turn,
    Interrupt,
    Steer,
    /// The user's answer to questions Codex does not wait for (`Questions`).
    Answer,
    /// What other chats wrote to an agent that rests.
    Note,
    /// A call the agent left running has its answer, which ends its rest.
    Wake,
    /// The chat's goal set, resumed or cleared (`codex_goals`), in place of a turn.
    Goal,
    /// The goal of the thread as it opened, which a reply follows while it is active.
    GoalState,
    /// The goal paused as the reply stops between two of its turns.
    Pause,
}

async fn send(
    process: &mut Process,
    pending: &mut HashMap<u64, Kind>,
    kind: Kind,
    method: &str,
    params: Value,
) -> Result<(), String> {
    let id = process.next_id;
    process.next_id += 1;
    pending.insert(id, kind);
    process
        .stdin
        .write_all(format!("{}\n", json!({"id":id,"method":method,"params":params})).as_bytes())
        .await
        .map_err(|_| "Could not send the Codex request".into())
}

/// A message to a running turn as the items of its input, what it carries as native ones.
fn steer_input(text: &str, carried: &super::steering::Carried) -> Vec<Value> {
    let mut input = vec![json!({"type":"text","text":text,"text_elements":[]})];
    for skill in &carried.skills {
        input.push(json!({"type":"skill","name":skill.name,"path":skill.path}));
    }
    for mention in &carried.mentions {
        input.push(json!({"type":"mention","name":mention.name,"path":mention.path}));
    }
    for (index, image) in carried.images.iter().enumerate() {
        let label = format!(
            "Image {} attached to this message. Filename: {}",
            index + 1,
            json!(image.name)
        );
        input.push(json!({"type":"text","text":label,"text_elements":[]}));
        input.push(json!({"type":"image","url":image.data_url()}));
    }
    input
}
/// Sends a message to the running turn, whose model reads it once the call it runs returns. A rest
/// ends at once.
async fn steer(
    process: &mut Process,
    pending: &mut HashMap<u64, Kind>,
    kind: Kind,
    (thread, turn): (&str, &str),
    text: &str,
    carried: &super::steering::Carried,
) -> Result<(), String> {
    send(
        process,
        pending,
        kind,
        "turn/steer",
        json!({"threadId":thread,"expectedTurnId":turn,"input":steer_input(text, carried)}),
    )
    .await
}

async fn start_turn(
    process: &mut Process,
    pending: &mut HashMap<u64, Kind>,
    request: &RunRequest,
    thread: &str,
) -> Result<(), String> {
    if let Some(goal) = &request.goal {
        let (method, params) = goal.request(thread);
        return send(process, pending, Kind::Goal, method, params).await;
    }
    if let Some(review) = &request.review {
        return send(
            process,
            pending,
            Kind::Turn,
            "review/start",
            review.params(thread),
        )
        .await;
    }
    if request.compact {
        send(
            process,
            pending,
            Kind::Turn,
            "thread/compact/start",
            json!({"threadId":thread}),
        )
        .await
    } else {
        let mut effective = request.clone();
        if effective.agent.model.is_empty() {
            effective.agent.model = process.reported_model.clone().unwrap_or_default();
        }
        // Every turn names its level: `collaborationMode` takes precedence over the thread's,
        // so a turn sent without one would run at the model's own instead of the profile's.
        if effective.agent.reasoning.is_empty() {
            effective.agent.reasoning = process.default_effort.clone().unwrap_or_default();
        }
        if effective.agent.plan_mode && effective.agent.model.is_empty() {
            return Err("Codex did not report the model needed to enter plan mode. Select a model and try again.".into());
        }
        send(
            process,
            pending,
            Kind::Turn,
            "turn/start",
            turn_params(&effective, thread),
        )
        .await
    }
}

// After initialization (and signing in with a borrowed login): set this run's skill roots, then
// read the defaults it lacks or open its thread. A stop while Codex has not answered leaves the
// thread unopened, and the run loop ends the reply as stopped.
async fn prepare_thread(
    process: &mut Process,
    pending: &mut HashMap<u64, Kind>,
    request: &RunRequest,
    read_config: bool,
    config_cwd: Option<&str>,
    cancel: &CancellationToken,
) -> Result<(), String> {
    let runtime = crate::plugins::for_run(request);
    if !runtime.skill_roots.is_empty() {
        let roots = json!({"extraRoots":runtime.skill_roots});
        tokio::select! {
            result = crate::plugins::rpc(process, "skills/extraRoots/set", roots) => result?,
            _ = cancel.cancelled() => return Ok(()),
        };
    }
    if read_config {
        send(
            process,
            pending,
            Kind::Config,
            "config/read",
            json!({"includeLayers":false,"cwd":config_cwd}),
        )
        .await
    } else {
        let method = thread_method(request);
        send(
            process,
            pending,
            Kind::Thread,
            method,
            start_params(request, process.direct_waits),
        )
        .await
    }
}

pub async fn run(
    process: &mut Process,
    request: &RunRequest,
    channel: Option<&EventSink>,
    cancel: CancellationToken,
    questions: &mut super::questions::Session,
    config_cwd: Option<&str>,
    reused: bool,
) -> Result<(String, String), String> {
    let mut effective = request.clone();
    // Default reasoning is the level the profile configures, or none (the model's own) when it
    // names none, on every reply alike (requested 2026-11-19): a new thread reports it, a resumed
    // one reads it before resuming, and the process remembers it for the replies it serves next.
    let leaves_reasoning = effective.agent.reasoning.is_empty();
    let resolve_defaults = !reused
        && effective.native_session.as_ref().is_some_and(|s| s.resumed)
        && (effective.agent.model.is_empty() || leaves_reasoning);
    // The workspace's instructions follow the profile's own, which its config holds.
    let read_config = resolve_defaults
        || (!reused
            && effective
                .codex_instructions
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty()));
    let request = &mut effective;
    let mut pending: HashMap<u64, Kind> = HashMap::new();
    let mut steering = HashMap::new();
    // Answers on their way as messages to the turn, and whether it asked any such question.
    let mut answers = HashMap::new();
    let mut asked = false;
    // The agent's own calls of the reservation tools without their answer yet, by request.
    let mut pc_calls = std::collections::HashSet::new();
    // A reply in Persistent mode goes on for hours by itself, resting between its checks, which
    // Windows' power plans take for a computer nobody uses.
    let _awake = (request.agent.persists() && !crate::server::active())
        .then(|| crate::shutdown::stay_awake("A chat works in Persistent mode"))
        .flatten();
    questions.steering.carries();
    // This reply reads the process's output from now on (`background_work`).
    if let Some(watch) = &process.background {
        watch.follow(&request.run_id);
    }
    let mut decoder = Decoder::default();
    if let Some(began) = channel.and_then(EventSink::began) {
        decoder.time_from(began);
    }
    let mut startup_hooks = Vec::new();
    decoder.compactions.manual = request.compact;
    let mut thread = String::new();
    let mut turn = String::new();
    // A thread this app-server offers Agent Studio's waits outside code mode calls pc_wait
    // directly, and its turn waits for the answer (reservations/codex_gate.rs).
    if let Some(pc) = &questions.pc {
        pc.direct_waits(process.direct_waits);
    }
    if reused {
        // The thread is already loaded; only this reply's turn is new.
        thread = process.thread.clone();
        // Its commands take the messages other chats send this one (reservations.rs).
        if let Some(pc) = &questions.pc {
            pc.thread(&thread);
        }
        decoder.reported_model(process.reported_model.as_deref());
        if let Some(session) = &request.native_session {
            session.bind(&thread, false)?;
        }
        start_turn(process, &mut pending, request, &thread).await?;
    } else {
        send(process, &mut pending, Kind::Init, "initialize", json!({"clientInfo":{"name":"agent_studio","version":"0.1.0"},"capabilities":{"experimentalApi":true}})).await.map_err(|_| "Could not initialize Codex")?;
    }
    // Bound cancellation only; startup and an active turn may run or wait for the user for as
    // long as needed.
    let cancellation_deadline = tokio::time::sleep(INTERRUPT_GRACE);
    tokio::pin!(cancellation_deadline);
    let mut cancelling = false;
    let mut last_usage = crate::protocol::TokenUsage {
        scope: Some("reply".into()),
        ..Default::default()
    };
    // The reply's own tokens and credits: how far its thread's running totals move from where
    // the process's last reply left them, or from nothing on a new thread. A process that resumed
    // its thread has seen neither, and the window counts its reply from the reply before.
    let mut tokens = super::codex_usage::TurnTokens::new(process.codex_tokens.filter(|_| reused));
    let mut credits_before = process.codex_credits.take().filter(|_| reused);
    let mut visualizer = super::visualize::Visualizer::default();
    let mut sender = super::sent_files::FileSender::default();
    let mut shower = super::artifact_tool::ArtifactShower::default();
    let mut screen_tools = crate::screens::tools::Agent::default();
    let screen_context = channel.and_then(EventSink::screens);
    // Files this reply shows are checked and kept where the conversation runs.
    let staging = super::sent_files::Staging::new(
        &request.run_id,
        process.exe.wsl.as_ref().map(|w| w.distribution.clone()),
        channel,
        cancel.clone(),
    );
    let mut tool_tick = tokio::time::interval(Duration::from_secs(1));
    tool_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // While the thread's goal is active, Codex begins a turn toward it by itself once the thread is
    // idle: the reply waits that long for it after each turn (`codex_goals`), and counts the turns
    // it followed so, the goal's last report saying where it stands.
    let mut goal_wait: Option<tokio::time::Instant> = None;
    let mut goal_turns = 0u64;
    let mut last_goal: Option<super::codex_goals::GoalSnapshot> = None;
    // What other chats write to this one, which ends its wait for a workflow run's or a chat's end.
    let mut mail = questions.pc.as_ref().map(|pc| pc.mail());
    let mut handed = mail.as_ref().map(|mail| mail.handed());
    loop {
        let only_waits = questions.workflow.waits();
        let resting = decoder.resting();
        // The tick makes this loop ask each second.
        let pressed = !turn.is_empty() && mail.as_ref().is_some_and(|mail| mail.presses());
        // What ends a wait is the answer to it, which Codex takes, and all else a message to the turn, which
        // may refuse it: its hook then hands that over.
        let ends_wait = only_waits && !resting;
        let reads = ends_wait || pressed || (resting && !turn.is_empty());
        let mut answered = false;
        let pc_rx = questions.pc.as_mut().map(|pc| &mut pc.rx);
        tokio::select! {
            biased;
            _ = tool_tick.tick() => {
                for event in decoder.tool_tick() {
                    if let Some(channel) = channel { if channel.send(event).is_err() { cancel.cancel(); } }
                }
            }
            _ = cancel.cancelled(), if !cancelling => {
                questions.close();
                questions.elicitation.close();
                questions.workflow.close();
                questions.steering.ready(false);
                // No turn runs between two of a goal's: the goal pauses, so Codex begins no other.
                if goal_wait.is_some() {
                    let _ = send(process, &mut pending, Kind::Pause, "thread/goal/set", json!({"threadId":thread,"origin":"user","status":"paused"})).await;
                    return Ok(("cancelled".into(), decoder.text));
                }
                if thread.is_empty() || turn.is_empty() {
                    process.healthy = false;
                    return Ok(("cancelled".into(), decoder.text));
                }
                cancelling = true;
                if send(process, &mut pending, Kind::Interrupt, "turn/interrupt", json!({"threadId":thread,"turnId":turn})).await.is_err() {
                    process.healthy = false;
                    return Ok(("cancelled".into(), decoder.text));
                }
                cancellation_deadline.as_mut().reset(tokio::time::Instant::now() + INTERRUPT_GRACE);
            },
            // Codex began no other turn toward the goal: the reply ends with what it has.
            _ = async { match goal_wait { Some(at) => tokio::time::sleep_until(at).await, None => std::future::pending().await } }, if goal_wait.is_some() && !cancelling => {
                if request.goal.is_some() && goal_turns == 0 {
                    return Err("Codex began no work on the goal. Check that goals are on for this account and its Codex version.".into());
                }
                break;
            }
            _ = &mut cancellation_deadline, if cancelling => {
                // The interrupt was never confirmed; the process state is unknown.
                process.healthy = false;
                return Ok(("cancelled".into(), decoder.text));
            }
            Some(delivery) = questions.rx.recv(), if !cancelling => {
                if !questions.can_deliver(&delivery) {
                    questions.delivered(delivery, Err("This request is no longer waiting.".into()));
                    continue;
                }
                let id = process.next_id;
                let sent = match &delivery.message {
                    // Codex confirms it once the turn takes the message.
                    Some(text) => steer(process, &mut pending, Kind::Answer, (&thread, &turn), text, &Default::default()).await.is_ok(),
                    // Skipped questions the agent does not wait for send nothing.
                    None if delivery.payload.is_null() => true,
                    None => process.stdin.write_all(format!("{}\n", delivery.payload).as_bytes()).await.is_ok(),
                };
                if !sent {
                    questions.delivered(delivery, Err("Could not send answers to Codex.".into()));
                    process.healthy = false;
                    return Err("Could not send answers to Codex.".into());
                }
                if delivery.message.is_some() { answers.insert(id, delivery); }
                else {
                    answered = !delivery.payload.is_null();
                    questions.delivered(delivery, Ok(()));
                }
            },
            Some(delivery) = questions.workflow.rx.recv(), if !cancelling => {
                let result = if questions.workflow.can_deliver(&delivery) {
                    process.stdin.write_all(format!("{}\n", delivery.payload).as_bytes()).await.map_err(|_| "Could not send the workflow's answer to Codex.".to_string())
                } else { Err("Codex is no longer waiting for this workflow call.".into()) };
                answered = result.is_ok();
                questions.workflow.delivered(delivery, result);
            },
            Some(delivery) = questions.elicitation.rx.recv(), if !cancelling => {
                let result = if questions.elicitation.can_deliver(&delivery) {
                    process.stdin.write_all(format!("{}\n", delivery.payload).as_bytes()).await.map_err(|_| "Could not send MCP input to Codex.".to_string())
                } else { Err("This MCP request is no longer waiting.".into()) };
                answered = result.is_ok();
                questions.elicitation.delivered(delivery, result);
            },
            // The answer to a call of the reservation tools, which may have waited for the computer.
            Some(answer) = async { match pc_rx { Some(rx) => rx.recv().await, None => std::future::pending().await } }, if !cancelling => {
                if process.stdin.write_all(format!("{answer}\n").as_bytes()).await.is_err() {
                    process.healthy = false;
                    return Err("Could not answer the reservation tool.".into());
                }
                answered = pc_calls.remove(&answer["id"].to_string());
            },
            Some(delivery) = questions.steering.rx.recv(), if !cancelling => {
                let id = process.next_id;
                let result = steer(process, &mut pending, Kind::Steer, (&thread, &turn), &delivery.said("codex"), &delivery.carried).await;
                if result.is_ok() { steering.insert(id, delivery); }
                else { questions.steering.delivered(delivery, result); process.healthy = false; return Err("Could not send steering to Codex.".into()); }
            },
            _ = async { match mail.as_mut() { Some(mail) => mail.arrives(!ends_wait).await, None => std::future::pending().await } }, if reads && !cancelling => {
                let Some(mail) = &mail else { continue };
                if ends_wait {
                    if let Some(messages) = mail.read() { questions.workflow.end_waits(super::workflow_calls::Writer::Chat, Some(&messages)); }
                    continue;
                }
                let Some(taken) = mail.hand() else { continue };
                // A resting agent makes no call to read it with until its rest ends, which can be
                // hours away: the message wakes it. One at work reads it once its call returns.
                let text = match resting {
                    true => format!("{}\n\n{}", taken.text, crate::reservations::tools::WHILE_RESTING),
                    false => taken.text.clone(),
                };
                if let Some(handed) = &mut handed { handed.sent(process.next_id, taken); }
                if steer(process, &mut pending, Kind::Note, (&thread, &turn), &text, &Default::default()).await.is_err() {
                    process.healthy = false;
                    return Err("Could not hand Codex another chat's message.".into());
                }
            },
            line = process.lines.recv() => {
                let Some(line) = line else { process.healthy = false; return Err("Codex exited before confirming the reply. Check its login and CLI version.".into()); };
                let Line::Out(line) = line else { continue; };
                let Ok(value) = serde_json::from_str::<Value>(&line) else { continue; };
                if value["method"] == "skills/changed" && value.get("id").is_none() {
                    if let Some(channel) = channel { let _ = channel.send(crate::protocol::RunEvent::SkillsChanged); }
                    continue;
                }
                // A failure another turn reports is not this reply's.
                if value["method"] == "error" && value["params"]["threadId"] == thread
                    && value["params"]["turnId"].as_str().is_some_and(|id| !turn.is_empty() && id != turn) { continue; }
                if let Some(id) = value["id"].as_u64().filter(|_| value.get("method").is_none()) {
                    let Some(kind) = pending.remove(&id) else { continue; };
                    let accepted = value["result"]["turnId"] == turn && value.get("error").is_none();
                    if kind == Kind::Answer {
                        if let Some(delivery) = answers.remove(&id) {
                            if accepted { questions.workflow.end_waits(super::workflow_calls::Writer::User, None); }
                            questions.delivered(delivery, if accepted { Ok(()) } else { Err("Codex did not take this answer. Send it again, or write it as a message.".into()) });
                        }
                        continue;
                    }
                    if kind == Kind::Note {
                        if let (Some(handed), Some(mail)) = (&mut handed, &mut mail) { handed.answered(id, accepted, mail); }
                        if accepted { questions.workflow.end_waits(super::workflow_calls::Writer::Chat, None); }
                        continue;
                    }
                    if kind == Kind::Steer {
                        if let Some(delivery) = steering.remove(&id) {
                            let result = if accepted { Ok(()) }
                            else { Err("Codex did not accept steering for this reply. It may have ended, or this CLI version may not support steering.".into()) };
                            // The model reads it once the running call returns: a wait for a
                            // workflow run ends.
                            if result.is_ok() {
                                questions.workflow.end_waits(super::workflow_calls::Writer::User, None);
                                if let Some(channel) = channel { channel.memories(|own| own.skills(&delivery.carried.skills)); }
                            }
                            questions.steering.delivered(delivery, result);
                        }
                        continue;
                    }
                    if matches!(kind, Kind::Interrupt | Kind::Wake | Kind::Pause) { continue; }
                    // A Codex without goals answers nothing about them.
                    // A thread without a goal says nothing of one.
                    if kind == Kind::GoalState { if value["error"].is_null() && !value["result"]["goal"].is_null() { report_goal(&mut decoder, &value["result"]["goal"], process, &mut last_goal, channel, &cancel); } continue; }
                    if kind == Kind::Goal && value["error"].is_object() {
                        let reason = value["error"]["message"].as_str().unwrap_or("Codex refused it").trim().to_string();
                        return Err(format!("Codex could not change this chat's goal: {reason}"));
                    }
                    if value["error"].is_object() {
                        // A thread or turn the fork names may be gone: the reply goes on from the
                        // saved messages in a thread of its own.
                        if kind == Kind::Thread {
                            if let Some(session) = request.native_session.as_mut().filter(|s| s.native_fork.is_some()) {
                                session.fork_refused();
                                if session.history_rewritten {
                                    if let Some(channel) = channel {
                                        let _ = channel.send(crate::protocol::RunEvent::Progress { id: "studio-session-rewound".into(), revision: 1, text: super::sessions::REWIND_REPLAYED.into() });
                                    }
                                }
                                send(process, &mut pending, Kind::Thread, thread_method(request), start_params(request, process.direct_waits)).await?;
                                continue;
                            }
                        }
                        process.healthy = false;
                        return Err(if kind == Kind::Thread && request.native_session.as_ref().is_some_and(|s| s.resumed) {
                            "Codex could not resume this conversation's native session. Its saved history was preserved. Check the selected CLI profile, or start a new conversation; no message was replayed."
                        } else if kind == Kind::Turn && request.agent.output_schema.is_some() && !request.compact {
                            "Codex could not start this structured reply. Check the output schema, model access, and CLI version, or disable structured output."
                        } else if kind == Kind::Turn && request.agent.persists() {
                            "Codex could not start this reply with Persistent reasoning. Check that this account has a model that offers it, or choose another level."
                        } else if kind == Kind::Login {
                            "Codex in WSL did not accept this account's Windows login. Check its sign-in on Windows and the Codex version in WSL."
                        } else { "Codex could not start this reply. Check its login, model access, and CLI version." }.into());
                    }
                    match kind {
                        Kind::Init => {
                            process.stdin.write_all(b"{\"method\":\"initialized\"}\n").await.map_err(|_| "Codex initialization failed")?;
                            // A separate WSL profile signs in with its account's Windows login first.
                            if let Some(lender) = crate::lending::codex_lender() {
                                let login = crate::lending::codex_login(&lender, false).await.inspect_err(|_| process.healthy = false)?;
                                send(process, &mut pending, Kind::Login, "account/login/start", login).await?;
                            } else {
                                prepare_thread(process, &mut pending, request, read_config, config_cwd, &cancel).await?;
                            }
                        }
                        Kind::Login => prepare_thread(process, &mut pending, request, read_config, config_cwd, &cancel).await?,
                        Kind::Config => {
                            let config = &value["result"]["config"];
                            if resolve_defaults { super::defaults::codex_config(request, config); }
                            request.codex_developer = super::defaults::codex_developer(config["developer_instructions"].as_str(), request.codex_instructions.as_deref());
                            // A level the profile leaves out stays out, as on a new thread.
                            if resolve_defaults && request.agent.model.is_empty() {
                                send(process, &mut pending, Kind::Models, "model/list", json!({"limit":100,"includeHidden":true})).await?;
                            } else {
                                send(process, &mut pending, Kind::Thread, thread_method(request), start_params(request, process.direct_waits)).await?;
                            }
                        }
                        Kind::Models => {
                            if super::defaults::codex_models(request, value["result"]["data"].as_array().ok_or("Codex did not report model defaults")?) {
                                send(process, &mut pending, Kind::Thread, thread_method(request), start_params(request, process.direct_waits)).await?;
                            } else if let Some(cursor) = value["result"]["nextCursor"].as_str() {
                                send(process, &mut pending, Kind::Models, "model/list", json!({"limit":100,"includeHidden":true,"cursor":cursor})).await?;
                            } else {
                                process.healthy = false;
                                return Err("Codex could not resolve its current default model. Select a model to continue.".into());
                            }
                        }
                        Kind::Thread => {
                            if leaves_reasoning {
                                // A new thread starts at the level the profile configures. A resumed
                                // one reports its own last instead, which `defaults::codex_config`
                                // already replaced with the profile's.
                                if request.agent.reasoning.is_empty() && thread_method(request) == "thread/start" {
                                    if let Some(effort) = value["result"]["reasoningEffort"].as_str().filter(|effort| *effort != crate::models::PERSISTENT) {
                                        request.agent.reasoning = effort.into();
                                    }
                                }
                                process.default_effort = Some(request.agent.reasoning.clone()).filter(|e| !e.is_empty());
                            }
                            if thread_method(request) == "thread/start" {
                                tokens.new_thread();
                                credits_before = Some(0.0);
                            }
                            decoder.reported_model(value["result"]["model"].as_str());
                            process.reported_model = value["result"]["model"].as_str().map(String::from);
                            if let Some(channel) = channel { channel.memories(|own| own.codex(&value["result"]["instructionSources"])); }
                            thread = value["result"]["thread"]["id"].as_str().ok_or("Codex did not return a thread identity")?.into();
                            process.thread = thread.clone();
                            if let Some(pc) = &questions.pc { pc.thread(&thread); }
                            // The binding records the CLI-named thread; reuse must match it.
                            process.session_id = thread.clone();
                            if let Some(session) = &request.native_session { session.bind(&thread, false)?; }
                            for hook in startup_hooks.drain(..) {
                                for event in decoder.decode_codex_server(&hook, &thread) {
                                    if let Some(channel) = channel { if channel.send(event).is_err() { cancel.cancel(); } }
                                }
                            }
                            // Answered before the turn's own request, which may change it.
                            send(process, &mut pending, Kind::GoalState, "thread/goal/get", json!({"threadId":thread})).await?;
                            start_turn(process, &mut pending, request, &thread).await?;
                        }
                        Kind::Turn => {
                            if let Some(id) = value["result"]["turn"]["id"].as_str() { turn = id.into(); }
                            if let Some(session) = &request.native_session {
                                if turn.is_empty() { session.bind(&thread, true)?; }
                                else { session.bind_turn(&thread, &request.run_id, &turn)?; }
                            }
                            questions.steering.ready(!request.compact && !turn.is_empty() && !cancelling);
                        }
                        Kind::Goal => {
                            let cleared = !request.goal.as_ref().is_some_and(super::codex_goals::GoalAction::continues);
                            let goal = if cleared { Value::Null } else { value["result"]["goal"].clone() };
                            report_goal(&mut decoder, &goal, process, &mut last_goal, channel, &cancel);
                            if let Some(session) = &request.native_session { session.bind(&thread, true)?; }
                            if cleared {
                                decoder.text = "Goal cleared.".into();
                                if let Some(channel) = channel { let _ = channel.send(crate::protocol::RunEvent::Text { text: decoder.text.clone() }); }
                                return Ok(("complete".into(), decoder.text));
                            }
                            // Codex begins its turn toward the goal by itself once the thread is idle.
                            goal_wait = Some(tokio::time::Instant::now() + super::codex_goals::NEXT_TURN);
                        }
                        Kind::Interrupt | Kind::Steer | Kind::Answer | Kind::Note | Kind::Wake | Kind::GoalState | Kind::Pause => {}
                    }
                    continue;
                }
                if value.get("id").is_some() && value["method"].is_string() {
                    // No hook asks about Agent Studio's own tools before Codex calls one.
                    let folder = request.location.as_ref().map(|own| own.path.as_str());
                    let refused = crate::context_files::keeps_codex(folder, &value);
                    let (names, cwd) = (request.names.as_deref(), request.folder());
                    let refused = refused.or_else(|| names.and_then(|names| names.refuses_codex(&value, cwd.as_deref())));
                    if let Some(response) = refused {
                        process.stdin.write_all(format!("{response}\n").as_bytes()).await.map_err(|_| "Could not answer the tool")?;
                        continue;
                    }
                    if let Some(response) = questions.elicitation.codex(&value, &thread, &turn, !cancelling && !request.compact) {
                        if let Some(response) = response { process.stdin.write_all(format!("{response}\n").as_bytes()).await.map_err(|_| "Could not respond to MCP input")?; }
                        continue;
                    }
                    if let Some(response) = questions.codex(&value, &thread) {
                        if let Some(response) = response { process.stdin.write_all(format!("{response}\n").as_bytes()).await.map_err(|_| "Could not respond to the Codex question")?; }
                        continue;
                    }
                    if let Some(response) = questions.workflow.codex(&value, &thread) {
                        if let Some(response) = response { process.stdin.write_all(format!("{response}\n").as_bytes()).await.map_err(|_| "Could not answer the workflow tool")?; }
                        continue;
                    }
                    // Reserving this computer: the answer comes once the call is done.
                    if questions.pc.as_ref().and_then(|pc| pc.codex(&value)).is_some() {
                        if value["params"]["threadId"] == thread { pc_calls.insert(value["id"].to_string()); }
                        continue;
                    }
                    if let Some((response, event)) = screen_tools.codex(&value, &thread, screen_context.as_deref()).await {
                        if let (Some(channel), Some(event)) = (channel, event) { if channel.send(event).is_err() { cancel.cancel(); } }
                        process.stdin.write_all(format!("{response}\n").as_bytes()).await.map_err(|_| "Could not answer the screen tool")?;
                        continue;
                    }
                    if let Some((response, event)) = sender.codex(&value, &thread, &staging).await {
                        if let (Some(channel), Some(event)) = (channel, event) { if channel.send(event).is_err() { cancel.cancel(); } }
                        process.stdin.write_all(format!("{response}\n").as_bytes()).await.map_err(|_| "Could not confirm the files shown")?;
                        continue;
                    }
                    if let Some((response, event)) = shower.codex(&value, &thread, &staging).await {
                        if let (Some(channel), Some(event)) = (channel, event) { if channel.send(event).is_err() { cancel.cancel(); } }
                        process.stdin.write_all(format!("{response}\n").as_bytes()).await.map_err(|_| "Could not confirm the artifact shown")?;
                        continue;
                    }
                    if let Some((response, event)) = visualizer.codex_response(&value, &thread) {
                        if let (Some(channel), Some(event)) = (channel, event) { if channel.send(event).is_err() { cancel.cancel(); } }
                        process.stdin.write_all(format!("{response}\n").as_bytes()).await.map_err(|_| "Could not confirm the Codex visualization")?;
                        continue;
                    }
                    if let Some((response, events)) = plan_response(&value, &thread, &mut decoder) {
                        for event in events { if let Some(channel) = channel { if channel.send(event).is_err() { cancel.cancel(); } } }
                        process.stdin.write_all(format!("{response}\n").as_bytes()).await.map_err(|_| "Could not confirm the Codex plan")?;
                        continue;
                    }
                    // The decoder reads what comes next from the call's own item.
                    if let Some(response) = super::up_next::codex_response(&value, &thread) {
                        process.stdin.write_all(format!("{response}\n").as_bytes()).await.map_err(|_| "Could not confirm what comes next to Codex")?;
                        continue;
                    }
                    // A borrowed login's token was refused: the Windows Codex renews it.
                    if value["method"] == "account/chatgptAuthTokens/refresh" {
                        let response = match crate::lending::codex_lender() {
                            Some(lender) => crate::lending::codex_refresh(&lender, &value).await,
                            None => json!({"id":value["id"],"error":{"code":-32601,"message":"Agent Studio does not manage this Codex login."}}),
                        };
                        process.stdin.write_all(format!("{response}\n").as_bytes()).await.map_err(|_| "Could not renew the Codex login")?;
                        continue;
                    }
                    // Full-access runs do not need approvals. Unsupported interactions
                    // fail explicitly instead of hanging or handling account secrets.
                    let response = json!({"id":value["id"],"error":{"code":-32601,"message":"This interaction is unavailable in Agent Studio. Ask the user in your text reply."}});
                    process.stdin.write_all(format!("{response}\n").as_bytes()).await.map_err(|_| "Could not respond to the Codex tool")?;
                    continue;
                }
                if thread.is_empty() {
                    if let Some(hook) = crate::protocol::hooks::startup_hook(&value) { startup_hooks.push(hook); }
                    continue;
                }
                if value["method"] == "turn/started" && value["params"]["threadId"] == thread {
                    if goal_wait.take().is_some() {
                        goal_turns += 1;
                        questions.steering.ready(!cancelling);
                    }
                    turn = value["params"]["turn"]["id"].as_str().unwrap_or_default().into();
                    if let Some(mail) = &mut mail { mail.turns(); }
                    // A compaction's turn is known only from here.
                    if let (Some(session), false) = (&request.native_session, turn.is_empty()) {
                        session.bind_turn(&thread, &request.run_id, &turn)?;
                    }
                }
                questions.resolved_codex(&value, &thread);
                questions.elicitation.observe(&value, Some(&thread));
                // A wait Codex gave up, or one its agent went on working beside, ends.
                if let Some(pc) = &questions.pc { pc.codex_seen(&value); }
                questions.workflow.codex_seen(&value);
                // This turn's lines alone tell what the reply's model does.
                if value["params"]["turnId"].as_str().is_none_or(|id| id == turn) {
                    if let Some(channel) = channel { channel.time(|ledger| ledger.codex(&value, &thread)); }
                }
                if value["params"]["threadId"] == thread
                    && value["method"].as_str().is_some_and(|m| m.starts_with("item/"))
                    && value["params"]["turnId"].as_str().is_some_and(|id| turn.is_empty() || id != turn) { continue; }
                if crate::protocol::hooks::is_codex_hook(&value) && value["params"]["threadId"] == thread
                    && !turn.is_empty() && value["params"]["turnId"].as_str().is_some_and(|id| id != turn) { continue; }
                let compaction = value["method"] == "thread/compacted" || value["params"]["item"]["type"] == "contextCompaction";
                if compaction && value["params"]["turnId"].as_str().is_some_and(|id| id != turn) { continue; }
                if value["method"] == "thread/tokenUsage/updated" && value["params"]["turnId"].as_str().is_some_and(|id| id != turn) { continue; }
                let reasoning = value["method"].as_str().is_some_and(|method| method.starts_with("item/reasoning/")) || value["params"]["item"]["type"] == "reasoning";
                if reasoning && value["params"]["turnId"].as_str().is_some_and(|id| id != turn) { continue; }
                let proposed_plan = value["method"] == "item/plan/delta" || value["params"]["item"]["type"] == "plan";
                if proposed_plan && (turn.is_empty() || value["params"]["turnId"] != turn) { continue; }
                // Questions the agent does not wait for show as questions, never as its words.
                if questions.codex_message(&value, &thread) { asked = true; continue; }
                let events = decoder.decode_codex_server(&value, &thread);
                if let Some(channel) = channel { channel.takes(&mut decoder); }
                for mut event in events {
                    if let crate::protocol::RunEvent::Goal { goal } = &event {
                        process.goal_active = goal.active();
                        last_goal = Some(goal.clone());
                    }
                    if let crate::protocol::RunEvent::Compaction { compaction } = &event {
                        if compaction.status == "complete" { last_usage.context_input = None; }
                    }
                    if request.compact {
                        if let crate::protocol::RunEvent::Usage { usage } = &mut event { usage.context_input = None; }
                    }
                    if let crate::protocol::RunEvent::Usage { usage } = &mut event {
                        if value["method"] == "thread/tokenUsage/updated" && value["params"]["threadId"] == thread && !turn.is_empty() && value["params"]["turnId"] == turn {
                            if let Some((total, own)) = tokens.report(&value["params"]["tokenUsage"]) {
                                usage.own = own;
                                process.codex_tokens = Some(total);
                            }
                        }
                        // The meter counts to where Codex compacts by itself, as Claude's does.
                        if let Some(usable) = usage.context_window {
                            usage.compact_window = Some(usable);
                            usage.compact_at = Some(super::codex_usage::compacts_at(usable, request.agent.auto_compact_tokens));
                        }
                        last_usage = usage.clone();
                    }
                    if let (Some(watch), crate::protocol::RunEvent::Tool { tool }) = (&process.background, &event) { watch.tool(&request.run_id, tool); }
                    if let Some(channel) = channel { if channel.send(event).is_err() { cancel.cancel(); } }
                }
                // An image Codex drew shows in the reply, from the result its row keeps.
                if let Some(event) = sender.generated(&value, &thread, &staging).await {
                    if let Some(channel) = channel { if channel.send(event).is_err() { cancel.cancel(); } }
                }
                if value["method"] == "turn/completed" && value["params"]["threadId"] == thread {
                    if value["params"]["turn"]["id"] != turn { continue; }
                    questions.close();
                    questions.elicitation.close();
                    questions.steering.ready(false);
                    // Never leave unacknowledged input running invisibly in a parked process.
                    if !steering.is_empty() || !answers.is_empty() { process.healthy = false; }
                    let status = value["params"]["turn"]["status"].as_str().unwrap_or_default();
                    // An interrupted turn leaves the thread loaded for the next reply, and its goal
                    // paused, which Codex would also stop by itself.
                    if status == "interrupted" {
                        if process.goal_active { let _ = send(process, &mut pending, Kind::Pause, "thread/goal/set", json!({"threadId":thread,"origin":"user","status":"paused"})).await; }
                        return Ok(("cancelled".into(), decoder.text));
                    }
                    if status != "completed" {
                        // A turn refused at the usage limit leaves the thread loaded and the
                        // server waiting, for the reply that continues after the reset.
                        if let Some(limit) = decoder.usage_limit.take() {
                            process.limited = true;
                            return Err(limit.text);
                        }
                        process.healthy = false;
                        return Err("Codex could not complete the reply. Check its login, model access, and connection.".into());
                    }
                    if request.compact {
                        if !decoder.compactions.completed() { process.healthy = false; return Err("Codex ended without confirming compaction. The conversation was preserved.".into()); }
                        if let Some(channel) = channel { let _ = channel.send(crate::protocol::RunEvent::Text { text: "Context compacted.".into() }); }
                        return Ok(("complete".into(), "Context compacted.".into()));
                    }
                    // Codex goes on with an active goal by itself: the reply follows its next turn.
                    if status == "completed" && process.goal_active && !cancelling {
                        goal_wait = Some(tokio::time::Instant::now() + super::codex_goals::NEXT_TURN);
                        continue;
                    }
                    break;
                }
            }
        }
        // Codex's code mode can leave a call running in a cell while the agent rests, and nothing
        // but a message ends a rest before its time, which can be hours away.
        if answered && resting {
            let text = crate::reservations::tools::ANSWERED_WHILE_RESTING;
            if steer(
                process,
                &mut pending,
                Kind::Wake,
                (&thread, &turn),
                text,
                &Default::default(),
            )
            .await
            .is_err()
            {
                process.healthy = false;
                return Err("Could not tell Codex that a call of it was answered.".into());
            }
        }
    }
    // A reply that only worked on its goal says where the goal stands.
    if decoder.text.trim().is_empty() {
        if let Some(goal) = &last_goal {
            decoder.text = goal.summary().into();
            if let Some(channel) = channel {
                let _ = channel.send(crate::protocol::RunEvent::Text {
                    text: decoder.text.clone(),
                });
            }
        }
    }
    if decoder.text.trim().is_empty()
        && !visualizer.has_visuals()
        && !sender.has_files()
        && !shower.has_artifacts()
        && !screen_tools.has_screens()
        && !decoder.proposed_plans.completed()
        && !decoder.sent_interim()
        && !asked
    {
        process.healthy = false;
        return Err(
            "The CLI finished without a text response. Check Connections or try another model."
                .into(),
        );
    }
    if request.agent.output_schema.is_some() {
        let value = serde_json::from_str(&decoder.text).unwrap_or(Value::Null);
        decoder.text = crate::structured_output::result(&value)?;
        if let Some(channel) = channel {
            let _ = channel.send(crate::protocol::RunEvent::Text {
                text: decoder.text.clone(),
            });
        }
    }
    // Commands whose processes Codex keeps going after their calls returned are the chat's
    // background work from now on, which the process's output tells the end of.
    for item in background_terminals(process, &thread, &cancel).await {
        if let Some(event) = decoder.left_running(&format!("codex:{thread}:{item}")) {
            if let (Some(watch), crate::protocol::RunEvent::Tool { tool }) =
                (&process.background, &event)
            {
                watch.tool(&request.run_id, tool);
            }
            if let Some(channel) = channel {
                let _ = channel.send(event);
            }
        }
    }
    // The billing route may only be available while this exact thread is loaded.
    // Optional read failure must never turn a successful reply into an error.
    let usage_id = process.next_id;
    process.next_id += 1;
    let estimate = async {
        process.stdin.write_all(format!("{}\n", json!({"id":usage_id,"method":"account/usage/read","params":{"threadId":thread}})).as_bytes()).await.ok()?;
        while let Some(line) = process.lines.recv().await {
            let Line::Out(line) = line else {
                continue;
            };
            let Ok(v) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if v["id"] == usage_id {
                let usage = &v["result"]["threadUsage"];
                return (usage["threadId"] == thread).then(|| usage.clone());
            }
        }
        None
    };
    let reading = tokio::select! {
        _ = cancel.cancelled() => None,
        result = tokio::time::timeout(Duration::from_secs(5), estimate) => result.ok().flatten(),
    };
    let credits = reading
        .as_ref()
        .and_then(|reading| crate::spend::micros(&reading["estimatedUsageCreditsMicros"]));
    process.codex_credits = credits;
    if let Some(reading) = reading {
        last_usage.session_credits = credits;
        last_usage.session_cost_usd = crate::spend::micros(&reading["estimatedUsageUsdMicros"]);
        last_usage.reply_credits = super::codex_usage::reply_credits(credits_before, credits);
        if let Some(channel) = channel {
            let _ = channel.send(crate::protocol::RunEvent::Usage { usage: last_usage });
        }
    }
    Ok(("complete".into(), decoder.text))
}

/// The items of the commands Codex keeps running in the thread's background terminals
/// (`thread/backgroundTerminals/list`, experimental in Codex 0.178), page by page. A Codex without
/// it answers nothing of them.
async fn background_terminals(
    process: &mut Process,
    thread: &str,
    cancel: &CancellationToken,
) -> Vec<String> {
    let mut items = vec![];
    let mut cursor: Option<String> = None;
    loop {
        let id = process.next_id;
        process.next_id += 1;
        let mut params = json!({"threadId":thread});
        if let Some(cursor) = &cursor {
            params["cursor"] = json!(cursor);
        }
        let page = async {
            let request =
                json!({"id":id,"method":"thread/backgroundTerminals/list","params":params});
            process
                .stdin
                .write_all(format!("{request}\n").as_bytes())
                .await
                .ok()?;
            while let Some(line) = process.lines.recv().await {
                let Line::Out(line) = line else { continue };
                let Ok(value) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if value["id"] == id {
                    return value.get("result").cloned();
                }
            }
            None
        };
        let result = tokio::select! {
            _ = cancel.cancelled() => None,
            result = tokio::time::timeout(Duration::from_secs(5), page) => result.ok().flatten(),
        };
        let Some(result) = result else { break };
        items.extend(
            result["data"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|terminal| terminal["itemId"].as_str().map(String::from)),
        );
        cursor = result["nextCursor"].as_str().map(String::from);
        if cursor.is_none() {
            break;
        }
    }
    items
}

/// Keeps what Codex reported of the chat's goal, which the reply's next turns follow while it is
/// active, and shows it.
fn report_goal(
    decoder: &mut Decoder,
    goal: &Value,
    process: &mut Process,
    last: &mut Option<super::codex_goals::GoalSnapshot>,
    channel: Option<&EventSink>,
    cancel: &CancellationToken,
) {
    if let Some(event) = decoder.goal(goal) {
        if let crate::protocol::RunEvent::Goal { goal } = &event {
            process.goal_active = goal.active();
            *last = Some(goal.clone());
        }
        if let Some(channel) = channel {
            if channel.send(event).is_err() {
                cancel.cancel();
            }
        }
    }
}

#[cfg(test)]
#[path = "codex_deadline_tests.rs"]
mod deadline_tests;

#[cfg(test)]
#[path = "codex_native_tests.rs"]
mod native_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn structured_output_is_a_turn_parameter_and_clears_when_disabled() {
        let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","instructions":"","outputSchema":"{\"type\":\"object\",\"properties\":{\"answer\":{\"type\":\"string\"}},\"required\":[\"answer\"],\"additionalProperties\":false}"},"messages":[{"role":"user","text":"Answer"}]})).unwrap();
        request.validate().unwrap();
        let schema: Value =
            serde_json::from_str(request.agent.output_schema.as_ref().unwrap()).unwrap();
        assert_eq!(turn_params(&request, "root")["outputSchema"], schema);
        assert!(start_params(&request, false).get("outputSchema").is_none());
        request.compact = true;
        assert!(turn_params(&request, "root").get("outputSchema").is_none());
        request.compact = false;
        request.agent.output_schema = None;
        assert!(turn_params(&request, "root").get("outputSchema").is_none());
    }
    #[test]
    fn fast_mode_is_each_turns_service_tier_and_never_the_threads() {
        let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","instructions":""},"messages":[{"role":"user","text":"Go"}]})).unwrap();
        assert!(turn_params(&request, "thread")
            .get("serviceTierForTurn")
            .is_none());
        for (fast, tier) in [(true, "fast"), (false, "default")] {
            request.agent.fast_mode = Some(fast);
            request.validate().unwrap();
            let turn = turn_params(&request, "thread");
            assert_eq!(turn["serviceTierForTurn"], tier);
            assert!(turn.get("serviceTier").is_none());
            assert!(start_params(&request, false).get("serviceTier").is_none());
        }
    }
    #[test]
    fn persistent_mode_is_the_turns_effort_and_the_next_turn_names_the_chats_own_again() {
        let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"conversationId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","reasoning":"high","instructions":"","persistent":true},"messages":[{"role":"user","text":"Watch it"}]})).unwrap();
        request.validate().unwrap();
        let efforts = |request: &RunRequest| {
            let turn = turn_params(request, "thread");
            (
                turn["effort"].clone(),
                turn["collaborationMode"]["settings"]["reasoning_effort"].clone(),
            )
        };
        let persistent = (json!("persistent"), json!("persistent"));
        assert_eq!(efforts(&request), persistent);
        request.agent.plan_mode = true;
        assert_eq!(efforts(&request), persistent);
        assert!(start_params(&request, false).get("effort").is_none());
        // Its agent says what comes next before every rest, so a chat that begins in it has the
        // tool at hand, and any other finds it once the mode is turned on.
        let loaded = |request: &RunRequest| {
            dynamic_tools(request, false)
                .iter()
                .any(|tool| tool["name"] == UP_NEXT && tool["deferLoading"] == false)
        };
        assert!(loaded(&request) && !held_back_guidance(&request).contains(UP_NEXT));
        request.agent.persistent = Some(false);
        assert!(!loaded(&request) && held_back_guidance(&request).contains(UP_NEXT));
        assert_eq!(efforts(&request), (json!("high"), json!("high")));
        // The model's own level, which only the collaboration mode can name.
        request.agent.reasoning.clear();
        assert_eq!(efforts(&request), (Value::Null, Value::Null));
    }
    #[test]
    fn proposed_plan_mode_uses_native_collaboration_and_build_resets_it() {
        let mut request:RunRequest=serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","reasoning":"low","instructions":"","planMode":true},"messages":[{"role":"user","text":"Plan"}]})).unwrap();
        let params = turn_params(&request, "thread");
        assert_eq!(
            params["collaborationMode"],
            json!({"mode":"plan","settings":{"model":"fixture","reasoning_effort":"low","developer_instructions":null}})
        );
        assert_eq!(
            start_params(&request, false)["sandbox"],
            "danger-full-access"
        );
        request.agent.plan_mode = false;
        assert_eq!(
            turn_params(&request, "thread")["collaborationMode"]["mode"],
            "default"
        );
        let mut d = Decoder::default();
        assert!(d.decode_codex_server(&json!({"method":"item/plan/delta","params":{"threadId":"child","itemId":"p","delta":"Foreign"}}),"thread").is_empty());
        assert!(!d.proposed_plans.completed());
    }
    #[test]
    fn a_thread_takes_the_developer_instructions_its_reply_worked_out() {
        let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"conversationId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","instructions":""},"codexInstructions":"Test to the end.","messages":[{"role":"user","text":"Hi"}]})).unwrap();
        // Until its config is read, nothing replaces the profile's own.
        assert!(start_params(&request, false)
            .get("developerInstructions")
            .is_none());
        request.codex_developer = Some("Answer in French.\n\nTest to the end.".into());
        assert_eq!(
            start_params(&request, false)["developerInstructions"],
            "Answer in French.\n\nTest to the end."
        );
    }
    #[test]
    fn persistent_turns_resume_exact_thread_and_only_send_new_input() {
        let root = tempfile::tempdir().unwrap();
        let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"conversationId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","instructions":""},"messages":[{"role":"user","text":"Earlier request"}]})).unwrap();
        request.native_session =
            super::super::sessions::Session::prepare(root.path(), &request).unwrap();
        assert_eq!(start_params(&request, false)["ephemeral"], false);
        assert!(start_params(&request, false)["dynamicTools"].is_array());
        let session = request.native_session.take().unwrap();
        let id = session.id().to_string();
        session.bind(&id, true).unwrap();
        drop(session);
        request
            .messages
            .push(serde_json::from_value(json!({"role":"assistant","text":"Final only"})).unwrap());
        request
            .messages
            .push(serde_json::from_value(json!({"role":"user","text":"Continue"})).unwrap());
        request.agent.model = "new-model".into();
        request.agent.reasoning = "high".into();
        request.native_session =
            super::super::sessions::Session::prepare(root.path(), &request).unwrap();
        let params = start_params(&request, false);
        assert_eq!(params["threadId"], id);
        assert_eq!(params["excludeTurns"], true);
        assert_eq!(params["model"], "new-model");
        assert!(params.get("dynamicTools").is_none());
        assert!(params.get("ephemeral").is_none());
        let turn = turn_params(&request, &id);
        assert_eq!(turn["input"].as_array().unwrap().len(), 1);
        assert_eq!(turn["input"][0]["text"], "Continue");
        assert_eq!(turn["effort"], "high");
        assert_eq!(turn["summary"], "auto");
    }
    #[test]
    fn a_fork_goes_through_its_turn_and_a_refused_one_starts_a_thread_from_the_saved_messages() {
        let root = tempfile::tempdir().unwrap();
        let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"conversationId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","instructions":""},"messages":[{"role":"user","text":"Earlier request"},{"role":"assistant","text":"Earlier answer"},{"role":"user","text":"Next"}]})).unwrap();
        let mut session = super::super::sessions::Session::prepare(root.path(), &request)
            .unwrap()
            .unwrap();
        session.resumed = true;
        session.native_fork = Some(super::super::sessions::NativeFork {
            thread: "source-thread".into(),
            turn: "kept-turn".into(),
            cwd: Some("C:/work".into()),
        });
        request.native_session = Some(session);
        assert_eq!(thread_method(&request), "thread/fork");
        let params = start_params(&request, false);
        assert_eq!(params["threadId"], "source-thread");
        assert_eq!(params["lastTurnId"], "kept-turn");
        assert_eq!(params["cwd"], "C:/work");
        assert_eq!(params["excludeTurns"], true);
        assert!(params.get("dynamicTools").is_none());
        let turn = turn_params(&request, "forked-thread");
        assert_eq!(turn["input"].as_array().unwrap().len(), 1);
        assert_eq!(turn["input"][0]["text"], "Next");
        let session = request.native_session.as_mut().unwrap();
        session.fork_refused();
        assert_eq!(thread_method(&request), "thread/start");
        let params = start_params(&request, false);
        assert!(params.get("lastTurnId").is_none() && params.get("threadId").is_none());
        assert!(params["dynamicTools"].is_array());
        let turn = turn_params(&request, "new-thread");
        assert!(turn["input"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Earlier answer"));
    }
    #[test]
    fn only_current_skills_are_native_inputs_and_arguments_remain_literal() {
        let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"","instructions":""},"messages":[
            {"role":"user","text":"/old","skills":[{"name":"old","path":"/old/SKILL.md"}]},
            {"role":"assistant","text":"Done"},
            {"role":"user","text":"/review quote $(literal)","skills":[{"name":"review","path":"/selected/profile/review/SKILL.md"}]}
        ]})).unwrap();
        assert!(request.validate().is_ok());
        let params = turn_params(&request, "thread");
        assert_eq!(params["input"].as_array().unwrap().len(), 2);
        assert_eq!(
            params["input"][1],
            json!({"type":"skill","name":"review","path":"/selected/profile/review/SKILL.md"})
        );
        let text = params["input"][0]["text"].as_str().unwrap();
        assert!(text.contains("$review quote $(literal)"));
        assert!(text.contains("/old"));
        assert_eq!(request.messages[2].text, "/review quote $(literal)");
        request.messages[2].skills.clear();
        assert_eq!(
            turn_params(&request, "thread")["input"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        request.agent.provider = "claude".into();
        assert!(request.validate().is_err());
    }
    #[test]
    fn mentions_are_current_turn_inputs_and_never_replayed_from_history() {
        let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"","instructions":""},"messages":[
            {"role":"user","text":"$old","mentions":[{"kind":"app","name":"Old","path":"app://old","token":"$old"}]},
            {"role":"assistant","text":"Done"},
            {"role":"user","text":"Read @src/file.ts with $demo","mentions":[{"kind":"file","name":"src/file.ts","path":"/project/src/file.ts","token":"@src/file.ts"},{"kind":"app","name":"Demo","path":"app://demo","token":"$demo"}]}
        ]})).unwrap();
        assert!(request.validate().is_ok());
        let params = turn_params(&request, "thread");
        assert_eq!(params["input"].as_array().unwrap().len(), 3);
        assert_eq!(
            params["input"][1],
            json!({"type":"mention","name":"src/file.ts","path":"/project/src/file.ts"})
        );
        assert_eq!(
            params["input"][2],
            json!({"type":"mention","name":"Demo","path":"app://demo"})
        );
        request.messages.last_mut().unwrap().mentions.clear();
        assert_eq!(
            turn_params(&request, "thread")["input"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        request.agent.provider = "claude".into();
        assert!(request.validate().is_err());
    }
    #[test]
    fn a_steer_carries_its_images_skills_and_mentions_as_a_turns_message_does() {
        use super::super::steering::{Carried, Message};
        let plain = steer_input("Check the tests", &Carried::default());
        assert_eq!(
            plain,
            [json!({"type":"text","text":"Check the tests","text_elements":[]})]
        );
        let message: Message = serde_json::from_value(json!({"id":uuid::Uuid::new_v4(),"text":"$review this with $demo",
            "images":[{"id":uuid::Uuid::new_v4(),"name":"a \"b\".png","mediaType":"image/png","hash":"a".repeat(64),"bytes":5}],
            "skills":[{"name":"review","path":"/profile/review/SKILL.md"}],
            "mentions":[{"kind":"app","name":"Demo","path":"app://demo","token":"$demo"}]})).unwrap();
        let (input, mut carried) = message.split().unwrap();
        carried.images[0].data = Some("aGVsbG8=".into());
        assert_eq!(
            steer_input(&input.text, &carried),
            [
                json!({"type":"text","text":"$review this with $demo","text_elements":[]}),
                json!({"type":"skill","name":"review","path":"/profile/review/SKILL.md"}),
                json!({"type":"mention","name":"Demo","path":"app://demo"}),
                json!({"type":"text","text":"Image 1 attached to this message. Filename: \"a \\\"b\\\".png\"","text_elements":[]}),
                json!({"type":"image","url":"data:image/png;base64,aGVsbG8="}),
            ]
        );
    }
    #[test]
    fn image_inputs_preserve_order_and_replay_images_as_visual_data() {
        let request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"","instructions":""},"messages":[{"role":"user","text":"first","images":[{"id":uuid::Uuid::new_v4(),"name":"first.png","mediaType":"image/png","data":"aGVsbG8="}]},{"role":"assistant","text":"seen"},{"role":"user","text":"second","images":[{"id":uuid::Uuid::new_v4(),"name":"second.jpeg","mediaType":"image/jpeg","data":"d29ybGQ="}]}]})).unwrap();
        let params = turn_params(&request, "thread");
        assert_eq!(
            params["input"][2],
            json!({"type":"image","url":"data:image/png;base64,aGVsbG8="})
        );
        assert_eq!(
            params["input"][4],
            json!({"type":"image","url":"data:image/jpeg;base64,d29ybGQ="})
        );
        assert!(params["input"][3]["text"]
            .as_str()
            .unwrap()
            .contains("message 3"));
        assert!(!params["input"][0]["text"]
            .as_str()
            .unwrap()
            .contains("aGVsbG8="));
    }
    #[test]
    fn server_requests_keep_full_access_ephemeral_state_and_prompt_as_data() {
        let request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture-model","reasoning":"high","instructions":"Do not reinterpret quotes"},"messages":[{"role":"user","text":"'\" $(literal)\nhello"}]})).unwrap();
        assert_eq!(
            start_params(&request, false),
            json!({"approvalPolicy":{"granular":{"sandbox_approval":false,"rules":false,"skill_approval":false,"request_permissions":false,"mcp_elicitations":true}},"sandbox":"danger-full-access","ephemeral":true,"model":"fixture-model","dynamicTools":dynamic_tools(&request, false)})
        );
        let turn = turn_params(&request, "fixture-thread");
        assert_eq!(turn["effort"], "high");
        assert_eq!(turn["input"][0]["text"], request.prompt());
        assert!(start_params(&request, false).get("cwd").is_none()); // Inherit validated process cwd, including WSL.
    }
    /// The tools a chat has, those in Agent Studio's namespace included.
    fn tool_names(tools: &[Value]) -> Vec<String> {
        let mut names: Vec<String> = tools
            .iter()
            .flat_map(|t| match t["tools"].as_array() {
                Some(inner) => inner.clone(),
                None => vec![t.clone()],
            })
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect();
        names.sort();
        names
    }
    #[test]
    fn saved_chats_get_workflow_tools_and_orchestrators_dynamic_tools() {
        let names = |request: &RunRequest| tool_names(&dynamic_tools(request, false));
        let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"","reasoning":"","instructions":""},"messages":[{"role":"user","text":"hi"}]})).unwrap();
        assert!(!names(&request).contains(&"workflow_save".to_string()));
        request.conversation_id = Some(uuid::Uuid::new_v4().to_string());
        assert!(names(&request).contains(&"workflow_save".to_string()));
        assert!(!names(&request).contains(&"dynamic_spawn".to_string()));
        request.mission = Some(super::super::workflow_calls::Binding {
            run_id: uuid::Uuid::new_v4().to_string(),
            role: "orchestrator".into(),
        });
        assert!(request.validate().is_ok());
        assert!(names(&request).contains(&"dynamic_spawn".to_string()));
        request.conversation_only = true;
        assert!(request.validate().is_err());
    }
    #[test]
    fn tools_a_chat_uses_now_and_then_wait_in_a_namespace_until_the_agent_finds_them() {
        let sorted = |list: &[&[&str]]| {
            let mut names: Vec<String> = list.concat().iter().map(|n| n.to_string()).collect();
            names.sort();
            names
        };
        // Codex accepts a deferred dynamic tool only in a namespace, and only those are deferred.
        let split = |tools: Vec<Value>| {
            let (namespaces, loaded): (Vec<Value>, Vec<Value>) =
                tools.into_iter().partition(|t| t["type"] == "namespace");
            assert_eq!(namespaces.len(), 1);
            assert_eq!(namespaces[0]["name"], NAMESPACE);
            let held = namespaces[0]["tools"].as_array().unwrap().clone();
            assert!(held
                .iter()
                .all(|t| t["type"] == "function" && t["deferLoading"] == true));
            assert!(loaded.iter().all(|t| t["deferLoading"] == false));
            (tool_names(&held), tool_names(&loaded))
        };
        let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"conversationId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"","reasoning":"","instructions":""},"messages":[{"role":"user","text":"hi"}]})).unwrap();
        let (held, loaded) = split(dynamic_tools(&request, false));
        // Every tool held back is one the chat has, so a renamed tool fails here.
        let cell = &[HELD_BACK_UNLESS_DIRECT][..];
        assert_eq!(
            held,
            sorted(&[
                HELD_BACK,
                HELD_BACK_WORKFLOW,
                HELD_BACK_UNLESS_ASSISTANT,
                cell
            ])
        );
        // The ones replies use often stay loaded, and pc_wait, which a command the gate refuses
        // names.
        assert_eq!(
            loaded,
            [
                "pc_wait",
                "send_files",
                "studio_ask_user",
                "studio_update_plan",
                "visualize"
            ]
        );
        // A static workflow's assistant keeps the two it uses before every change.
        let mut assistant = request.clone();
        assistant.workflow_assistant = true;
        let (held, loaded) = split(dynamic_tools(&assistant, false));
        assert_eq!(held, sorted(&[HELD_BACK, HELD_BACK_WORKFLOW, cell]));
        assert!(HELD_BACK_UNLESS_ASSISTANT
            .iter()
            .all(|name| loaded.contains(&name.to_string())));
        // An orchestrator keeps the workflow tools loaded beside its own.
        request.mission = Some(super::super::workflow_calls::Binding {
            run_id: uuid::Uuid::new_v4().to_string(),
            role: "orchestrator".into(),
        });
        let (held, loaded) = split(dynamic_tools(&request, false));
        // It starts its agents with dynamic_spawn, so it has none of the tools that start chats.
        let others: Vec<&str> = HELD_BACK
            .iter()
            .copied()
            .filter(|name| !super::super::chat_calls::NAMES.contains(name))
            .collect();
        assert_eq!(held, sorted(&[&others]));
        assert!(HELD_BACK_WORKFLOW
            .iter()
            .chain(HELD_BACK_UNLESS_ASSISTANT)
            .chain(&["dynamic_spawn", "dynamic_complete"])
            .all(|name| loaded.contains(&name.to_string())));
        // Calls from the namespace are Agent Studio's own, as are a chat's older top-level tools.
        assert!(own_namespace(&Value::Null) && own_namespace(&json!(NAMESPACE)));
        assert!(!own_namespace(&json!("mcp")));
    }
    #[test]
    fn a_new_thread_calls_pc_wait_outside_code_mode_where_its_codex_offers_it() {
        let request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"conversationId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"","reasoning":"","instructions":""},"messages":[{"role":"user","text":"hi"}]})).unwrap();
        let tools = dynamic_tools(&request, true);
        let namespace = |name: &str| {
            tools
                .iter()
                .find(|t| t["type"] == "namespace" && t["name"] == name)
                .cloned()
        };
        // pc_wait and chat_wait alone, loaded, in the namespace its app-server offers outside
        // code mode.
        let waits = namespace(WAITS_NAMESPACE).expect("the waits' namespace");
        assert_eq!(
            tool_names(waits["tools"].as_array().unwrap()),
            ["chat_wait", "pc_wait"]
        );
        let wait = &waits["tools"][0];
        assert_eq!(wait["name"], "pc_wait");
        assert_eq!(wait["type"], "function");
        assert_eq!(wait["deferLoading"], false);
        // Its call waits as a Claude chat's does, and reads as Claude's tool reads.
        let claude = crate::reservations::tools::tools()
            .into_iter()
            .find(|t| t["name"] == "pc_wait")
            .unwrap();
        assert_eq!(wait["description"], claude["description"]);
        // Nowhere else: not among the tools loaded at the top, nor among those held back.
        assert!(!tools.iter().any(|t| t["name"] == "pc_wait"));
        let held = namespace(NAMESPACE).unwrap();
        assert!(!tool_names(held["tools"].as_array().unwrap())
            .iter()
            .any(|name| name == "pc_wait" || name == "chat_wait"));
        assert!(!held_back_guidance(&request).contains("pc_wait"));
        // chat_start says where to find the wait for what it starts, which no script reaches.
        let start = |tools: &Value| {
            tools
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["name"] == "chat_start")
                .and_then(|t| t["description"].as_str())
                .unwrap()
                .contains("agent_studio_waits.chat_wait")
        };
        assert!(start(&held["tools"]));
        let cells = dynamic_tools(&request, false);
        let cells = cells.iter().find(|t| t["name"] == NAMESPACE).unwrap();
        assert!(!start(&cells["tools"]));
        // Its calls are Agent Studio's own.
        assert!(own_namespace(&json!(WAITS_NAMESPACE)));
        // A new thread takes them; a process without the flag keeps pc_wait loaded at the top,
        // as a code-mode tool, with what Codex reads of it besides.
        assert_eq!(start_params(&request, true)["dynamicTools"], json!(tools));
        let nested = dynamic_tools(&request, false);
        let nested = nested.iter().find(|t| t["name"] == "pc_wait").unwrap();
        assert_ne!(nested["description"], claude["description"]);
        assert!(nested["description"]
            .as_str()
            .unwrap()
            .starts_with(claude["description"].as_str().unwrap()));
        // An unsaved chat reserves nothing, so it has no wait either.
        let mut unsaved = request.clone();
        unsaved.conversation_id = None;
        assert!(!dynamic_tools(&unsaved, true)
            .iter()
            .any(|t| t["name"] == WAITS_NAMESPACE));
    }
    #[test]
    fn the_guidance_names_the_tools_held_back_and_asks_to_read_them_first() {
        let mut request: RunRequest = serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"conversationId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"","reasoning":"","instructions":""},"messages":[{"role":"user","text":"hi"}]})).unwrap();
        let held = held_back_guidance(&request);
        assert!(
            held.starts_with("compare_files, show_artifact, update_up_next, save_screen, "),
            "{held}"
        );
        assert!(held.contains(
            "dynamic_start, time_report, chat_start, chat_read, chat_stop and chat_accounts wait in your tool search, under agent_studio"
        ));
        assert!(held.contains("workflow_read, workflow_save, "));
        assert!(held.contains("read the description of the one you need"));
        assert!(request.guidance().contains(&held));
        // An unsaved chat has no workflow tools to hold back.
        request.conversation_id = None;
        let held = held_back_guidance(&request);
        assert!(
            held.contains("and call_mcp_tool wait") && !held.contains("workflow"),
            "{held}"
        );
        assert!(request.guidance().contains(&held));
        // Claude's Agent Studio tools wait in its own tool search, which shows their schemas.
        request.agent.provider = "claude".into();
        assert!(!request.guidance().contains("under agent_studio"));
    }
    #[test]
    fn plan_tool_validates_parent_and_bounds_without_changing_work() {
        let mut decoder = Decoder::default();
        let mut value = json!({"id":"call","method":"item/tool/call","params":{"threadId":"root","tool":"studio_update_plan","arguments":{"plan":[{"step":"Check","status":"inProgress"}]}}});
        let (response, events) = plan_response(&value, "root", &mut decoder).unwrap();
        assert_eq!(response["result"]["success"], true);
        assert!(
            matches!(&events[0], crate::protocol::RunEvent::Plan{plan} if plan.revision == 1 && plan.steps[0].status == "running")
        );
        assert!(plan_response(&value, "root", &mut decoder)
            .unwrap()
            .1
            .is_empty());
        value["params"]["threadId"] = json!("child");
        assert_eq!(
            plan_response(&value, "root", &mut decoder).unwrap().0["result"]["success"],
            false
        );
        value["params"]["threadId"] = json!("root");
        value["params"]["arguments"]["plan"][0]["status"] = json!("invented");
        assert_eq!(
            plan_response(&value, "root", &mut decoder).unwrap().0["result"]["success"],
            false
        );
        value["params"]["arguments"]["plan"] = json!([{"step":"Check","status":"completed"}]);
        assert!(
            matches!(&plan_response(&value, "root", &mut decoder).unwrap().1[0], crate::protocol::RunEvent::Plan{plan} if plan.revision == 2)
        );
        // Any number of steps of any length, past the 64 steps earlier releases accepted.
        let long = "Check ".repeat(500);
        value["params"]["arguments"]["plan"] =
            json!(vec![json!({"step":long,"status":"pending"}); 65]);
        value["params"]["arguments"]["explanation"] = json!("Why ".repeat(1000));
        let (response, events) = plan_response(&value, "root", &mut decoder).unwrap();
        assert_eq!(response["result"]["success"], true);
        assert!(
            matches!(&events[0], crate::protocol::RunEvent::Plan{plan} if plan.steps.len() == 65 && plan.steps[64].title == long)
        );
        value["params"]["arguments"]["explanation"] = json!(7);
        assert_eq!(
            plan_response(&value, "root", &mut decoder).unwrap().0["result"]["success"],
            false
        );
    }
}
