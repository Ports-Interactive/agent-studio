//! Real Git, fresh local data, no remotes. The GPUI interaction tests reuse
//! precisely the same project through host/project.mjs.
use crate::{call, error, id};
use serde_json::{json, Value};
use std::{fs, path::Path, process::Command};
use studio_host::Client;

const FEATURE: &str = "feature/apricot";

fn git(root: &Path, project: &Path, args: &[&str]) -> String {
    let mut command = Command::new("git");
    // The runner supplies a clean environment. Keep the fixture scoped even
    // when the test executable is invoked directly from a checkout.
    for key in std::env::vars_os().map(|(key, _)| key) {
        if key.to_string_lossy().to_uppercase().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    let result = command
        .env("GIT_CEILING_DIRECTORIES", root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", root.join("home/.fixture-gitconfig"))
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_TEMPLATE_DIR", root.join("projects/Templates"))
        .current_dir(project)
        .args(["-c", "core.longpaths=true", "-c", "core.hooksPath=disabled"])
        .args(args)
        .output()
        .expect("Git for synthetic project");
    assert!(
        result.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap().trim().to_owned()
}

fn plain(path: &Path, directory: bool) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes()
            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
            != 0
        {
            return false;
        }
    }
    if directory {
        meta.is_dir()
    } else {
        meta.is_file()
    }
}

pub(super) fn seed(profile: &Path) -> Value {
    assert!(
        profile.is_absolute()
            && profile.ancestors().all(|dir| plain(dir, true))
            && plain(&profile.join(".studio-gpui"), false)
            && plain(&profile.join(".studio-qa"), false)
            && !profile.join(".studio-installed-clis").exists()
            && !profile.join(".studio-native").exists()
            && fs::read(profile.join(".studio-gpui")).unwrap() == b"agent-studio/2",
        "Choose a fresh QA profile"
    );
    let projects = profile.join("projects");
    fs::create_dir(&projects).expect("Use a new profile for each repository test");
    for name in ["Orchard", "Empty", "Storage", "Templates"] {
        fs::create_dir(projects.join(name)).unwrap();
    }
    let path = projects.join("Orchard");
    let app = path.join("app");
    fs::create_dir(&app).unwrap();
    let run = |args: &[&str]| git(profile, &path, args);
    run(&["init", "-q", "--initial-branch=main"]);
    run(&["config", "user.name", "Vinicius Portela"]);
    run(&["config", "user.email", "vinicius.portela.stm@gmail.com"]);
    run(&["config", "core.autocrlf", "false"]);
    fs::write(path.join(".gitignore"), "*.tmp\n").unwrap();
    fs::write(path.join(".worktreeinclude"), "app/local.tmp\n").unwrap();
    fs::write(app.join("fruit.txt"), "Pear\n").unwrap();
    run(&["add", "--all"]);
    run(&["commit", "-qm", "Plant a pear tree"]);
    run(&["switch", "-qc", FEATURE]);
    fs::write(app.join("fruit.txt"), "Apricot\n").unwrap();
    run(&["commit", "-qam", "Plant an apricot tree"]);
    run(&["switch", "-q", "main"]);
    fs::write(app.join("fruit.txt"), "Peach\n").unwrap();
    fs::write(app.join("notes.txt"), "Untracked\n").unwrap();
    fs::write(app.join("local.tmp"), "Included\n").unwrap();
    fs::write(app.join("ignored.tmp"), "Ignored\n").unwrap();
    json!({"path":path,"subfolder":app,"empty":projects.join("Empty"),
        "folder":projects.join("Storage"),"current":"main","other":FEATURE})
}

pub(super) fn journey(host: &Client, root: &Path, env: &str) {
    let project = seed(root);
    let path = Path::new(project["path"].as_str().unwrap());
    let app = path.join("app");
    let worktrees = root.join("worktrees");
    let manage = |request: Value| {
        call(
            host,
            "manage_repository",
            json!({"environmentId":env, "request":request}),
        )
    };
    let refuse = |request: Value| {
        error(
            host,
            "manage_repository",
            json!({"environmentId":env, "request":request}),
        )
    };
    let list = |path: &Path| json!({"op":"branches","path":path});
    let outside = root.parent().unwrap().join("foreign");
    fs::create_dir(&outside).unwrap();
    for invalid in [&outside, &root.join("home"), &path.join("../..")] {
        assert!(refuse(list(invalid)).contains("test profile"));
        assert!(
            error(host, "set_worktree_folder", json!({"folder":invalid})).contains("test profile")
        );
        assert!(error(
            host,
            "create_comparison_worktrees",
            json!({
                "environmentId":env,"comparisonId":id(),"count":2,"path":invalid
            })
        )
        .contains("test profile"));
    }
    assert!(error(
        host,
        "manage_repository",
        json!({
            "environmentId":id(),"request":list(path)
        })
    )
    .contains("WSL"));
    let empty = Path::new(project["empty"].as_str().unwrap());
    assert_eq!(manage(list(empty))["repository"], false);
    fs::write(
        empty.join(".git"),
        format!("gitdir: {}\n", outside.display()),
    )
    .unwrap();
    assert!(refuse(list(empty)).contains("test profile"));
    fs::remove_file(empty.join(".git")).unwrap();
    assert_eq!(manage(list(&app))["current"], "main");

    // A worktree starts from a committed revision and shares its branch.
    let tree = id();
    let created = manage(json!({"op":"create","path":app,"name":"fall-harvest","id":tree}));
    assert_eq!(created["base"], "main");
    let folder = Path::new(created["path"].as_str().unwrap());
    assert!(folder.starts_with(&worktrees));
    assert_eq!(manage(list(folder))["current"], created["branch"]);
    assert_eq!(fs::read(folder.join("fruit.txt")).unwrap(), b"Pear\n");
    assert!(!folder.join("notes.txt").exists());
    let shared = manage(json!({"op":"switch","path":app,"branch":created["branch"]}));
    assert_eq!(shared["result"], "elsewhere");
    assert_eq!(shared["id"], tree);
    fs::write(folder.join("fruit.txt"), "Plum\n").unwrap();
    let held = manage(json!({"op":"inspect","id":tree}));
    assert_eq!(held["files"], 1);
    let remove = |discard| json!({"op":"remove","id":tree,"discard":discard,"forget":true});
    assert!(!refuse(remove(false)).is_empty());
    assert_eq!(fs::read(folder.join("fruit.txt")).unwrap(), b"Plum\n");
    // Startup cleanup and id-based removal must refuse a redirected record,
    // even if its other metadata still belongs to this profile.
    let record_file = root.join("chat-worktrees").join(format!("{tree}.json"));
    let original = fs::read(&record_file).unwrap();
    let mut redirect: Value = serde_json::from_slice(&original).unwrap();
    redirect["root"] = json!(outside);
    fs::write(&record_file, redirect.to_string()).unwrap();
    assert!(refuse(remove(true)).contains("test profile"));
    assert!(outside.is_dir() && folder.is_dir());
    fs::write(&record_file, original).unwrap();
    manage(remove(true));
    assert!(!folder.exists());

    // Every run gets the same snapshot, including untracked and explicitly
    // included files. A conflict refuses the entire apply.
    let storage = Path::new(project["folder"].as_str().unwrap());
    let chosen = call(host, "set_worktree_folder", json!({"folder":storage}));
    assert_eq!(chosen["chosen"], project["folder"]);
    let comparison = id();
    let created = call(
        host,
        "create_comparison_worktrees",
        json!({
            "comparisonId":comparison,"environmentId":env,"path":app,"count":2
        }),
    );
    assert_eq!(created["worktrees"].as_array().unwrap().len(), 2);
    let runs: Vec<_> = created["worktrees"]
        .as_array()
        .unwrap()
        .iter()
        .map(|run| Path::new(run["path"].as_str().unwrap()))
        .collect();
    for run in &runs {
        assert!(run.starts_with(storage.join("agent-studio-worktrees")));
        assert_eq!(fs::read(run.join("fruit.txt")).unwrap(), b"Peach\n");
        assert_eq!(fs::read(run.join("notes.txt")).unwrap(), b"Untracked\n");
        assert_eq!(fs::read(run.join("local.tmp")).unwrap(), b"Included\n");
        assert!(!run.join("ignored.tmp").exists());
        assert_eq!(manage(list(run))["repository"], true);
    }
    let changes = |apply| json!({"comparisonId":comparison,"run":0,"apply":apply});
    fs::write(runs[0].join("fruit.txt"), "Blueberry\n").unwrap();
    fs::write(runs[0].join("recipe.txt"), "Pie\n").unwrap();
    let preview = call(host, "comparison_changes", changes(false));
    assert_eq!(preview.as_array().unwrap().len(), 2);
    assert_eq!(fs::read(runs[1].join("fruit.txt")).unwrap(), b"Peach\n");
    fs::write(app.join("fruit.txt"), "New input\n").unwrap();
    assert!(!error(host, "comparison_changes", changes(true)).is_empty());
    assert!(!app.join("recipe.txt").exists());
    assert_eq!(fs::read(app.join("fruit.txt")).unwrap(), b"New input\n");
    fs::write(app.join("fruit.txt"), "Peach\n").unwrap();
    assert_eq!(call(host, "comparison_changes", changes(true)), preview);
    assert_eq!(fs::read(app.join("fruit.txt")).unwrap(), b"Blueberry\n");
    assert_eq!(fs::read(app.join("recipe.txt")).unwrap(), b"Pie\n");
    call(
        host,
        "remove_comparison_worktrees",
        json!({"comparisonId":comparison}),
    );
    assert!(runs.iter().all(|run| !run.exists()));
    let reset = call(host, "set_worktree_folder", json!({"folder":null}));
    assert_eq!(Path::new(reset["path"].as_str().unwrap()), worktrees);

    // Compare all three resolutions against the actual index and working tree.
    let switch = |name: &str, handling: Option<&str>| {
        manage(json!({"op":"switch","path":app,"branch":name,"changes":handling}))
    };
    let blocked = switch(FEATURE, None);
    assert_eq!(blocked["result"], "changes");
    assert_eq!(blocked["files"], 3);
    assert_eq!(switch(FEATURE, Some("stash"))["result"], "done");
    assert!(git(root, path, &["stash", "list"]).starts_with("stash@{0}"));
    assert!(!app.join("notes.txt").exists());
    fs::write(app.join("fruit.txt"), "Banana\n").unwrap();
    assert_eq!(switch("main", Some("commit"))["result"], "done");
    assert_eq!(
        git(root, path, &["show", "feature/apricot:app/fruit.txt"]),
        "Banana"
    );
    fs::write(app.join("fruit.txt"), "Kiwi\n").unwrap();
    assert_eq!(switch(FEATURE, Some("discard"))["result"], "done");
    assert_eq!(fs::read(app.join("fruit.txt")).unwrap(), b"Banana\n");
    assert_eq!(fs::read_dir(outside).unwrap().count(), 0);
}
