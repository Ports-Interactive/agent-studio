//! The normal installed-terminal connection path, exercised only through
//! staged CLI binaries, a marked test worker and a synthetic sibling home.
use super::*;
use studio_host::TerminalPermissions;
const HOME: &str = "terminal-test-home";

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
        ".claude/settings.json",
        ".gemini/GEMINI.md",
        ".codex/sessions/existing.jsonl",
    ];
    for name in untouched {
        let path = home.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "Unchanged test data").unwrap();
    }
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

    let reopened = Client::start_with_cli_dir(&root, &cli).unwrap();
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
    println!("Synthetic terminal permission, agent, managed login, revocation and restart passed.");
}
