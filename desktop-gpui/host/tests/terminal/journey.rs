//! The normal installed-terminal connection path, exercised only through
//! staged CLI binaries, a marked test worker and a synthetic sibling home.
use super::*;
use studio_host::TerminalPermissions;
const HOME: &str = "terminal-test-home";
#[cfg(windows)]
#[path = "gemini.rs"]
mod antigravity;
#[path = "imports.rs"]
mod imports;
#[path = "transfer.rs"]
mod transfer;

pub(super) fn journey() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("desktop");
    let cli = area.path().join("bin");
    let home = root.join(HOME);
    support::stage(&cli);
    let host = Client::start_with_cli_dir(&root, &cli).unwrap();
    assert!(host.terminal_login_supported());
    assert!(!home.exists());
    let installation = call(&host, "get_installation", json!({}));
    let mut workspace = crate::profile::workspace(&installation);
    let fresh = |workspace: &Value, provider: &str| {
        workspace["preferences"]["connectionByProvider"][provider]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let codex = fresh(&workspace, "codex");
    let claude = fresh(&workspace, "claude");
    let gemini = fresh(&workspace, "gemini");
    let managed = workspace["fleet"]["connections"][1]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let managed_owner = workspace["fleet"]["connections"][1]["accountId"]
        .as_str()
        .unwrap()
        .to_owned();
    let owner = workspace["fleet"]["connections"][0]["accountId"]
        .as_str()
        .unwrap()
        .to_owned();
    let save = |host: &Client, w: &Value| {
        call(host, "save_workspace", json!({"workspace":w}));
    };
    for row in workspace["fleet"]["connections"].as_array_mut().unwrap() {
        if row["id"] != managed {
            row["terminalLogin"] = json!(true);
        }
    }
    save(&host, &workspace);
    let defaults = TerminalPermissions::default();
    assert_eq!(host.terminal_permissions(&codex).unwrap(), None);
    assert!(host
        .set_terminal_permissions(&codex, &owner, "codex", Some(defaults))
        .is_err());
    assert!(!home.exists());
    let args = json!({"provider":"codex","connectionId":codex});
    assert!(error(&host, "detect_connection", args.clone()).contains("Allow this terminal"));
    assert!(error(
        &host,
        "native_terminal_login",
        json!({"kind":"get","connection":codex})
    )
    .contains("Unrecognized"));
    assert!(
        done(&host.request_json("native_terminal_login", b"{}".to_vec()))
            .unwrap_err()
            .contains("Unrecognized")
    );
    for folder in [".codex", ".claude", ".gemini"] {
        fs::create_dir_all(home.join(folder)).unwrap();
    }
    let untouched = [
        ".codex/AGENTS.md",
        ".codex/config.toml",
        ".claude/CLAUDE.md",
        ".gemini/GEMINI.md",
        ".codex/sessions/existing.jsonl",
    ];
    for name in untouched {
        let path = home.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "Unchanged test data").unwrap();
    }
    // An invalid JSON sentinel would never exercise the 1.x retention
    // writer. Use ordinary settings with no period and keep the exact bytes.
    let preferences = home.join(".claude/settings.json");
    let no_period = "{\r\n  \"model\": \"opus\"\r\n}\r\n";
    fs::write(&preferences, no_period).unwrap();
    for (account, provider, connection) in [
        (&managed_owner, "codex", &managed),
        (&managed_owner, "codex", &codex),
        (&owner, "claude", &codex),
    ] {
        assert!(host
            .set_terminal_permissions(connection, account, provider, Some(defaults))
            .is_err());
    }
    let active = call(
        &host,
        "detect_connection",
        json!({"provider":"codex","connectionId":managed}),
    );
    assert_eq!(active["auth"], "ready");
    assert!(!home.join("fixture.jsonl").exists());
    for (provider, connection, model, reply) in [
        ("codex", &codex, "fixture", "Codex answer"),
        ("claude", &claude, "", "Claude answer"),
        ("gemini", &gemini, "gemini-4-neon", "Gemini answer"),
    ] {
        if provider == "gemini" && !cfg!(windows) {
            continue;
        }
        let account = workspace["fleet"]["connections"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == *connection)
            .unwrap()["accountId"]
            .as_str()
            .unwrap();
        host.set_terminal_permissions(connection, account, provider, Some(defaults))
            .unwrap();
        assert_eq!(
            host.terminal_permissions(connection).unwrap(),
            Some(defaults)
        );
        let status = call(
            &host,
            "detect_connection",
            json!({"provider":provider,"connectionId":connection}),
        );
        assert_eq!(status["auth"], "ready", "{provider} {status}");
        let mut run = request(provider, &id(), connection, "CLI TEST MESSAGE 1");
        run["request"]["agent"]["model"] = json!(model);
        let events = complete(host.request("run_agent", run));
        assert!(
            events
                .iter()
                .any(|event| event["kind"] == "text" && event["text"] == reply),
            "{provider} {events:?}"
        );
    }
    #[cfg(windows)]
    antigravity::exercise(&host, &root, &workspace, &gemini);
    imports::catalog(&host, &root, &workspace, &codex, &managed, &claude);
    parked(&host, &root, &workspace, &codex, &owner, &managed);
    retire_tickets(&host, &root, &workspace, &codex, &owner, &claude);
    transfer::exercise(&host, &root, &workspace, &codex, &owner, &managed, &claude);
    // The CLI fixture records launches only in this profile's selected fake home.
    let launches = crate::profile::records(&home, "armed");
    for cli in ["codex", "claude", "agy"] {
        assert!(cli == "agy" && !cfg!(windows) || launches.iter().any(|entry| entry["cli"] == cli));
    }
    let signin = json!({"connectionId":codex,"provider":"codex","remote":true});
    let mcp = json!({"connectionId":codex,"provider":"codex","action":{"kind":"reload"}});
    let blocked = |host: &Client, command: &str, args: &Value| {
        let message = error(host, command, args.clone());
        assert!(
            message.contains("Allow this terminal account change"),
            "{command} {message}"
        )
    };
    blocked(&host, "sign_in", &signin);
    blocked(&host, "manage_mcp", &mcp);
    blocked(
        &host,
        "manage_account",
        &json!({"connectionId":codex,
        "input":{"action":"consumeResetCredit","idempotencyKey":id(),"confirmed":true}}),
    );
    let account_only = TerminalPermissions {
        account_changes: true,
        ..defaults
    };
    host.set_terminal_permissions(&codex, &owner, "codex", Some(account_only))
        .unwrap();
    blocked(&host, "manage_mcp", &mcp);
    let events = host.events();
    let view = call(&host, "sign_in", signin.clone());
    assert_eq!(view["phase"], "waiting");
    assert_eq!(broadcast(&events, "studio-sign-in"), view);
    assert_eq!(broadcast(&events, "studio-sign-in")["phase"], "connected");
    let extensions_only = TerminalPermissions {
        extension_changes: true,
        ..defaults
    };
    host.set_terminal_permissions(&codex, &owner, "codex", Some(extensions_only))
        .unwrap();
    blocked(&host, "sign_in", &signin);
    call(&host, "manage_mcp", mcp.clone());
    assert!(!crate::profile::records(&home.join(".codex"), "config/mcpServer/reload").is_empty());
    assert_eq!(call(&host, "load_workspace", json!({})), workspace);
    host.shutdown();

    assert_eq!(fs::read_to_string(&preferences).unwrap(), no_period);
    fs::remove_file(&preferences).unwrap();
    let claude_turn = |client: &Client| {
        let call = request("claude", &id(), &claude, "CLI TEST MESSAGE 1");
        let reply = complete(client.request("run_agent", call));
        assert!(reply
            .iter()
            .any(|e| e["kind"] == "text" && e["text"] == "Claude answer"));
    };
    let reopened = Client::start_with_cli_dir(&root, &cli).unwrap();
    claude_turn(&reopened);
    assert!(!preferences.exists(), "The terminal has no settings file");
    assert_eq!(
        reopened.terminal_permissions(&codex).unwrap(),
        Some(extensions_only)
    );
    assert_eq!(
        call(&reopened, "detect_connection", args.clone())["auth"],
        "ready"
    );
    reopened
        .set_terminal_permissions(&codex, &owner, "codex", None)
        .unwrap();
    assert!(error(&reopened, "detect_connection", args.clone()).contains("Allow this terminal"));
    reopened
        .set_terminal_permissions(&codex, &owner, "codex", Some(defaults))
        .unwrap();
    let mut changed = workspace.clone();
    changed["fleet"]["connections"][0]["sharedContext"] = json!("computer");
    save(&reopened, &changed);
    assert!(error(&reopened, "detect_connection", args.clone()).contains("terminal"));
    save(&reopened, &workspace);
    assert_eq!(reopened.terminal_permissions(&codex).unwrap(), None);
    reopened
        .set_terminal_permissions(&codex, &owner, "codex", Some(defaults))
        .unwrap();
    changed = workspace.clone();
    changed["fleet"]["connections"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    save(&reopened, &changed);
    save(&reopened, &workspace);
    assert_eq!(
        reopened.terminal_permissions(&codex).unwrap(),
        None,
        "disconnect must revoke"
    );
    for name in untouched {
        assert_eq!(
            fs::read_to_string(home.join(name)).unwrap(),
            "Unchanged test data"
        );
    }
    reopened.shutdown();
    assert!(!preferences.exists());
    let custom = r#"{"cleanupPeriodDays":9,"model":"opus"}"#;
    fs::write(&preferences, custom).unwrap();
    let final_host = Client::start_with_cli_dir(&root, &cli).unwrap();
    claude_turn(&final_host);
    final_host.shutdown();
    assert_eq!(fs::read_to_string(&preferences).unwrap(), custom);
    println!("Synthetic terminal permission, agent, managed login, revocation and restart passed.");
}

// Only subprocesses launched by this test see the marker. A saved rename
// leaves both parked children intact. Revocation and reapproval before
// the next turn cannot revive an old child or affect another account.
fn parked(
    host: &Client,
    root: &Path,
    workspace: &Value,
    terminal: &str,
    owner: &str,
    managed: &str,
) {
    let private = root.join("profiles/codex").join(managed);
    let external = root.join(HOME).join(".codex");
    fs::write(root.join(".fixture-retirements"), "1").unwrap();
    let turn = |run: &Value, dir: &Path| {
        complete(host.request("run_agent", run.clone()));
        crate::profile::records(dir, "turn/start").pop().unwrap()
    };
    let first = |connection: &str| {
        let mut input = request("codex", &id(), connection, "CLI TEST MESSAGE 1");
        input["request"]["agent"]["model"] = json!("fixture");
        input
    };
    let closed = |dir: &Path, pid: &Value| {
        let text = fs::read_to_string(dir.join("fixture.jsonl")).unwrap();
        text.lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .any(|row| row["method"] == "test/eof" && row["pid"] == *pid)
    };
    let wait = |dir: &Path, pid: &Value| {
        let start = std::time::Instant::now();
        while !closed(dir, pid) {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(30),
                "idle child remained after its profile was revoked"
            );
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    };
    let approve = |permission| {
        host.set_terminal_permissions(terminal, owner, "codex", permission)
            .unwrap()
    };
    let original = first(terminal);
    let independent = first(managed);
    let first_terminal = turn(&original, &external);
    let first_managed = turn(&independent, &private);
    let mut renamed = workspace.clone();
    renamed["fleet"]["accounts"][0]["name"] = json!("Renamed");
    call(host, "save_workspace", json!({"workspace":renamed}));
    let follow = continuation(&original, "CLI TEST MESSAGE 2");
    let follow_private = continuation(&independent, "CLI TEST MESSAGE 2");
    assert_eq!(turn(&follow, &external)["pid"], first_terminal["pid"]);
    assert_eq!(turn(&follow_private, &private)["pid"], first_managed["pid"]);
    let saving = host.request("save_workspace", json!({"workspace":workspace}));
    approve(None);
    approve(Some(TerminalPermissions::default()));
    done(&saving).unwrap();
    // No next turn or explicit release should be necessary.
    wait(&external, &first_terminal["pid"]);
    assert!(!closed(&private, &first_managed["pid"]));
    let resumed = continuation(&follow, "CLI TEST MESSAGE 3");
    let resumed_terminal = turn(&resumed, &external);
    assert_eq!(resumed_terminal["threadId"], first_terminal["threadId"]);
    assert_ne!(resumed_terminal["pid"], first_terminal["pid"]);
    assert_eq!(resumed_terminal["receivedInitial"], false);
    let mut modified = workspace.clone();
    modified["fleet"]["connections"][1]["sharedContext"] = json!("computer");
    let pending = host.request("save_workspace", json!({"workspace":modified}));
    let restored = host.request("save_workspace", json!({"workspace":workspace}));
    done(&pending).unwrap();
    done(&restored).unwrap();
    wait(&private, &first_managed["pid"]);
    assert!(!closed(&external, &resumed_terminal["pid"]));

    // Keep a foreground turn until its normal settlement, even when
    // permission changes while the program is awaiting its input.
    let held = continuation(&resumed, "[hold] keep this active reply");
    let run = held["request"]["runId"].clone();
    let feed = host.request("run_agent", held);
    assert_eq!(until(&feed, "progress")["text"], "Waiting for input");
    let pid = crate::profile::records(&external, "turn/start")
        .pop()
        .unwrap()["pid"]
        .clone();
    assert_eq!(pid, resumed_terminal["pid"]);
    approve(None);
    approve(Some(TerminalPermissions::default()));
    assert!(!closed(&external, &pid));
    call(
        host,
        "steer_run",
        json!({"runId":run,"connectionId":terminal,"input":{"id":id(),"text":"Go on"}}),
    );
    complete(feed);
    wait(&external, &pid);
    fs::remove_file(root.join(".fixture-retirements")).unwrap();
}

fn retire_tickets(
    host: &Client,
    root: &Path,
    workspace: &Value,
    codex: &str,
    owner: &str,
    claude: &str,
) {
    // Both actions stop at a synthetic URL. No attempted network navigation.
    let claude_owner = workspace["fleet"]["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == claude)
        .unwrap()["accountId"]
        .as_str()
        .unwrap();
    let claude_permission = TerminalPermissions {
        account_changes: true,
        extension_changes: false,
    };
    let codex_permission = TerminalPermissions {
        account_changes: false,
        extension_changes: true,
    };
    host.set_terminal_permissions(claude, claude_owner, "claude", Some(claude_permission))
        .unwrap();
    host.set_terminal_permissions(codex, owner, "codex", Some(codex_permission))
        .unwrap();
    let notifications = host.events();
    let waiting = call(
        host,
        "sign_in",
        json!({"provider":"claude","connectionId":claude,"remote":true}),
    );
    assert_eq!(broadcast(&notifications, "studio-sign-in"), waiting);
    assert_eq!(waiting["phase"], "waiting");
    fs::write(root.join(".fixture-retirements"), "1").unwrap();
    let oauth = call(
        host,
        "manage_mcp",
        json!({"provider":"codex","connectionId":codex,
        "action":{"kind":"authenticate","name":"docs"}}),
    );
    assert_eq!(oauth["status"], "pending");
    let operation = oauth["operationId"].as_str().unwrap();
    let external = root.join(HOME).join(".codex");
    let login = crate::profile::records(&external, "mcpServer/oauth/login")
        .pop()
        .unwrap();
    host.set_terminal_permissions(codex, owner, "codex", Some(TerminalPermissions::default()))
        .unwrap();
    host.set_terminal_permissions(codex, owner, "codex", Some(codex_permission))
        .unwrap();
    let start = std::time::Instant::now();
    while !crate::profile::records(&external, "test/eof")
        .iter()
        .any(|row| row["pid"] == login["pid"])
    {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(30),
            "orphaned OAuth process"
        );
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    let result = error(
        host,
        "manage_mcp",
        json!({"provider":"codex","connectionId":codex,"action":{"kind":"poll","operationId":operation}}),
    );
    assert!(
        result.contains("ended") || result.contains("another selection"),
        "{result}"
    );
    let callback = error(
        host,
        "manage_mcp",
        json!({"provider":"codex","connectionId":codex,
         "action":{"kind":"callback","operationId":operation,"callbackUrl":"https://example.invalid/callback"}}),
    );
    assert!(
        callback.contains("ended") || callback.contains("another selection"),
        "{callback}"
    );
    assert_eq!(call(host, "sign_ins", json!({})), json!([waiting]));
    host.set_terminal_permissions(claude, claude_owner, "claude", None)
        .unwrap();
    host.set_terminal_permissions(claude, claude_owner, "claude", Some(claude_permission))
        .unwrap();
    let ending = broadcast(&notifications, "studio-sign-in");
    assert_eq!(ending["phase"], "cancelled");
    assert_eq!(ending["id"], waiting["id"]);
    assert_eq!(call(host, "sign_ins", json!({})), json!([]));
    assert!(error(
        host,
        "sign_in_code",
        json!({"id":waiting["id"],"code":"test#test-state"})
    )
    .contains("ended"));
    for (connection, account, provider) in
        [(claude, claude_owner, "claude"), (codex, owner, "codex")]
    {
        host.set_terminal_permissions(
            connection,
            account,
            provider,
            Some(TerminalPermissions::default()),
        )
        .unwrap();
    }
    fs::remove_file(root.join(".fixture-retirements")).unwrap();
}
