//! Reuse the upstream launch, cancellation and merge code. The isolated
//! login directory and account-link transitions belong to this host.
use super::{replace_once, write};
use std::{env, fs, path::Path};

fn source(file: &Path) -> String {
    fs::read_to_string(file).unwrap().replace("\r\n", "\n")
}

fn helper(name: &str) -> String {
    let path = Path::new("src/isolation/linux").join(name);
    println!("cargo:rerun-if-changed={}", path.display());
    source(&path)
}

pub(super) fn scripts(file: &Path, out: &Path) {
    let mut launch = source(file);
    let share = source(&file.with_file_name("wsl-share.sh"));
    let names = share
        .lines()
        .filter_map(|s| s.trim().strip_prefix("for name in ")?.strip_suffix("; do"))
        .collect::<Vec<_>>();
    assert_eq!(names.len(), 1, "Review WSL link policy");
    let names = names[0];
    assert!(
        names.split_ascii_whitespace().any(|s| s == "projects")
            && names
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-'))
    );
    let scope = helper("scope.sh");
    replace_once(
        &mut launch,
        r#"root="$HOME/.local/share/$namespace""#,
        "studio_scope || studio_reject",
    );
    // Synthetic or stale records may never select a different installation,
    // ownership marker, job path or standalone working directory.
    replace_once(
        &mut launch,
        "working_directory=''",
        r#"
owner=''
if [ "${1-}" = --agent-studio-owner ]; then
    owner=$2
    shift 2
fi
working_directory=''"#,
    );
    replace_once(
        &mut launch,
        "studio_scope || studio_reject",
        r#"studio_scope && studio_uuid "$job" || studio_reject
if [[ -n $standalone ]]; then
    studio_directory "$root/standalone/$standalone" || studio_reject
fi"#,
    );
    let start = launch
        .find("if [ \"$profile\" != existing ]; then")
        .unwrap();
    let end = launch.find("# Its own process group").unwrap();
    let prior = &launch[start..end];
    assert!(
        prior.contains("share_link")
            && prior.contains("CODEX_HOME")
            && prior.contains("share_retain"),
        "Review upstream WSL program startup"
    );
    launch.replace_range(
        start..end,
        &helper("launch.sh").replace("__SHARED_NAMES__", names),
    );
    write(out, format!("{scope}\n{launch}"));
    let migrate = helper("migrate.sh").replace("__SHARED_NAMES__", names);
    let dir = env::var_os("OUT_DIR").unwrap();
    write(
        &Path::new(&dir).join("scope-transfer.sh"),
        format!("{scope}\n{share}\n{migrate}"),
    );
}

pub(super) fn mirror(file: &Path, text: &mut String) {
    if file.ends_with("src/profiles.rs") {
        replace_once(
            text,
            "pub struct Profile {",
            r#"pub struct Profile {
              #[cfg_attr(not(windows),allow(dead_code))]
              pub(crate) distribution_owner: Option<String>,"#,
        );
        replace_once(
            text,
            r#"isolated: connection["profile"] == "isolated","#,
            r#"
            distribution_owner,
            isolated: connection["profile"] == "isolated","#,
        );
        replace_once(
            text,
            "let root = match connection[\"profile\"].as_str() {",
            r#"let distribution_owner=crate::isolation::distribution_owner(fleet,&local.id,connection,provider,distribution.as_deref())?;
            let root = match connection["profile"].as_str() {"#,
        );
        // Checking native permissions must never wake every managed Linux
        // distribution by resolving profiles that cannot occur in this list.
        replace_once(
            text,
            "            // The agent is its account's.",
            r#"
            if connection["environmentId"] != local.id { return None; }
            // The agent is its account's."#,
        );
    }
    if file.ends_with("src/wsl.rs") {
        replace_once(
            text,
            "let login = if profile.provider == provider && profile.isolated {",
            r#"let login = if profile.terminal.is_some() {
            crate::terminal::check(provider)?;
            "terminal"
        } else if profile.provider == provider && profile.isolated {"#,
        );
    }
    if file.ends_with("src/wsl.rs") {
        replace_once(
            text,
            "        return Ok(crate::providers::Executable {",
            r#"
        let mut prefix=launch.prefix(provider,&path,login);
        if login!="existing" && login!="terminal" {
            let owner=profile.distribution_owner.as_ref().ok_or("Review this Linux account in Connections.")?;
            prefix.extend(["--agent-studio-owner".into(),owner.clone()]);
        }
        return Ok(crate::providers::Executable {"#,
        );
        replace_once(
            text,
            "            prefix: launch.prefix(provider, &path, login),",
            "            prefix,",
        );
    }
    if file.ends_with("src/context.rs") {
        replace_once(
            text,
            r#"let root = home.join(".local/share").join(&profile.namespace);"#,
            r#"let root = home.join(".local/share").join(&profile.namespace);
            let home = root.join("home");"#,
        );
        // Terminal reuse authorizes the CLI alone. Context and file reads
        // continue to address a managed profile in the same namespace.
        replace_once(
            text,
            r#"PathBuf::from(paths[if provider == "codex" { 1 } else { 2 }])"#,
            r#"home.join(if provider=="codex" {".codex"} else {".claude"})"#,
        );
    }
}
