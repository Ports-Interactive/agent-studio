//! Terminal permissions allow the CLI to authenticate. An isolated
//! workspace listing cannot use a terminal's personal thread catalog.
use super::*;

pub(super) fn catalog(
    host: &Client,
    root: &Path,
    workspace: &Value,
    terminal: &str,
    managed: &str,
    claude: &str,
) {
    let home = root.join(HOME);
    let shadow = root.join("profiles/codex").join(terminal);
    fs::create_dir_all(shadow.join("sessions")).unwrap();
    let before = crate::profile::records(&home, "armed");
    let environment = workspace["fleet"]["environments"][0]["id"]
        .as_str()
        .unwrap();
    let sources = call(host, "list_import_sources", json!({}));
    for (provider, id) in [("codex", terminal), ("claude", claude)] {
        // Even if the isolated shadow once held rollouts, a command
        // issued by a paired client cannot enumerate the delegated CLI.
        let source = format!("{provider}:{environment}:{id}");
        let result = done(&host.request("list_importable_chats", json!({"source":source})));
        assert_eq!(crate::profile::records(&home, "armed"), before);
        assert!(result.unwrap_err().contains("source is no longer"));
        assert!(!sources
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == source));
    }
    let source = format!("codex:{environment}:{managed}");
    assert!(sources
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["id"] == source));
    let listing = call(host, "list_importable_chats", json!({"source":source}));
    assert!(listing["chats"].as_array().unwrap().is_empty());
    assert_eq!(crate::profile::records(&home, "armed"), before);
}
