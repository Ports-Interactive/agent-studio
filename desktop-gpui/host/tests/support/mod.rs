//! Standalone executables used only by the journeys test. They exchange protocol records
//! over real stdin/stdout handles and never contact a provider.
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{self, BufRead, Write},
    path::Path,
};

pub fn stage(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    for name in ["codex", "claude", "agy"] {
        let path = dir.join(format!("{name}{}", env::consts::EXE_SUFFIX));
        assert!(!path.exists(), "refuse to replace a fixture");
        fs::hard_link(env::current_exe().unwrap(), &path)
            .or_else(|_| fs::copy(env::current_exe()?, &path).map(|_| ()))
            .unwrap();
    }
}

pub fn fixture() -> bool {
    let program = env::args_os().next().unwrap();
    let Some(cli @ ("codex" | "claude" | "agy")) =
        Path::new(&program).file_stem().and_then(|s| s.to_str())
    else {
        return false;
    };
    assert!(env::var_os("STUDIO_HOST_MUST_NOT_INHERIT").is_none());
    let args: Vec<_> = env::args().skip(1).collect();
    assert!(!args.iter().any(|arg| arg.contains("CLI TEST MESSAGE")));
    if args.iter().any(|arg| arg == "--version") {
        println!("{cli} 1.2.3");
        return true;
    }
    match cli {
        "codex" if args.iter().any(|arg| arg == "app-server") => codex(),
        "codex" if args.iter().any(|arg| arg == "login") => println!("Logged in using ChatGPT"),
        "codex" if args.iter().any(|arg| arg == "features") => println!(),
        _ => std::process::exit(2),
    }
    true
}

fn send(json: Value) {
    let mut out = io::stdout().lock();
    writeln!(out, "{json}").unwrap();
    out.flush().unwrap();
}

fn codex() {
    let mut thread = super::id();
    for line in io::stdin().lock().lines() {
        let message: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let id = &message["id"];
        let params = &message["params"];
        if id.is_null() {
            continue;
        }
        let answer = |value: Value| send(json!({"id":id,"result":value}));
        match message["method"].as_str().unwrap_or_default() {
            "initialize" => answer(json!({"userAgent":"codex-cli/1.2.3"})),
            "thread/start" | "thread/resume" => {
                if let Some(previous) = params["threadId"].as_str() {
                    thread = previous.into();
                }
                answer(
                    json!({"thread":{"id":thread},"model":"fixture","reasoningEffort":"medium"}),
                );
            }
            "thread/goal/get" => answer(json!({"goal":null})),
            "turn/start" => {
                assert_eq!(params["threadId"], thread);
                assert!(params["input"].to_string().contains("CLI TEST MESSAGE"));
                let turn = super::id();
                let item = super::id();
                answer(json!({"turn":{"id":turn}}));
                send(
                    json!({"method":"turn/started","params":{"threadId":thread,"turn":{"id":turn}}}),
                );
                send(
                    json!({"method":"item/started","params":{"threadId":thread,"turnId":turn,
                    "item":{"id":item,"type":"agentMessage","phase":"final_answer","text":""}}}),
                );
                send(
                    json!({"method":"item/agentMessage/delta","params":{"threadId":thread,"turnId":turn,
                    "itemId":item,"delta":"Codex answer"}}),
                );
                send(
                    json!({"method":"item/completed","params":{"threadId":thread,"turnId":turn,
                    "item":{"type":"agentMessage","id":item,"phase":"final_answer","text":"Codex answer"}}}),
                );
                send(
                    json!({"method":"turn/completed","params":{"threadId":thread,
                    "turn":{"id":turn,"status":"completed"}}}),
                );
            }
            _ => answer(json!({})),
        }
    }
}
