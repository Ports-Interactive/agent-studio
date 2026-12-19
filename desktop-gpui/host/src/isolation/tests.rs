use super::*;
use crate::providers::sessions::profile_account;
use tempfile::TempDir;
fn id() -> String {
    Uuid::new_v4().to_string()
}

struct Fixture {
    dir: TempDir,
    profile: profiles::Profile,
    row: Value,
    environment: String,
    active: Active,
}
impl Fixture {
    fn new(provider: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let environment = id();
        let row =
            json!({"accountId":id(),"profile":"isolated","id":id(),"environmentId":environment});
        let connection = row["id"].as_str().unwrap();
        let root = dir.path().join("profiles").join(provider).join(connection);
        let source = dir.path().join("home").join(format!(".{provider}"));
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(dir.path().join("native-sessions")).unwrap();
        let profile = profiles::Profile {
            id: connection.to_owned(),
            provider: provider.to_owned(),
            isolated: true,
            root: Some(root),
            ..Default::default()
        };
        let mut f = Self {
            dir,
            profile,
            row,
            environment,
            active: Active::default(),
        };
        let scope = f.scope();
        let mut state = Active::default();
        state.select(&scope, true).unwrap();
        state
            .authorize_links(scope.kind, &scope.root, &scope.shared)
            .unwrap();
        linking::link_folders_of(scope.kind, &scope.root, &scope.shared).unwrap();
        f.active = state;
        f
    }

    fn scope(&self) -> Scope<'_> {
        Scope::new(self.dir.path(), &self.profile, &self.row, &self.environment).unwrap()
    }
    fn claim(&self, session: &str, previous: &[&str], account: Option<String>) -> PathBuf {
        let path = self
            .dir
            .path()
            .join("native-sessions")
            .join(format!("{}.json", id()));
        write_new(
            &path,
            &json!({
                "version":if account.is_some(){2}else{1},"scope":id(),"location":id(),
                "account":account.unwrap_or_default(),"id":session,
                "history":[id()],"instructions":"","received":true,"ancestors":previous,
            }),
        )
        .unwrap();
        path
    }
    fn account(&self) -> Option<String> {
        Some(profile_account(&self.profile, "claude").unwrap())
    }
    fn session(&self, project: &str, session: &str) -> PathBuf {
        let folder = self.scope().shared.join("projects").join(project);
        ensure_folder(&folder).unwrap();
        let file = folder.join(format!("{session}.jsonl"));
        fs::write(&file, row(session, "sample")).unwrap();
        file
    }
    fn linked(&self) -> bool {
        let s = self.scope();
        linking::folders_linked_of(s.kind, &s.root, &s.shared)
    }
    fn detach(&mut self) -> Result<()> {
        let s = Scope::new(self.dir.path(), &self.profile, &self.row, &self.environment)?;
        self.active.select(&s, false)
    }
}

fn row(id: &str, text: &str) -> String {
    format!(
        "{}\n",
        json!({"type":"assistant","sessionId":id,"message":{"content":text}})
    )
}
fn path(root: &Path, session: &str) -> PathBuf {
    root.join("projects/p").join(format!("{session}.jsonl"))
}

#[test]
fn only_the_local_accounts_validated_transcripts_move_and_originals_survive() {
    let mut f = Fixture::new("claude");
    let (own, earlier, other, external) = (id(), id(), id(), id());
    f.claim(&own, &[&earlier], f.account());
    f.claim(&other, &[], Some(id()));
    let main = f.session("p", &own);
    let prior = f.session("old", &earlier);
    let unrelated = f.session("p", &other);
    let free = f.session("p", &external);
    fs::write(&unrelated, "an unrelated partial transcript").unwrap();
    let shared = f.scope().shared;
    let root = f.scope().root;
    fs::write(shared.join("projects/p/private.txt"), "unrelated").unwrap();
    let expected = format!(
        "{}{}",
        row(&own, "stored"),
        row(&own, &"x".repeat(2_100_000))
    );
    fs::write(&main, &expected).unwrap();
    assert!(f.linked());
    let _ = transition::Plan::inspect(&f.scope()).unwrap();
    assert!(f.linked());
    f.detach().unwrap();
    assert!(!f.linked());
    assert_eq!(fs::read_to_string(path(&root, &own)).unwrap(), expected);
    assert_eq!(fs::read_to_string(&main).unwrap(), expected);
    assert_eq!(
        fs::read(root.join("projects/old").join(prior.file_name().unwrap())).unwrap(),
        fs::read(&prior).unwrap()
    );
    assert!(absent(&path(&root, &other)) && absent(&path(&root, &external)));
    assert!(absent(&root.join("projects/p/private.txt")));
    assert!(unrelated.is_file() && free.is_file());
    assert!(absent(&root.join(JOURNAL)));
    fs::write(path(&root, &own), "independent local data").unwrap();
    assert_eq!(fs::read_to_string(main).unwrap(), expected);
    f.detach().unwrap();
    assert!(f
        .active
        .authorize_links(&linking::CLAUDE, &root, &shared)
        .is_err());
}

#[test]
fn ambiguity_incomplete_and_missing_sessions_block_before_unlink() {
    let mut f = Fixture::new("claude");
    let own = id();
    let binding = f.claim(&own, &[], f.account());
    assert!(f.detach().is_err());
    let file = f.session("p", &own);
    for partial in [
        String::new(),
        row(&own, "test").trim().into(),
        format!("{}{{", row(&own, "test")),
        row(&id(), "wrong"),
        "{}\n".into(),
    ] {
        fs::write(&file, &partial).unwrap();
        assert!(f.detach().is_err());
        assert!(f.linked());
        assert_eq!(fs::read_to_string(&file).unwrap(), partial);
        assert!(absent(&f.scope().root.join(JOURNAL)));
    }
    fs::write(&file, row(&own, "test")).unwrap();
    let duplicate = f.session("q", &own);
    assert!(f.detach().is_err());
    fs::remove_file(duplicate).unwrap();
    let conflict = f.claim(&own, &[], Some(id()));
    assert!(f.detach().is_err());
    fs::remove_file(conflict).unwrap();
    fs::remove_file(binding).unwrap();
    let legacy = f.claim(&own, &[], None);
    assert!(f.detach().is_err());
    fs::write(legacy, "not complete").unwrap();
    assert!(f.detach().is_err());
    assert!(f.linked());
}

#[test]
fn a_foreign_hard_link_junction_or_owner_never_becomes_a_copy() {
    let mut f = Fixture::new("claude");
    let own = id();
    let root = f.scope().root;
    let source = f.scope().shared;
    f.claim(&own, &[], f.account());
    let path = f.session("p", &own);
    let external = f.dir.path().join("unrelated");
    fs::hard_link(&path, &external).unwrap();
    assert!(f.detach().is_err());
    fs::remove_file(external).unwrap();
    let injected = source.join("projects/redirect");
    fs::rename(root.join("skills"), &injected).unwrap();
    assert!(f.detach().is_err());
    fs::rename(injected, root.join("skills")).unwrap();
    let saved = f.row["accountId"].clone();
    f.row["accountId"] = json!(id());
    assert!(f.detach().is_err());
    f.row["accountId"] = saved;
    assert!(f.linked());
    assert_eq!(fs::read_to_string(&path).unwrap(), row(&own, "sample"));
    f.detach().unwrap();
}

#[test]
fn interruption_and_content_collision_recover_without_clobbering() {
    let mut f = Fixture::new("claude");
    let own = id();
    let root = f.scope().root;
    f.claim(&own, &[], f.account());
    let original = f.session("p", &own);
    transition::Plan::inspect(&f.scope())
        .unwrap()
        .interrupt(&f.scope())
        .unwrap();
    assert!(root.join(JOURNAL).is_file());
    assert!(absent(&root.join("projects")));
    let private = path(&root, &own);
    fs::create_dir_all(private.parent().unwrap()).unwrap();
    fs::write(&private, "user-owned destination").unwrap();
    assert!(f.detach().is_err());
    assert_eq!(
        fs::read_to_string(&private).unwrap(),
        "user-owned destination"
    );
    assert_eq!(fs::read_to_string(&original).unwrap(), row(&own, "sample"));
    fs::rename(&private, root.join("saved-destination")).unwrap();
    fs::write(&original, row(&own, "later")).unwrap();
    assert!(f.detach().is_err());
    assert!(absent(&private));
    fs::write(&original, row(&own, "sample")).unwrap();
    f.active = Active::default();
    f.detach().unwrap();
    assert_eq!(fs::read(&private).unwrap(), fs::read(&original).unwrap());
    assert_eq!(
        fs::read_to_string(root.join("saved-destination")).unwrap(),
        "user-owned destination"
    );
    assert!(absent(&root.join(JOURNAL)));
}

#[test]
fn codex_detaches_only_the_managed_names_and_ignores_claude_history() {
    let mut f = Fixture::new("codex");
    let root = f.scope().root;
    let source = f.scope().shared;
    fs::write(root.join("ordinary"), "keep").unwrap();
    fs::write(root.join("config.toml"), "keep these preferences").unwrap();
    fs::write(source.join("skills/example"), "source").unwrap();
    fs::write(
        f.dir
            .path()
            .join("native-sessions")
            .join(format!("{}.json", id())),
        "malformed",
    )
    .unwrap();
    f.detach().unwrap();
    assert!(absent(&root.join("skills")));
    assert_eq!(
        fs::read_to_string(source.join("skills/example")).unwrap(),
        "source"
    );
    assert_eq!(fs::read_to_string(root.join("ordinary")).unwrap(), "keep");
    assert_eq!(
        fs::read_to_string(root.join("config.toml")).unwrap(),
        "keep these preferences"
    );
}

#[test]
fn preflight_is_read_only_and_rejects_wrong_or_incomplete_identity() {
    let f = Fixture::new("claude");
    let check = Check {
        attach: false,
        connection_id: f.profile.id.clone(),
        provider: "claude".into(),
        account_id: f.row["accountId"].as_str().unwrap().into(),
    };
    let saved =
        json!({"connections":[&f.row],"accounts":[{"id":check.account_id,"provider":"claude"}]});
    let inspect = |fleet: &Value| inspect_fleet(f.dir.path(), &f.environment, fleet, &check);
    inspect(&saved).unwrap();
    assert!(f.linked());
    for (key, wrong) in [
        ("profile", json!("existing")),
        ("environmentId", json!(id())),
        ("terminalLogin", json!(true)),
        ("sharedContext", json!("none")),
        ("sharedContextConnectionId", json!(id())),
        ("accountId", json!(id())),
    ] {
        let mut other = saved.clone();
        other["connections"][0][key] = wrong;
        assert!(inspect(&other).is_err(), "{key}");
    }
    let mut other = saved.clone();
    other["accounts"][0]["provider"] = json!("codex");
    assert!(inspect(&other).is_err());
    for key in ["connections", "accounts"] {
        let mut other = saved.clone();
        other[key]
            .as_array_mut()
            .unwrap()
            .push(saved[key][0].clone());
        assert!(inspect(&other).is_err());
    }
    let current = id();
    f.claim(&current, &[], f.account());
    assert!(inspect(&saved).is_err());
    f.session("p", &current);
    inspect(&saved).unwrap();
    let scope = f.scope();
    transition::Plan::inspect(&scope)
        .unwrap()
        .interrupt(&scope)
        .unwrap();
    inspect(&saved).unwrap();
    assert!(absent(&scope.root.join("projects")));
    assert!(scope.root.join(JOURNAL).is_file());
    let mut empty = saved.clone();
    let unused = id();
    empty["connections"][0]["id"] = json!(unused);
    let fresh = Check {
        connection_id: unused.clone(),
        ..check
    };
    inspect_fleet(f.dir.path(), &f.environment, &empty, &fresh).unwrap();
    assert!(absent(&scope.root.parent().unwrap().join(unused)));
}

#[test]
fn journal_paths_and_destination_redirects_are_never_followed() {
    let mut f = Fixture::new("claude");
    let own = id();
    let root = f.scope().root;
    f.claim(&own, &[], f.account());
    let original = f.session("p", &own);
    transition::Plan::inspect(&f.scope())
        .unwrap()
        .interrupt(&f.scope())
        .unwrap();
    let journal = root.join(JOURNAL);
    let stored = fs::read(&journal).unwrap();
    let mut tampered: Value = serde_json::from_slice(&stored).unwrap();
    tampered["sessions"][0]["project"] = json!("../../escape");
    fs::write(&journal, serde_json::to_vec(&tampered).unwrap()).unwrap();
    assert!(f.detach().is_err());
    assert!(absent(&root.join("projects")));
    fs::write(&journal, stored).unwrap();
    fs::create_dir(root.join("projects")).unwrap();
    let redirected = root.join("projects/p");
    fs::rename(root.join("skills"), &redirected).unwrap();
    assert!(f.detach().is_err());
    assert!(absent(
        &f.scope()
            .shared
            .join("skills")
            .join(original.file_name().unwrap())
    ));
    fs::rename(redirected, root.join("skills")).unwrap();
    f.detach().unwrap();
    assert_eq!(
        fs::read(path(&root, &own)).unwrap(),
        fs::read(&original).unwrap()
    );
}

#[test]
fn rejoining_rejects_stale_copies_and_nested_escapes_without_touching_either_profile() {
    let mut f = Fixture::new("claude");
    let sid = id();
    f.claim(&sid, &[], f.account());
    let original = f.session("p", &sid);
    let root = f.scope().root;
    f.detach().unwrap();
    let private = path(&root, &sid);
    let check = Check {
        attach: true,
        provider: "claude".into(),
        connection_id: f.profile.id.clone(),
        account_id: f.row["accountId"].as_str().unwrap().to_owned(),
    };
    let mut row_data = f.row.clone();
    row_data["sharedContext"] = json!("none");
    let fleet =
        json!({"connections":[row_data],"accounts":[{"id":check.account_id,"provider":"claude"}]});
    let inspect = || inspect_fleet(f.dir.path(), &f.environment, &fleet, &check);
    inspect().unwrap();
    fs::write(&private, row(&sid, "progressed")).unwrap();
    assert!(inspect().is_err());
    assert_eq!(fs::read_to_string(&original).unwrap(), row(&sid, "sample"));
    assert_eq!(
        fs::read_to_string(&private).unwrap(),
        row(&sid, "progressed")
    );
    fs::write(&private, row(&sid, "sample")).unwrap();
    let retained_link = Fixture::new("codex");
    let donor = retained_link.scope().root.join("skills");
    let redirected = root.join("projects/p/redirected");
    fs::rename(&donor, &redirected).unwrap();
    assert!(inspect().is_err());
    fs::rename(redirected, &donor).unwrap();
    inspect().unwrap();
    assert!(retained_link.linked());
    let hidden = f.session("extra", &sid);
    assert!(inspect().is_err());
    assert!(original.is_file() && hidden.is_file() && private.is_file());
}
