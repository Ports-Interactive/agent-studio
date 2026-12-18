//! Disposable app-server + control protocol peers for the context journey.
//! This executable cannot access a user profile, start subprocesses or open URLs.
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
};
mod claude;
mod codex;

const START: &str = "https://signin.example.invalid/start";
const DOCS: &str = "documentation";
const SKILL: &str = "review";
const PLUGIN: &str = "editor@studio";

fn send(value: Value) {
    let mut out = io::stdout().lock();
    writeln!(out, "{value}").unwrap();
    out.flush().unwrap();
}
fn incoming() -> impl Iterator<Item = Value> {
    io::stdin()
        .lock()
        .lines()
        .map_while(Result::ok)
        .map(|s| serde_json::from_str(&s).unwrap())
}

struct Lab {
    profile: PathBuf,
    config: PathBuf,
}
impl Lab {
    fn open(program: &Path, claude: bool) -> Self {
        let profile = program
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("profile")
            .canonicalize()
            .unwrap();
        assert_eq!(
            program.parent().unwrap().file_name().unwrap(),
            "context-cli"
        );
        assert_eq!(
            fs::read_to_string(profile.join(".studio-gpui"))
                .unwrap()
                .trim(),
            "agent-studio/2"
        );
        assert!(profile.join(".studio-qa").is_file());
        assert_eq!(
            fs::read_to_string(profile.join(".context-lab")).unwrap(),
            "isolated"
        );
        assert_eq!(
            profile.join("home").canonicalize().unwrap(),
            PathBuf::from(env::var_os("HOME").unwrap())
                .canonicalize()
                .unwrap()
        );
        let config = PathBuf::from(
            env::var_os(if claude {
                "CLAUDE_CONFIG_DIR"
            } else {
                "CODEX_HOME"
            })
            .unwrap(),
        )
        .canonicalize()
        .unwrap();
        assert!(config.starts_with(&profile) && config != profile);
        Self { profile, config }
    }
    fn has(&self, key: &str) -> bool {
        self.config.join(format!("fixture-{key}")).is_file()
    }
    fn set(&self, key: &str, on: bool) {
        let p = self.config.join(format!("fixture-{key}"));
        if on {
            fs::write(p, b"yes").unwrap()
        } else if p.exists() {
            fs::remove_file(p).unwrap();
        }
    }
    fn note(&self, method: &str) {
        assert!(
            method
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_/-".contains(c))
        );
        let mut f = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(self.profile.join("operations.txt"))
            .unwrap();
        f.write_all(format!("{method}\n").as_bytes()).unwrap();
    }
    fn seed(&self, relative: &str, contents: &str) -> PathBuf {
        let path = self.config.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        if let Ok(mut f) = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
        {
            f.write_all(contents.as_bytes()).unwrap()
        }
        path
    }
}

fn main() {
    let program = env::current_exe().unwrap();
    let name = program.file_stem().unwrap().to_str().unwrap();
    assert!(matches!(name, "codex" | "claude"));
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version") {
        println!("{name} 1.2.3");
        return;
    }
    let lab = Lab::open(&program, name == "claude");
    if args.first().is_some_and(|v| v == "plugin") && name == "claude" {
        return claude::plugin(&lab, &args);
    }
    if let Some(i) = args.iter().position(|s| s == "mcp") {
        match args[i + 1].as_str() {
            "login" => lab.note("mcp/login"),
            "logout" => {
                lab.note("mcp/logout");
                lab.set("connected", false)
            }
            "add" | "add-json" => {
                lab.note("mcp/add");
                lab.set("added", true)
            }
            _ => std::process::exit(2),
        }
        return;
    }
    match name {
        "claude" if args.first().is_some_and(|s| s == "auth") => send(
            json!({"loggedIn":true,"email":"context@example.invalid","orgId":"df7d6408-5ea6-4299-92c1-5870eb8a2dc8"}),
        ),
        "claude" if args.iter().any(|s| s == "stream-json") => claude::serve(&lab),
        "codex" if args.iter().any(|s| s == "login") => println!("Logged in using ChatGPT"),
        "codex" if args.iter().any(|s| s == "features") => println!(),
        "codex" if args.iter().any(|s| s == "app-server") => codex::serve(&lab),
        _ => std::process::exit(2),
    }
}
