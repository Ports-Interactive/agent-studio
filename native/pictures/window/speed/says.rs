//! What the replies these checks play report.
use serde_json::{Value, json};

/// What a reply that writes its answer has said by its report `at`.
pub fn words(at: usize) -> Vec<Value> {
    const SAID: &str = "The change keeps the saved history **intact** and only updates the part of \
        the workspace it owns, as `Workspace::hold` does for a chat that shows.\n\n\
        - A chat is read whole as it opens, and left as another one takes its place.\n\
        - What a reply reports goes into its chat as it arrives.\n\n\
        ```rust\nfn update(value: usize) -> usize {\n    value + 1\n}\n```\n\n";
    let long = SAID.repeat(at * 18 / SAID.len() + 1);
    let end = (at * 18..).find(|end| long.is_char_boundary(*end));
    vec![json!({ "kind": "text", "text": &long[..end.unwrap_or(long.len())] })]
}

/// What a reply says of its sub-agents in its report `at`: every fourth one has another number of them at
/// work, for which the sidebar makes room or leaves some.
pub fn sub_agents(at: usize) -> Vec<Value> {
    const AT_WORK: [usize; 5] = [1, 4, 2, 6, 0];
    let agents = (0..6).map(|agent| {
        let works = agent < AT_WORK[at / 4 % AT_WORK.len()];
        json!({ "id": format!("agent-{agent}"), "name": format!("Read module {agent}"),
            "status": if works { "running" } else { "complete" }, "startMs": 1 })
    });
    vec![json!({ "kind": "tool", "tool": {
        "id": "claude:agents", "revision": at + 1, "category": "agent", "status": "running",
        "name": "Agents", "agents": agents.collect::<Vec<_>>(),
    } })]
}

/// What a reply that works says in its report `at`: each call begins with one and ends two later.
pub fn calls(at: usize) -> Vec<Value> {
    let call = |number: usize, status: &str| {
        json!({ "kind": "tool", "tool": {
            "id": format!("call-{number}"), "revision": if status == "running" { 1 } else { 2 },
            "category": "tool", "status": status, "name": "Bash", "operation": "command",
            "commandRun": true, "detail": format!("Run the tests of module {number}"),
            "facts": [], "sources": [], "agents": [], "elapsedMs": 50,
            "startMs": number * 25,
        } })
    };
    let ended = at.checked_sub(2).map(|before| call(before, "complete"));
    [call(at, "running")].into_iter().chain(ended).collect()
}
