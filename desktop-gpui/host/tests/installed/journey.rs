//! The installed-CLI API is only tested under an independent, synthetic parent home.
//! No actual provider binary, credential store or per-user CLI folder is used.
use super::*;
use std::process::Command;

pub(super) fn spawn() {
    let area = tempfile::tempdir().unwrap();
    let home = area.path().join("synthetic terminal");
    let cli = home.join(".local/bin");
    support::stage(&cli);
    for folder in [".claude", ".codex", ".gemini"] {
        fs::create_dir(home.join(folder)).unwrap();
    }
    fs::write(area.path().join(".terminal-fixture"), "test").unwrap();
    fs::write(area.path().join(".studio-gpui"), "agent-studio/2").unwrap();
    let mut command = Command::new(env::current_exe().unwrap());
    command.env_clear();
    for key in [
        "SystemRoot",
        "WINDIR",
        "COMSPEC",
        "OS",
        "PATHEXT",
        "PROCESSOR_ARCHITECTURE",
        "ProgramFiles",
        "ProgramData",
    ] {
        if let Some(value) = env::var_os(key) {
            command.env(key, value);
        }
    }
    let status = command
        .current_dir(area.path())
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("APPDATA", area.path().join("roaming"))
        .env("LOCALAPPDATA", area.path().join("local"))
        .env("TEMP", area.path())
        .env("TMP", area.path())
        .env("TMPDIR", area.path())
        .env("PATH", &cli)
        .env("STUDIO_HOST_MUST_NOT_INHERIT", "synthetic")
        .env("CODEX_HOME", area.path().join("not-this-account"))
        .env("CLAUDE_CONFIG_DIR", area.path().join("not-this-account"))
        .env("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "1")
        .arg("--terminal-fixture")
        .status()
        .unwrap();
    assert!(status.success());
}

pub(super) fn check_launch(cli: &str, args: &[String]) {
    let home = PathBuf::from(env::var_os("USERPROFILE").unwrap());
    let bin = home.join(".local/bin");
    assert_eq!(env::current_exe().unwrap().parent(), Some(bin.as_path()));
    assert_eq!(env::var_os("HOME").as_deref(), Some(home.as_os_str()));
    for key in [
        "STUDIO_INSTALLED_CLI_HOME",
        "CODEX_HOME",
        "CLAUDE_CONFIG_DIR",
        "AGY_CLI_FORCE_FILE_TOKEN_STORAGE",
    ] {
        assert!(env::var_os(key).is_none());
    }
    for key in [
        "DISABLE_TELEMETRY",
        "DISABLE_ERROR_REPORTING",
        "DISABLE_AUTOUPDATER",
        "DO_NOT_TRACK",
    ] {
        assert_eq!(env::var(key).unwrap(), "1");
    }
    let profile = home.parent().unwrap().join("live");
    for key in ["APPDATA", "LOCALAPPDATA", "TMP", "TEMP"] {
        assert!(PathBuf::from(env::var_os(key).unwrap()).starts_with(&profile));
    }
    assert!(env::current_dir().unwrap().starts_with(&profile));
    assert!(!args
        .iter()
        .any(|a| a.contains("dangerously") || a.contains("not-this-account")));
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let pair = |flag: &str, value: &str| args.windows(2).any(|p| p == [flag, value]);
    match cli {
        "codex" => {
            assert!(pair("-c", "analytics.enabled=false"));
            assert!(pair("-c", "features.shell_tool=false"));
            assert!(pair("-c", "web_search=\"disabled\""));
            assert!(!has("web_search=\"live\""));
            assert!(!has("login") || has("status"));
        }
        "claude" if has("--session-id") || has("--resume") => {
            assert!(has("--safe-mode") && has("--strict-mcp-config"));
            assert!(pair("--permission-mode", "dontAsk"));
            assert!(pair("--tools", ""));
        }
        "agy" if has("acp") => {
            assert!(pair("--agent", "agent-studio-chat"));
            let hooks = fs::read_to_string(".agents/hooks.json").unwrap();
            assert!(hooks.contains("PreToolUse"));
        }
        _ => {}
    }
    support::record_at(&home, json!({"method":"spawn","cli":cli}));
}

pub(super) fn test_synthetic_home() {
    // Never trust an external invocation of this test dispatch. Only the parent's
    // staged executables in the clean synthetic home may answer provider calls.
    let area = env::current_dir().unwrap();
    let home = area.join("synthetic terminal");
    let cli = home.join(".local/bin");
    assert_eq!(
        fs::read_to_string(area.join(".terminal-fixture")).unwrap(),
        "test"
    );
    for key in ["HOME", "USERPROFILE"] {
        assert_eq!(env::var_os(key).as_deref(), Some(home.as_os_str()));
    }
    assert_eq!(env::var_os("PATH").as_deref(), Some(cli.as_os_str()));
    let fixture = fs::read(env::current_exe().unwrap()).unwrap();
    for name in ["codex", "claude", "agy"] {
        let file = cli.join(format!("{name}{}", env::consts::EXE_SUFFIX));
        assert!(fixture == fs::read(file).unwrap());
    }
    drop(fixture);
    let root = area.join("live");
    let private = area.join("private");
    let qa = area.join("qa");
    let normal = Client::start(&private).unwrap();
    assert!(normal.device_history_available());
    normal.shutdown();
    Client::start_with_cli_dir(&qa, &cli).unwrap().shutdown();
    for other in [qa, private] {
        assert!(Client::start_with_installed_clis(&other)
            .err()
            .unwrap()
            .contains("separate profile"));
    }
    let host = Client::start_with_installed_clis(&root).unwrap();
    assert!(!host.device_history_available());
    assert!(host.device_history().is_err());
    assert!(host.begin_workspace_export().is_err());
    assert!(!root.join("exports").exists());
    assert!(root.join(".studio-installed-clis").is_file());
    assert!(call(&host, "load_workspace", json!({})).is_null());
    assert!(call(&host, "live_runs", json!({}))
        .as_array()
        .unwrap()
        .is_empty());
    let local = call(&host, "get_installation", json!({}));
    updates_unavailable(&host, &root);
    assert_eq!(local["name"], "Local");
    let bootstrap = "prepare_installed_workspace";
    for invalid in [json!([]), json!(["other"]), json!(["codex", "codex"])] {
        assert!(!error(&host, bootstrap, json!({"providers":invalid})).is_empty());
        assert!(call(&host, "load_workspace", json!({})).is_null());
    }
    let args = json!({"providers":["codex","claude","gemini"]});
    let workspace = call(&host, bootstrap, args.clone());
    // Round-trip through the actual GPUI workspace parser. A workspace that
    // storage faithfully preserves can still be missing required preferences.
    let store = studio_domain::Store::open(workspace.clone()).expect("valid desktop workspace");
    for provider in studio_domain::Provider::ALL {
        let settings = store.meta.defaults_for(provider);
        let connection = store
            .meta
            .fleet
            .validate_selection(&settings, None)
            .unwrap();
        assert_eq!(
            connection.id,
            workspace["preferences"]["connectionByProvider"][provider.id()]
        );
        assert_eq!(connection.profile, "existing");
        assert_eq!(connection.environment_id, local["id"]);
    }
    assert!(error(&host, bootstrap, args).contains("already initialized"));
    assert_eq!(
        workspace["fleet"]["computers"][0]["id"],
        local["computerId"]
    );
    assert_eq!(
        workspace["fleet"]["connections"].as_array().unwrap().len(),
        3
    );
    assert_eq!(workspace, call(&host, "load_workspace", json!({})));
    for command in [
        "detect_providers",
        "detect_environment_login",
        "discover_wsl",
        "install_cli",
        "sign_in",
        "cancel_sign_in",
        "manage_account",
        "share_claude_files",
        "manage_plugins",
        "manage_mcp",
        "import_chat",
        "open_sign_in",
        "relay_request",
        "relay_resume",
        "check_cli_updates",
        "set_cli_auto_update",
        "desktop_notification",
        "set_shutdown_watch",
        "shut_down_computer",
        "run_in_console",
        "save_artifact",
        "export_workspace",
        "manage_screen",
        "site_icon",
        "upload_chat_images",
    ] {
        assert!(
            error(&host, command, json!({})).contains("installed CLI test"),
            "{command}"
        );
    }
    for command in [
        "detect_connection",
        "list_models",
        "read_usage",
        "run_agent",
    ] {
        assert!(error(&host, command, json!({"provider":"codex"})).contains("terminal account"));
    }
    let first = &workspace["preferences"]["connectionByProvider"]["codex"];
    for (key, value) in [
        ("profile", json!("isolated")),
        ("environmentId", json!(id())),
        ("sharedContextConnectionId", json!(id())),
    ] {
        let mut invalid = workspace.clone();
        invalid["fleet"]["connections"][0][key] = value;
        call(&host, "save_workspace", json!({"workspace":invalid}));
        assert!(!error(
            &host,
            "detect_connection",
            json!({"provider":"codex","connectionId":first})
        )
        .is_empty());
    }
    call(&host, "save_workspace", json!({"workspace":workspace}));
    for key in [
        "location",
        "nativeSession",
        "mission",
        "review",
        "takeOver",
        "goal",
    ] {
        let mut invalid = request("codex", &id(), first.as_str().unwrap(), "invalid");
        invalid["request"][key] = json!({});
        assert!(error(&host, "run_agent", invalid).contains("Standalone"));
    }
    assert!(
        !home.join("fixture.jsonl").exists(),
        "CLI launched before dispatch"
    );
    assert!(!root.join("profiles").exists());
    let mut pending = None;
    for (provider, answer) in [
        ("codex", "Codex answer"),
        ("claude", "Claude answer"),
        ("gemini", "Gemini answer"),
    ] {
        let connection = workspace["preferences"]["connectionByProvider"][provider]
            .as_str()
            .unwrap();
        let account = json!({"provider":provider,"connectionId":connection});
        let status = call(&host, "detect_connection", account.clone());
        assert_eq!(status["auth"], "ready", "{provider}: {status}");
        let models = call(&host, "list_models", account.clone());
        assert!(models[provider].as_array().unwrap().len() > 1);
        let usage = call(
            &host,
            "read_usage",
            json!({"provider":provider,"connectionId":connection,"model":"","force":true}),
        );
        assert_eq!(usage["provider"], provider);
        assert!(!usage["windows"].as_array().unwrap().is_empty());
        let chat = id();
        let run = request(provider, &chat, connection, "CLI TEST MESSAGE 1");
        let events = complete(host.request("run_agent", run.clone()));
        assert!(
            events.iter().any(|v| v["text"] == answer),
            "{provider} {events:?}"
        );
        call(
            &host,
            "release_conversation",
            json!({"conversationId":chat}),
        );
        assert!(root.join("standalone").join(&chat).is_dir());
        if provider == "codex" {
            pending = Some(continuation(&run, "CLI TEST MESSAGE 2"));
        }
    }
    host.shutdown();
    assert!(Client::start(&root)
        .err()
        .unwrap()
        .contains("separate profile"));
    assert!(Client::start_with_cli_dir(&root, &cli)
        .err()
        .unwrap()
        .contains("separate profile"));
    let host = Client::start_with_installed_clis(&root).unwrap();
    assert_eq!(workspace, call(&host, "load_workspace", json!({})));
    complete(host.request("run_agent", pending.unwrap()));
    host.shutdown();
    let codex = home.join(".codex");
    let threads = crate::profile::records(&codex, "thread/start");
    assert_eq!(threads.len(), 1);
    let resumes = crate::profile::records(&codex, "thread/resume");
    assert_eq!(resumes.len(), 1);
    assert_eq!(resumes[0]["threadId"], threads[0]["threadId"]);
    assert!(!root.join("home/.codex/fixture.jsonl").exists());
    assert!(!root.join("home/.claude/fixture.jsonl").exists());
    assert!(!root.join("home/.gemini/fixture.jsonl").exists());
    assert!(!area.join("not-this-account").exists());
    println!("Passed opt-in terminal account isolation, provider transports and resume with synthetic CLI homes.");
}
