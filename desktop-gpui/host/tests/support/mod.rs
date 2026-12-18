//! Standalone executables used only by the journeys test. They exchange protocol records
//! over real stdin/stdout handles and never contact a provider.
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{self, Write},
    path::Path,
};

pub fn stage(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    assert!(
        fs::read_dir(dir).unwrap().next().is_none(),
        "CLI directory must be empty"
    );
    for name in ["codex", "claude", "agy"] {
        let path = dir.join(format!("{name}{}", env::consts::EXE_SUFFIX));
        assert!(!path.exists(), "refuse to replace a fixture");
        fs::hard_link(env::current_exe().unwrap(), &path)
            .or_else(|_| fs::copy(env::current_exe()?, &path).map(|_| ()))
            .unwrap();
    }
}

/// Provide a valid v3 fleet to the desktop tests using the synthetic host installation.
pub fn workspace(installation: &Value) -> Value {
    let mut fleet = json!({
        "computers":[{"id":installation["computerId"],"name":"Test computer"}],
        "environments":[{"id":installation["id"],"computerId":installation["computerId"],
            "name":"Local","platform":installation["platform"]}],
        "accounts":[],"connections":[]
    });
    let mut preferences = json!({"lastProvider":"codex","connectionByProvider":{},
        "modelByProvider":{"codex":"fixture"},"reasoningByProvider":{"codex":{"fixture":"medium"}}});
    for (provider, name) in [
        ("codex", "Codex QA"),
        ("codex", "Codex secondary"),
        ("claude", "Claude QA"),
        ("gemini", "Gemini QA"),
    ] {
        let account = crate::id();
        let connection = crate::id();
        fleet["accounts"].as_array_mut().unwrap().push(json!({
            "id":account,"provider":provider,"name":name,"purpose":"personal"
        }));
        fleet["connections"].as_array_mut().unwrap().push(json!({
            "id":connection,"environmentId":installation["id"],"accountId":account,
            "profile":"isolated","sharedContext":"none"
        }));
        if preferences["connectionByProvider"][provider].is_null() {
            preferences["connectionByProvider"][provider] = json!(connection);
        }
    }
    json!({"version":3,"preferences":preferences,"fleet":fleet,"conversations":[]})
}

pub fn prepare(area: &Path) {
    fs::create_dir_all(area).expect("cannot create fixture directory");
    assert!(
        fs::read_dir(area).unwrap().next().is_none(),
        "choose a new or empty fixture directory"
    );
    let (cli, root) = (area.join("cli"), area.join("profile"));
    stage(&cli);
    let host = studio_host::Client::start_with_cli_dir(&root, &cli).expect("test host");
    let installation = crate::call(&host, "get_installation", json!({}));
    let workspace = workspace(&installation);
    crate::call(&host, "save_workspace", json!({"workspace":workspace}));
    assert_eq!(crate::call(&host, "load_workspace", json!({})), workspace);
    let fleet = &workspace["fleet"];
    let mut connections = vec![];
    for entry in fleet["connections"].as_array().unwrap() {
        let account = fleet["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == entry["accountId"])
            .unwrap();
        let args = json!({"provider":account["provider"],"connectionId":entry["id"]});
        let status = crate::call(&host, "detect_connection", args.clone());
        assert_eq!(status["auth"], "ready", "Fixture CLI not ready: {status}");
        let models = crate::call(&host, "list_models", args);
        connections.push(
            json!({"id":entry["id"],"name":account["name"],"provider":account["provider"],
            "models":models[account["provider"].as_str().unwrap()]}),
        );
    }
    host.shutdown();
    println!(
        "{}",
        json!({"profile":root,"cli":cli,"connections":connections})
    );
}

pub fn fixture() -> bool {
    let program = env::args_os().next().unwrap();
    let Some(cli @ ("codex" | "claude" | "agy")) =
        Path::new(&program).file_stem().and_then(|s| s.to_str())
    else {
        return false;
    };
    assert!(env::var_os("STUDIO_HOST_MUST_NOT_INHERIT").is_none());
    let _ = home();
    let args: Vec<_> = env::args().skip(1).collect();
    assert!(!args.iter().any(|arg| arg.contains("CLI TEST MESSAGE")));
    if cli == "codex" {
        assert_eq!(
            args.windows(2)
                .any(|pair| pair == ["-c", "cli_auth_credentials_store=\"file\""]),
            !installed()
        );
        let executable = env::current_exe().unwrap();
        let path = env::var_os("PATH").unwrap();
        assert_eq!(
            env::split_paths(&path).next().as_deref(),
            executable.parent()
        );
    }
    if installed() {
        crate::installed::check_launch(cli, &args);
    }
    if args.iter().any(|arg| arg == "--version") {
        println!("{cli} 1.2.3");
        return true;
    }
    match cli {
        "agy" => gemini::run(&args),
        "claude" => claude::run(&args),
        "codex" if args.iter().any(|arg| arg == "app-server") => codex::run(),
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

fn home() -> std::path::PathBuf {
    let home = std::path::PathBuf::from(env::var_os("HOME").unwrap());
    let marker = home.parent().unwrap().join(".studio-gpui");
    assert_eq!(fs::read_to_string(marker).unwrap().trim(), "agent-studio/2");
    home
}

fn installed() -> bool {
    home().parent().unwrap().join(".terminal-fixture").is_file()
}

/// Only synthetic protocol metadata. Never capture message bodies, command arguments
/// or credentials. Each profile's log proves which connection and process served it.
fn record(config: &str, entry: Value) {
    let dir = if installed() {
        assert!(env::var_os(config).is_none());
        home().join(match config {
            "CODEX_HOME" => ".codex",
            "CLAUDE_CONFIG_DIR" => ".claude",
            _ => panic!("unknown synthetic config"),
        })
    } else {
        std::path::PathBuf::from(env::var_os(config).unwrap())
    };
    record_at(&dir, entry);
}

pub(super) fn record_at(dir: &Path, mut entry: Value) {
    assert!(dir.starts_with(home().parent().unwrap()));
    entry["pid"] = json!(std::process::id());
    let mut file = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(dir.join("fixture.jsonl"))
        .unwrap();
    let line = format!("{entry}\n");
    file.write_all(line.as_bytes()).unwrap();
}

pub fn records(dir: &Path, method: &str) -> Vec<Value> {
    fs::read_to_string(dir.join("fixture.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|v| v["method"] == method)
        .collect()
}

mod claude;
mod codex;
mod gemini;
pub mod pages;
