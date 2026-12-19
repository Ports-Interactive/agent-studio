use super::*;
use std::fs;

fn reader(profile: &Path) -> Arc<Browser> {
    Arc::new(Browser {
        catalog: Catalog::default(),
        environment: Uuid::new_v4().to_string(),
        fleet: json!({"connections":[{"id":"right", "accountId":"a"},{"id":"other","accountId":"b"}]}),
        roots: Roots::fixture(profile),
        files: Mutex::default(),
        desktops: Mutex::default(),
        codex_names: Mutex::default(),
        accounts: Mutex::default(),
    })
}

fn write(path: &Path, data: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

fn rollout(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("rollout-2026-12-19T14-18-00-{id}.jsonl"))
}

fn record(id: &str) -> String {
    format!(
        "{}\n{}\n",
        json!({"type":"session_meta","payload":{"id":id,"source":"cli"}}),
        json!({"type":"event_msg","payload":{"type":"user_message","message":"Which pears?"}})
    )
}

#[test]
fn empty_profile_does_not_fall_back_or_walk_the_profile_parent() {
    let area = tempfile::tempdir().unwrap();
    let profile = area.path().join("profile");
    let scope = reader(&profile);
    let id = Uuid::new_v4().to_string();
    for dir in [
        area.path().join(".codex"),
        profile.join("home/.codex"),
        profile.join(".codex"),
    ] {
        write(&rollout(&dir.join("sessions"), &id), &record(&id));
    }
    assert!(scope.codex_threads().unwrap().is_empty());
    assert!(scope.claude_files().unwrap().is_empty());
    assert_eq!(roots(Mode::Fixtures, &profile).unwrap(), json!(scope.roots));
    assert!(roots(Mode::Installed, &profile).is_err());
    assert!(!directory(Path::new("relative")));
    assert!(Roots::root(profile.ancestors().last().unwrap()).is_err());
    assert!(Roots::root(Path::new("")).is_err());
    assert!(!directory(&profile.join("../profile")));
    #[cfg(windows)]
    assert!(!directory(Path::new(r"\\unreachable.invalid\share")));
    assert!(!scope.roots.codex.exists());
}

#[test]
fn credentials_and_aliases_are_never_candidates() {
    let area = tempfile::tempdir().unwrap();
    let scope = reader(area.path());
    let projects = scope.roots.claude.join("projects/p");
    let sessions = scope.roots.codex.join("sessions");
    let id = Uuid::new_v4().to_string();
    let outside = area.path().join("decoy");
    let fake = record(&id);
    write(&outside, &fake);
    write(&projects.join(".credentials.json"), &fake);
    write(&sessions.join("auth.json"), &fake);
    write(&sessions.join("rollout-auth.jsonl"), &fake);
    write(&rollout(&sessions.join("keys"), &id), &fake);
    write(&rollout(&sessions, &Uuid::new_v4().to_string()), &fake);
    let alias = rollout(&sessions, &id);
    fs::hard_link(&outside, &alias).unwrap();
    fs::hard_link(&outside, projects.join(format!("{id}.jsonl"))).unwrap();
    assert!(open(&alias).is_err());
    assert!(scope.claude_files().unwrap().is_empty());
    assert!(scope.codex_threads().unwrap().is_empty());
    #[cfg(unix)]
    {
        let link = scope.roots.codex.join("archived_sessions");
        std::os::unix::fs::symlink(area.path(), &link).unwrap();
        assert!(scope.codex_threads().is_err());
    }
}

#[test]
fn only_the_original_computer_and_matching_account_can_be_selected() {
    let area = tempfile::tempdir().unwrap();
    let scope = reader(area.path());
    let mut source = Source {
        provider: "claude".into(),
        environment_id: scope.environment.clone(),
        connection_id: None,
    };
    assert!(scope
        .allow(&source, &scope.environment, &scope.fleet)
        .is_ok());
    assert!(scope.allow(&source, "other", &scope.fleet).is_err());
    assert!(scope
        .allow(&source, &scope.environment, &json!({}))
        .is_err());
    source.connection_id = Some("right".into());
    assert!(scope
        .allow(&source, &scope.environment, &scope.fleet)
        .is_err());
    let id = Uuid::new_v4().to_string();
    scope
        .desktops
        .lock()
        .unwrap()
        .insert(id.clone(), Some("Desktop label".into()));
    assert_eq!(
        scope.title("claude", &id, None).unwrap().as_deref(),
        Some("Desktop label")
    );
    assert_eq!(
        scope
            .title("claude", &id, Some("Custom".into()))
            .unwrap()
            .as_deref(),
        Some("Custom")
    );
    for (owners, proposed, result) in [
        (vec!["a".into()], "right", Some("right".to_string())),
        (vec!["a".into()], "other", None),
        (vec![], "right", None),
    ] {
        let key = Uuid::new_v4().to_string();
        assert_eq!(
            scope
                .bind(key.clone(), &id, "claude", &owners, Some(proposed.into()))
                .unwrap(),
            result
        );
        assert!(scope.review(&key, &result).is_ok());
        assert!(scope.review(&key, &Some("other".into())).is_err());
    }
    assert!(scope.review("unknown", &None).is_err());
}

#[tokio::test]
async fn listed_rollouts_are_scoped_and_only_the_recorded_ancestor_prefix_is_kept() {
    let area = tempfile::tempdir().unwrap();
    let scope = reader(area.path());
    let root = &scope.roots.codex;
    let parent = Uuid::new_v4().to_string();
    let child = Uuid::new_v4().to_string();
    let prefix = record(&parent);
    let container = root.join("sessions/2026/12/19");
    let first = rollout(&container, &parent);
    let selected = rollout(&root.join("archived_sessions"), &child);
    write(
        &first,
        &format!("{prefix}{}\n", json!({"type":"unrelated"})),
    );
    write(
        &selected,
        &format!(
            "{}\n",
            json!({"type":"session_meta","payload":{"id":child,"history_mode":"paginated","forked_from_id":parent,
            "history_base":{"thread_id":parent,"end_byte_offset":prefix.len(),"end_ordinal_exclusive":2}}})
        ),
    );
    write(
        &root.join("session_index.jsonl"),
        &format!("{}\n", json!({"id":child,"thread_name":"Orchard"})),
    );
    let unrelated = Uuid::new_v4().to_string();
    let other = rollout(&container, &unrelated);
    write(&other, &record(&unrelated));
    let rows = scope.codex_threads().unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows
        .iter()
        .any(|row| row.id == parent && row.preview.as_deref() == Some("Which pears?")));
    assert!(rows
        .iter()
        .any(|row| row.id == child && row.archived && row.name.as_deref() == Some("Orchard")));
    let target = area.path().join("data");
    let result = scope
        .stage(&target, &Uuid::new_v4().to_string(), "codex", &child)
        .await
        .unwrap();
    let copy = result.root();
    assert_eq!(result.selected(), rollout(&copy.join("sessions"), &child));
    assert!(selected.exists());
    assert!(!copy.join("archived_sessions").exists());
    assert!(!rollout(&root.join("sessions"), &child).exists());
    assert_eq!(
        fs::read_to_string(copy.join(first.strip_prefix(root).unwrap())).unwrap(),
        prefix
    );
    assert_eq!(
        fs::read(result.selected()).unwrap(),
        fs::read(&selected).unwrap()
    );
    assert!(!copy.join(other.strip_prefix(root).unwrap()).exists());
    assert!(!copy.join("session_index.jsonl").exists());
    drop(result);
    assert!(!copy.exists(), "uncommitted copies must be reclaimed");
    write(&first, &prefix);
    assert!(scope
        .stage(&target, &Uuid::new_v4().to_string(), "codex", &child)
        .await
        .is_err());
    assert!(fs::read_dir(target.join("imports/device"))
        .unwrap()
        .next()
        .is_none());
}

#[test]
fn rollout_copies_are_relative_to_the_active_session_tree() {
    for invalid in [
        "other/rollout-x.jsonl",
        "sessions",
        "archived_sessions/../private/rollout-x.jsonl",
        "/sessions/rollout-x.jsonl",
    ] {
        assert!(active_rollout(Path::new(invalid)).is_err());
    }
    for folder in ["sessions", "archived_sessions"] {
        let original = Path::new(folder).join("2026/01/02/rollout-x.jsonl");
        assert_eq!(
            active_rollout(&original).unwrap(),
            PathBuf::from("sessions/2026/01/02/rollout-x.jsonl")
        );
    }
}

#[test]
fn duplicate_rollouts_conflicting_with_an_archive_do_not_guess_the_owner() {
    let area = tempfile::tempdir().unwrap();
    let scope = reader(area.path());
    let id = Uuid::new_v4().to_string();
    for dir in ["sessions", "archived_sessions"] {
        write(&rollout(&scope.roots.codex.join(dir), &id), &record(&id));
    }
    assert!(scope.codex_threads().unwrap().is_empty());
    assert!(scope.file("codex", &id).is_err());
}
