//! The restricted Codex protocol runs separately from app-server chat threads.
use super::{home, record, send};
use serde_json::json;
use std::io::Read;

pub(super) fn enabled() -> bool {
    home().parent().unwrap().join(".fixture-metadata").is_file()
}

// Only booleans reach the synthetic trace. Include command options as
// well as stdin so an accidental --config override cannot go unnoticed.
pub(super) fn private_guidance(text: &str) -> bool {
    let marked = |s: &str| {
        [
            "Shared orchard guidance",
            "Orchard rules",
            "QA CHAT INSTRUCTIONS",
        ]
        .iter()
        .any(|marker| s.contains(marker))
    };
    marked(text) || std::env::args().any(|s| marked(&s))
}

pub(super) fn run(args: &[String]) {
    let root = home();
    if !enabled() {
        std::process::exit(2);
    }
    for expected in [
        "--json",
        "--ephemeral",
        "--ignore-user-config",
        "--ignore-rules",
        "features.shell_tool=false",
        "features.apply_patch_freeform=false",
        "gpt-5.6-luna",
    ] {
        assert!(args.iter().any(|arg| arg == expected));
    }
    assert!(args.windows(2).any(|a| a == ["--sandbox", "read-only"]));
    let mut prompt = String::new();
    std::io::stdin().read_to_string(&mut prompt).unwrap();
    assert!(!prompt.contains("QA CHAT INSTRUCTIONS"));
    let (method, answer) = if prompt.contains("Choose an icon for a project folder shown") {
        ("icon", "code")
    } else if prompt.contains("Generate a short conversation title for") {
        let title = if prompt.contains("[invalid-title]") {
            "More than\none line"
        } else {
            "Orchard notes"
        };
        ("title", title)
    } else {
        panic!("Unexpected background request")
    };
    record(
        "CODEX_HOME",
        json!({"method":method,
            "guidance":private_guidance(&prompt),
            "schema":prompt.contains("additionalProperties")
        }),
    );
    if prompt.contains("[interrupted-title]") {
        // Let the driver interrupt exactly this private process after the
        // concurrent answer is durable. No dependence on CLI startup time.
        let waiting = root.parent().unwrap().join(".naming");
        std::fs::write(&waiting, b"waiting").unwrap();
        while waiting.exists() {
            std::thread::sleep(std::time::Duration::from_millis(80));
        }
    }
    if prompt.contains("[slow-title]") {
        std::thread::sleep(std::time::Duration::from_secs(4));
    }
    send(json!({"type":"thread.started","thread_id":crate::id()}));
    send(json!({"type":"turn.started"}));
    send(
        json!({"type":"item.completed","item":{"id":"answer","type":"agent_message","text":answer}}),
    );
    send(
        json!({"type":"turn.completed","usage":{"input_tokens":30,"cached_input_tokens":0,"output_tokens":2}}),
    );
}
