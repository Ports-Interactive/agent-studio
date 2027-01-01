//! The tools an agent starts other chats with (docs/promises/agents-and-chats.md; requested
//! 2026-12-20: "I would like the agents to be able to start new chats, but they would show as
//! subchats by default (associated), in this way they can start reviews, make assets or call other
//! providers, use other account models when usage limit is near, without needing to use a entire
//! workflow for this"). A started chat is an ordinary one, on the provider, account, model and
//! reasoning its starter chose, listed under the chat that started it. The window of this computer
//! answers the calls (`src/lib/chat-tools.ts`), which reach it as the workflow tools' do
//! (`workflow_calls`); this module holds what agents read of them.
use serde_json::{json, Value};

pub const START: &str = "chat_start";
pub const WAIT: &str = "chat_wait";
pub const READ: &str = "chat_read";
pub const STOP: &str = "chat_stop";
pub const ACCOUNTS: &str = "chat_accounts";
pub const NAMES: [&str; 5] = [START, WAIT, READ, STOP, ACCOUNTS];

/// When to start a chat, which every saved chat's guidance says: how is in the tools' own
/// descriptions. It asks no agent to use one (requested 2026-11-19: prefer one agent).
pub const GUIDANCE: &str = "To have another agent, provider, model or account take on a task, such as a review, an asset, or work an account with more room does once this one nears its usage limit, start a chat with chat_start (Claude: mcp__agent_studio__chat_start): it shows under this chat, and its reply comes back to you. chat_accounts lists the accounts with their usage, and the models.";

const START_DESCRIPTION: &str = "Start another chat: an agent of its own, with the provider, account, model and reasoning you choose, that does the task you give it by itself. It shows under this chat, where the user can open it, read it and write in it, and it reads nothing of this conversation. Returns its id at once. Its reply comes back to you: as a message once both it and your reply have ended, so you may simply end your turn, or sooner through chat_wait when you need it to go on. chat_message sends it more. Read chat_accounts first to choose an account by its usage or a model by its name.";
const WAIT_DESCRIPTION: &str = "Wait until chats you started, or wrote to with chat_message, have ended their replies, however long that takes, and read those replies. Call it when you need them to go on and nothing else is left to do meanwhile. A message from the user or another chat ends the wait early: read it, then call chat_wait again if you still need the replies.";
/// What a Codex agent reads of chat_start besides, in a thread that calls Agent Studio's waits
/// directly (`codex_chat::WAITS_NAMESPACE`): its model looks for a tool among those its scripts
/// reach, and one that found no chat_wait there ended its turn instead of waiting (2026-12-20).
pub const CODEX_DIRECT_WAIT: &str = " chat_wait is one of your own tools, agent_studio_waits.chat_wait, which you call directly: no script reaches it, nor does ALL_TOOLS list it.";
const READ_DESCRIPTION: &str = "Read a chat: how it stands and its latest reply, or its last count messages. One you started, or any other of the user's, as before you write to it with chat_message. Without chat, lists the chats you started, or with list or search the user's: how each stands, when it was last used, and its folder.";
const STOP_DESCRIPTION: &str = "Stop the running reply of a chat you started. What it wrote stays, and chat_message sends it on.";
const ACCOUNTS_DESCRIPTION: &str = "List what chat_start takes: every account with its provider, its computer, whether it can answer now and how much of its usage limits it has used, the one this chat runs on marked; each provider's models with the reasoning levels they offer; and the computers with their recent folders.";

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({"name":name,"description":description,"inputSchema":{
        "type":"object","properties":properties,"required":required,"additionalProperties":false
    },
    // What a chat in Plan mode may call: reading changes nothing.
    "annotations":{"readOnlyHint":reads_only(name)}})
}

/// Whether one of these tools only reads, which a chat in Plan mode may call and Claude Code runs
/// beside other calls (`protocol::activity::queue`).
pub fn reads_only(name: &str) -> bool {
    NAMES.contains(&name) && ![START, STOP].contains(&name)
}

/// The tools of Claude's agent_studio server.
pub fn tools() -> Vec<Value> {
    vec![
        tool(
            START,
            START_DESCRIPTION,
            json!({
                "title":{"type":"string","minLength":1,"description":"What the sidebar calls it, in a few words."},
                "message":{"type":"string","minLength":1,"description":"Its task, with everything it needs to know, files by their absolute paths, and what its reply must hold."},
                "provider":{"type":"string","enum":["claude","codex","gemini"],"description":"This chat's when omitted."},
                "account":{"type":"string","description":"An account of that provider, by its name or id. When omitted, the one a new chat starts on, or one with room when that one cannot answer now."},
                "model":{"type":"string","description":"A model, by its name or id. When omitted, this chat's for its own provider, else the one last chosen for that provider."},
                "reasoning":{"type":"string","description":"A reasoning level the model offers. When omitted, the one that goes with that model."},
                "computer":{"type":"string","description":"The computer it runs on, by its name or id. This chat's when omitted."},
                "folder":{"type":"string","description":"The absolute path of its folder on that computer. When omitted, this chat's folder on its own computer. Empty for a Standalone folder of its own."},
                "separate":{"type":"boolean","description":"List it among the user's chats as one of its own instead of under this one. Its reply then comes back to you only through chat_wait or chat_read."}
            }),
            &["title", "message"],
        ),
        tool(
            WAIT,
            WAIT_DESCRIPTION,
            json!({
                "chats":{"type":"array","items":{"type":"string","minLength":1},"description":"Their ids. When omitted, every chat you started that still works, and those whose answer you asked for."}
            }),
            &[],
        ),
        tool(
            READ,
            READ_DESCRIPTION,
            json!({
                "chat":{"type":"string","minLength":1,"description":"Its id or title."},
                "count":{"type":"integer","minimum":1,"description":"How many of its last messages to read instead of its latest reply, or how many chats to list."},
                "list":{"type":"string","enum":["chats","history"],"description":"List the user's chats, the last used first: chats, those in use, or history, those put away."},
                "search":{"type":"string","minLength":1,"description":"List the user's chats whose title or folder has these words."}
            }),
            &[],
        ),
        tool(
            STOP,
            STOP_DESCRIPTION,
            json!({"chat":{"type":"string","minLength":1,"description":"Its id or title."}}),
            &["chat"],
        ),
        tool(ACCOUNTS, ACCOUNTS_DESCRIPTION, json!({}), &[]),
    ]
}

/// The same tools as Codex dynamic tools. `chat_wait` goes where `pc_wait` does when the thread
/// calls Agent Studio's waits directly (`codex_chat::WAITS_NAMESPACE`).
pub fn codex_tools() -> Vec<Value> {
    tools()
        .into_iter()
        .map(|mut tool| {
            if let Some(fields) = tool.as_object_mut() {
                fields.remove("annotations");
            }
            tool["type"] = json!("function");
            tool["deferLoading"] = json!(false);
            tool
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tools_say_what_each_takes_and_which_only_read() {
        let tools = tools();
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, NAMES);
        let of = |name: &str| tools.iter().find(|t| t["name"] == name).unwrap();
        assert_eq!(
            of(START)["inputSchema"]["required"],
            json!(["title", "message"])
        );
        for (name, reads) in [
            (START, false),
            (WAIT, true),
            (READ, true),
            (STOP, false),
            (ACCOUNTS, true),
        ] {
            assert_eq!(of(name)["annotations"]["readOnlyHint"], reads, "{name}");
            assert_eq!(of(name)["inputSchema"]["additionalProperties"], false);
        }
        // An agent hears that a reply comes back by itself, and how to hear it sooner.
        let start = of(START)["description"].as_str().unwrap();
        assert!(start.contains("you may simply end your turn") && start.contains("chat_wait"));
        // Codex takes none of the fields of an MCP tool.
        for tool in codex_tools() {
            assert_eq!(tool["type"], "function");
            assert!(tool.get("annotations").is_none());
        }
    }

    #[test]
    fn the_guidance_says_when_and_leaves_how_to_the_descriptions() {
        assert!(GUIDANCE.contains("chat_start") && GUIDANCE.contains("chat_accounts"));
        assert!(GUIDANCE.len() < 420, "{}", GUIDANCE.len());
        for tool in tools() {
            let description = tool["description"].as_str().unwrap();
            assert!(!GUIDANCE.contains(description));
        }
    }
}
