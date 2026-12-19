//! Standalone executables used only by the journeys test. They exchange protocol records
//! over real stdin/stdout handles and never contact a provider.
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{self, Write},
    path::Path,
};

mod metadata;

pub fn stage(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    assert!(
        fs::read_dir(dir).unwrap().next().is_none(),
        "CLI directory must be empty"
    );
    // Do not pin Cargo's linker output while another product journey uses
    // the staged CLI on Windows. Keep the three fixture aliases inexpensive.
    let mut primary: Option<std::path::PathBuf> = None;
    for name in ["codex", "claude", "agy"] {
        let path = dir.join(format!("{name}{}", env::consts::EXE_SUFFIX));
        assert!(!path.exists(), "refuse to replace a fixture");
        if let Some(source) = &primary {
            fs::hard_link(source, &path)
                .or_else(|_| fs::copy(source, &path).map(|_| ()))
                .unwrap();
        } else {
            fs::copy(env::current_exe().unwrap(), &path).unwrap();
            primary = Some(path);
        }
    }
}

pub fn fixture(check_launch: impl FnOnce(&str, &[String])) -> bool {
    let program = env::args_os().next().unwrap();
    let Some(cli @ ("codex" | "claude" | "agy")) =
        Path::new(&program).file_stem().and_then(|s| s.to_str())
    else {
        return false;
    };
    for setting in [
        "STUDIO_HOST_MUST_NOT_INHERIT",
        "AGENT_STUDIO_SERVER",
        "AGENT_STUDIO_RELAY_URL",
        "AGENT_STUDIO_RELAY_KEY_FILE",
        "CREDENTIALS_DIRECTORY",
        "AGENT_STUDIO_COMPUTER_NAME",
        "STUDIO_GPUI_RENDERER",
    ] {
        assert!(env::var_os(setting).is_none());
    }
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
        check_launch(cli, &args);
    }
    if args.iter().any(|arg| arg == "--version") {
        println!("{cli} 1.2.3");
        return true;
    }
    match cli {
        "agy" => gemini::run(&args),
        "claude" => claude::run(&args),
        "codex" if args.iter().any(|arg| arg == "exec") => metadata::run(&args),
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

mod claude;
mod codex;
mod gemini;
pub mod pages;
