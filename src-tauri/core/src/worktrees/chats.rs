//! The git worktree a chat starts in when its reader asks for one (docs/WORKTREES.md): a checkout
//! of the folder's repository of its own, on a branch of its own, so what the chat changes stays
//! apart from the folder and from other chats. It lives in this app's data, or in the folder its
//! user chose for worktrees, never in the repository, and stays until its chat is deleted or its
//! reader removes it. This computer records the worktrees it made, so a window names one by its
//! id, never by a path.
use super::{branches, exists, git, remove_folder, text, Place};
use crate::folders::ChatLocation;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

const VERSION: u32 = 1;
const FOLDER: &str = "chat-worktrees";
/// How long a removal waits, between its attempts, for what still uses the folder: a chat's CLI
/// and the programs it left running take a moment to end.
const WAITS: [u64; 5] = [0, 1, 2, 4, 8];

/// What a window, or another device through the relay, asks about a folder's repository.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(
    tag = "op",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Request {
    /// The branches a new chat in a folder can start from.
    Branches { path: String },
    /// Puts the folder on another branch.
    Switch {
        path: String,
        branch: String,
        #[serde(default)]
        changes: Option<branches::Handling>,
    },
    /// Makes a branch from where the folder is, and puts the folder on it.
    Branch { path: String, name: String },
    /// Makes the worktree `id` of a folder from a branch or, for a folder on none, from its
    /// commit.
    Create {
        id: String,
        path: String,
        #[serde(default)]
        branch: Option<String>,
        /// What its folder and branch are called after.
        name: String,
    },
    /// What removing a worktree would lose.
    Inspect { id: String },
    /// Removes a worktree: one with work that is not committed only with `discard`, and for good
    /// with `forget`, as when its chat is deleted. Otherwise the chat's next reply makes it again.
    Remove {
        id: String,
        discard: bool,
        forget: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    version: u32,
    environment_id: String,
    /// The WSL distribution the folder is in; none on this computer's own system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    distribution: Option<String>,
    /// The folder the chat was started in, and its place in its repository, such as `app/`.
    folder: String,
    prefix: String,
    /// The repository's own git folder, which outlives the checkout the chat was started in.
    repository: String,
    /// The branch it was made from, unless the folder was on none, and the commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    base: Option<String>,
    start: String,
    root: String,
    /// The branch made with it.
    branch: String,
    /// Removed while its chat stays: the chat's next reply makes it again, on the branch it was
    /// on by then.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    removed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    on: Option<String>,
    /// Its chat is gone, but something still used its folder: the next start of the app removes
    /// it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    ending: bool,
}

impl Record {
    fn place(&self) -> Place {
        self.distribution.clone().map_or(Place::Here, Place::Wsl)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Created {
    /// Where the chat works: the worktree's own copy of the chosen folder.
    pub path: String,
    pub branch: String,
    /// The branch it was made from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
}

/// What a worktree holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Held {
    /// Files changed since its last commit, which go with it.
    pub files: usize,
    /// Commits on no branch, which go with it too.
    pub commits: u64,
    /// Whether its branch stays, for the commits only it has.
    pub kept: bool,
}

fn record_file(records: &Path, id: &str) -> Result<PathBuf, String> {
    let id = uuid::Uuid::parse_str(id).map_err(|_| "Invalid worktree id")?;
    Ok(records.join(format!("{id}.json")))
}

fn read(file: &Path) -> Result<Option<Record>, String> {
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("Cannot read this worktree's record.".into()),
    };
    let record: Record = serde_json::from_slice(&bytes)
        .map_err(|_| "This worktree's record is invalid; it was kept.")?;
    if record.version != VERSION {
        return Err("This worktree was made by another release.".into());
    }
    Ok(Some(record))
}

fn save(file: &Path, record: &Record) -> Result<(), String> {
    let write = || -> std::io::Result<()> {
        let folder = file.parent().unwrap_or(Path::new("."));
        let mut temporary = tempfile::NamedTempFile::new_in(folder)?;
        std::io::Write::write_all(&mut temporary, &serde_json::to_vec_pretty(record)?)?;
        temporary.as_file().sync_all()?;
        temporary.persist(file)?;
        Ok(())
    };
    write().map_err(|_| "Cannot save this worktree's record.".into())
}

/// Every worktree recorded, with its file.
fn all(records: &Path) -> Vec<(PathBuf, Record)> {
    let Ok(entries) = std::fs::read_dir(records) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|e| e.to_str()) == Some("json"))
        .filter_map(|path| read(&path).ok().flatten().map(|record| (path, record)))
        .collect()
}

/// The worktree a chat works in, by the folder its messages run in.
fn find(records: &Path, environment_id: &str, path: &str) -> Option<(PathBuf, Record)> {
    all(records).into_iter().find(|(_, record)| {
        record.environment_id == environment_id && record.place().inside(path, &record.root)
    })
}

fn records(app: &crate::App) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Cannot locate the app data directory")?
        .join(FOLDER))
}

/// Answers a window's request about a folder of one of this computer's environments.
pub async fn manage(
    app: crate::App,
    environment_id: String,
    request: Request,
) -> Result<serde_json::Value, String> {
    let distribution = crate::folders::environment_distribution(&app, &environment_id)?;
    let linux = distribution.is_some() || !cfg!(windows);
    let place = distribution.map_or(Place::Here, Place::Wsl);
    let folder = |path: &str| {
        if path.is_empty() {
            return Err(branches::NOT_A_REPOSITORY.to_string());
        }
        crate::folders::validate_path(path, linux)
    };
    let records = records(&app)?;
    let answer = match request {
        Request::Branches { path } => {
            folder(&path)?;
            serde_json::to_value(branches::list(&place, &path).await?)
        }
        Request::Switch {
            path,
            branch,
            changes,
        } => {
            folder(&path)?;
            let switched = branches::switch(&place, &path, &branch, changes).await?;
            let mut answer = serde_json::to_value(&switched);
            // A chat on a branch another chat's worktree has shares that worktree.
            if let (branches::Switched::Elsewhere { path }, Ok(answer)) = (&switched, &mut answer) {
                if let Some(id) = find(&records, &environment_id, path)
                    .and_then(|(file, _)| file.file_stem()?.to_str().map(String::from))
                {
                    answer["id"] = id.into();
                }
            }
            answer
        }
        Request::Branch { path, name } => {
            folder(&path)?;
            branches::begin(&place, &path, &name).await?;
            serde_json::to_value(())
        }
        Request::Create {
            id,
            path,
            branch,
            name,
        } => {
            folder(&path)?;
            let base = super::new_base(&app, &place).await?;
            let made = create(
                &records,
                &base,
                place,
                New {
                    environment_id,
                    folder: path,
                    id,
                    branch,
                    name,
                },
            )
            .await?;
            serde_json::to_value(made)
        }
        Request::Inspect { id } => {
            let held = match read(&record_file(&records, &id)?)? {
                Some(record) if record.environment_id == environment_id => inspect(&record).await?,
                _ => Held::default(),
            };
            serde_json::to_value(held)
        }
        Request::Remove {
            id,
            discard,
            forget,
        } => {
            let base = super::base(&app, &place).await?;
            remove(&records, &base, &environment_id, &id, discard, forget).await?;
            Ok(serde_json::Value::Null)
        }
    };
    answer.map_err(|_| "Cannot answer this request.".into())
}

/// A worktree to make.
struct New {
    environment_id: String,
    folder: String,
    id: String,
    branch: Option<String>,
    name: String,
}

async fn create(records: &Path, base: &str, place: Place, new: New) -> Result<Created, String> {
    let file = record_file(records, &new.id)?;
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    if new.name.is_empty() || !new.name.chars().all(plain) || new.name.starts_with('-') {
        return Err("Invalid worktree name".into());
    }
    std::fs::create_dir_all(records).map_err(|_| "Cannot prepare the worktrees folder.")?;
    if file.exists() {
        return Err("This chat already has its worktree.".into());
    }
    let repository = branches::read(&place, &new.folder)
        .await?
        .ok_or(branches::NOT_A_REPOSITORY)?;
    let (start, base_name) = start(&place, &repository, new.branch.as_deref()).await?;
    let named = base_name.clone().unwrap_or_else(|| start[..7].to_string());
    repository.check_folder(&place, &start, &named).await?;
    let git_folder = text(
        &place,
        &repository.top,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        &[],
    )
    .await?;
    let called = format!(
        "{}-{}",
        new.name.trim_end_matches('-'),
        &new.id.replace('-', "").to_lowercase()[..6]
    );
    let record = Record {
        version: VERSION,
        environment_id: new.environment_id,
        distribution: match &place {
            Place::Here => None,
            Place::Wsl(distribution) => Some(distribution.clone()),
        },
        root: place.join(base, &format!("{}/{called}", repository_name(&git_folder))),
        branch: format!("agent-studio/{called}"),
        folder: new.folder,
        prefix: repository.prefix,
        repository: git_folder,
        base: base_name,
        start,
        removed: false,
        on: None,
        ending: false,
    };
    // A folder or branch of that name is someone else's: nothing of it is touched.
    if exists(&place, &record.root).await
        || is_branch(&place, &record.repository, &record.branch).await
    {
        return Err(format!("{} or its branch already exists.", record.root));
    }
    // Recorded before it is made, so a removal finds whatever a failure leaves.
    save(&file, &record)?;
    if let Err(error) = add(&place, &record).await {
        // A chat that could not start leaves nothing behind.
        if dismantle(&place, base, &record).await.is_ok() {
            let _ = std::fs::remove_file(&file);
        } else {
            let _ = save(
                &file,
                &Record {
                    ending: true,
                    ..record
                },
            );
        }
        return Err(error);
    }
    Ok(Created {
        path: place.join(&record.root, &record.prefix),
        branch: record.branch,
        base: record.base,
    })
}

/// The commit a chat's worktree starts at, and the branch it comes from. A branch the remote has
/// further along, as last fetched, starts there, so a worktree never starts behind what is known.
async fn start(
    place: &Place,
    repository: &branches::Repository,
    branch: Option<&str>,
) -> Result<(String, Option<String>), String> {
    let name = branch.or(repository.current.as_deref());
    let reference = match name {
        None => "HEAD".to_string(),
        Some(name) => {
            let known = repository.find(name)?;
            let own = known.reference();
            match &known.remote {
                Some(remote)
                    if known.local
                        && git(
                            place,
                            &repository.top,
                            &["merge-base", "--is-ancestor", &own, remote],
                            &[],
                            None,
                        )
                        .await
                        .is_ok() =>
                {
                    remote.clone()
                }
                _ => own,
            }
        }
    };
    let commit = text(
        place,
        &repository.top,
        &["rev-parse", "--verify", &format!("{reference}^{{commit}}")],
        &[],
    )
    .await?;
    Ok((commit, name.map(String::from)))
}

/// What a repository's worktrees are filed under: the name of the folder it is in.
fn repository_name(git_folder: &str) -> String {
    let path = git_folder.replace('\\', "/");
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix("/.git").unwrap_or(path);
    let name = path.rsplit('/').next().unwrap_or_default();
    let name: String = name
        .strip_suffix(".git")
        .unwrap_or(name)
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "-_.".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();
    let name = name.trim_matches(['-', '.']);
    if name.is_empty() { "repository" } else { name }.to_string()
}

async fn is_branch(place: &Place, repository: &str, branch: &str) -> bool {
    git(
        place,
        repository,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ],
        &[],
        None,
    )
    .await
    .is_ok()
}

/// Makes the worktree's folder: on its branch, new at the commit it starts from unless it was
/// made before, with the files its repository's `.worktreeinclude` names.
async fn add(place: &Place, record: &Record) -> Result<(), String> {
    let mut branch = &record.branch;
    if let Some(on) = &record.on {
        if is_branch(place, &record.repository, on).await {
            branch = on;
        }
    }
    let mut args = Vec::new();
    if cfg!(windows) && *place == Place::Here {
        // Worktrees in app data sit deeper than the repository the user chose.
        args.extend(["-c", "core.longpaths=true"]);
    }
    args.extend(["worktree", "add", "--quiet"]);
    let existing = is_branch(place, &record.repository, branch).await;
    let reference = format!("refs/heads/{branch}");
    let from = if existing { &reference } else { &record.start };
    super::room::check(place, &record.repository, from, 1, &record.root).await?;
    if existing {
        args.extend([record.root.as_str(), branch]);
    } else {
        args.extend(["-b", branch, &record.root, &record.start]);
    }
    if let Err(error) = git(place, &record.repository, &args, &[], None).await {
        // Git removes what it could not finish, so one on its branch only met a hook that failed.
        if branches::on(place, &record.root).await.as_ref() != Some(branch) {
            return Err(error);
        }
    }
    let top = text(
        place,
        &record.folder,
        &["rev-parse", "--show-toplevel"],
        &[],
    )
    .await;
    match top {
        Ok(top) => super::include(place, &top, vec![record.root.clone()]).await,
        // The checkout it was made from is gone, and the files it would bring with it.
        Err(_) => Ok(()),
    }
}

/// Counts the commits of `reference` that no branch but `branch`, tag or remote has.
async fn unique(place: &Place, dir: &str, reference: &str, branch: &str) -> Result<u64, String> {
    text(
        place,
        dir,
        &[
            "rev-list",
            "--count",
            reference,
            "--not",
            &format!("--exclude={branch}"),
            "--branches",
            "--tags",
            "--remotes",
        ],
        &[],
    )
    .await?
    .parse()
    .map_err(|_| "Git answered with unreadable text.".into())
}

async fn inspect(record: &Record) -> Result<Held, String> {
    let place = record.place();
    let kept = unique(
        &place,
        &record.repository,
        &format!("refs/heads/{}", record.branch),
        &record.branch,
    )
    .await
    .is_ok_and(|commits| commits > 0);
    if record.removed || !exists(&place, &record.root).await {
        return Ok(Held {
            kept,
            ..Held::default()
        });
    }
    let commits = match branches::on(&place, &record.root).await {
        Some(_) => 0,
        None => unique(&place, &record.root, "HEAD", "").await?,
    };
    Ok(Held {
        files: branches::changed(&place, &record.root).await?.len(),
        commits,
        kept,
    })
}

async fn remove(
    records: &Path,
    base: &str,
    environment_id: &str,
    id: &str,
    discard: bool,
    forget: bool,
) -> Result<(), String> {
    let file = record_file(records, id)?;
    let Some(mut record) = read(&file)? else {
        return Ok(());
    };
    if record.environment_id != environment_id {
        return Err("This worktree is in another place.".into());
    }
    if !discard {
        let held = inspect(&record).await?;
        if held.files > 0 || held.commits > 0 {
            return Err("It holds work that is not committed.".into());
        }
    }
    let place = record.place();
    if !record.removed {
        record.on = branches::on(&place, &record.root)
            .await
            .filter(|branch| *branch != record.branch);
    }
    let gone = dismantle(&place, base, &record).await;
    match &gone {
        Ok(()) if forget => match std::fs::remove_file(&file) {
            // The device that deleted its chat and this computer both remove it.
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err("Cannot forget this worktree.".into())
            }
            _ => {}
        },
        Ok(()) => {
            record.removed = true;
            save(&file, &record)?;
        }
        Err(_) if forget => {
            record.ending = true;
            save(&file, &record)?;
        }
        Err(_) => {}
    }
    gone
}

/// Removes the folder at `root`, following no link out of it: git's own removal leaves a folder
/// that holds a junction, as a chat may make one to share installed packages. Whole or not at
/// all: one a program still uses cannot be moved aside on Windows, and stays as it is.
async fn take_away(place: &Place, base: &str, root: &str) -> bool {
    if *place != Place::Here {
        return !exists(place, root).await || remove_folder(place, base, root).await;
    }
    let aside = format!("{root}.removing");
    if Path::new(&aside).exists() && !remove_folder(place, base, &aside).await {
        return false;
    }
    !Path::new(root).exists()
        || (std::fs::rename(root, &aside).is_ok() && remove_folder(place, base, &aside).await)
}

/// Removes a worktree's folder and, when no commit would go with it, its branch.
async fn dismantle(place: &Place, base: &str, record: &Record) -> Result<(), String> {
    let mut gone = false;
    for wait in WAITS {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        gone = take_away(place, base, &record.root).await;
        if gone {
            break;
        }
    }
    if !gone {
        return Err(format!("Something still uses {}.", record.root));
    }
    forget(place, record).await;
    let reference = format!("refs/heads/{}", record.branch);
    if unique(place, &record.repository, &reference, &record.branch).await == Ok(0) {
        let _ = git(
            place,
            &record.repository,
            &["branch", "--quiet", "-D", &record.branch],
            &[],
            None,
        )
        .await;
    }
    Ok(())
}

/// Removes git's own record of a worktree whose folder is gone.
async fn forget(place: &Place, record: &Record) {
    let _ = git(
        place,
        &record.repository,
        &["worktree", "remove", "--force", "--force", &record.root],
        &[],
        None,
    )
    .await;
}

/// Makes a chat's worktree again, before a reply works in it, when it was removed and its chat
/// stayed.
pub async fn restore(data: &Path, location: &ChatLocation) -> Result<(), String> {
    let Some((file, mut record)) =
        find(&data.join(FOLDER), &location.environment_id, &location.path)
    else {
        return Ok(());
    };
    let place = record.place();
    if !record.removed && (place != Place::Here || Path::new(&record.root).exists()) {
        return Ok(());
    }
    // A folder deleted by hand leaves git's record of it.
    forget(&place, &record).await;
    add(&place, &record)
        .await
        .map_err(|error| format!("This chat's worktree could not be made again. {error}"))?;
    record.removed = false;
    record.on = None;
    save(&file, &record)
}

/// Removes the worktrees of deleted chats that something still used when they were to go.
pub async fn finish(app: crate::App) {
    let Ok(records) = records(&app) else {
        return;
    };
    for (file, record) in all(&records) {
        if !record.ending {
            continue;
        }
        let place = record.place();
        if let Ok(base) = super::base(&app, &place).await {
            if dismantle(&place, &base, &record).await.is_ok() {
                let _ = std::fs::remove_file(&file);
            }
        }
    }
}

/// How long a worktree no chat works in may be one whose chat is only about to be saved.
const NEW: Duration = Duration::from_secs(3600);

/// Whether a worktree is one of a chat that is gone or never came to be, as when its window closed
/// while it was made: none of the chats, in the folders `open`, works in it.
fn left_behind(record: &Record, age: Duration, open: &[ChatLocation]) -> bool {
    let place = record.place();
    age >= NEW
        && !record.ending
        && !open.iter().any(|chat| {
            chat.environment_id == record.environment_id && place.inside(&chat.path, &record.root)
        })
}

/// Removes the worktrees left behind, as the app starts; one that holds work nobody was asked
/// about stays.
pub async fn prune(app: crate::App, open: Vec<ChatLocation>) {
    let Ok(records) = records(&app) else {
        return;
    };
    for (file, record) in all(&records) {
        let age = std::fs::metadata(&file)
            .and_then(|data| data.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .unwrap_or_default();
        let Some(id) = file.file_stem().and_then(|name| name.to_str()) else {
            continue;
        };
        if !left_behind(&record, age, &open) {
            continue;
        }
        if let Ok(base) = super::base(&app, &record.place()).await {
            let _ = remove(&records, &base, &record.environment_id, id, false, true).await;
        }
    }
}

/// The folder the worktree at `location` was made from: a chat that moved to it worked there before,
/// and its session, its edits and what it asks for by path are known by that.
pub fn made_from(data: &Path, location: &ChatLocation) -> Option<ChatLocation> {
    let (_, record) = find(&data.join(FOLDER), &location.environment_id, &location.path)?;
    let mut folder = location.clone();
    folder.path = record.folder;
    Some(folder)
}

/// What a reply learns when its chat works in a worktree, read from this computer's own record of
/// it, never from the window.
pub(super) fn note(data: &Path, location: &ChatLocation) -> Option<String> {
    let (_, record) = find(&data.join(FOLDER), &location.environment_id, &location.path)?;
    let from = match &record.base {
        Some(base) => base.clone(),
        None => record.start[..7].to_string(),
    };
    Some(format!(
        "This conversation has a git worktree of its own, {}, on branch {}, which started from {from}. Work in it: leave {}, the checkout it was made from, as it is unless the user asks otherwise.",
        record.root, record.branch, record.folder
    ))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{failing_hook, git_available, location, repository, run};
    use super::*;

    struct Test {
        _dir: tempfile::TempDir,
        repo: PathBuf,
        data: PathBuf,
        base: String,
    }

    impl Test {
        /// A repository with committed, staged, unstaged, untracked and ignored files, on `main`.
        fn new() -> Option<Self> {
            if !git_available() {
                return None;
            }
            let (dir, repo) = repository();
            run(&repo, &["branch", "-M", "main"]);
            let data = dir.path().join("data");
            let base = data.join("worktrees").to_string_lossy().into_owned();
            Some(Self {
                _dir: dir,
                repo,
                data,
                base,
            })
        }
        fn records(&self) -> PathBuf {
            self.data.join(FOLDER)
        }
        async fn create(
            &self,
            id: &str,
            folder: &Path,
            branch: Option<&str>,
        ) -> Result<Created, String> {
            create(
                &self.records(),
                &self.base,
                Place::Here,
                New {
                    environment_id: "e".into(),
                    folder: folder.to_string_lossy().into_owned(),
                    id: id.into(),
                    branch: branch.map(String::from),
                    name: "fix-login".into(),
                },
            )
            .await
        }
        async fn remove(&self, id: &str, discard: bool, forget: bool) -> Result<(), String> {
            remove(&self.records(), &self.base, "e", id, discard, forget).await
        }
        async fn held(&self, id: &str) -> Held {
            inspect(&self.record(id).unwrap()).await.unwrap()
        }
        fn record(&self, id: &str) -> Option<Record> {
            read(&record_file(&self.records(), id).unwrap()).unwrap()
        }
        fn branches(&self) -> String {
            run(&self.repo, &["branch", "--list", "agent-studio/*"])
        }
    }

    fn id() -> String {
        uuid::Uuid::new_v4().to_string()
    }

    #[tokio::test]
    async fn a_chat_works_in_a_checkout_of_its_own_until_it_is_deleted() {
        let Some(test) = Test::new() else { return };
        let status = run(&test.repo, &["status", "--porcelain"]);
        let id = id();
        let made = test
            .create(&id, &test.repo.join("app"), None)
            .await
            .unwrap();
        let short = &id.replace('-', "")[..6];
        assert_eq!(made.branch, format!("agent-studio/fix-login-{short}"));
        assert_eq!(made.base.as_deref(), Some("main"));
        // The chosen folder inside the repository is the same folder of the worktree, which is
        // filed under the repository's name.
        let folder = Path::new(&made.path);
        let top = folder.parent().unwrap();
        assert!(
            folder.ends_with(format!("worktrees/project/fix-login-{short}/app")),
            "{}",
            made.path
        );
        // It starts from what is committed, with the files .worktreeinclude names.
        assert_eq!(
            std::fs::read_to_string(folder.join("main.txt")).unwrap(),
            "one\n"
        );
        assert!(!folder.join("new.txt").exists());
        assert_eq!(
            std::fs::read_to_string(top.join(".env")).unwrap(),
            "SECRET=kept-local\n"
        );
        assert_eq!(run(top, &["branch", "--show-current"]), made.branch);
        // The folder it was made from stays as it was.
        assert_eq!(run(&test.repo, &["status", "--porcelain"]), status);
        assert_eq!(run(&test.repo, &["branch", "--show-current"]), "main");

        // Its replies read about it, and the folder's own chats do not.
        let told = super::super::note(&test.data, &location(&made.path)).unwrap();
        for part in [made.branch.as_str(), "started from main", "fix-login-"] {
            assert!(told.contains(part), "{told}");
        }
        assert!(super::super::note(&test.data, &location(&test.repo.to_string_lossy())).is_none());

        // A worktree of one id is made once.
        assert!(test
            .create(&id, &test.repo, None)
            .await
            .unwrap_err()
            .contains("already has"));

        // Work that is not committed is only removed on purpose.
        assert_eq!(test.held(&id).await, Held::default());
        std::fs::write(folder.join("main.txt"), "one\ntwo\n").unwrap();
        std::fs::write(folder.join("more.txt"), "more\n").unwrap();
        assert_eq!(test.held(&id).await.files, 2);
        assert!(test
            .remove(&id, false, true)
            .await
            .unwrap_err()
            .contains("not committed"));
        assert!(folder.exists());
        assert!(
            remove(&test.records(), &test.base, "other", &id, true, true)
                .await
                .is_err()
        );

        test.remove(&id, true, true).await.unwrap();
        assert!(!top.exists());
        assert!(test.record(&id).is_none());
        // Nothing was committed on its branch, which goes too.
        assert_eq!(test.branches(), "");
        assert!(!run(&test.repo, &["worktree", "list"]).contains("fix-login"));
        assert_eq!(run(&test.repo, &["status", "--porcelain"]), status);
        // Removing it again is nothing to do.
        test.remove(&id, true, true).await.unwrap();
    }

    #[tokio::test]
    async fn a_worktree_that_cannot_fit_is_never_begun() {
        let Some(test) = Test::new() else { return };
        let status = run(&test.repo, &["status", "--porcelain"]);
        let id = id();
        super::super::room::FREE.with(|free| free.set(Some(1)));
        let error = test.create(&id, &test.repo, None).await.unwrap_err();
        super::super::room::FREE.with(|free| free.set(None));
        assert!(error.starts_with("This worktree needs "), "{error}");
        // Nothing of it was made: no record, folder or branch, and the folder is as it was.
        assert!(test.record(&id).is_none());
        assert!(!Path::new(&test.base).join("project").exists());
        assert_eq!(test.branches(), "");
        assert_eq!(run(&test.repo, &["status", "--porcelain"]), status);
    }

    #[tokio::test]
    async fn worktrees_in_a_folder_the_user_chose_are_removed_from_there() {
        let Some(test) = Test::new() else { return };
        let chosen = test.data.parent().unwrap().join("chosen");
        std::fs::create_dir_all(&chosen).unwrap();
        let base = super::super::made_in(&chosen.to_string_lossy());
        assert!(base.ends_with(super::super::MADE), "{base}");
        let id = id();
        let made = create(
            &test.records(),
            &base,
            Place::Here,
            New {
                environment_id: "e".into(),
                folder: test.repo.to_string_lossy().into_owned(),
                id: id.clone(),
                branch: None,
                name: "elsewhere".into(),
            },
        )
        .await
        .unwrap();
        assert!(Place::Here.inside(&made.path, &base), "{}", made.path);
        // Removed later, from this app's own folder for worktrees, it still goes.
        test.remove(&id, true, true).await.unwrap();
        assert!(!Path::new(&made.path).exists());
        assert_eq!(test.branches(), "");
    }

    #[tokio::test]
    async fn commits_outlive_the_worktree_they_were_made_in() {
        let Some(test) = Test::new() else { return };
        let id = id();
        let made = test.create(&id, &test.repo, None).await.unwrap();
        let top = Path::new(&made.path);
        std::fs::write(top.join("done.txt"), "done\n").unwrap();
        run(top, &["add", "-A"]);
        run(top, &["commit", "-q", "-m", "done"]);
        assert_eq!(
            test.held(&id).await,
            Held {
                kept: true,
                ..Held::default()
            }
        );
        test.remove(&id, false, true).await.unwrap();
        assert!(!top.exists());
        assert_eq!(
            run(&test.repo, &["log", "-1", "--format=%s", &made.branch]),
            "done"
        );

        // Commits on another branch keep nothing of the worktree's own.
        let second = super::tests::id();
        let made = test.create(&second, &test.repo, None).await.unwrap();
        let top = Path::new(&made.path);
        run(top, &["switch", "-q", "-c", "topic"]);
        std::fs::write(top.join("topic.txt"), "topic\n").unwrap();
        run(top, &["add", "-A"]);
        run(top, &["commit", "-q", "-m", "topic"]);
        assert_eq!(test.held(&second).await, Held::default());
        // Commits on no branch would be lost.
        run(top, &["switch", "-q", "--detach"]);
        std::fs::write(top.join("loose.txt"), "loose\n").unwrap();
        run(top, &["add", "-A"]);
        run(top, &["commit", "-q", "-m", "loose"]);
        assert_eq!(test.held(&second).await.commits, 1);
        assert!(test.remove(&second, false, true).await.is_err());
        test.remove(&second, true, true).await.unwrap();
        assert!(!test.branches().contains(&made.branch));
        assert_eq!(
            run(&test.repo, &["log", "-1", "--format=%s", "topic"]),
            "topic"
        );
    }

    #[tokio::test]
    async fn a_worktree_starts_at_the_branch_chosen_as_far_along_as_it_is_known() {
        let Some(test) = Test::new() else { return };
        run(&test.repo, &["stash", "-q", "-u"]);
        let dir = test.repo.parent().unwrap();
        run(dir, &["clone", "-q", "project", "clone"]);
        let clone = dir.join("clone");
        let commit = |repo: &Path, name: &str| {
            std::fs::write(repo.join(name), name).unwrap();
            run(repo, &["add", "-A"]);
            run(repo, &["commit", "-q", "-m", name]);
            run(repo, &["rev-parse", "HEAD"])
        };
        let head = |path: &str| run(Path::new(path), &["rev-parse", "HEAD"]);

        // The remote is further along than the folder's branch.
        let ahead = commit(&test.repo, "ahead");
        run(&test.repo, &["branch", "shared"]);
        run(&clone, &["fetch", "-q"]);
        let made = test.create(&id(), &clone, None).await.unwrap();
        assert_eq!(head(&made.path), ahead);
        // The folder's branch has commits of its own.
        let own = commit(&clone, "own");
        let made = test.create(&id(), &clone, Some("main")).await.unwrap();
        assert_eq!(head(&made.path), own);
        // Only the remote has the branch.
        let made = test.create(&id(), &clone, Some("shared")).await.unwrap();
        assert_eq!(head(&made.path), ahead);
        assert_eq!(made.base.as_deref(), Some("shared"));
        // The new branch follows no remote.
        let upstream = std::process::Command::new("git")
            .arg("-C")
            .arg(&made.path)
            .args(["rev-parse", "--abbrev-ref", "@{upstream}"])
            .output()
            .unwrap();
        assert!(!upstream.status.success());
        // A folder on no branch starts at its commit.
        run(&clone, &["switch", "-q", "--detach"]);
        let made = test.create(&id(), &clone, None).await.unwrap();
        assert_eq!((head(&made.path), made.base), (own, None));

        // One made from a worktree of the user's own is filed with the rest, and outlives it.
        run(&clone, &["worktree", "add", "-q", "../linked", "main"]);
        let third = id();
        let made = test
            .create(&third, &dir.join("linked"), None)
            .await
            .unwrap();
        assert!(made.path.contains("clone"), "{}", made.path);
        run(&clone, &["worktree", "remove", "--force", "../linked"]);
        test.remove(&third, false, true).await.unwrap();
        assert!(!Path::new(&made.path).exists());
    }

    #[tokio::test]
    async fn a_removed_worktree_is_made_again_for_its_chats_next_reply() {
        let Some(test) = Test::new() else { return };
        let id = id();
        let made = test
            .create(&id, &test.repo.join("app"), None)
            .await
            .unwrap();
        let place = location(&made.path);
        let folder = Path::new(&made.path);
        // Nothing to do while it is there.
        restore(&test.data, &place).await.unwrap();

        // Without commits its branch went too: it starts again where it started.
        test.remove(&id, true, false).await.unwrap();
        assert!(!folder.exists());
        assert_eq!(test.branches(), "");
        assert!(test.record(&id).unwrap().removed);
        assert_eq!(test.held(&id).await, Held::default());
        restore(&test.data, &place).await.unwrap();
        assert_eq!(run(folder, &["branch", "--show-current"]), made.branch);
        assert!(folder.parent().unwrap().join(".env").exists());
        assert!(!test.record(&id).unwrap().removed);

        // With commits it goes on from them.
        std::fs::write(folder.join("done.txt"), "done\n").unwrap();
        run(folder, &["add", "-A"]);
        run(folder, &["commit", "-q", "-m", "done"]);
        test.remove(&id, false, false).await.unwrap();
        assert!(!folder.exists());
        restore(&test.data, &place).await.unwrap();
        assert!(folder.join("done.txt").exists());

        // So does one whose folder was deleted by hand.
        std::fs::remove_dir_all(folder.parent().unwrap()).unwrap();
        restore(&test.data, &place).await.unwrap();
        assert!(folder.join("done.txt").exists());

        // One whose chat went on to another branch goes on there.
        run(folder, &["switch", "-q", "-c", "topic"]);
        test.remove(&id, false, false).await.unwrap();
        assert!(!folder.exists());
        restore(&test.data, &place).await.unwrap();
        assert_eq!(run(folder, &["branch", "--show-current"]), "topic");
        // One whose branch the user has checked out meanwhile says so.
        test.remove(&id, false, false).await.unwrap();
        run(&test.repo, &["stash", "-q", "-u"]);
        run(&test.repo, &["switch", "-q", "topic"]);
        let error = restore(&test.data, &place).await.unwrap_err();
        assert!(
            error.starts_with("This chat's worktree could not be made again. Git:"),
            "{error}"
        );
        run(&test.repo, &["switch", "-q", "main"]);
        restore(&test.data, &place).await.unwrap();
        assert_eq!(run(folder, &["branch", "--show-current"]), "topic");
        // A folder that is no chat's worktree is left alone.
        restore(&test.data, &location(&test.repo.to_string_lossy()))
            .await
            .unwrap();
        test.remove(&id, true, true).await.unwrap();
    }

    #[tokio::test]
    async fn a_worktree_that_cannot_be_made_leaves_nothing() {
        let Some(test) = Test::new() else { return };
        let gone = |id: &str| {
            assert!(test.record(id).is_none());
            assert_eq!(test.branches(), "");
            assert!(!run(&test.repo, &["worktree", "list"]).contains("fix-login"));
        };
        let first = id();
        assert_eq!(
            test.create(&first, &test.repo, Some("nowhere"))
                .await
                .unwrap_err(),
            "The branch nowhere no longer exists."
        );
        gone(&first);
        // A folder the branch does not have: here, one not committed yet.
        std::fs::create_dir_all(test.repo.join("fresh")).unwrap();
        std::fs::write(test.repo.join("fresh/a.txt"), "a").unwrap();
        assert_eq!(
            test.create(&first, &test.repo.join("fresh"), None)
                .await
                .unwrap_err(),
            "main has no folder fresh."
        );
        gone(&first);
        // Git itself fails half way.
        std::fs::write(
            test.repo.join(".git/info/attributes"),
            "app/main.txt filter=broken\n",
        )
        .unwrap();
        run(&test.repo, &["config", "filter.broken.smudge", "false"]);
        run(&test.repo, &["config", "filter.broken.required", "true"]);
        let error = test.create(&first, &test.repo, None).await.unwrap_err();
        assert!(error.starts_with("Git:"), "{error}");
        gone(&first);
        std::fs::remove_file(test.repo.join(".git/info/attributes")).unwrap();

        // A branch of that name that was there first stays.
        let second = id();
        let taken = format!("agent-studio/fix-login-{}", &second.replace('-', "")[..6]);
        run(&test.repo, &["branch", &taken]);
        assert!(test
            .create(&second, &test.repo, None)
            .await
            .unwrap_err()
            .contains("already exists"));
        assert!(test.record(&second).is_none());
        assert!(test.branches().contains(&taken));

        // A hook that fails once the worktree is there does not undo it.
        failing_hook(&test.repo, "post-checkout");
        let third = id();
        let made = test.create(&third, &test.repo, None).await.unwrap();
        assert!(Path::new(&made.path).join("app/main.txt").exists());
        test.remove(&third, false, true).await.unwrap();
        // Names and ids come from a window: neither leaves the worktrees folder.
        for name in ["", "..", "a/b", "-x", "A b"] {
            let new = New {
                environment_id: "e".into(),
                folder: test.repo.to_string_lossy().into_owned(),
                id: id(),
                branch: None,
                name: name.into(),
            };
            assert!(create(&test.records(), &test.base, Place::Here, new)
                .await
                .is_err());
        }
        assert!(test.create("../x", &test.repo, None).await.is_err());
    }

    /// A chat may link a folder from elsewhere into its worktree, as to share installed packages.
    #[cfg(windows)]
    #[tokio::test]
    async fn removing_a_worktree_follows_no_link_out_of_it() {
        let Some(test) = Test::new() else { return };
        let id = id();
        let made = test.create(&id, &test.repo, None).await.unwrap();
        let shared = test.data.join("shared");
        std::fs::create_dir_all(shared.join("package")).unwrap();
        std::fs::write(shared.join("package/index.js"), "kept").unwrap();
        let linked = std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(Path::new(&made.path).join("node_modules"))
            .arg(&shared)
            .output()
            .unwrap();
        assert!(linked.status.success());
        assert!(Path::new(&made.path)
            .join("node_modules/package/index.js")
            .exists());
        // Read-only files go too.
        let file = Path::new(&made.path).join("app/main.txt");
        let mut permissions = std::fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&file, permissions).unwrap();
        test.remove(&id, true, true).await.unwrap();
        assert!(!Path::new(&made.path).exists());
        assert_eq!(
            std::fs::read_to_string(shared.join("package/index.js")).unwrap(),
            "kept"
        );
    }

    /// The same inside a WSL distribution, through wsl.exe. Run with
    /// AGENT_STUDIO_TEST_WSL=<distribution> and `--ignored`; everything it makes is under /tmp.
    #[tokio::test]
    #[ignore = "needs a WSL distribution named by AGENT_STUDIO_TEST_WSL"]
    async fn wsl_chats_start_inside_the_distribution() {
        let Ok(distribution) = std::env::var("AGENT_STUDIO_TEST_WSL") else {
            return;
        };
        let shell = |script: &str| {
            let output = std::process::Command::new("wsl.exe")
                .args([
                    "--distribution",
                    &distribution,
                    "--cd",
                    "~",
                    "--exec",
                    "bash",
                    "-c",
                ])
                .arg(script)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{script}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        };
        let root = format!("/tmp/agent-studio-chats-{}", uuid::Uuid::new_v4().simple());
        shell(&format!(
            "set -e; mkdir -p {root}/repo/app && cd {root}/repo && git init -q -b main && git config user.email t@localhost && git config user.name T && printf 'one\\n' > app/a.txt && printf '.env\\n' > .gitignore && printf '.env\\n' > .worktreeinclude && git add -A && git commit -qm first && git switch -qc topic && printf 'topic\\n' > app/a.txt && git commit -qam topic && git switch -q main && printf 'two\\n' >> app/a.txt && printf 'S=1\\n' > .env"
        ));
        let place = Place::Wsl(distribution.clone());
        let folder = format!("{root}/repo/app");
        let listed = branches::list(&place, &folder).await.unwrap();
        assert_eq!(listed.current.as_deref(), Some("main"));
        assert_eq!(listed.branches.len(), 2);
        assert!(
            !branches::list(&place, &root).await.unwrap().repository,
            "a folder outside git"
        );
        // `topic` changes the file the folder changed, so the change waits for what
        // becomes of it.
        assert_eq!(
            branches::switch(&place, &folder, "topic", None)
                .await
                .unwrap(),
            branches::Switched::Changes {
                files: 1,
                additions: 1,
                deletions: 0
            }
        );
        let data = tempfile::tempdir().unwrap();
        let records = data.path().join(FOLDER);
        let base = format!("{root}/worktrees");
        let id = id();
        let made = create(
            &records,
            &base,
            place.clone(),
            New {
                environment_id: "e".into(),
                folder: folder.clone(),
                id: id.clone(),
                branch: Some("topic".into()),
                name: "fix-login".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(
            made.path,
            format!("{base}/repo/fix-login-{}/app", &id.replace('-', "")[..6])
        );
        assert_eq!(
            shell(&format!("cat {0}/a.txt {0}/../.env", made.path)),
            "topic\nS=1"
        );
        let Ok(branches::Switched::Elsewhere { path }) =
            branches::switch(&place, &folder, &made.branch, None).await
        else {
            panic!("expected the chat's worktree")
        };
        assert_eq!(path, made.path);
        shell(&format!("echo more > {}/more.txt", made.path));
        let record = read(&record_file(&records, &id).unwrap()).unwrap().unwrap();
        assert_eq!(inspect(&record).await.unwrap().files, 1);
        assert!(remove(&records, &base, "e", &id, false, true)
            .await
            .is_err());
        remove(&records, &base, "e", &id, true, false)
            .await
            .unwrap();
        restore(data.path(), &location(&made.path)).await.unwrap();
        assert_eq!(shell(&format!("cat {}/a.txt", made.path)), "topic");
        remove(&records, &base, "e", &id, true, true).await.unwrap();
        assert_eq!(
            shell(&format!(
                "ls {base}/repo | wc -l; git -C {root}/repo branch --list 'agent-studio/*' | wc -l"
            )),
            "0\n0"
        );
        assert_eq!(
            branches::switch(&place, &folder, "topic", Some(branches::Handling::Stash))
                .await
                .unwrap(),
            branches::Switched::Done
        );
        assert_eq!(
            shell(&format!("git -C {root}/repo branch --show-current")),
            "topic"
        );
        shell(&format!("rm -rf {root}"));
    }

    #[tokio::test]
    async fn a_worktree_no_chat_works_in_is_left_behind() {
        let Some(test) = Test::new() else { return };
        let id = id();
        let made = test
            .create(&id, &test.repo.join("app"), None)
            .await
            .unwrap();
        let record = test.record(&id).unwrap();
        let (day, minute) = (Duration::from_secs(86_400), Duration::from_secs(60));
        let elsewhere = location(&test.repo.to_string_lossy());
        assert!(left_behind(&record, day, &[]));
        assert!(left_behind(&record, day, std::slice::from_ref(&elsewhere)));
        // Its chat, or one that went on to another folder of it, works there.
        assert!(!left_behind(
            &record,
            day,
            &[elsewhere.clone(), location(&made.path)]
        ));
        assert!(!left_behind(&record, day, &[location(&record.root)]));
        // The same folder of another place is not it.
        let mut other = location(&made.path);
        other.environment_id = "other".into();
        assert!(left_behind(&record, day, &[other]));
        // One made a moment ago may be a chat's about to be saved, and one to go is gone already.
        assert!(!left_behind(&record, minute, &[]));
        let ending = Record {
            ending: true,
            ..record
        };
        assert!(!left_behind(&ending, day, &[]));
    }

    #[test]
    fn requests_name_only_what_they_ask() {
        let parse = |value: serde_json::Value| serde_json::from_value::<Request>(value);
        assert_eq!(
            parse(
                serde_json::json!({"op": "switch", "path": "/p", "branch": "b", "changes": "stash"})
            )
            .unwrap(),
            Request::Switch {
                path: "/p".into(),
                branch: "b".into(),
                changes: Some(branches::Handling::Stash)
            }
        );
        assert_eq!(
            parse(serde_json::json!({"op": "create", "id": "i", "path": "/p", "name": "n"}))
                .unwrap(),
            Request::Create {
                id: "i".into(),
                path: "/p".into(),
                branch: None,
                name: "n".into()
            }
        );
        assert_eq!(
            parse(serde_json::json!({"op": "branch", "path": "/p", "name": "n"})).unwrap(),
            Request::Branch {
                path: "/p".into(),
                name: "n".into()
            }
        );
        for wrong in [
            serde_json::json!({"op": "remove", "id": "i", "discard": true, "forget": true, "path": "/p"}),
            serde_json::json!({"op": "remove", "id": "i"}),
            serde_json::json!({"op": "switch", "path": "/p", "branch": "b", "changes": "lose"}),
            serde_json::json!({"op": "anything"}),
        ] {
            assert!(parse(wrong.clone()).is_err(), "{wrong}");
        }
    }

    #[test]
    fn worktrees_are_filed_under_their_repositorys_name() {
        for (folder, name) in [
            ("C:/Users/me/agent-studio/.git", "agent-studio"),
            ("/home/me/My App (2)/.git", "My-App--2"),
            ("/srv/git/tool.git", "tool"),
            ("/home/me/app/.git/modules/lib", "lib"),
            ("/.git", "repository"),
            ("/home/me/.../.git", "repository"),
        ] {
            assert_eq!(repository_name(folder), name, "{folder}");
        }
    }
}
