//! The branches a new chat can start from in its folder's repository, and the folder's checkout
//! put on one of them.
use super::{exists, git, is_one, own_files, text, Place};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub(super) const NOT_A_REPOSITORY: &str = "This folder is not in a git repository.";
/// Reading a checkout's state never takes the lock the user's own git commands need.
pub(super) const READING: [(&str, &str); 1] = [("GIT_OPTIONAL_LOCKS", "0")];

/// What a new chat's Branch picker shows of its folder.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Branches {
    /// Whether the folder is in a repository a chat can start from: one with a commit, which
    /// does not ignore the folder.
    pub repository: bool,
    /// The branch the folder has checked out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    /// The commit, shortened, of a folder on no branch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// The repository's main branch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    /// The most recently committed first.
    pub branches: Vec<Branch>,
    /// Where a chat's worktree of the folder goes, by which a window shows the chat there before that is
    /// made (chats.rs).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apart: Option<super::chats::Apart>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    pub name: String,
    /// The remote that has the branch, when the repository has none of its own by that name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    /// The chosen folder in another worktree, the one that has the branch checked out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
}

/// What becomes of the folder's uncommitted changes before its checkout is put on another branch
/// that they are in the way of.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Handling {
    Stash,
    Commit,
    Discard,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "result",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Switched {
    /// The folder is on the branch.
    Done,
    /// The folder's uncommitted changes are in the way, and nothing said what becomes of them.
    Changes {
        files: usize,
        additions: u64,
        deletions: u64,
    },
    /// Another worktree has the branch checked out: a chat on it works there.
    Elsewhere { path: String },
}

/// A folder's repository.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Repository {
    /// The checkout's top folder, and the chosen folder's place below it, such as `app/`.
    pub top: String,
    pub prefix: String,
    pub current: Option<String>,
    pub commit: Option<String>,
    pub default: Option<String>,
    pub branches: Vec<Known>,
}

/// A branch a repository has, of its own or on a remote.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Known {
    pub name: String,
    pub local: bool,
    /// The remote's branch of the same name as last fetched, such as `refs/remotes/origin/main`.
    pub remote: Option<String>,
    /// The top folder of another worktree that has it checked out.
    pub worktree: Option<String>,
    /// That one is yet to be made.
    pub is_to_come: bool,
    /// Nobody begins with it now (`Own`).
    pub is_busy: bool,
}

/// A worktree of the app's (`own` in chats.rs).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Own {
    /// Its top folder. Git tells of the real one, where this goes through a link.
    pub root: String,
    /// The worktree that leads to, where chats have these by turns (slots.rs): git tells of that alone, whose
    /// folder is another chat's later.
    pub at: Option<String>,
    /// For one that is yet to be made, or is busy: the first of these the repository has is its own.
    pub branches: Vec<String>,
    /// It is being removed, or made for a window that may call that off.
    pub is_busy: bool,
}

impl Known {
    /// The branch itself, or the remote's where the repository has none of its own.
    pub fn reference(&self) -> String {
        match &self.remote {
            Some(remote) if !self.local => remote.clone(),
            _ => format!("refs/heads/{}", self.name),
        }
    }
}

/// `None` outside a repository, and in one a chat cannot start from.
pub(super) async fn read(place: &Place, folder: &str) -> Result<Option<Repository>, String> {
    let found = match text(
        place,
        folder,
        &["rev-parse", "--show-toplevel", "--show-prefix"],
        &[],
    )
    .await
    {
        Ok(found) => found,
        Err(error) if outside_git(&error) => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut lines = found.lines();
    let top = lines.next().unwrap_or_default().to_string();
    let prefix = lines.next().unwrap_or_default().to_string();
    if top.is_empty() {
        return Ok(None);
    }
    let (refs, ignored) = tokio::join!(
        git(
            place,
            folder,
            &[
                "for-each-ref",
                "--sort=-committerdate",
                "--format=%(refname)%00%(symref)%00%(upstream)%00%(HEAD)%00%(worktreepath)",
                "refs/heads",
                "refs/remotes",
            ],
            &[],
            None,
        ),
        git(place, folder, &["check-ignore", "--quiet", "."], &[], None)
    );
    // A folder its repository ignores, such as a build's output, is on no branch.
    if !prefix.is_empty() && ignored.is_ok() {
        return Ok(None);
    }
    let Refs {
        current,
        default,
        branches,
    } = parse(&refs?);
    let commit = if current.is_some() {
        None
    } else {
        match text(
            place,
            folder,
            &["rev-parse", "--short", "--verify", "--quiet", "HEAD"],
            &[],
        )
        .await
        {
            Ok(commit) if !commit.is_empty() => Some(commit),
            // Nothing is committed yet, so there is nothing to start from.
            _ => return Ok(None),
        }
    };
    Ok(Some(Repository {
        top,
        prefix,
        current,
        commit,
        default,
        branches,
    }))
}

/// The same with what the app knows of its `own` worktrees: where they are, which of them are busy, and which
/// branches those have that are yet to be made, unless one is elsewhere.
async fn read_with(place: &Place, folder: &str, own: &[Own]) -> Result<Option<Repository>, String> {
    let Some(mut repository) = read(place, folder).await? else {
        return Ok(None);
    };
    let called = |path: &str| path.rsplit(['/', '\\']).next().map(String::from);
    for own in own {
        let root = &own.root;
        let found = own.at.as_ref().unwrap_or(root);
        for known in &mut repository.branches {
            let at = known
                .worktree
                .as_mut()
                .filter(|at| called(at) == called(found));
            let Some(at) = at else { continue };
            if is_one(place, at, found).await {
                (*at, known.is_busy) = (root.clone(), own.is_busy);
            }
        }
        let at = |name: &String| {
            let mut all = repository.branches.iter();
            all.position(|known| known.local && known.name == *name)
        };
        let Some(at) = own.branches.iter().find_map(at) else {
            continue;
        };
        let known = &mut repository.branches[at];
        let is_here = repository.current.as_ref() == Some(&known.name);
        // Git may have begun with it.
        if !is_here && known.worktree.as_ref().is_none_or(|at| at == root) {
            (known.worktree, known.is_to_come) = (Some(root.clone()), true);
            known.is_busy = own.is_busy;
        }
    }
    Ok(Some(repository))
}

/// Whether git says the folder is in no repository, or in one without files of its own.
fn outside_git(error: &str) -> bool {
    error.contains("not a git repository") || error.contains("must be run in a work tree")
}

#[derive(Debug, Default, PartialEq)]
struct Refs {
    current: Option<String>,
    default: Option<String>,
    branches: Vec<Known>,
}

/// What `for-each-ref` lists: a branch of the repository and the remotes' of its name are one,
/// at the place of whichever was committed last.
fn parse(output: &[u8]) -> Refs {
    let output = String::from_utf8_lossy(output);
    let mut refs = Refs::default();
    let mut places: HashMap<String, usize> = HashMap::new();
    let mut tracked: HashMap<String, bool> = HashMap::new();
    let mut default_remote = String::new();
    for line in output.lines() {
        let mut fields = line.split('\0');
        let name = fields.next().unwrap_or_default();
        let symref = fields.next().unwrap_or_default();
        let upstream = fields.next().unwrap_or_default();
        let head = fields.next().unwrap_or_default();
        let worktree = fields.next().unwrap_or_default();
        let (remote, branch) = if let Some(branch) = name.strip_prefix("refs/heads/") {
            (None, branch)
        } else if let Some((remote, branch)) = name
            .strip_prefix("refs/remotes/")
            .and_then(|rest| rest.split_once('/'))
        {
            (Some(remote), branch)
        } else {
            continue;
        };
        if let (Some(remote), "HEAD") = (remote, branch) {
            // The remote's main branch, as it was cloned.
            if let Some(main) = symref.strip_prefix(&format!("refs/remotes/{remote}/")) {
                if refs.default.is_none() || (remote == "origin" && default_remote != "origin") {
                    refs.default = Some(main.to_string());
                    default_remote = remote.to_string();
                }
            }
            continue;
        }
        let at = *places.entry(branch.to_string()).or_insert_with(|| {
            refs.branches.push(Known {
                name: branch.to_string(),
                local: false,
                remote: None,
                worktree: None,
                is_to_come: false,
                is_busy: false,
            });
            refs.branches.len() - 1
        });
        let known = &mut refs.branches[at];
        match remote {
            None => {
                known.local = true;
                if head == "*" {
                    refs.current = Some(branch.to_string());
                } else if !worktree.is_empty() {
                    known.worktree = Some(worktree.to_string());
                }
                let same = upstream
                    .strip_prefix("refs/remotes/")
                    .and_then(|rest| rest.split_once('/'))
                    .is_some_and(|(_, name)| name == branch);
                if same {
                    known.remote = Some(upstream.to_string());
                    tracked.insert(branch.to_string(), true);
                }
            }
            // The branch's own upstream, then origin's, then whichever remote has it.
            Some(remote) => {
                if !tracked.contains_key(branch) && (known.remote.is_none() || remote == "origin") {
                    known.remote = Some(name.to_string());
                }
            }
        }
    }
    // An upstream configured for a branch the remote no longer has is no branch to start from.
    let listed: HashSet<&str> = output
        .lines()
        .filter_map(|line| line.split('\0').next())
        .collect();
    for known in &mut refs.branches {
        if known
            .remote
            .as_deref()
            .is_some_and(|remote| !listed.contains(remote))
        {
            known.remote = None;
        }
    }
    if refs.default.is_none() {
        refs.default = ["main", "master"]
            .into_iter()
            .find(|name| refs.branches.iter().any(|b| b.local && b.name == *name))
            .map(String::from);
    }
    refs
}

impl Repository {
    pub fn find(&self, branch: &str) -> Result<&Known, String> {
        self.branches
            .iter()
            .find(|known| known.name == branch)
            // A name git would read as an option is no branch to check out.
            .filter(|known| !known.name.starts_with('-'))
            .ok_or_else(|| format!("The branch {branch} no longer exists."))
    }

    /// Whether `commit` has the chosen folder, which another branch may not.
    pub async fn check_folder(
        &self,
        place: &Place,
        commit: &str,
        name: &str,
    ) -> Result<(), String> {
        let prefix = self.prefix.trim_end_matches('/');
        if prefix.is_empty() {
            return Ok(());
        }
        let tree = format!("{commit}:{prefix}");
        git(
            place,
            &self.top,
            &["rev-parse", "--verify", "--quiet", &tree],
            &[],
            None,
        )
        .await
        .map(|_| ())
        .map_err(|_| format!("{name} has no folder {prefix}."))
    }

    /// The chosen folder in another checkout of the repository.
    fn folder_in(&self, place: &Place, top: &str) -> String {
        place.native(&place.join(top, &self.prefix))
    }
}

pub(super) async fn list(place: &Place, folder: &str, own: &[Own]) -> Result<Branches, String> {
    let Some(repository) = read_with(place, folder, own).await? else {
        return Ok(Branches::default());
    };
    let branches = repository
        .branches
        .iter()
        .filter(|known| !known.name.starts_with('-'))
        .map(|known| Branch {
            name: known.name.clone(),
            remote: known
                .remote
                .as_deref()
                .filter(|_| !known.local)
                .and_then(|remote| remote.strip_prefix("refs/remotes/"))
                .and_then(|rest| rest.split_once('/'))
                .map(|(remote, _)| remote.to_string()),
            worktree: known
                .worktree
                .as_deref()
                .map(|top| repository.folder_in(place, top)),
        })
        .collect();
    Ok(Branches {
        repository: true,
        current: repository.current,
        commit: repository.commit,
        default: repository.default,
        branches,
        apart: None,
    })
}

/// The files a checkout has changed since its last commit, untracked ones included, below its top
/// folder.
async fn changed(place: &Place, top: &str) -> Result<HashSet<Vec<u8>>, String> {
    status(place, top, &[], &READING).await
}

/// The same for whoever takes the folder away, with what `env` tells git: also what lies in a submodule its user has
/// git pass over.
pub(super) async fn changed_in_all(
    place: &Place,
    top: &str,
    env: &[(&str, &str)],
) -> Result<HashSet<Vec<u8>>, String> {
    let changed = status(place, top, &["--ignore-submodules=none"], env).await?;
    own_files::as_they_lie(place, top, changed).await
}

/// The same but for the files in submodules, where git looks at the place the worktree had as they were brought there, and
/// fails while that lies somewhere else. It still tells of one that is at another commit, or is to be.
pub(super) async fn changed_by_place(
    place: &Place,
    top: &str,
    env: &[(&str, &str)],
) -> Result<HashSet<Vec<u8>>, String> {
    let changed = status(place, top, &["--ignore-submodules=dirty"], env).await?;
    own_files::as_they_lie(place, top, changed).await
}

async fn status(
    place: &Place,
    top: &str,
    also: &[&str],
    env: &[(&str, &str)],
) -> Result<HashSet<Vec<u8>>, String> {
    let mut asked = vec![
        "status",
        "--porcelain=v1",
        "-z",
        "--no-renames",
        "--untracked-files=all",
    ];
    asked.extend(also);
    let status = git(place, top, &asked, env, None).await?;
    // Each has two letters of its state and a space before its path.
    Ok(status
        .split(|byte| *byte == 0)
        .filter_map(|entry| entry.get(3..).map(<[u8]>::to_vec))
        .collect())
}

/// The lines those files gained and lost, untracked ones apart.
async fn lines_changed(place: &Place, top: &str) -> (u64, u64) {
    let counts = text(
        place,
        top,
        &["diff", "--numstat", "--no-renames", "HEAD"],
        &READING,
    )
    .await
    .unwrap_or_default();
    counts.lines().fold((0, 0), |(added, removed), line| {
        let mut fields = line.split('\t');
        let mut count = || {
            fields
                .next()
                .and_then(|n| n.parse::<u64>().ok())
                .unwrap_or(0)
        };
        (added + count(), removed + count())
    })
}

/// Makes the branch `name` from where the folder's checkout is, and puts that on it with whatever is not
/// committed.
pub(super) async fn begin(place: &Place, folder: &str, name: &str) -> Result<(), String> {
    let repository = read(place, folder).await?.ok_or(NOT_A_REPOSITORY)?;
    let top = &repository.top;
    let named = git(
        place,
        top,
        &["check-ref-format", "--branch", name],
        &[],
        None,
    )
    .await;
    if named.is_err() {
        return Err(format!("“{name}” cannot name a branch."));
    }
    if repository.find(name).is_ok() {
        return Err(format!("There is a branch {name} already."));
    }
    let made = git(
        place,
        top,
        &["switch", "--quiet", "--create", name],
        &[],
        None,
    )
    .await;
    // A hook that fails after the switch changes nothing about it.
    match made {
        Err(_) if on(place, top).await.as_deref() == Some(name) => Ok(()),
        made => made.map(|_| ()),
    }
}

/// Puts the folder's checkout on `branch`, as `git switch` does: a remote's branch becomes one
/// of the repository's own, and uncommitted changes stay in the folder. Those in the way wait for
/// `handling`, as in the Claude app.
pub(super) async fn switch(
    place: &Place,
    folder: &str,
    branch: &str,
    handling: Option<Handling>,
    own: &[Own],
) -> Result<Switched, String> {
    let repository = read_with(place, folder, own).await?;
    let repository = repository.ok_or(NOT_A_REPOSITORY)?;
    let known = repository.find(branch)?;
    if repository.current.as_deref() == Some(branch) {
        return Ok(Switched::Done);
    }
    if known.is_busy {
        return Err(format!(
            "The worktree with {branch} is being made or removed."
        ));
    }
    let (top, reference) = (&repository.top, known.reference());
    if let Some(other) = &known.worktree {
        let path = repository.folder_in(place, other);
        if known.is_to_come {
            repository.check_folder(place, &reference, branch).await?;
            return Ok(Switched::Elsewhere { path });
        }
        if exists(place, &path).await {
            return Ok(Switched::Elsewhere { path });
        }
        if exists(place, other).await {
            return Err(format!(
                "{branch} has no folder {}.",
                repository.prefix.trim_end_matches('/')
            ));
        }
        // Its worktree's folder is gone, and only git's record of it is left.
    }
    repository.check_folder(place, &reference, branch).await?;
    let unfinished = text(
        place,
        top,
        &[
            "rev-parse",
            "--revs-only",
            "--quiet",
            "MERGE_HEAD",
            "REBASE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
        ],
        &[],
    )
    .await?;
    if !unfinished.is_empty() {
        return Err("This folder is in the middle of a merge or rebase.".into());
    }
    let mut kept = changed(place, top).await?;
    let mut put_back: Option<Vec<String>> = None;
    if let (Some(handling), false) = (handling, kept.is_empty()) {
        put_back = set_aside(place, top, branch, handling).await?;
        kept.clear();
    }
    let mut args = vec!["switch", "--quiet"];
    if known.worktree.is_some() {
        args.push("--ignore-other-worktrees");
    }
    if known.local {
        args.extend(["--no-guess", branch]);
    } else {
        args.extend(["--create", branch, "--track", &reference]);
    }
    if let Err(error) = git(place, top, &args, &[], None).await {
        // A hook that fails after the switch changes nothing about it.
        if on(place, top).await.as_deref() == Some(branch) {
            return Ok(Switched::Done);
        }
        // Git looks for changes in the way before it changes anything.
        if handling.is_none() && in_the_way(&error) {
            let files = changed(place, top).await?.len();
            let (additions, deletions) = lines_changed(place, top).await;
            return Ok(Switched::Changes {
                files,
                additions,
                deletions,
            });
        }
        let _ = bring_back(place, top, &reference, &kept).await;
        if let Some(args) = put_back {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let _ = git(place, top, &args, &[], None).await;
        }
        return Err(error);
    }
    Ok(Switched::Done)
}

/// Whether git refused to switch over the folder's uncommitted changes.
fn in_the_way(error: &str) -> bool {
    [
        "would be overwritten by",
        "would be removed by",
        "would lose untracked files",
    ]
    .iter()
    .any(|reason| error.contains(reason))
}

/// Brings back the files that a switch which failed half way, as at one a program has open, left
/// as the other branch has them. Git never touches `kept`, the files with changes of their own.
async fn bring_back(
    place: &Place,
    top: &str,
    other: &str,
    kept: &HashSet<Vec<u8>>,
) -> Result<(), String> {
    let differ = ["diff", "--name-only", "-z", "--no-renames", "HEAD", other];
    let differ = git(place, top, &differ, &READING, None).await?;
    let differ: HashSet<&[u8]> = differ.split(|byte| *byte == 0).collect();
    let left: Vec<Vec<u8>> = changed(place, top)
        .await?
        .into_iter()
        .filter(|file| differ.contains(file.as_slice()) && !kept.contains(file))
        .collect();
    if left.is_empty() {
        return Ok(());
    }
    let list = left.join(&0);
    let reset = [
        "--literal-pathspecs",
        "reset",
        "--quiet",
        "--pathspec-from-file=-",
        "--pathspec-file-nul",
    ];
    let _ = git(place, top, &reset, &[], Some(list.clone())).await;
    let restore = ["checkout-index", "--force", "--quiet", "-z", "--stdin"];
    let _ = git(place, top, &restore, &[], Some(list)).await;
    // Those only the other branch has; a command takes so many names on Windows.
    let names: Vec<&str> = left
        .iter()
        .filter_map(|file| std::str::from_utf8(file).ok())
        .collect();
    for names in names.chunks(50) {
        let mut clean = vec!["--literal-pathspecs", "clean", "--quiet", "--force", "--"];
        clean.extend(names);
        git(place, top, &clean, &[], None).await?;
    }
    Ok(())
}

/// The branch a checkout is on.
pub(super) async fn on(place: &Place, top: &str) -> Option<String> {
    text(
        place,
        top,
        &["symbolic-ref", "--quiet", "--short", "HEAD"],
        &[],
    )
    .await
    .ok()
}

/// Takes the checkout's uncommitted changes out of the way, and returns the git command that
/// brings them back.
async fn set_aside(
    place: &Place,
    top: &str,
    branch: &str,
    handling: Handling,
) -> Result<Option<Vec<String>>, String> {
    match handling {
        Handling::Stash => {
            let stash = ["rev-parse", "--verify", "--quiet", "refs/stash"];
            let before = text(place, top, &stash, &[]).await.unwrap_or_default();
            let message = format!("Agent Studio: before {branch}");
            git(
                place,
                top,
                &[
                    "stash",
                    "push",
                    "--quiet",
                    "--include-untracked",
                    "--message",
                    &message,
                ],
                &[],
                None,
            )
            .await?;
            let after = text(place, top, &stash, &[]).await.unwrap_or_default();
            Ok((after != before).then(|| {
                ["stash", "pop", "--quiet", "--index"]
                    .map(String::from)
                    .to_vec()
            }))
        }
        Handling::Commit => {
            let head = text(place, top, &["rev-parse", "--verify", "HEAD"], &[]).await?;
            git(place, top, &["add", "--all"], &[], None).await?;
            let committed = git(
                place,
                top,
                &["commit", "--quiet", "--no-verify", "--message", "WIP"],
                &[],
                None,
            )
            .await;
            if let Err(error) = committed {
                let _ = git(place, top, &["reset", "--quiet"], &[], None).await;
                return Err(error);
            }
            Ok(Some(vec!["reset".into(), "--quiet".into(), head]))
        }
        Handling::Discard => {
            git(place, top, &["reset", "--quiet", "--hard"], &[], None).await?;
            git(
                place,
                top,
                &["clean", "--quiet", "--force", "-d"],
                &[],
                None,
            )
            .await?;
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{git_available, run};
    use super::*;
    use std::path::{Path, PathBuf};

    /// A repository on `main`, with `feature` a commit ahead, which changes `app/a.txt` and adds
    /// two files, and a remote it was cloned from that has `shared` besides.
    fn cloned() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let origin = dir.path().join("origin");
        std::fs::create_dir_all(origin.join("app")).unwrap();
        run(&origin, &["init", "-q", "-b", "main"]);
        run(&origin, &["config", "core.autocrlf", "false"]);
        std::fs::write(origin.join("app/a.txt"), "one\n").unwrap();
        std::fs::write(origin.join("app/b.txt"), "b\n").unwrap();
        run(&origin, &["add", "-A"]);
        run(&origin, &["commit", "-q", "-m", "first"]);
        run(&origin, &["branch", "shared"]);
        let repo = dir.path().join("project");
        run(
            dir.path(),
            &[
                "clone",
                "-q",
                "-c",
                "core.autocrlf=false",
                "origin",
                "project",
            ],
        );
        for (key, value) in [("user.name", "Test"), ("user.email", "test@localhost")] {
            run(&repo, &["config", key, value]);
        }
        run(&repo, &["switch", "-q", "-c", "feature"]);
        std::fs::create_dir_all(repo.join("app/early")).unwrap();
        for file in ["app/a.txt", "app/early/first.txt", "app/feature.txt"] {
            std::fs::write(repo.join(file), "feature\n").unwrap();
        }
        run(&repo, &["add", "-A"]);
        run(&repo, &["commit", "-q", "-m", "feature"]);
        run(&repo, &["switch", "-q", "main"]);
        (dir, repo)
    }

    async fn branches(folder: &Path) -> Branches {
        list(&Place::Here, &folder.to_string_lossy(), &[])
            .await
            .unwrap()
    }
    async fn switched(folder: &Path, branch: &str, handling: Option<Handling>) -> Switched {
        switch(
            &Place::Here,
            &folder.to_string_lossy(),
            branch,
            handling,
            &[],
        )
        .await
        .unwrap()
    }
    async fn refused(folder: &Path, branch: &str, handling: Option<Handling>) -> String {
        switch(
            &Place::Here,
            &folder.to_string_lossy(),
            branch,
            handling,
            &[],
        )
        .await
        .unwrap_err()
    }

    #[test]
    fn a_branch_and_its_remotes_are_one_branch_where_the_latest_was_committed() {
        let line = |fields: [&str; 5]| format!("{}\n", fields.join("\0"));
        let listed = [
            ["refs/remotes/fork/topic", "", "", " ", ""],
            ["refs/heads/main", "", "refs/remotes/up/main", "*", "/r"],
            ["refs/remotes/origin/main", "", "", " ", ""],
            ["refs/remotes/up/main", "", "", " ", ""],
            [
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/main",
                "",
                " ",
                "",
            ],
            [
                "refs/remotes/fork/HEAD",
                "refs/remotes/fork/dev",
                "",
                " ",
                "",
            ],
            ["refs/remotes/origin/topic", "", "", " ", ""],
            [
                "refs/heads/held",
                "",
                "refs/remotes/origin/gone",
                " ",
                "/w/held",
            ],
            ["refs/heads/gone", "", "refs/remotes/origin/gone", " ", ""],
        ]
        .map(line)
        .concat();
        let refs = parse(listed.as_bytes());
        assert_eq!(refs.current.as_deref(), Some("main"));
        assert_eq!(refs.default.as_deref(), Some("main"));
        let known = |name: &str, local, remote: Option<&str>, worktree: Option<&str>| Known {
            name: name.into(),
            local,
            remote: remote.map(String::from),
            worktree: worktree.map(String::from),
            is_to_come: false,
            is_busy: false,
        };
        assert_eq!(
            refs.branches,
            [
                // Origin's, of the two remotes that have it.
                known("topic", false, Some("refs/remotes/origin/topic"), None),
                // The upstream it follows, of the two remotes that have it.
                known("main", true, Some("refs/remotes/up/main"), None),
                // An upstream of another name says nothing about this branch.
                known("held", true, None, Some("/w/held")),
                // Nor does one the remote no longer has.
                known("gone", true, None, None),
            ]
        );
        assert_eq!(refs.branches[0].reference(), "refs/remotes/origin/topic");
        assert_eq!(refs.branches[1].reference(), "refs/heads/main");
        // Without a remote, the repository's own main branch is its default.
        let local = line(["refs/heads/master", "", "", " ", ""]);
        assert_eq!(parse(local.as_bytes()).default.as_deref(), Some("master"));
        assert_eq!(parse(b""), Refs::default());
    }

    #[tokio::test]
    async fn a_folder_lists_its_branches_and_where_each_is_checked_out() {
        if !git_available() {
            return;
        }
        let (dir, repo) = cloned();
        run(&repo, &["worktree", "add", "-q", "-b", "held", "../held"]);
        // A folder inside the repository stands for the same folder in each checkout.
        let listed = branches(&repo.join("app")).await;
        assert!(listed.repository);
        assert_eq!(listed.current.as_deref(), Some("main"));
        assert_eq!(listed.default.as_deref(), Some("main"));
        let mut names: Vec<&str> = listed.branches.iter().map(|b| b.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["feature", "held", "main", "shared"]);
        let find = |name: &str| listed.branches.iter().find(|b| b.name == name).unwrap();
        assert_eq!(find("shared").remote.as_deref(), Some("origin"));
        assert_eq!(find("main").remote, None);
        assert_eq!(find("feature").worktree, None);
        let held = find("held").worktree.clone().unwrap();
        assert!(Path::new(&held).ends_with("held/app"), "{held}");
        assert!(Path::new(&held).is_dir(), "{held}");

        // On no branch, it names the commit.
        run(&repo, &["switch", "-q", "--detach"]);
        let detached = branches(&repo).await;
        assert!(detached.repository);
        assert_eq!(detached.current, None);
        assert_eq!(
            detached.commit.as_deref(),
            Some(run(&repo, &["rev-parse", "--short", "HEAD"]).as_str())
        );

        // Nothing to start from: a folder the repository ignores, one without commits, one
        // outside git.
        std::fs::write(repo.join(".gitignore"), "out/\n").unwrap();
        std::fs::create_dir_all(repo.join("out")).unwrap();
        assert_eq!(branches(&repo.join("out")).await, Branches::default());
        let empty = dir.path().join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        run(&empty, &["init", "-q"]);
        assert_eq!(branches(&empty).await, Branches::default());
        assert_eq!(branches(&repo.join(".git")).await, Branches::default());
        assert!(list(
            &Place::Here,
            &dir.path().join("gone").to_string_lossy(),
            &[]
        )
        .await
        .is_err());
    }

    #[tokio::test]
    async fn a_clean_folder_is_put_on_the_branch_chosen() {
        if !git_available() {
            return;
        }
        let (_dir, repo) = cloned();
        let app = repo.join("app");
        assert_eq!(switched(&app, "main", None).await, Switched::Done);
        assert_eq!(switched(&app, "feature", None).await, Switched::Done);
        assert_eq!(run(&repo, &["branch", "--show-current"]), "feature");
        assert!(app.join("feature.txt").exists());
        // A remote's branch becomes one of the repository's own that follows it.
        assert_eq!(switched(&app, "shared", None).await, Switched::Done);
        assert_eq!(run(&repo, &["branch", "--show-current"]), "shared");
        assert_eq!(
            run(&repo, &["rev-parse", "--abbrev-ref", "shared@{upstream}"]),
            "origin/shared"
        );
        assert_eq!(
            refused(&app, "nowhere", None).await,
            "The branch nowhere no longer exists."
        );
        assert!(refused(&app, "--detach", None)
            .await
            .contains("no longer exists"));
        assert_eq!(run(&repo, &["branch", "--show-current"]), "shared");

        // A branch without the chosen folder.
        run(&repo, &["switch", "-q", "--orphan", "bare"]);
        std::fs::write(repo.join("b.txt"), "b\n").unwrap();
        run(&repo, &["add", "b.txt"]);
        run(&repo, &["commit", "-q", "-m", "bare"]);
        run(&repo, &["switch", "-q", "main"]);
        assert_eq!(refused(&app, "bare", None).await, "bare has no folder app.");
        assert_eq!(switched(&repo, "bare", None).await, Switched::Done);
    }

    #[tokio::test]
    async fn a_new_branch_begins_where_the_folder_is() {
        if !git_available() {
            return;
        }
        let (_dir, repo) = cloned();
        let folder = repo.to_string_lossy().into_owned();
        std::fs::write(repo.join("mine.txt"), "mine\n").unwrap();
        begin(&Place::Here, &folder, "night-colors").await.unwrap();
        assert_eq!(
            branches(&repo).await.current.as_deref(),
            Some("night-colors")
        );
        assert!(
            repo.join("mine.txt").exists(),
            "what is not committed stays"
        );
        for wrong in ["feature", "night-colors", "-c", "a..b", "two words", ""] {
            let refused = begin(&Place::Here, &folder, wrong).await;
            assert!(refused.is_err(), "{wrong:?}");
        }
    }

    #[tokio::test]
    async fn uncommitted_changes_out_of_the_way_stay_in_the_folder() {
        if !git_available() {
            return;
        }
        let (_dir, repo) = cloned();
        std::fs::write(repo.join("app/b.txt"), "changed\n").unwrap();
        std::fs::write(repo.join("app/staged.txt"), "staged\n").unwrap();
        run(&repo, &["add", "app/staged.txt"]);
        std::fs::write(repo.join("new.txt"), "new\n").unwrap();
        let status = run(&repo, &["status", "--porcelain"]);
        assert_eq!(status.lines().count(), 3);
        assert_eq!(switched(&repo, "feature", None).await, Switched::Done);
        assert_eq!(run(&repo, &["branch", "--show-current"]), "feature");
        assert_eq!(run(&repo, &["status", "--porcelain"]), status);
        assert_eq!(
            std::fs::read_to_string(repo.join("app/b.txt")).unwrap(),
            "changed\n"
        );
        assert_eq!(run(&repo, &["stash", "list"]), "");
        assert_eq!(switched(&repo, "main", None).await, Switched::Done);
        assert_eq!(run(&repo, &["status", "--porcelain"]), status);

        // An untracked file where the other branch has one of its own.
        std::fs::write(repo.join("app/feature.txt"), "mine\n").unwrap();
        assert_eq!(
            switched(&repo, "feature", None).await,
            Switched::Changes {
                files: 4,
                additions: 2,
                deletions: 1
            }
        );
        // Nothing of the branch is left where it was not put.
        assert_eq!(run(&repo, &["branch", "--show-current"]), "main");
        assert!(!repo.join("app/early").exists());
        assert_eq!(
            switched(&repo, "feature", Some(Handling::Stash)).await,
            Switched::Done
        );
        assert_eq!(
            std::fs::read_to_string(repo.join("app/feature.txt")).unwrap(),
            "feature\n"
        );
        assert_eq!(run(&repo, &["status", "--porcelain"]), "");
    }

    #[tokio::test]
    async fn uncommitted_changes_in_the_way_wait_for_what_becomes_of_them() {
        if !git_available() {
            return;
        }
        for handling in [Handling::Stash, Handling::Commit, Handling::Discard] {
            let (_dir, repo) = cloned();
            std::fs::write(repo.join("app/a.txt"), "two\nthree\n").unwrap();
            std::fs::write(repo.join("app/new.txt"), "new\n").unwrap();
            assert_eq!(
                switched(&repo, "feature", None).await,
                Switched::Changes {
                    files: 2,
                    additions: 2,
                    deletions: 1
                }
            );
            assert_eq!(run(&repo, &["branch", "--show-current"]), "main");
            assert_eq!(
                switched(&repo, "feature", Some(handling)).await,
                Switched::Done
            );
            assert_eq!(run(&repo, &["branch", "--show-current"]), "feature");
            assert_eq!(run(&repo, &["status", "--porcelain"]), "");
            assert!(!repo.join("app/new.txt").exists());
            let stashes = run(&repo, &["stash", "list"]);
            let last = run(&repo, &["log", "-1", "--format=%s", "main"]);
            match handling {
                Handling::Stash => {
                    assert!(stashes.contains("On main: Agent Studio: before feature"));
                    assert_eq!(last, "first");
                    run(&repo, &["switch", "-q", "main"]);
                    run(&repo, &["stash", "pop", "-q"]);
                    assert!(repo.join("app/new.txt").exists());
                }
                Handling::Commit => {
                    assert_eq!((stashes.as_str(), last.as_str()), ("", "WIP"));
                    assert_eq!(run(&repo, &["show", "main:app/new.txt"]), "new");
                }
                Handling::Discard => {
                    assert_eq!((stashes.as_str(), last.as_str()), ("", "first"));
                }
            }
        }
    }

    #[tokio::test]
    async fn a_switch_that_fails_leaves_the_folder_as_it_was() {
        if !git_available() {
            return;
        }
        for handling in [None, Some(Handling::Stash), Some(Handling::Commit)] {
            let (_dir, repo) = cloned();
            let aside = handling.is_some();
            let changed = if aside { "app/a.txt" } else { "app/b.txt" };
            std::fs::write(repo.join(changed), "changed\n").unwrap();
            std::fs::write(repo.join("app/new.txt"), "new\n").unwrap();
            let status = run(&repo, &["status", "--porcelain"]);
            // Writing one of the other branch's files fails, after the ones before it.
            std::fs::write(
                repo.join(".git/info/attributes"),
                "app/feature.txt filter=broken\n",
            )
            .unwrap();
            run(&repo, &["config", "filter.broken.smudge", "false"]);
            run(&repo, &["config", "filter.broken.required", "true"]);
            let error = refused(&repo, "feature", handling).await;
            assert!(error.starts_with("Git:"), "{error}");
            assert_eq!(run(&repo, &["branch", "--show-current"]), "main");
            assert_eq!(run(&repo, &["status", "--porcelain"]), status);
            assert!(!repo.join("app/early/first.txt").exists());
            for (file, held) in [(changed, "changed\n"), ("app/new.txt", "new\n")] {
                assert_eq!(std::fs::read_to_string(repo.join(file)).unwrap(), held);
            }
            assert_eq!(run(&repo, &["log", "-1", "--format=%s", "main"]), "first");
            assert_eq!(run(&repo, &["stash", "list"]), "");
        }

        // An unfinished merge is the user's to end, whatever becomes of the changes.
        let (_dir, repo) = cloned();
        std::fs::write(repo.join("app/feature.txt"), "other\n").unwrap();
        run(&repo, &["add", "-A"]);
        run(&repo, &["commit", "-q", "-m", "other"]);
        let merge = std::process::Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(["merge", "-q", "feature"])
            .output()
            .unwrap();
        assert!(!merge.status.success());
        assert!(refused(&repo, "feature", Some(Handling::Commit))
            .await
            .contains("middle of a merge"));
    }

    #[tokio::test]
    async fn a_hook_that_fails_after_the_switch_does_not_undo_it() {
        if !git_available() {
            return;
        }
        let (_dir, repo) = cloned();
        super::super::tests::failing_hook(&repo, "post-checkout");
        std::fs::write(repo.join("app/new.txt"), "new\n").unwrap();
        assert_eq!(
            switched(&repo, "feature", Some(Handling::Stash)).await,
            Switched::Done
        );
        assert_eq!(run(&repo, &["branch", "--show-current"]), "feature");
        assert!(!repo.join("app/new.txt").exists());
    }

    #[tokio::test]
    async fn a_branch_another_worktree_has_is_worked_on_there() {
        if !git_available() {
            return;
        }
        let (dir, repo) = cloned();
        run(&repo, &["worktree", "add", "-q", "-b", "held", "../held"]);
        let Switched::Elsewhere { path } = switched(&repo.join("app"), "held", None).await else {
            panic!("expected the other worktree")
        };
        assert!(Path::new(&path).ends_with("held/app"), "{path}");
        assert_eq!(run(&repo, &["branch", "--show-current"]), "main");
        // One whose folder was deleted holds the branch no more.
        std::fs::remove_dir_all(dir.path().join("held")).unwrap();
        assert_eq!(switched(&repo, "held", None).await, Switched::Done);
        assert_eq!(run(&repo, &["branch", "--show-current"]), "held");
    }
}
