//! Exercise the actual discovery, inventory and installation commands against
//! an explicitly named synthetic process. It never evaluates the shell script.
use crate::{call, error};
use serde_json::json;
use std::{
    env, fs,
    io::{self, Write},
    path::PathBuf,
};
use studio_host::Client;

const TEST_NAME: &str = "Studio QA";

pub fn fixture() -> bool {
    let exe = env::current_exe().unwrap();
    if exe.file_name().unwrap() != "wsl-fixture.exe" {
        return false;
    }
    let home = PathBuf::from(env::var_os("HOME").unwrap());
    let profile = home.parent().unwrap();
    assert!(profile.join(".studio-qa").is_file());
    assert!(!profile.join(".studio-native").exists());
    assert!(!profile.join(".studio-installed-clis").exists());
    let dir = profile.join("tmp");
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args == ["--list", "--quiet"] || args == ["--list", "--running", "--quiet"] {
        let list = if args.len() == 2 {
            "Studio QA\r\nStudio Offline\r\n"
        } else {
            "Studio QA\r\n"
        };
        io::stdout()
            .write_all(
                &list
                    .encode_utf16()
                    .flat_map(u16::to_le_bytes)
                    .collect::<Vec<_>>(),
            )
            .unwrap();
        return true;
    }
    assert_eq!(args[0], "--distribution");
    if args[1] == "Studio Offline" {
        std::process::exit(2);
    }
    assert_eq!(args[1], TEST_NAME);
    assert_eq!(&args[2..7], ["--cd", "~", "--exec", "bash", "-lc"]);
    let installed = dir.join("fixture-codex");
    if args.len() == 8 {
        assert!(args[7].contains("agent-studio-cli"));
        let codex = if installed.is_file() {
            "/home/test/.local/bin/codex"
        } else {
            "/mnt/c/Windows/codex.exe"
        };
        println!("agent-studio-cli\tcodex\t{codex}");
        println!("agent-studio-cli\tclaude\t/usr/bin/claude");
        println!("agent-studio-cli\tgemini\t");
    } else {
        assert_eq!(args.len(), 10);
        assert!(args[7].contains("agent-studio-installed"));
        assert_eq!(&args[8..], ["agent-studio", "codex"]);
        if dir.join("wsl-deny").exists() {
            eprintln!("Test installer unavailable.");
            std::process::exit(4);
        }
        fs::write(installed, b"1").unwrap();
        println!("agent-studio-installed 1.4.5");
    }
    true
}

pub fn journey() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("profile");
    let cli = area.path().join("cli");
    crate::support::stage(&cli);
    let host = Client::start_with_cli_dir(&root, &cli).unwrap();
    assert!(error(&host, "discover_wsl", json!({})).contains("isolated"));
    assert!(error(&host, "install_cli", json!({})).contains("isolated"));
    let binary = cli.join("wsl-fixture.exe");
    fs::copy(env::current_exe().unwrap(), &binary).unwrap();
    let local = call(&host, "get_installation", json!({}));
    let discovery = call(&host, "discover_wsl", json!({}));
    let rows = discovery["distributions"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["name"], TEST_NAME);
    assert_eq!(rows[0]["running"], true);
    assert_eq!(rows[1]["running"], false);
    assert_eq!(call(&host, "discover_wsl", json!({})), discovery);
    let mut workspace = crate::profile::workspace(&local);
    let list = workspace["fleet"]["environments"].as_array_mut().unwrap();
    for row in rows {
        list.push(
            json!({"id":row["id"],"discoveredOn":local["id"],"computerId":local["computerId"],
             "platform":"wsl","name":row["name"],"distribution":row["name"]}),
        );
    }
    call(&host, "save_workspace", json!({"workspace":workspace}));
    let environment = &rows[0]["id"];
    let args = json!({"environmentId":environment,"provider":"codex"});
    let inspect = || {
        call(
            &host,
            "inspect_environment_clis",
            json!({"environmentId":environment}),
        )
    };
    let entries = inspect();
    assert_eq!(entries[0], json!({"id":"codex","path":null}));
    assert_eq!(entries[1], json!({"id":"claude","path":"/usr/bin/claude"}));
    assert!(error(
        &host,
        "inspect_environment_clis",
        json!({"environmentId":rows[1]["id"]})
    )
    .contains("WSL"));
    let denied = || {
        assert!(error(
            &host,
            "list_folders",
            json!({"environmentId":environment,"path":""})
        )
        .contains("isolated"));
        assert!(error(&host, "detect_environment_login", args.clone()).contains("isolated"));
    };
    denied();
    assert!(error(
        &host,
        "install_cli",
        json!({"environmentId":environment,"provider":"gemini"})
    )
    .contains("only"));
    assert!(error(
        &host,
        "install_cli",
        json!({"environmentId":local["id"],"provider":"codex"})
    )
    .contains("WSL"));
    let refusal = root.join("tmp/wsl-deny");
    fs::write(&refusal, b"1").unwrap();
    assert!(!error(&host, "install_cli", args.clone()).is_empty());
    assert_eq!(inspect(), entries);
    fs::remove_file(refusal).unwrap();
    assert_eq!(call(&host, "install_cli", args.clone()), "1.4.5");
    assert_eq!(inspect()[0]["path"], "/home/test/.local/bin/codex");
    denied();
    fs::remove_file(&binary).unwrap();
    assert!(error(&host, "discover_wsl", json!({})).contains("isolated"));
    assert!(error(&host, "inspect_environment_clis", args.clone()).contains("isolated"));
    assert!(error(&host, "install_cli", args).contains("isolated"));
    host.shutdown();
    println!("Passed synthetic WSL discovery, inventory, explicit install and isolation.");
}
