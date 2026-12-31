//! Holding a Codex chat's commands while another chat holds this computer,
//! as Claude chats' own gate does (`tools::Session::gate`). Codex runs `preToolUse` hooks before a
//! shell command and blocks the command when one denies it with a reason. Each Windows Codex chat
//! starts its app-server with one such hook given as a session flag (`-c hooks.PreToolUse=...`):
//! this app's own program in its gate mode (`GATE_ARG`), which asks the running app over a named
//! pipe whether the command may run and prints Codex's refusal when it may not. Codex runs hook
//! commands through PowerShell on Windows, so the program is called with `&` (a quoted program
//! alone failed, and Codex lets a command through when its hook fails).
//!
//! Codex runs a session-flag hook only once it is trusted by the hash Codex gives its
//! definition, which Codex does not document. The app asks Codex for it instead: once per Codex
//! executable and hook command, an app-server started with the hook and no thread lists its hooks
//! (`hooks/list`), and the key and hash it reports go with every launch after
//! (`-c hooks.state={...}`, which Codex merges with the user's own trust entries). Both are kept
//! in memory and in app data `reservations/codex-gate.json`. Found 2026-11-24 on Codex 0.172. There is no
//! other way in: `thread/start`'s `config` registers no hooks, and the `untrusted` approval mode, whose
//! requests the app could have held, is gone since that version.
//!
//! A Codex chat in a WSL distribution this computer manages gets the same hook, run by the
//! distribution's shell: this Windows program at the path the distribution reaches it by
//! (`/mnt/<drive>/…`), started through WSL's interop, with the pipe and the chat passed into the
//! distribution and back out through `WSLENV` (requested 2026-11-24). A distribution without
//! interop cannot run it, and its commands go ahead as when any hook fails. Other systems have no
//! named pipe to this app: their Codex chats are not held yet.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

/// The argument that runs this program as Codex's gate hook.
pub const GATE_ARG: &str = "--pc-gate";
/// Where the gate finds the running app, and the chat it asks for: set on each Codex chat's
/// app-server, whose hooks inherit them.
const PIPE_ENV: &str = "AGENT_STUDIO_PC_PIPE";
const CHAT_ENV: &str = "AGENT_STUDIO_PC_CHAT";
/// The folder a chat that makes a proposal is kept to (`context_files::keeps`).
const KEPT_ENV: &str = "AGENT_STUDIO_PC_KEPT";
/// How long Codex waits for the gate, which answers at once unless it holds the command (`HOLD`).
const TIMEOUT_SECONDS: u64 = 30;
/// The same in a chat that makes a proposal, and how long its hook waits for the app: Codex runs the command of a
/// hook that ran out of time, which nobody would have looked at, so that this one refuses it long before.
const KEPT_TIMEOUT_SECONDS: u64 = 120;
const KEPT_WAITS: std::time::Duration = std::time::Duration::from_secs(60);
/// How long the gate holds a build or a run that only waits for a slot or for room before it refuses
/// it, as Claude's does for longer (`tools::HOLD`). Codex's models run commands from script cells,
/// which hand back after 30 seconds while they run: past that a held command would have its agent
/// ask after it again and again, where a refusal sends it to `pc_wait`, which waits without a request.
/// Short of `TIMEOUT_SECONDS` by what the hook takes to start on a busy computer, through a shell,
/// since Codex runs the command of a hook that ran out of time.
#[cfg(any(windows, test))]
const HOLD: std::time::Duration = std::time::Duration::from_secs(20);
/// How long a check of an installed Codex has the gate hold one instead: longer than Codex waits.
#[cfg(test)]
pub(crate) static LONGER: OnceLock<std::time::Duration> = OnceLock::new();
#[cfg(windows)]
fn hold() -> std::time::Duration {
    #[cfg(test)]
    if let Some(longer) = LONGER.get() {
        return *longer;
    }
    HOLD
}

/// The named pipe this app answers the gate on.
static PIPE: OnceLock<String> = OnceLock::new();
/// Trust Codex gave the gate, by Codex executable and hook command.
static TRUSTED: Mutex<Option<HashMap<String, Trust>>> = Mutex::new(None);

/// The key and hash Codex trusts a session-flag hook by.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trust {
    pub key: String,
    pub hash: String,
}

/// A TOML basic string, as Codex reads `-c` values.
fn toml_string(text: &str) -> String {
    let mut out = String::from('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The hook command: this program in its gate mode, called as PowerShell calls a quoted path.
fn hook_command(program: &Path) -> String {
    format!(
        "& '{}' {GATE_ARG}",
        program.to_string_lossy().replace('\'', "''")
    )
}

/// The hook command inside a WSL distribution: this Windows program, at the path the
/// distribution reaches it by, run through WSL's interop by the distribution's shell.
fn wsl_hook_command(program: &str) -> String {
    format!("'{}' {GATE_ARG}", program.replace('\'', r"'\''"))
}

/// Where a WSL distribution reaches a program of this computer's drives: `/mnt/<drive>/…`.
pub(crate) fn linux_program(program: &Path) -> Option<String> {
    let text = program.to_string_lossy();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    let mut chars = text.chars();
    let drive = chars.next().filter(char::is_ascii_alphabetic)?;
    if chars.next() != Some(':') {
        return None;
    }
    Some(format!(
        "/mnt/{}{}",
        drive.to_ascii_lowercase(),
        text[2..].replace('\\', "/")
    ))
}

/// The tools the gate is asked about: shell commands, which Codex names `Bash` to hooks, and every
/// MCP server's tools, which it names `mcp__<server>__<tool>` (Codex's hooks documentation).
const GATED: &str = "^(Bash|mcp__.+)$";
/// The same for a chat that works on a proposal, whose patches are asked about too.
const GATED_WITH_PATCHES: &str = "^(Bash|apply_patch|mcp__.+)$";
/// The same for one that works in another worktree than before: every tool that is told of a file or folder.
const GATED_WITH_FILES: &str = "^(Bash|apply_patch|view_image|read_mcp_resource|mcp__.+)$";
/// Those of them that run no command, and so wait for nobody.
#[cfg_attr(not(windows), allow(dead_code))]
const BESIDE_SHELLS: [&str; 3] = [
    crate::context_files::PATCH,
    "view_image",
    "read_mcp_resource",
];

/// The session flag that adds the gate before every shell command and MCP tool call, before every
/// patch of a chat that is `kept` to its folder, and before all that is told of a file where it `has_moved` to another.
pub fn hook_flag(command: &str, kept: bool, has_moved: bool) -> String {
    let (gated, seconds) = match (kept, has_moved) {
        (true, _) => (GATED_WITH_PATCHES, KEPT_TIMEOUT_SECONDS),
        (_, true) => (GATED_WITH_FILES, TIMEOUT_SECONDS),
        _ => (GATED, TIMEOUT_SECONDS),
    };
    format!(
        "hooks.PreToolUse=[{{matcher = {}, hooks = [{{type = \"command\", command = {}, timeout = {seconds}}}]}}]",
        toml_string(gated),
        toml_string(command)
    )
}

/// The session flag that trusts the gate.
pub fn trust_flag(trust: &Trust) -> String {
    format!(
        "hooks.state={{{} = {{trusted_hash = {}}}}}",
        toml_string(&trust.key),
        toml_string(&trust.hash)
    )
}

/// The session flag that has Codex offer Agent Studio's waits (`codex_chat::WAITS_NAMESPACE`)
/// outside code mode: its model calls `pc_wait` as a tool of its own rather than from a cell, and
/// its turn waits for the answer as Claude's does, without a request to the model meanwhile
/// (requested 2026-12-16: "In practice I want parity between the two"). In a cell, which yields
/// after 30 seconds or as soon as the model asks, the model could go on working, end the cell or
/// end its turn instead of waiting. It replaces a list the user's own configuration gives.
pub fn direct_waits_flag() -> String {
    format!(
        "features.code_mode.direct_only_tool_namespaces=[{}]",
        toml_string(crate::providers::codex_chat::WAITS_NAMESPACE)
    )
}

/// Whether each Codex took `direct_waits_flag()`, as this run asked it.
static DIRECT: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);

/// `direct_waits_flag()` for a Codex that takes it, asked once per Codex in each run. A Codex that
/// does not know a `-c` key refuses to start (Codex 0.178 has the option, unknown to earlier ones),
/// and `features list` with the flag answers at once, starting no thread, model or connection. A
/// check that never answers is asked again next time; a refused flag is left out.
pub async fn direct_waits(exe: &crate::providers::Executable) -> Option<String> {
    let flag = direct_waits_flag();
    // The file it runs, which an update of it changes (`pool::installed`); a WSL Codex, whose file
    // this computer cannot read, by its launch.
    let codex = format!(
        "{}|{}|{}",
        exe.program.display(),
        crate::wsl::reusable_prefix(exe).join("\u{1f}"),
        crate::pool::installed(exe).unwrap_or_default()
    );
    let known = DIRECT
        .lock()
        .ok()?
        .as_ref()
        .and_then(|known| known.get(&codex))
        .copied();
    let takes = match known {
        Some(takes) => takes,
        None => {
            let mut c = exe.command();
            c.args(["features", "list", "-c", &flag])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            // A liveness bound, as the trust's probe has.
            let status = tokio::time::timeout(std::time::Duration::from_secs(60), c.status())
                .await
                .ok()?
                .ok()?;
            DIRECT
                .lock()
                .ok()?
                .get_or_insert_with(HashMap::new)
                .insert(codex, status.success());
            status.success()
        }
    };
    takes.then_some(flag)
}

/// Whether a chat's launch offers Agent Studio's waits outside code mode (`direct_waits`).
pub fn launches_direct_waits(command: &std::process::Command) -> bool {
    let flag = direct_waits_flag();
    command.get_args().any(|arg| arg == flag.as_str())
}

/// What a Codex chat's app-server takes to run the gate: its `-c` values and environment.
pub struct Launch {
    pub flags: Vec<String>,
    pub env: Vec<(&'static str, String)>,
}

/// The program Codex runs as the gate: this one (`gate_main`).
#[cfg(not(test))]
fn gate_program() -> Option<std::path::PathBuf> {
    std::env::current_exe().ok()
}
/// A test's program is no gate: the checks of an installed Codex have the server's, which
/// `cargo build -p agent-studio-server` makes beside it.
#[cfg(test)]
fn gate_program() -> Option<std::path::PathBuf> {
    let program = std::env::current_exe().ok()?;
    let server = program.parent()?.with_file_name("agent-studio-server.exe");
    server.is_file().then_some(server)
}

/// The gate for a Codex chat with tools, on Windows or in one of its WSL distributions, or None
/// where it cannot run: another system, no pipe, or a Codex that did not report the gate's trust. The
/// chat works in `folder`, as its computer names it, and in another worktree than before where it `has_moved`.
pub async fn launch(
    exe: &crate::providers::Executable,
    conversation: &str,
    data: &Path,
    folder: Option<&str>,
    has_moved: bool,
) -> Option<Launch> {
    if !cfg!(windows) {
        return None;
    }
    let pipe = PIPE.get()?.clone();
    let program = gate_program()?;
    let mut env = vec![(PIPE_ENV, pipe), (CHAT_ENV, conversation.to_string())];
    let kept = folder.filter(|own| crate::context_files::is_proposal(own));
    env.extend(kept.map(|own| (KEPT_ENV, own.to_string())));
    let command = match &exe.wsl {
        None => hook_command(&program),
        Some(_) => {
            // The pipe and the chat cross into the distribution with the launch and back out to
            // this program with the hook: WSLENV names them without a direction.
            env.push((
                "WSLENV",
                crate::wsl::passing(&format!("{PIPE_ENV}:{CHAT_ENV}:{KEPT_ENV}")),
            ));
            wsl_hook_command(&linux_program(&program)?)
        }
    };
    let flag = hook_flag(&command, kept.is_some(), has_moved);
    let trust = trust(exe, data, &command, &flag).await?;
    Some(Launch {
        flags: vec![flag, trust_flag(&trust)],
        env,
    })
}

/// The Codex executable and hook the trust holds for: the whole session flag, since Codex trusts
/// a hash of the hook's definition, matcher included, and skips a hook whose definition changed.
/// A WSL Codex is named by its launch, which this computer cannot read the file of, so its trust
/// is kept for the run alone.
fn identity(exe: &crate::providers::Executable, hook: &str) -> Option<String> {
    if exe.wsl.is_some() {
        return Some(format!(
            "wsl|{}|{hook}",
            crate::wsl::reusable_prefix(exe).join("\u{1f}")
        ));
    }
    let meta = std::fs::metadata(&exe.program).ok()?;
    let modified = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis();
    Some(format!(
        "{}|{}|{modified}|{hook}",
        exe.program.display(),
        meta.len()
    ))
}

async fn trust(
    exe: &crate::providers::Executable,
    data: &Path,
    command: &str,
    hook: &str,
) -> Option<Trust> {
    let identity = identity(exe, hook)?;
    if let Some(trust) = TRUSTED
        .lock()
        .ok()?
        .as_ref()
        .and_then(|known| known.get(&identity))
        .cloned()
    {
        return Some(trust);
    }
    let trust = if exe.wsl.is_some() {
        probe(exe, data, "/", command, hook).await?
    } else {
        let file = data.join("reservations").join("codex-gate.json");
        let mut saved: HashMap<String, Trust> = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        match saved.get(&identity) {
            Some(trust) => trust.clone(),
            None => {
                let trust = probe(exe, data, &data.to_string_lossy(), command, hook).await?;
                saved.insert(identity.clone(), trust.clone());
                if let Some(folder) = file.parent() {
                    let _ = std::fs::create_dir_all(folder);
                }
                let _ = std::fs::write(&file, serde_json::to_vec(&saved).ok()?);
                trust
            }
        }
    };
    if let Ok(mut known) = TRUSTED.lock() {
        known
            .get_or_insert_with(HashMap::new)
            .insert(identity, trust.clone());
    }
    Some(trust)
}

/// Asks Codex for the gate's trust: an app-server started with the hook lists it, untrusted, with
/// its key and hash, for `folder` as Codex reaches it. It starts no thread or turn, and ends as
/// any CLI of this app ends, with its input, so a WSL one leaves nothing behind.
async fn probe(
    exe: &crate::providers::Executable,
    data: &Path,
    folder: &str,
    command: &str,
    hook: &str,
) -> Option<Trust> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let mut c = exe.command();
    c.args(["app-server", "--stdio", "-c", hook])
        .current_dir(data)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let mut child = c.spawn().ok()?;
    let (mut input, output) = (child.stdin.take()?, child.stdout.take()?);
    let asked = async {
        let mut lines = BufReader::new(output).lines();
        let send = |value: Value| format!("{value}\n");
        input
            .write_all(send(json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"agent_studio","version":"0.1.0"},"capabilities":{"experimentalApi":true}}})).as_bytes())
            .await
            .ok()?;
        loop {
            let value: Value =
                serde_json::from_str(&lines.next_line().await.ok()??).unwrap_or_default();
            if value["id"] == 1 {
                break;
            }
        }
        input
            .write_all(
                format!(
                    "{}{}",
                    send(json!({"method":"initialized"})),
                    send(json!({"id":2,"method":"hooks/list","params":{"cwds":[folder]}}))
                )
                .as_bytes(),
            )
            .await
            .ok()?;
        loop {
            let value: Value =
                serde_json::from_str(&lines.next_line().await.ok()??).unwrap_or_default();
            if value["id"] == 2 {
                return gate_trust(&value, command);
            }
        }
    };
    // A liveness bound: an app-server that never answers is not waited for.
    let trust = tokio::time::timeout(std::time::Duration::from_secs(60), asked)
        .await
        .ok()
        .flatten();
    exe.end(child, Some(input), None, None).await;
    trust
}

/// The gate's trust in a `hooks/list` answer: the session-flag hook running `command`.
fn gate_trust(answer: &Value, command: &str) -> Option<Trust> {
    answer["result"]["data"]
        .as_array()?
        .iter()
        .flat_map(|entry| entry["hooks"].as_array().into_iter().flatten())
        .find(|hook| hook["source"] == "sessionFlags" && hook["command"] == command)
        .and_then(|hook| {
            Some(Trust {
                key: hook["key"].as_str()?.into(),
                hash: hook["currentHash"].as_str()?.into(),
            })
        })
}

/// Answers the gate on a named pipe of its own for as long as the app runs.
#[cfg(windows)]
pub fn serve(broker: std::sync::Arc<super::Broker>) {
    let name = format!(
        r"\\.\pipe\agent-studio-pc-{}",
        uuid::Uuid::new_v4().simple()
    );
    let _ = PIPE.set(name.clone());
    // A pipe belongs to the runtime that made it, so it is made and served in one task of the
    // app's runtime. A gate that asks before it is made lets its command run.
    crate::runtime::spawn(async move {
        let _ = listen(&name, broker, None).await;
    });
}

/// Serves the gate on `name` until the pipe fails, telling `ready` once it accepts questions.
#[cfg(windows)]
async fn listen(
    name: &str,
    broker: std::sync::Arc<super::Broker>,
    ready: Option<tokio::sync::oneshot::Sender<()>>,
) -> std::io::Result<()> {
    use tokio::net::windows::named_pipe::ServerOptions;
    let next = || {
        ServerOptions::new()
            .reject_remote_clients(true)
            .create(name)
    };
    let mut server = ServerOptions::new()
        .first_pipe_instance(true)
        .reject_remote_clients(true)
        .create(name)?;
    if let Some(ready) = ready {
        let _ = ready.send(());
    }
    loop {
        if server.connect().await.is_err() {
            server = next()?;
            continue;
        }
        let connected = std::mem::replace(&mut server, next()?);
        let broker = broker.clone();
        tokio::spawn(async move {
            let _ = answer(connected, &broker).await;
        });
    }
}

/// One question of the gate: may this chat run this command, or call this MCP tool? Messages
/// other chats sent the chat's own agent come with the answer.
#[cfg(windows)]
async fn answer(
    pipe: tokio::net::windows::named_pipe::NamedPipeServer,
    broker: &super::Broker,
) -> std::io::Result<()> {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    let (read, mut write) = tokio::io::split(pipe);
    let mut line = String::new();
    let mut read = BufReader::new(read);
    read.read_line(&mut line).await?;
    let request: Value = serde_json::from_str(&line).unwrap_or_default();
    let reply = match (request["chat"].as_str(), request["command"].as_str()) {
        (Some(chat), Some(command)) => {
            let thread = request["thread"].as_str();
            let agent = broker.sub_agent(chat, thread);
            let asker = super::Asker { chat, agent };
            let refusal = decide(
                broker,
                asker,
                request["tool"].as_str().unwrap_or_default(),
                (command, &request["input"]),
                request["cwd"].as_str(),
                request["call"].as_str(),
                request["kept"].as_str(),
            );
            let deny = match refusal {
                Some((
                    shell,
                    refusal @ super::Refusal {
                        place: Some(place), ..
                    },
                )) => {
                    broker.at_gate(place, true);
                    let mut end = [0u8; 1];
                    tokio::select! {
                        refusal = shell.held(broker, refusal, hold()) => refusal.map(|r| r.reason),
                        // Codex ended the hook. Where it took too long to start, its command
                        // runs all the same; where its turn was stopped, its end follows.
                        _ = read.read(&mut end) => {
                            broker.give_up(place, true);
                            return Ok(());
                        }
                    }
                }
                refusal => refusal.map(|(_, refusal)| refusal.reason),
            };
            // Messages wait for the chat's own agent; a sub-agent hears what came for its own work.
            let messages = thread
                .filter(|thread| agent.is_some() || broker.main_thread(chat, thread))
                .and_then(|_| broker.deliver(asker));
            match (deny, messages) {
                (Some(deny), Some(messages)) => json!({"deny": format!("{deny}\n\n{messages}")}),
                (Some(deny), None) => json!({"deny": deny}),
                (None, Some(messages)) => json!({"context": messages}),
                (None, None) => json!({}),
            }
        }
        _ => json!({}),
    };
    write.write_all(format!("{reply}\n").as_bytes()).await?;
    write.flush().await
}

/// Whether `asker` must wait to call the hook's `tool`, and why: an MCP server's tool, or else the
/// shell with `command`, run in `cwd`, whose repository sizes a build. Agent Studio's own tools,
/// pc_wait among them, answer for themselves. One `kept` to its folder changes nothing elsewhere.
/// `input`: all that the call holds.
#[cfg(any(windows, test))]
fn decide(
    broker: &super::Broker,
    asker: super::Asker,
    tool: &str,
    (command, input): (&str, &Value),
    cwd: Option<&str>,
    call: Option<&str>,
    kept: Option<&str>,
) -> Option<(super::tools::Shell, super::Refusal)> {
    let cwd = cwd.map(str::trim).filter(|cwd| !cwd.is_empty());
    let shell = super::tools::Shell {
        chat: asker.chat.into(),
        agent: asker.agent.map(String::from),
        command: command.into(),
        folders: cwd.map(Into::into).into_iter().collect(),
        call: call.map(String::from),
        wait: "pc_wait",
        // Codex's hook does not say whether its agent waits: 0.2% of its commands that neither
        // build, test nor serve took longer than five minutes (46,783 in a month).
        awaited: true,
    };
    let runs = json!({ "command": command });
    let refused = kept.and_then(|own| crate::context_files::keeps(own, cwd, tool, &runs));
    // One that names a worktree the chat worked in before, or runs there, would reach another chat's files.
    let refused = refused.or_else(|| {
        let names = crate::worktrees::names::of(asker.chat)?;
        names.refuses(&json!({ "command": command, "input": input }), cwd)
    });
    if let Some(reason) = refused {
        return Some((
            shell,
            super::Refusal {
                reason,
                place: None,
            },
        ));
    }
    let refusal = match crate::protocol::activity::mcp_tool(tool) {
        Some((server, called)) => broker
            .gate_call(asker, server, called, call, shell.wait)
            .map(|reason| super::Refusal {
                reason,
                place: None,
            }),
        None if tool.starts_with("mcp__") || BESIDE_SHELLS.contains(&tool) => None,
        None => shell.ask(broker),
    };
    refusal.map(|refusal| (shell, refusal))
}

/// What the app answers the gate.
#[derive(Debug, Default, PartialEq)]
pub struct Reply {
    /// Why the command must wait.
    pub deny: Option<String>,
    /// Messages for the chat's agent, while its command runs.
    pub context: Option<String>,
}

/// What the gate asks the app: the hook's tool, the command a shell call runs and the folder it
/// runs in, the call's activity identity and the thread it was made in.
pub struct Question<'a> {
    pub tool: &'a str,
    pub command: &'a str,
    /// All that the call holds, the command as well.
    pub input: &'a Value,
    pub cwd: Option<&'a str>,
    pub call: Option<&'a str>,
    pub thread: Option<&'a str>,
    /// The folder the chat is kept to.
    pub kept: Option<&'a str>,
}

/// Asks the app on `pipe` whether `chat` may make the call `question` names. Nothing when the
/// app does not answer, since a gate that fails holds nothing: but a chat that is kept to its folder,
/// for which nobody would be left to do that, is held.
pub fn ask(pipe: &str, chat: &str, question: &Question) -> Reply {
    let line = json!({
        "chat": chat, "tool": question.tool, "command": question.command, "cwd": question.cwd,
        "input": question.input, "call": question.call, "thread": question.thread, "kept": question.kept,
    });
    let line = line.to_string();
    if question.kept.is_none() {
        return asked(pipe, &line).unwrap_or_default();
    }
    let (tell, told) = std::sync::mpsc::channel();
    let pipe = pipe.to_owned();
    // It ends with this program, where the app never answers.
    std::thread::spawn(move || tell.send(asked(&pipe, &line)));
    let reply = told.recv_timeout(KEPT_WAITS).ok().flatten();
    reply.unwrap_or_else(|| unanswered(question))
}

/// What a call hears that nobody could be asked about.
fn unanswered(question: &Question) -> Reply {
    Reply {
        deny: question.kept.map(|_| crate::context_files::UNKEPT.into()),
        context: None,
    }
}

fn asked(pipe: &str, line: &str) -> Option<Reply> {
    use std::io::{BufRead, BufReader, Write};
    // Between two questions the pipe has no instance waiting for a moment.
    let mut file = None;
    for _ in 0..40 {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe)
        {
            Ok(opened) => {
                file = Some(opened);
                break;
            }
            Err(error) if error.raw_os_error() == Some(231) => {
                std::thread::sleep(std::time::Duration::from_millis(50))
            }
            Err(_) => return None,
        }
    }
    let mut file = file?;
    writeln!(file, "{line}").ok()?;
    let mut line = String::new();
    BufReader::new(file).read_line(&mut line).ok()?;
    let reply: Value = serde_json::from_str(&line).ok()?;
    Some(Reply {
        deny: reply["deny"].as_str().map(String::from),
        context: reply["context"].as_str().map(String::from),
    })
}

/// This program as Codex's gate hook: reads the hook's input, asks the app, and prints Codex's
/// refusal when the command must wait, or the messages the chat's agent reads as it runs.
/// Always exits 0: a gate that fails lets the command run, but for a chat that is kept to its folder, whose
/// calls it refuses whatever it is that failed.
pub fn gate_main() -> i32 {
    use std::io::Read;
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let own = |name: &str| std::env::var(name).ok();
    let (app, kept) = (own(PIPE_ENV).zip(own(CHAT_ENV)), own(KEPT_ENV));
    let output = refusal(&input, kept.as_deref(), |question| match &app {
        Some((pipe, chat)) => ask(pipe, chat, question),
        None => unanswered(question),
    });
    if let Some(output) = output {
        print!("{output}");
    }
    0
}

/// The hook's output for its input, given how the app answers.
fn refusal(
    input: &str,
    kept: Option<&str>,
    ask: impl FnOnce(&Question) -> Reply,
) -> Option<String> {
    let denies = |reason: &str| {
        json!({"hookSpecificOutput":{
            "hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":reason
        }})
        .to_string()
    };
    let Ok(hook) = serde_json::from_str::<Value>(input) else {
        return kept.map(|_| denies(crate::context_files::UNKEPT));
    };
    if hook["hook_event_name"] != "PreToolUse" {
        return None;
    }
    let thread = hook["session_id"].as_str();
    // The call's activity identity, as the tool decoder names a Codex call.
    let call = match (thread, hook["tool_use_id"].as_str()) {
        (Some(thread), Some(id)) => Some(format!("codex:{thread}:{id}")),
        _ => None,
    };
    let question = Question {
        tool: hook["tool_name"].as_str().unwrap_or_default(),
        command: hook["tool_input"]["command"].as_str().unwrap_or_default(),
        input: &hook["tool_input"],
        cwd: hook["cwd"].as_str(),
        call: call.as_deref(),
        thread,
        kept,
    };
    let output = match ask(&question) {
        Reply {
            deny: Some(reason), ..
        } => return Some(denies(&reason)),
        Reply {
            context: Some(context),
            ..
        } => json!({"hookSpecificOutput":{
            "hookEventName":"PreToolUse","additionalContext":context
        }}),
        Reply { .. } => return None,
    };
    Some(output.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flags_are_toml_codex_reads() {
        let command = hook_command(Path::new(
            r"C:\Users\O'Neil\AppData\Local\Agent Studio\agent-studio.exe",
        ));
        assert_eq!(
            command,
            r"& 'C:\Users\O''Neil\AppData\Local\Agent Studio\agent-studio.exe' --pc-gate"
        );
        let hook: toml::Value = toml::from_str(&hook_flag(&command, false, false)).unwrap();
        let group = &hook["hooks"]["PreToolUse"][0];
        assert_eq!(group["matcher"].as_str(), Some(GATED));
        // Codex tests the matcher as a regular expression against the hook's tool name.
        let gated = regex::Regex::new(GATED).unwrap();
        assert!(gated.is_match("Bash") && gated.is_match("mcp__unreal-mcp__execute_python"));
        assert!(!gated.is_match("apply_patch") && !gated.is_match("update_plan"));
        let kept: toml::Value = toml::from_str(&hook_flag(&command, true, false)).unwrap();
        let kept = kept["hooks"]["PreToolUse"][0]["matcher"].as_str().unwrap();
        assert!(regex::Regex::new(kept).unwrap().is_match("apply_patch"));
        assert_eq!(group["hooks"][0]["type"].as_str(), Some("command"));
        assert_eq!(
            group["hooks"][0]["command"].as_str(),
            Some(command.as_str())
        );
        assert_eq!(group["hooks"][0]["timeout"].as_integer(), Some(30));
        let trust = Trust {
            key: r"C:\<session-flags>\config.toml:pre_tool_use:0:0".into(),
            hash: "sha256:745fe2".into(),
        };
        let state: toml::Value = toml::from_str(&trust_flag(&trust)).unwrap();
        assert_eq!(
            state["hooks"]["state"][trust.key.as_str()]["trusted_hash"].as_str(),
            Some("sha256:745fe2")
        );
        assert_eq!(toml_string("a\tb"), "\"a\\u0009b\"");
    }

    #[tokio::test]
    async fn the_direct_waits_flag_goes_only_to_a_codex_that_takes_it() {
        let flag: toml::Value = toml::from_str(&direct_waits_flag()).unwrap();
        assert_eq!(
            flag["features"]["code_mode"]["direct_only_tool_namespaces"],
            toml::Value::Array(vec![toml::Value::String(
                crate::providers::codex_chat::WAITS_NAMESPACE.into()
            )])
        );
        // Codex refuses to start with a `-c` key it does not know, as `features list` shows.
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("codex.cjs");
        let asked = dir.path().join("asked.txt");
        std::fs::write(
            &script,
            format!(
                "const fs = require('fs');\nconst [mode, ...args] = process.argv.slice(2);\nfs.appendFileSync({}, mode + '\\n');\nconst takes = mode === 'takes' && args.join(' ') === 'features list -c ' + {};\nif (!takes) console.error('Error: unknown configuration field');\nprocess.exit(takes ? 0 : 1);\n",
                serde_json::to_string(&asked.to_string_lossy()).unwrap(),
                serde_json::to_string(&direct_waits_flag()).unwrap()
            ),
        )
        .unwrap();
        let codex = |mode: &str| crate::providers::Executable {
            provider: "codex".into(),
            program: "node".into(),
            prefix: vec![script.to_string_lossy().into(), mode.into()],
            wsl: None,
        };
        assert_eq!(
            direct_waits(&codex("takes")).await,
            Some(direct_waits_flag())
        );
        assert_eq!(direct_waits(&codex("refuses")).await, None);
        // Asked once per Codex in a run.
        assert_eq!(
            direct_waits(&codex("takes")).await,
            Some(direct_waits_flag())
        );
        assert_eq!(direct_waits(&codex("refuses")).await, None);
        assert_eq!(std::fs::read_to_string(&asked).unwrap(), "takes\nrefuses\n");
        // The launch names it when it was given.
        let mut command = std::process::Command::new("codex");
        command.args(["app-server", "--stdio", "-c", "web_search=\"live\""]);
        assert!(!launches_direct_waits(&command));
        command.args(["-c", &direct_waits_flag()]);
        assert!(launches_direct_waits(&command));
    }

    #[test]
    fn the_trust_is_read_from_the_session_flag_hook_running_the_gate() {
        let command = "& 'C:\\app.exe' --pc-gate";
        let answer = json!({"id":2,"result":{"data":[{"cwd":"C:\\x","hooks":[
            {"key":"C:\\Users\\u\\.codex\\config.toml:pre_tool_use:0:0","source":"user","command":command,"currentHash":"sha256:user"},
            {"key":"C:\\<session-flags>\\config.toml:pre_tool_use:0:0","source":"sessionFlags","command":"node other.mjs","currentHash":"sha256:other"},
            {"key":"C:\\<session-flags>\\config.toml:pre_tool_use:1:0","source":"sessionFlags","command":command,"currentHash":"sha256:gate","trustStatus":"untrusted"}
        ]}]}});
        assert_eq!(
            gate_trust(&answer, command),
            Some(Trust {
                key: "C:\\<session-flags>\\config.toml:pre_tool_use:1:0".into(),
                hash: "sha256:gate".into()
            })
        );
        assert_eq!(gate_trust(&json!({"error":{"code":1}}), command), None);
    }

    #[test]
    fn the_hook_refuses_only_what_the_app_refuses_and_names_the_call() {
        let input = json!({"session_id":"t1","cwd":"D:\\modeler","hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"cargo build"},"tool_use_id":"exec-1"}).to_string();
        let mut asked = None;
        let output = refusal(&input, None, |question| {
            asked = Some((
                question.tool.to_string(),
                question.command.to_string(),
                question.call.map(String::from),
                question.thread.map(String::from),
            ));
            // Where it runs, whose repository sizes a build.
            assert_eq!(question.cwd, Some("D:\\modeler"));
            Reply {
                deny: Some("Wait for the benchmark.".into()),
                context: None,
            }
        })
        .unwrap();
        assert_eq!(
            asked,
            Some((
                "Bash".into(),
                "cargo build".into(),
                Some("codex:t1:exec-1".into()),
                Some("t1".into())
            ))
        );
        let output: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(output["hookSpecificOutput"]["permissionDecision"], "deny");
        assert_eq!(
            output["hookSpecificOutput"]["permissionDecisionReason"],
            "Wait for the benchmark."
        );
        // Messages reach the agent beside a command that runs.
        let context = refusal(&input, None, |_| Reply {
            deny: None,
            context: Some("A message from another chat.".into()),
        })
        .unwrap();
        let context: Value = serde_json::from_str(&context).unwrap();
        assert_eq!(
            context["hookSpecificOutput"],
            json!({"hookEventName":"PreToolUse","additionalContext":"A message from another chat."})
        );
        assert!(refusal(&input, None, |_| Reply::default()).is_none());
        assert!(refusal("not json", None, |_| panic!("never asked")).is_none());
        let other = json!({"hook_event_name":"PostToolUse"}).to_string();
        assert!(refusal(&other, None, |_| panic!("never asked")).is_none());
        // An MCP call goes by its tool's name, its arguments carrying no command.
        let mcp = json!({"session_id":"t1","hook_event_name":"PreToolUse","tool_name":"mcp__unreal-mcp__execute_python","tool_input":{"code":"print(1)"},"tool_use_id":"call-2"}).to_string();
        refusal(&mcp, Some("C:/data"), |question| {
            assert_eq!(
                (question.tool, question.command),
                ("mcp__unreal-mcp__execute_python", "")
            );
            assert_eq!(question.kept, Some("C:/data"));
            Reply::default()
        });
    }

    /// The same for a chat that has another worktree than before (worktrees/slots.rs), whose patches are asked about.
    #[test]
    fn a_call_that_names_an_earlier_worktree_is_refused() {
        use crate::worktrees::{names::Names, Place};
        let flag: toml::Value = toml::from_str(&hook_flag("gate", false, true)).unwrap();
        let asks = &flag["hooks"]["PreToolUse"][0];
        assert_eq!(asks["matcher"].as_str(), Some(GATED_WITH_FILES));
        let gated = regex::Regex::new(GATED_WITH_FILES).unwrap();
        for tool in ["Bash", "apply_patch", "view_image", "read_mcp_resource"] {
            assert!(gated.is_match(tool), "{tool}");
        }
        assert_eq!(
            asks["hooks"][0]["timeout"].as_integer(),
            Some(TIMEOUT_SECONDS as i64)
        );
        let (chat, one, two) = ("C:/trees/app/fix", "C:/trees/app/1", "C:/trees/app/2");
        let names = Names::new(&Place::Here, chat, two, &[one.into()]).unwrap();
        let names = std::sync::Arc::new(names);
        let id = uuid::Uuid::new_v4().to_string();
        names.are_of(&id);
        let broker = super::super::Broker::new(
            Box::new(|_| {}),
            Box::new(|_| None),
            Box::new(Vec::new),
            None,
        );
        // As the hook hands it on, through the program Codex runs for it.
        let asked = |chat: &str, tool: &str, cwd: &str, input: Value| {
            let hook = json!({"session_id": "t", "cwd": cwd, "hook_event_name": "PreToolUse",
                "tool_name": tool, "tool_input": input, "tool_use_id": "exec-1"});
            let mut reason = None;
            refusal(&hook.to_string(), None, |own| {
                let asker = super::super::Asker { chat, agent: None };
                let what = (own.command, own.input);
                let refused = decide(&broker, asker, own.tool, what, own.cwd, own.call, None);
                reason = refused.map(|(_, refusal)| refusal.reason);
                Reply::default()
            });
            reason
        };
        let refused = |chat: &str, tool: &str, command: &str| {
            asked(chat, tool, two, json!({ "command": command }))
        };
        let patch = format!("*** Begin Patch\n*** Update File: {one}/a.rs\n*** End Patch");
        for (tool, command) in [
            ("Bash", format!("git -C {one} status")),
            ("Bash", "git -C ../1 status".into()),
            ("apply_patch", patch),
            (
                "apply_patch",
                "*** Begin Patch\n*** Update File: ../1/a.rs\n*** End Patch".into(),
            ),
        ] {
            let why = refused(&id, tool, &command).unwrap();
            assert!(why.contains(two), "{why}");
            assert_eq!(refused("other", tool, &command), None);
        }
        assert_eq!(refused(&id, "Bash", &format!("git -C {two} status")), None);
        // One that runs there, or names it beside its command.
        let status = json!({"command": "git status"});
        assert!(asked(&id, "Bash", one, status.clone()).is_some());
        assert_eq!(asked(&id, "Bash", two, status), None);
        let elsewhere = json!({"command": "git status", "workdir": one});
        assert!(asked(&id, "Bash", two, elsewhere).is_some());
        let reads = |path: &str| {
            let input = json!({"path": format!("{path}/a.md"), "content": one});
            asked(&id, "mcp__files__read", two, input)
        };
        assert!(reads(one).is_some() && reads(two).is_none());
        let moves = json!({"source": format!("{two}/a.md"), "destination": format!("{one}/a.md")});
        assert!(asked(&id, "mcp__files__move", two, moves).is_some());
        // What a patch writes may tell of any folder.
        let writes = format!(
            "*** Begin Patch\n*** Update File: {two}/a.md\n+It was in {one}.\n*** End Patch"
        );
        assert_eq!(refused(&id, "apply_patch", &writes), None);
    }

    /// Whatever fails, a chat that is kept to its folder changes nothing, and every other goes on.
    #[test]
    fn a_kept_chat_is_refused_what_nobody_answers_for() {
        let hook = json!({"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"ls"}});
        let hook = hook.to_string();
        let nobody = |question: &Question| unanswered(question);
        for input in ["", "{ broken", hook.as_str()] {
            let output = refusal(input, Some("C:/data"), nobody).unwrap();
            assert!(output.contains("\"deny\""), "{output}");
            assert_eq!(refusal(input, None, nobody), None);
        }
        let question = Question {
            input: &Value::Null,
            tool: "Bash",
            command: "ls",
            cwd: None,
            call: None,
            thread: None,
            kept: Some("C:/data"),
        };
        let none = r"\\.\pipe\agent-studio-pc-none";
        let reply = ask(none, "own", &question);
        assert_eq!(reply.deny.as_deref(), Some(crate::context_files::UNKEPT));
        let any = Question {
            kept: None,
            ..question
        };
        assert_eq!(ask(none, "any", &any), Reply::default());
        // Codex waits for its hook well past the moment that gives up.
        let flag: toml::Value = toml::from_str(&hook_flag("gate", true, false)).unwrap();
        let seconds = flag["hooks"]["PreToolUse"][0]["hooks"][0]["timeout"].as_integer();
        assert!(seconds.unwrap() as u64 >= 2 * KEPT_WAITS.as_secs());
    }

    #[test]
    fn the_app_holds_mcp_calls_but_not_its_own_tools() {
        let broker = super::super::Broker::new(
            Box::new(|_| {}),
            Box::new(|_| Some("Chunk benchmark".into())),
            Box::new(Vec::new),
            None,
        );
        broker.reserve("run-bench", "bench", "Benchmark", None);
        let deny = |tool: &str, command: &str| {
            decide(
                &broker,
                "ui".into(),
                tool,
                (command, &Value::Null),
                None,
                None,
                None,
            )
            .map(|(_, r)| r.reason)
        };
        let reason = deny("mcp__unreal-mcp__execute_python", "").unwrap();
        assert!(reason.starts_with("This tool call did not run"), "{reason}");
        assert!(reason.contains("Call pc_wait"), "{reason}");
        assert!(deny("mcp__agent_studio__pc_wait", "").is_none());
        assert!(deny("mcp__codex_apps__github_search", "").is_none());
        assert!(deny("Bash", "cargo build")
            .unwrap()
            .starts_with("This command did not run"));
        assert!(deny("Bash", "git status").is_none());
        // One that works on a proposal changes its copies alone, wherever a command of its is run.
        crate::context_files::serves(Path::new("C:/data/kept"));
        let own = "C:/data/kept/context-proposals/Context";
        let keeps = |tool: &str, command: &str, cwd: &str| {
            let (cwd, kept) = (Some(cwd), Some(own));
            decide(
                &broker,
                "own".into(),
                tool,
                (command, &Value::Null),
                cwd,
                None,
                kept,
            )
            .map(|(_, r)| r.reason)
        };
        let patch = |file: &str| format!("*** Begin Patch\n*** Delete File: {file}\n*** End Patch");
        assert!(keeps("apply_patch", &patch("files/a.md"), own).is_none());
        let reason = keeps("apply_patch", &patch("C:/work/app/CLAUDE.md"), own).unwrap();
        assert!(reason.starts_with("This chat works on copies"), "{reason}");
        assert!(keeps("Bash", "rm CLAUDE.md", "C:/work/app").is_some());
        assert!(keeps("Bash", "git status", "C:/work/app").is_none());
        assert!(keeps("mcp__files__write", "", own).is_some());
        // What a sub-agent wants is that one's to wait for.
        let sub_agent = super::super::Asker {
            chat: "api",
            agent: Some("child"),
        };
        let tool = "mcp__unreal-mcp__execute_python";
        assert!(decide(
            &broker,
            sub_agent,
            tool,
            ("", &Value::Null),
            None,
            None,
            None
        )
        .is_some());
        let state = broker.lock();
        let turned_away = &state.turned_away;
        assert!(turned_away.contains_key(&("api".into(), Some("child".into()))));
        assert!(!turned_away.contains_key(&("api".into(), None)));
    }

    #[test]
    fn a_wsl_codex_runs_this_program_at_the_path_its_distribution_reaches() {
        assert_eq!(
            linux_program(Path::new(
                r"C:\Users\O'Neil\AppData\Local\Agent Studio\agent-studio.exe"
            ))
            .as_deref(),
            Some("/mnt/c/Users/O'Neil/AppData/Local/Agent Studio/agent-studio.exe")
        );
        assert_eq!(
            linux_program(Path::new(r"\\?\D:\Apps\agent-studio.exe")).as_deref(),
            Some("/mnt/d/Apps/agent-studio.exe")
        );
        assert_eq!(linux_program(Path::new(r"\\server\share\a.exe")), None);
        let command = wsl_hook_command("/mnt/c/Users/O'Neil/Agent Studio/agent-studio.exe");
        assert_eq!(
            command,
            r"'/mnt/c/Users/O'\''Neil/Agent Studio/agent-studio.exe' --pc-gate"
        );
        let hook: toml::Value = toml::from_str(&hook_flag(&command, false, false)).unwrap();
        assert_eq!(
            hook["hooks"]["PreToolUse"][0]["hooks"][0]["command"].as_str(),
            Some(command.as_str())
        );
    }

    /// Run with `cargo build` first, then `cargo test --lib
    /// the_gate_answers_a_wsl_hook_through_interop -- --ignored` on a computer with a WSL
    /// distribution (AGENT_STUDIO_TEST_WSL, Ubuntu by default) whose interop is on.
    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "runs the built app's gate inside a WSL distribution"]
    async fn the_gate_answers_a_wsl_hook_through_interop() {
        use std::process::Stdio;
        use tokio::io::AsyncWriteExt;
        let app = std::env::current_exe()
            .unwrap()
            .parent()
            .and_then(Path::parent)
            .map(|debug| debug.join("agent-studio.exe"))
            .unwrap();
        assert!(app.exists(), "build the app first: {}", app.display());
        let broker = super::super::Broker::new(
            Box::new(|_| {}),
            Box::new(|_| Some("Chunk benchmark".into())),
            Box::new(Vec::new),
            None,
        );
        let name = format!(
            r"\\.\pipe\agent-studio-pc-test-{}",
            uuid::Uuid::new_v4().simple()
        );
        let (ready, accepting) = tokio::sync::oneshot::channel();
        tokio::spawn({
            let (name, broker) = (name.clone(), broker.clone());
            async move { listen(&name, broker, Some(ready)).await }
        });
        accepting.await.unwrap();
        broker.reserve("run-bench", "bench", "Benchmark", None);
        let distribution =
            std::env::var("AGENT_STUDIO_TEST_WSL").unwrap_or_else(|_| "Ubuntu".into());
        let command = wsl_hook_command(&linux_program(&app).unwrap());
        let ask = |input: Value| {
            let (name, distribution, command) =
                (name.clone(), distribution.clone(), command.clone());
            async move {
                let mut child = tokio::process::Command::new("wsl.exe")
                    .args([
                        "--distribution",
                        &distribution,
                        "--exec",
                        "sh",
                        "-c",
                        &command,
                    ])
                    .env(PIPE_ENV, &name)
                    .env(CHAT_ENV, "ui")
                    .env(
                        "WSLENV",
                        crate::wsl::passing(&format!("{PIPE_ENV}:{CHAT_ENV}")),
                    )
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .creation_flags(0x08000000)
                    .spawn()
                    .unwrap();
                let mut stdin = child.stdin.take().unwrap();
                stdin.write_all(input.to_string().as_bytes()).await.unwrap();
                drop(stdin);
                let output = child.wait_with_output().await.unwrap();
                String::from_utf8_lossy(&output.stdout).into_owned()
            }
        };
        let hook = |command: &str| json!({"session_id":"t1","hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":command},"tool_use_id":"exec-1"});
        let refused: Value = serde_json::from_str(ask(hook("cargo build")).await.trim()).unwrap();
        assert_eq!(refused["hookSpecificOutput"]["permissionDecision"], "deny");
        let reason = refused["hookSpecificOutput"]["permissionDecisionReason"]
            .as_str()
            .unwrap();
        assert!(reason.contains("the chat \"Chunk benchmark\""), "{reason}");
        // A light command runs, and so does every command once the computer is free.
        assert_eq!(ask(hook("git status")).await.trim(), "");
        // One hook asks once: one command waited.
        let report = broker.release("bench").unwrap();
        assert_eq!(report.record["held"]["refused"], 1);
        assert_eq!(ask(hook("cargo build")).await.trim(), "");
    }

    /// Run with `cargo test --lib installed_codex -- --ignored` on a computer with Codex.
    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "starts the installed Codex CLI's app-server, without a thread or turn"]
    async fn the_installed_codex_reports_the_gate_trust() {
        let exe = crate::providers::resolve("codex").await.unwrap();
        let data = tempfile::tempdir().unwrap();
        let command = hook_command(Path::new(r"C:\Program Files\Agent Studio\agent-studio.exe"));
        let folder = data.path().to_string_lossy().into_owned();
        let asks = |kept: bool| {
            let (exe, data, folder, command) = (&exe, data.path(), &folder, &command);
            let hook = hook_flag(command, kept, false);
            async move { probe(exe, data, folder, command, &hook).await.unwrap() }
        };
        let trust = asks(false).await;
        assert!(trust.key.contains("session-flags"), "{trust:?}");
        assert!(trust.hash.starts_with("sha256:"), "{trust:?}");
        // The same definition gets the same hash, and one that asks about patches too another.
        assert_eq!(asks(false).await, trust);
        assert_ne!(asks(true).await.hash, trust.hash);
    }

    /// Until 2026-12-24 a build that waited a few seconds for a slot was refused, and its agent
    /// waited in pc_wait and ran it again.
    #[cfg(windows)]
    #[tokio::test]
    async fn the_pipe_holds_a_build_until_there_is_a_slot_or_its_hook_ends() {
        use crate::protocol::activity::ToolDecoder;
        let broker = super::super::Broker::new(
            Box::new(|_| {}),
            Box::new(|_| None),
            Box::new(Vec::new),
            None,
        );
        broker.read_with(super::super::tests::room_for_one);
        let name = format!(
            r"\\.\pipe\agent-studio-pc-test-{}",
            uuid::Uuid::new_v4().simple()
        );
        let (ready, accepting) = tokio::sync::oneshot::channel();
        tokio::spawn({
            let (name, broker) = (name.clone(), broker.clone());
            async move { listen(&name, broker, Some(ready)).await }
        });
        accepting.await.unwrap();
        broker.run_started("run-ui", "ui");
        let mut decoder = ToolDecoder::default();
        let mut line = |value: Value| decoder.decode("claude", &value).pop().unwrap();
        let build = line(
            json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"b","name":"Bash","input":{"command":"cargo build"}}]}}),
        );
        let built = line(
            json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"b","content":"done"}]}}),
        );
        broker.tool("run-ui", &build);
        // The chat's own agent works in thread t, and a sub-agent of it in another.
        broker.run_started("run-art", "art");
        broker.attach("run-art", "art", None);
        broker.thread("run-art", "t");
        let ask_in = |thread: &'static str| {
            let name = name.clone();
            crate::panics::spawn_blocking_tokio(move || {
                let question = Question {
                    input: &Value::Null,
                    tool: "Bash",
                    command: "cargo test",
                    cwd: None,
                    call: None,
                    thread: Some(thread),
                    kept: None,
                };
                ask(&name, "art", &question)
            })
        };
        let in_line = |count: usize| {
            let broker = broker.clone();
            async move {
                for _ in 0..500 {
                    if broker.snapshot().slots.len() == count {
                        return;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
                panic!("{} in line, not {count}", broker.snapshot().slots.len());
            }
        };
        let own = ask_in("t");
        in_line(1).await;
        let other = ask_in("sub");
        in_line(2).await;
        // A hook Codex ends takes its command's place along.
        {
            use std::io::Write;
            let mut hook = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&name)
                .unwrap();
            writeln!(hook, "{}", json!({"chat":"bench","command":"cargo check"})).unwrap();
            in_line(3).await;
        }
        in_line(2).await;
        assert!(!own.is_finished() && !other.is_finished());
        broker.tool("run-ui", &built);
        assert_eq!(own.await.unwrap(), Reply::default());
        in_line(1).await;
        assert!(!other.is_finished());
        // Its chat's reply ends with the other still in line: that one is told, and asks no more.
        broker.run_ended("run-art");
        let refused = other.await.unwrap().deny.unwrap();
        assert!(refused.starts_with("This build did not run"), "{refused}");
        assert!(broker.snapshot().slots.is_empty());
    }

    /// Until 2026-12-25 every command of a Codex chat waited beside the older work of a measurement,
    /// since its hook does not say whether its agent waits for it.
    #[tokio::test]
    async fn what_ends_soon_starts_beside_older_work_for_codex_as_well() {
        let broker = super::super::Broker::new(
            Box::new(|_| {}),
            Box::new(|_| None),
            Box::new(Vec::new),
            None,
        );
        let settings = super::super::Settings {
            lull_minutes: 0.0,
            ..Default::default()
        };
        broker.set_settings(settings).unwrap();
        broker.run_started("run-ui", "ui");
        let (fuzz, _) = super::super::tests::command("fuzz", "node fuzz.mjs");
        broker.tool("run-ui", &fuzz);
        broker.run_started("run-bench", "bench");
        broker.reserve("run-bench", "bench", "Benchmark", None);
        broker.run_started("run-art", "art");
        let asks = |command| {
            decide(
                &broker,
                "art".into(),
                "Bash",
                (command, &Value::Null),
                None,
                None,
                None,
            )
        };
        for command in ["cargo check", "node a.mjs", "npx playwright test"] {
            assert!(asks(command).is_none(), "{command}");
        }
        for command in ["npm run dev", "pwsh -File Tools/Run-Tests.ps1"] {
            assert!(asks(command).is_some(), "{command}");
        }
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn the_pipe_answers_whether_a_chat_may_run_a_command() {
        let broker = super::super::Broker::new(
            Box::new(|_| {}),
            Box::new(|_| Some("Chunk benchmark".into())),
            Box::new(Vec::new),
            None,
        );
        let name = format!(
            r"\\.\pipe\agent-studio-pc-test-{}",
            uuid::Uuid::new_v4().simple()
        );
        let (ready, accepting) = tokio::sync::oneshot::channel();
        tokio::spawn({
            let (name, broker) = (name.clone(), broker.clone());
            async move { listen(&name, broker, Some(ready)).await }
        });
        accepting.await.unwrap();
        let ask_in = |chat: &'static str, command: &'static str, thread: &'static str| {
            let name = name.clone();
            crate::panics::spawn_blocking_tokio(move || {
                let question = Question {
                    input: &Value::Null,
                    tool: "Bash",
                    command,
                    cwd: None,
                    call: Some("codex:t:c"),
                    thread: Some(thread),
                    kept: None,
                };
                ask(&name, chat, &question)
            })
        };
        let ask_now = |chat: &'static str, command: &'static str| ask_in(chat, command, "t");
        assert_eq!(
            ask_now("ui", "cargo build").await.unwrap(),
            Reply::default()
        );
        // It ended.
        broker.lock().grants.clear();
        broker.reserve("run-bench", "bench", "Benchmark", None);
        let reason = ask_now("ui", "cargo build").await.unwrap().deny.unwrap();
        assert!(reason.contains("Call pc_wait"), "{reason}");
        assert!(reason.contains("the chat \"Chunk benchmark\""), "{reason}");
        assert_eq!(ask_now("ui", "git status").await.unwrap(), Reply::default());
        assert_eq!(
            ask_now("bench", "cargo build").await.unwrap(),
            Reply::default()
        );
        // Questions side by side all get their answer.
        let answers =
            futures_util::future::join_all((0..8).map(|_| ask_now("ui", "npm test"))).await;
        assert!(answers
            .into_iter()
            .all(|answer| answer.unwrap().deny.is_some()));
        // A message goes to the chat's own agent, never to a sub-agent's thread.
        broker.run_started("run-ui", "ui");
        broker.attach("run-ui", "ui", None);
        broker.thread("run-ui", "t");
        broker
            .message("bench", "ui", "Close your editor when you can.", false)
            .unwrap();
        assert_eq!(
            ask_in("ui", "git status", "sub-agent").await.unwrap(),
            Reply::default()
        );
        let context = ask_now("ui", "git status").await.unwrap().context.unwrap();
        assert!(
            context.contains("Close your editor when you can."),
            "{context}"
        );
        // An MCP call that drives a program here waits like a command.
        let mcp = {
            let name = name.clone();
            crate::panics::spawn_blocking_tokio(move || {
                let question = Question {
                    input: &Value::Null,
                    tool: "mcp__unreal-mcp__execute_python",
                    command: "",
                    cwd: None,
                    call: None,
                    thread: Some("t"),
                    kept: None,
                };
                ask(&name, "other", &question)
            })
        };
        let reason = mcp.await.unwrap().deny.unwrap();
        assert!(reason.starts_with("This tool call did not run"), "{reason}");
        // No app on the pipe: the command runs.
        let question = Question {
            input: &Value::Null,
            tool: "Bash",
            command: "cargo build",
            cwd: None,
            call: None,
            thread: None,
            kept: None,
        };
        assert_eq!(
            ask(r"\\.\pipe\agent-studio-pc-nobody", "ui", &question),
            Reply::default()
        );
    }
}
