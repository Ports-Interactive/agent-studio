//! The git worktree a chat starts in when its reader asks for one (docs/WORKTREES.md): a checkout
//! of the folder's repository of its own, on a branch of its own, so what the chat changes stays
//! apart from the folder and from other chats. It lives in this app's data, or in the folder its
//! user chose for worktrees, never in the repository, and stays until its chat is deleted or its
//! reader removes it. This computer records the worktrees it made, so a window names one by its
//! id, never by a path.
//!
//! A chat shows as soon as it is sent, before its worktree is there. The window knows where that goes
//! from what it read of the folder (`apart`), so the chat works there from the start and keeps what it
//! asked for, and the reply that finds nothing there has it made first (`restore`), as it has one made
//! again that was removed while its chat stayed.
use super::{
    beside, branches, contents, exists, git, is_file, is_in_use, made_here, make_folder,
    making::{self, Makings},
    remove_empty, remove_file, remove_folder, room, text, Place,
};
use crate::folders::ChatLocation;
use serde::{Deserialize, Serialize};
use std::future::Future;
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
    /// It is not there, or not whole: it was removed while its chat stays, or is yet to be made.
    /// The chat's next reply makes it, on the branch it was on by then.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    removed: bool,
    /// It is being made, or was as the app ended: only then is what stands at its folder this app's
    /// though it is `removed`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    making: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    on: Option<String>,
    /// Its chat is gone, but something still used its folder: the next start of the app removes
    /// it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    ending: bool,
}

/// The worktree a chat works in, as the chat keeps it (`worktree` in src/lib/domain.ts).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Own {
    /// None for a worktree of the user's own.
    #[serde(default)]
    pub id: Option<String>,
    /// The folder the chat was started in.
    pub folder: String,
    pub branch: String,
    /// The branch it starts from: none for a folder on no branch.
    #[serde(default)]
    pub base: Option<String>,
}

/// Where a chat's worktree of a folder goes: what that is called stands between the two, which makes the
/// folder the chat works in.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Apart {
    pub before: String,
    pub after: String,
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
            making::ready(&app, &environment_id, &path).await;
            let (listed, apart) = tokio::join!(branches::list(&place, &path), async {
                let base = super::new_base(&app, &place).await.ok()?;
                apart(&place, &base, &path).await
            });
            let mut listed = listed?;
            listed.apart = apart.filter(|_| listed.repository);
            serde_json::to_value(listed)
        }
        Request::Switch {
            path,
            branch,
            changes,
        } => {
            folder(&path)?;
            making::ready(&app, &environment_id, &path).await;
            // The worktree that has the branch may be on its way, and the folder in it yet to come.
            if let Some(called) = branch.strip_prefix(BRANCHES) {
                Makings::of(&app).called(&environment_id, called).await;
            }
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
            making::ready(&app, &environment_id, &path).await;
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
            making::ready(&app, &environment_id, &path).await;
            let base = super::new_base(&app, &place).await?;
            let new = New {
                environment_id,
                folder: path,
                called: named(&name, &id)?,
                id,
                branch,
                goes: Goes::In(base.clone()),
            };
            let made = create(&Makings::of(&app), &records, &base, place, new).await?;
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
            let makings = Makings::of(&app);
            let asked = Removal { discard, forget };
            remove(&makings, &records, &base, &environment_id, &id, asked).await?;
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
    /// What its folder is called, and its branch after `agent-studio/`.
    called: String,
    goes: Goes,
}

/// Where it goes.
enum Goes {
    /// To the worktrees of its repository in this folder.
    In(String),
    /// Where its chat works, which is within one of the app's own folders, such as `base`.
    To { folder: String, base: String },
}

/// What the branches of chats' worktrees begin with.
pub const BRANCHES: &str = "agent-studio/";

/// What the worktree `id` is called after `name`, as its folder and its branch are: a window tells by it
/// where the chat works (`Apart`; `worktreeAt` in src/lib/chat-worktrees.ts, change both together).
pub fn named(name: &str, id: &str) -> Result<String, String> {
    uuid::Uuid::parse_str(id).map_err(|_| "Invalid worktree id")?;
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    if name.is_empty() || !name.chars().all(plain) || name.starts_with('-') {
        return Err("Invalid worktree name".into());
    }
    let digits = &id.replace('-', "").to_lowercase()[..6];
    Ok(format!("{}-{digits}", name.trim_end_matches('-')))
}

/// Where a chat's worktree of `folder` goes, in a folder of its repository's within `base`.
async fn apart(place: &Place, base: &str, folder: &str) -> Option<Apart> {
    let asked = [
        "rev-parse",
        "--path-format=absolute",
        "--git-common-dir",
        "--show-prefix",
    ];
    let said = text(place, folder, &asked, &[]).await.ok()?;
    let mut lines = said.lines();
    let repository = repository_name(lines.next()?);
    let called = "\0";
    let root = place.join(base, &format!("{repository}/{called}"));
    let whole = place.join(&root, lines.next().unwrap_or_default());
    let (before, after) = whole.split_once(called)?;
    Some(Apart {
        before: before.into(),
        after: after.into(),
    })
}

/// Makes a worktree for a window that asks for one, before it answers.
async fn create(
    makings: &Makings,
    records: &Path,
    base: &str,
    place: Place,
    new: New,
) -> Result<Created, String> {
    let (file, record) = plan(records, &place, new).await?;
    let known = std::future::ready(Ok(base.to_owned()));
    let made = make(makings, known, &file, &record, true).await;
    if let Err(error) = made {
        // A chat that could not start leaves nothing behind.
        if dismantle(&place, base, &record).await.is_ok() {
            let _ = std::fs::remove_file(&file);
        } else {
            let ending = Record {
                ending: true,
                ..record
            };
            let _ = save(&file, &ending);
        }
        return Err(error);
    }
    Ok(Created {
        path: place.join(&record.root, &record.prefix),
        branch: record.branch,
        base: record.base,
    })
}

/// What the worktree `new` starts from and where it goes, recorded as one that is yet to be made: all
/// that can keep it from being made is found out before anything of it is.
async fn plan(records: &Path, place: &Place, new: New) -> Result<(PathBuf, Record), String> {
    let file = record_file(records, &new.id)?;
    std::fs::create_dir_all(records).map_err(|_| "Cannot prepare the worktrees folder.")?;
    if read(&file)?.is_some() {
        return Err("This chat already has its worktree.".into());
    }
    let repository = branches::read(place, &new.folder)
        .await?
        .ok_or(branches::NOT_A_REPOSITORY)?;
    let (start, base_name) = start(place, &repository, new.branch.as_deref()).await?;
    let named = base_name.clone().unwrap_or_else(|| start[..7].to_string());
    repository.check_folder(place, &start, &named).await?;
    let git_folder = text(
        place,
        &repository.top,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        &[],
    )
    .await?;
    let called = new.called;
    let root = match new.goes {
        Goes::In(base) => place.join(&base, &format!("{}/{called}", repository_name(&git_folder))),
        Goes::To { folder, base } => {
            let root = root_of(place, &folder, &called, &repository.prefix);
            root.filter(|root| made_here(place, &base, root))
                .ok_or_else(|| format!("{folder} is no place for this chat's worktree."))?
        }
    };
    let record = Record {
        version: VERSION,
        environment_id: new.environment_id,
        distribution: match place {
            Place::Here => None,
            Place::Wsl(distribution) => Some(distribution.clone()),
        },
        root,
        branch: format!("{BRANCHES}{called}"),
        folder: new.folder,
        prefix: repository.prefix,
        repository: git_folder,
        base: base_name,
        start,
        removed: true,
        making: true,
        on: None,
        ending: false,
    };
    // A folder or branch of that name is someone else's, or that of a chat whose id begins like this one's
    // and its message as well: nothing of it is touched.
    let is_taken = |other: &Record| {
        other.environment_id == record.environment_id && is_same(place, &other.root, &record.root)
    };
    if all(records).iter().any(|(_, other)| is_taken(other))
        || exists(place, &record.root).await
        || is_branch(place, &record.repository, &record.branch).await
    {
        return Err(format!("{} or its branch already exists.", record.root));
    }
    room::check(place, &record.repository, &record.start, 1, &record.root).await?;
    // Recorded before it is made, so a removal finds whatever a failure leaves.
    save(&file, &record)?;
    Ok((file, record))
}

/// The top folder of the worktree `called` so, where `folder` is the folder `prefix` of it.
fn root_of(place: &Place, folder: &str, called: &str, prefix: &str) -> Option<String> {
    let end = folder.find(called)? + called.len();
    let root = &folder[..end];
    is_same(place, folder, &place.join(root, prefix)).then(|| root.to_owned())
}

/// Whether two paths name one folder.
fn is_same(place: &Place, one: &str, other: &str) -> bool {
    place.inside(one, other) && place.inside(other, one)
}

/// Why nothing is made or used at `path`.
fn holds_else(path: &str) -> String {
    format!("{path} holds something else now.")
}

/// Has the worktree of `record` made, unless it is being made already: for the `first` time, where
/// nothing of it is there, or again. `base` is what keeps the app's worktrees there.
fn make(
    makings: &Makings,
    base: impl Future<Output = Result<String, String>> + Send + 'static,
    file: &Path,
    record: &Record,
    first: bool,
) -> making::Made {
    let own = (
        record.environment_id.as_str(),
        record.place(),
        &*record.root,
    );
    let file_of = file.to_owned();
    makings.make(file, own, async move {
        let base = base.await?;
        // As it is recorded by now: forgotten, nothing is to be made.
        let Some(mut record) = read(&file_of)? else {
            return Ok(());
        };
        let place = record.place();
        if first {
            add(&place, &base, &record).await?;
        } else {
            add_again(&place, &base, &file_of, &mut record).await?;
        }
        made(&file_of, record)
    })
}

/// It is there, all of it.
fn made(file: &Path, mut record: Record) -> Result<(), String> {
    (record.removed, record.making, record.on) = (false, false, None);
    save(file, &record)
}

/// Makes a worktree again. What git left of one that was being made as the app ended goes first, unless
/// it is whole: git goes on with it by itself, which this waits for. What somebody else put there since
/// stays.
async fn add_again(
    place: &Place,
    base: &str,
    file: &Path,
    record: &mut Record,
) -> Result<(), String> {
    let mut waits = WAITS.into_iter();
    loop {
        let Some(wait) = waits.next() else {
            return Err(format!("Something still uses {}.", record.root));
        };
        tokio::time::sleep(Duration::from_secs(wait)).await;
        match stands(place, record).await {
            Stands::Nothing => break,
            Stands::Whole => return bring_included(place, record).await,
            Stands::Half => {
                let is_over = !is_in_use(place, &record.root).await;
                if is_over && take_away(place, base, &record.root).await {
                    break;
                }
            }
            // An empty folder is in nobody's way.
            Stands::Other if remove_empty(place, &record.root).await => break,
            Stands::Other => return Err(holds_else(&record.root)),
        }
    }
    // A folder deleted by hand leaves git's record of it.
    forget(place, record).await;
    let from = match branch_to_add(place, record).await {
        Some(branch) => format!("refs/heads/{branch}"),
        None => record.start.clone(),
    };
    room::check(place, &record.repository, &from, 1, &record.root).await?;
    if !record.making {
        (record.removed, record.making) = (true, true);
        save(file, record)?;
    }
    add(place, base, record).await
}

/// What stands where a worktree is that its record says is not there, or not whole.
enum Stands {
    Nothing,
    /// The worktree, all of it: git finished it, and the app ended before it wrote that down.
    Whole,
    /// What git left of it as it was ended itself.
    Half,
    /// Something of somebody else's, or that cannot be told from it.
    Other,
}

async fn stands(place: &Place, record: &Record) -> Stands {
    if !exists(place, &record.root).await {
        return Stands::Nothing;
    }
    // Git begins with the file that names the repository. Without one, another repository around the
    // folder would answer for it.
    if !record.making || !is_file(place, &place.join(&record.root, ".git")).await {
        return Stands::Other;
    }
    let asked = [
        "rev-parse",
        "--path-format=absolute",
        "--git-common-dir",
        "--git-path",
        "locked",
    ];
    let Ok(said) = text(place, &record.root, &asked, &[]).await else {
        return Stands::Other;
    };
    let (repository, lock) = said.split_once('\n').unwrap_or((&said, ""));
    if !is_same(place, repository.trim_end(), &record.repository) {
        return Stands::Other;
    }
    let on = branches::on(place, &record.root).await;
    let is_its_own = on
        .as_ref()
        .map(|on| *on == record.branch || Some(on) == record.on.as_ref());
    // Git locks a worktree until it has checked it out, and says that this is why. Whoever else locks one
    // has their own reasons. It puts it on its branch before that, right after it began.
    let lock = contents(place, lock.trim_end()).await;
    let is_begun = lock.is_some_and(|why| why.trim() == "initializing");
    match (is_begun, is_its_own) {
        (true, Some(true) | None) => Stands::Half,
        (false, Some(true)) => Stands::Whole,
        _ => Stands::Other,
    }
}

/// Whether what stands at `path` is a checkout of the repository the folder `project` is in.
async fn is_checkout_of(place: &Place, path: &str, project: &str) -> bool {
    let asked = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
    let (own, repository) = tokio::join!(
        text(place, path, &asked, &[]),
        text(place, project, &asked, &[])
    );
    matches!((own, repository), (Ok(own), Ok(repository)) if is_same(place, &own, &repository))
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

/// The branch a worktree goes on with, where it was made before: the one it was on last, or its own.
async fn branch_to_add<'a>(place: &Place, record: &'a Record) -> Option<&'a String> {
    for branch in record.on.iter().chain([&record.branch]) {
        if is_branch(place, &record.repository, branch).await {
            return Some(branch);
        }
    }
    None
}

/// Makes the worktree's folder, where nothing stands yet: on its branch, new at the commit it starts
/// from unless it was made before, with the files its repository's `.worktreeinclude` names.
async fn add(place: &Place, base: &str, record: &Record) -> Result<(), String> {
    // Git takes an empty folder. One made here is nobody else's, nor is what git leaves in it.
    match make_folder(place, &record.root).await {
        Ok(true) => {}
        Ok(false) => return Err(holds_else(&record.root)),
        Err(()) => return Err(format!("Cannot make the folder {}.", record.root)),
    }
    let existing = branch_to_add(place, record).await;
    let branch = existing.unwrap_or(&record.branch);
    let mut args = Vec::new();
    if cfg!(windows) && *place == Place::Here {
        // Worktrees in app data sit deeper than the repository the user chose.
        args.extend(["-c", "core.longpaths=true"]);
    }
    args.extend(["worktree", "add", "--quiet"]);
    if existing.is_some() {
        args.extend([record.root.as_str(), branch]);
    } else {
        args.extend(["-b", branch, &record.root, &record.start]);
    }
    if let Err(error) = git(place, &record.repository, &args, &[], None).await {
        // Git removes what it could not finish, so one on its branch only met a hook that failed.
        if branches::on(place, &record.root).await.as_ref() != Some(branch) {
            // Not always all of it, as where a program looked at a file just then.
            clear(place, base, &record.root).await;
            return Err(error);
        }
    }
    bring_included(place, record).await
}

/// Copies the files the repository's `.worktreeinclude` names into a worktree.
async fn bring_included(place: &Place, record: &Record) -> Result<(), String> {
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
    let is_there = match record.removed {
        true => matches!(stands(&place, record).await, Stands::Whole),
        false => exists(&place, &record.root).await,
    };
    if !is_there {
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

/// How a worktree is removed.
#[derive(Clone, Copy)]
struct Removal {
    /// With work that is not committed.
    discard: bool,
    /// For good, as its chat is gone.
    forget: bool,
}

async fn remove(
    makings: &Makings,
    records: &Path,
    base: &str,
    environment_id: &str,
    id: &str,
    Removal { discard, forget }: Removal,
) -> Result<(), String> {
    let file = record_file(records, id)?;
    // One that is being made is there as a whole first, or not at all.
    if let Some(made) = makings.under_way(&file) {
        let _ = made.await;
    }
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
            (record.removed, record.making) = (true, false);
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

/// Waits until no program works in the folder at `root`, and tells whether that came.
async fn rests(place: &Place, root: &str) -> bool {
    for wait in WAITS {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        if !is_in_use(place, root).await {
            return true;
        }
    }
    false
}

/// Takes the folder at `root` away once nothing uses it any more, and tells whether it is gone.
async fn clear(place: &Place, base: &str, root: &str) -> bool {
    for wait in WAITS {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        if take_away(place, base, root).await {
            return true;
        }
    }
    false
}

/// Removes a worktree's folder and, when no commit would go with it, its branch. What somebody else put
/// where one was that is gone stays, a worktree of theirs too.
async fn dismantle(place: &Place, base: &str, record: &Record) -> Result<(), String> {
    let stands = match record.removed {
        true => stands(place, record).await,
        false => Stands::Whole,
    };
    if !matches!(stands, Stands::Other) {
        // Git may be at it still, though the app that had it make one is gone.
        let is_over = !matches!(stands, Stands::Half) || rests(place, &record.root).await;
        if !is_over || !clear(place, base, &record.root).await {
            return Err(format!("Something still uses {}.", record.root));
        }
        if record.making {
            remove_file(place, &beside(&record.root)).await;
        }
        forget(place, record).await;
    }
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

/// Has a chat's worktree there before a reply works in it. One that is being made is waited for, and one
/// that is not there is made now: the chat asked for it (`own`) and this is its first reply, it was
/// removed while the chat stayed, or it could not be made before. It is known to be on its way as this
/// answers, and is made whether or not anybody goes on waiting for it.
pub(super) fn restore(
    app: &crate::App,
    location: &ChatLocation,
    own: Option<&Own>,
) -> impl Future<Output = Result<(), String>> + Send + 'static {
    let place = || {
        let place = crate::folders::environment_distribution(app, &location.environment_id)?;
        Ok(place.map_or(Place::Here, Place::Wsl))
    };
    let base = |place: Place| {
        let app = app.clone();
        async move { super::base(&app, &place).await }
    };
    let made = records(app).and_then(|records| {
        let places = (place, base);
        restored(&Makings::of(app), &records, (location, own), places)
    });
    readied(made)
}

/// Waits for what `restored` answers, and says of what it is that it failed.
async fn readied(made: Result<Option<making::Made>, String>) -> Result<(), String> {
    let made = match made {
        Ok(Some(made)) => made.await,
        Ok(None) => Ok(()),
        Err(error) => Err(error),
    };
    made.map_err(|error| format!("This chat's worktree could not be made. {error}"))
}

/// The same with the worktrees `records` tells of: what is waited for, or none where one is there or none
/// was asked for. `place` is where the chat runs, and `base` finds what keeps the app's worktrees there.
fn restored<B: Future<Output = Result<String, String>> + Send + 'static>(
    makings: &Makings,
    records: &Path,
    (location, own): (&ChatLocation, Option<&Own>),
    (place, base): (
        impl FnOnce() -> Result<Place, String>,
        impl FnOnce(Place) -> B,
    ),
) -> Result<Option<making::Made>, String> {
    let id = own.and_then(|own| own.id.as_deref());
    let mine = id.map(|id| record_file(records, id)).transpose()?;
    let found = find(records, &location.environment_id, &location.path);
    match (found, own, mine) {
        // Of two chats whose ids begin alike, and their messages as well, the first got the folder.
        (Some((file, record)), _, Some(mine)) if file != mine => {
            Err(format!("{} is another chat's.", record.root))
        }
        (Some((file, _)), ..) => again(makings, &file, base),
        (None, Some(own), Some(file)) => {
            let chat = (&*file, location, own);
            begin(makings, records, chat, place()?, base)
        }
        (None, ..) => Ok(None),
    }
}

/// Has the worktree a new chat asks for made where the chat works.
fn begin<B: Future<Output = Result<String, String>> + Send + 'static>(
    makings: &Makings,
    records: &Path,
    (file, location, own): (&Path, &ChatLocation, &Own),
    place: Place,
    base: impl FnOnce(Place) -> B,
) -> Result<Option<making::Made>, String> {
    // A chat that went on in a worktree of another branch asked for none by that name.
    let id = own.id.clone().unwrap_or_default();
    let called = own.branch.strip_prefix(BRANCHES).unwrap_or_default();
    let name = called.rsplit_once('-').map_or("", |(name, _)| name);
    if named(name, &id).as_deref() != Ok(called) {
        return Ok(None);
    }
    crate::folders::validate_path(&own.folder, place != Place::Here || !cfg!(windows))?;
    let end = location.path.find(called).map(|at| at + called.len());
    let root = &location.path[..end.unwrap_or(location.path.len())];
    let at = (&*location.environment_id, place.clone(), root);
    let (base, records) = (base(place.clone()), records.to_owned());
    let (called, location, own) = (called.to_owned(), location.clone(), own.clone());
    Ok(Some(makings.make(file, at, async move {
        let base = base.await?;
        // The app lost its record, and its worktree is there still.
        if exists(&place, &location.path).await {
            return match is_checkout_of(&place, &location.path, &own.folder).await {
                true => Ok(()),
                false => Err(holds_else(&location.path)),
            };
        }
        let new = New {
            environment_id: location.environment_id,
            folder: own.folder,
            id,
            branch: own.base,
            called,
            goes: Goes::To {
                folder: location.path,
                base: base.clone(),
            },
        };
        let (file, record) = plan(&records, &place, new).await?;
        add(&place, &base, &record).await?;
        made(&file, record)
    })))
}

/// Waits for the worktree `file` records while that is being made, and has it made again where it is not
/// there. A folder deleted by hand counts as one that was removed.
fn again<B: Future<Output = Result<String, String>> + Send + 'static>(
    makings: &Makings,
    file: &Path,
    base: impl FnOnce(Place) -> B,
) -> Result<Option<making::Made>, String> {
    if let Some(made) = makings.under_way(file) {
        return Ok(Some(made));
    }
    // It may have been made since it was looked for.
    let Some(record) = read(file)? else {
        return Ok(None);
    };
    let is_there = record.place() != Place::Here || Path::new(&record.root).exists();
    if is_there && !record.removed {
        return Ok(None);
    }
    let base = base(record.place());
    Ok(Some(make(makings, base, file, &record, false)))
}

/// The worktree the chat `id` asked for, as it is saved here.
pub(super) async fn saved(app: &crate::App, id: &str) -> Option<Own> {
    let chat = crate::saved_conversation(app, id).await?;
    serde_json::from_value(chat.worktree).ok()
}

/// Whether nothing is at `path` yet though a chat's worktree goes there: the chat shows before its first
/// reply has that made, which begins a moment later.
pub(super) async fn is_to_come(app: &crate::App, environment_id: &str, path: &str) -> bool {
    let place = crate::folders::environment_distribution(app, environment_id);
    let (Ok(records), Ok(base), Ok(place)) = (records(app), super::records(app), place) else {
        return false;
    };
    let place = place.map_or(Place::Here, Place::Wsl);
    let is_ours = match &place {
        Place::Here => made_here(&place, &base.to_string_lossy(), path),
        Place::Wsl(_) => {
            let base = format!("/.local/share/{}/worktrees/", app.config().identifier);
            path.contains(&base)
        }
    };
    let is_there = place == Place::Here && Path::new(path).exists();
    is_ours
        && !is_there
        && find(&records, environment_id, path).is_none()
        && super::run_at(&base, environment_id, path).is_none()
        && !exists(&place, path).await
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
            let (makings, gone) = (
                Makings::of(&app),
                Removal {
                    discard: false,
                    forget: true,
                },
            );
            let _ = remove(&makings, &records, &base, &record.environment_id, id, gone).await;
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
        makings: Makings,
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
                makings: Makings::default(),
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
            self.create_in(&self.base, id, folder, branch).await
        }
        async fn create_in(
            &self,
            base: &str,
            id: &str,
            folder: &Path,
            branch: Option<&str>,
        ) -> Result<Created, String> {
            let new = New {
                environment_id: "e".into(),
                folder: folder.to_string_lossy().into_owned(),
                called: named("fix-login", id)?,
                id: id.into(),
                branch: branch.map(String::from),
                goes: Goes::In(base.into()),
            };
            let records = self.records();
            create(&self.makings, &records, base, Place::Here, new).await
        }
        /// A chat with the worktree `id` of `folder`, as its window shows it before that is made.
        async fn chat(&self, id: &str, folder: &Path, branch: Option<&str>) -> Chat {
            let folder = folder.to_string_lossy().into_owned();
            chat(&Place::Here, &self.base, id, folder, branch).await
        }
        async fn remove(&self, id: &str, discard: bool, forget: bool) -> Result<(), String> {
            let asked = Removal { discard, forget };
            remove(&self.makings, &self.records(), &self.base, "e", id, asked).await
        }
        /// Has the worktree of a chat there, as before its reply.
        async fn replies(&self, chat: &Chat) -> Result<(), String> {
            self.readies(&chat.at, Some(&chat.own)).await
        }
        /// The same for a chat that tells nothing of its worktree but where it works.
        async fn restore(&self, location: &ChatLocation) -> Result<(), String> {
            self.readies(location, None).await
        }
        async fn readies(&self, location: &ChatLocation, own: Option<&Own>) -> Result<(), String> {
            readied(self.begins(location, own, std::future::ready(()))).await
        }
        /// The same as the reply begins, whose computer tells where worktrees go once `told` ended.
        fn begins(
            &self,
            location: &ChatLocation,
            own: Option<&Own>,
            told: impl Future<Output = ()> + Send + 'static,
        ) -> Result<Option<making::Made>, String> {
            let base = self.base.clone();
            let base = |_| async move {
                told.await;
                Ok(base)
            };
            let places = (|| Ok(Place::Here), base);
            restored(&self.makings, &self.records(), (location, own), places)
        }
        /// The worktree of `id` while it is being made.
        fn making(&self, id: &str) -> Option<making::Made> {
            self.makings
                .under_way(&record_file(&self.records(), id).unwrap())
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

    /// Where a chat works and the worktree it asked for.
    struct Chat {
        at: ChatLocation,
        own: Own,
    }

    async fn chat(
        place: &Place,
        base: &str,
        id: &str,
        folder: String,
        branch: Option<&str>,
    ) -> Chat {
        let Apart { before, after } = apart(place, base, &folder).await.unwrap();
        let called = named("fix-login", id).unwrap();
        Chat {
            at: location(&format!("{before}{called}{after}")),
            own: Own {
                id: Some(id.into()),
                folder,
                branch: format!("{BRANCHES}{called}"),
                base: branch.map(String::from),
            },
        }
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
        let asked = Removal {
            discard: true,
            forget: true,
        };
        let records = test.records();
        assert!(
            remove(&test.makings, &records, &test.base, "other", &id, asked)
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
        let made = test.create_in(&base, &id, &test.repo, None).await.unwrap();
        assert!(Place::Here.inside(&made.path, &base), "{}", made.path);
        // Removed later, from this app's own folder for worktrees, it still goes.
        test.remove(&id, true, true).await.unwrap();
        assert!(!Path::new(&made.path).exists());
        assert_eq!(test.branches(), "");
        // So does one its chat's first reply made there, wherever new ones go by then.
        let id = super::tests::id();
        let folder = test.repo.to_string_lossy().into_owned();
        let chat = chat(&Place::Here, &base, &id, folder, None).await;
        test.replies(&chat).await.unwrap();
        assert!(Place::Here.inside(&chat.at.path, &base));
        assert!(Path::new(&chat.at.path).join("app/main.txt").exists());
        test.remove(&id, true, true).await.unwrap();
        assert!(!Path::new(&chat.at.path).exists() && test.branches().is_empty());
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
        test.restore(&place).await.unwrap();

        // Without commits its branch went too: it starts again where it started.
        test.remove(&id, true, false).await.unwrap();
        assert!(!folder.exists());
        assert_eq!(test.branches(), "");
        assert!(test.record(&id).unwrap().removed);
        assert_eq!(test.held(&id).await, Held::default());
        test.restore(&place).await.unwrap();
        assert_eq!(run(folder, &["branch", "--show-current"]), made.branch);
        assert!(folder.parent().unwrap().join(".env").exists());
        assert!(!test.record(&id).unwrap().removed);

        // With commits it goes on from them.
        std::fs::write(folder.join("done.txt"), "done\n").unwrap();
        run(folder, &["add", "-A"]);
        run(folder, &["commit", "-q", "-m", "done"]);
        test.remove(&id, false, false).await.unwrap();
        assert!(!folder.exists());
        test.restore(&place).await.unwrap();
        assert!(folder.join("done.txt").exists());

        // So does one whose folder was deleted by hand.
        std::fs::remove_dir_all(folder.parent().unwrap()).unwrap();
        test.restore(&place).await.unwrap();
        assert!(folder.join("done.txt").exists());

        // One whose chat went on to another branch goes on there.
        run(folder, &["switch", "-q", "-c", "topic"]);
        test.remove(&id, false, false).await.unwrap();
        assert!(!folder.exists());
        test.restore(&place).await.unwrap();
        assert_eq!(run(folder, &["branch", "--show-current"]), "topic");
        // One whose branch the user has checked out meanwhile says so.
        test.remove(&id, false, false).await.unwrap();
        run(&test.repo, &["stash", "-q", "-u"]);
        run(&test.repo, &["switch", "-q", "topic"]);
        let error = test.restore(&place).await.unwrap_err();
        assert!(
            error.starts_with("This chat's worktree could not be made. Git:"),
            "{error}"
        );
        run(&test.repo, &["switch", "-q", "main"]);
        test.restore(&place).await.unwrap();
        assert_eq!(run(folder, &["branch", "--show-current"]), "topic");
        // A folder that is no chat's worktree is left alone.
        test.restore(&location(&test.repo.to_string_lossy()))
            .await
            .unwrap();
        test.remove(&id, true, true).await.unwrap();
    }

    /// Has git take a while over a checkout: until the file it answers with is there.
    fn slow_checkout(test: &Test) -> PathBuf {
        let goes_on = test.data.parent().unwrap().join("goes-on");
        std::fs::write(
            test.repo.join(".git/info/attributes"),
            "app/main.txt filter=slow\n",
        )
        .unwrap();
        let waits = format!(
            "while [ ! -e '{}' ]; do sleep 0.05; done; cat",
            goes_on.to_string_lossy().replace('\\', "/")
        );
        run(&test.repo, &["config", "filter.slow.smudge", &waits]);
        goes_on
    }

    #[tokio::test]
    async fn a_window_knows_where_a_chats_worktree_goes() {
        let Some(test) = Test::new() else { return };
        run(&test.repo, &["worktree", "add", "-q", "../linked"]);
        let linked = test.repo.parent().unwrap().join("linked");
        for folder in [&test.repo, &test.repo.join("app"), &linked.join("app")] {
            let id = id();
            let chat = test.chat(&id, folder, None).await;
            let made = test.create(&id, folder, None).await.unwrap();
            assert_eq!((made.path, made.branch), (chat.at.path, chat.own.branch));
        }
        let nowhere = apart(&Place::Here, &test.base, &test.base);
        assert!(nowhere.await.is_none());
    }

    #[tokio::test]
    async fn a_chats_first_reply_makes_its_worktree_where_the_chat_works() {
        let Some(test) = Test::new() else { return };
        let goes_on = slow_checkout(&test);
        let id = id();
        let folder = test.repo.join("app");
        let chat = test.chat(&id, &folder, Some("main")).await;
        let folder = PathBuf::from(&chat.at.path);
        let short = &id.replace('-', "")[..6];
        assert!(folder.ends_with(format!("worktrees/project/fix-login-{short}/app")));
        // Nothing of it is there before a reply asks for it.
        assert!(test.record(&id).is_none() && test.branches().is_empty());

        // One that is stopped meanwhile leaves it be, and all that ask wait for the same one.
        let stopped = tokio::time::timeout(Duration::from_millis(50), test.replies(&chat));
        assert!(stopped.await.is_err());
        let goes = async {
            while test.record(&id).is_none() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            assert!(test.making(&id).is_some() && test.record(&id).unwrap().removed);
            assert!(!folder.join("main.txt").exists());
            // It holds nothing yet, and its replies are told where they work all the same.
            assert_eq!(test.held(&id).await, Held::default());
            assert!(super::super::note(&test.data, &chat.at).is_some());
            std::fs::write(&goes_on, "").unwrap();
        };
        let (one, other, ()) = tokio::join!(test.replies(&chat), test.replies(&chat), goes);
        one.unwrap();
        other.unwrap();
        assert_eq!(
            std::fs::read_to_string(folder.join("main.txt")).unwrap(),
            "one\n"
        );
        assert!(folder.parent().unwrap().join(".env").exists());
        assert_eq!(run(&folder, &["branch", "--show-current"]), chat.own.branch);
        let record = test.record(&id).unwrap();
        assert!(!record.removed && !record.making && test.making(&id).is_none());
        assert_eq!(record.base.as_deref(), Some("main"));
        assert_eq!(record.folder, chat.own.folder);

        // The replies after it find it there, whatever their chat says of it.
        std::fs::write(folder.join("mine.txt"), "mine").unwrap();
        test.replies(&chat).await.unwrap();
        test.restore(&chat.at).await.unwrap();
        // So do those of a chat whose worktree this computer forgot, or cannot read of.
        let file = record_file(&test.records(), &id).unwrap();
        std::fs::write(&file, "{").unwrap();
        test.replies(&chat).await.unwrap();
        std::fs::remove_file(&file).unwrap();
        test.replies(&chat).await.unwrap();
        assert!(folder.join("mine.txt").exists() && !file.exists());
    }

    /// Its reply is stopped and the chat deleted before the computer even told where worktrees go.
    #[tokio::test]
    async fn a_chat_deleted_right_after_it_was_sent_leaves_nothing() {
        let Some(test) = Test::new() else { return };
        let id = id();
        let chat = test.chat(&id, &test.repo, None).await;
        let (tells, told) = tokio::sync::oneshot::channel::<()>();
        let told = async { drop(told.await) };
        drop(test.begins(&chat.at, Some(&chat.own), told).unwrap());
        assert!(test.making(&id).is_some() && test.record(&id).is_none());
        let (removed, ()) = tokio::join!(test.remove(&id, true, true), async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            tells.send(()).unwrap();
        });
        removed.unwrap();
        assert!(!Path::new(&chat.at.path).exists() && test.branches().is_empty());
        assert!(test.record(&id).is_none() && test.making(&id).is_none());
    }

    /// Two chats whose ids begin alike, and their messages as well: the second gets no part of the first's.
    #[tokio::test]
    async fn two_chats_never_share_a_folder_by_chance() {
        let Some(test) = Test::new() else { return };
        let goes_on = slow_checkout(&test);
        let first = "abcdef01-0000-4000-8000-000000000001";
        let second = "abcdef02-0000-4000-8000-000000000002";
        let one = test.chat(first, &test.repo, None).await;
        let other = test.chat(second, &test.repo, None).await;
        assert_eq!(one.at.path, other.at.path);
        let refused = |answer: Result<(), String>| {
            let error = answer.unwrap_err();
            assert!(error.ends_with("is another chat's."), "{error}");
        };
        // Both begin at once.
        let ready = std::future::ready(());
        let made = test.begins(&one.at, Some(&one.own), ready).unwrap();
        refused(test.replies(&other).await);
        std::fs::write(&goes_on, "").unwrap();
        made.unwrap().await.unwrap();
        // One comes after the other, and is deleted before it.
        refused(test.replies(&other).await);
        assert!(test.create(second, &test.repo, None).await.is_err());
        test.remove(second, true, true).await.unwrap();
        assert!(test.record(second).is_none());
        assert!(Path::new(&one.at.path).join("app/main.txt").exists());
        test.replies(&one).await.unwrap();
        // Nor once the first is only yet to be made again.
        test.remove(first, true, false).await.unwrap();
        refused(test.replies(&other).await);
        assert!(test.create(second, &test.repo, None).await.is_err());
        assert!(!Path::new(&one.at.path).exists());
        test.replies(&one).await.unwrap();
    }

    /// Somebody takes the folder between the looks at it and git.
    #[tokio::test]
    async fn a_folder_that_came_in_between_is_not_cleared() {
        let Some(test) = Test::new() else { return };
        let id = id();
        let chat = test.chat(&id, &test.repo, None).await;
        let folder = Path::new(&chat.at.path);
        let new = New {
            environment_id: "e".into(),
            folder: chat.own.folder.clone(),
            called: named("fix-login", &id).unwrap(),
            id: id.clone(),
            branch: None,
            goes: Goes::In(test.base.clone()),
        };
        let (_, record) = plan(&test.records(), &Place::Here, new).await.unwrap();
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join("notes.txt"), "mine").unwrap();
        let error = add(&Place::Here, &test.base, &record).await.unwrap_err();
        assert_eq!(error, holds_else(&record.root));
        // Neither the chat's next reply nor its deletion takes it.
        let error = test.replies(&chat).await.unwrap_err();
        assert!(error.ends_with(&holds_else(&record.root)), "{error}");
        test.remove(&id, true, true).await.unwrap();
        assert!(folder.join("notes.txt").exists() && test.branches().is_empty());
    }

    /// Nothing is recorded of the worktree, and something else stands where the chat works.
    #[tokio::test]
    async fn a_reply_works_in_nothing_but_a_checkout_of_its_project() {
        let Some(test) = Test::new() else { return };
        let id = id();
        let chat = test.chat(&id, &test.repo.join("app"), None).await;
        let folder = Path::new(&chat.at.path);
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join("notes.txt"), "mine").unwrap();
        let refused = |answer: Result<(), String>| {
            let error = answer.unwrap_err();
            assert!(error.ends_with(&holds_else(&chat.at.path)), "{error}");
        };
        refused(test.replies(&chat).await);
        run(folder.parent().unwrap(), &["init", "--quiet"]);
        refused(test.replies(&chat).await);
        assert!(folder.join("notes.txt").exists() && test.branches().is_empty());
        // One that asked for no worktree is not asked about its folder.
        test.restore(&chat.at).await.unwrap();
    }

    #[tokio::test]
    async fn a_worktree_that_is_removed_as_it_is_made_goes_whole() {
        let Some(test) = Test::new() else { return };
        let goes_on = slow_checkout(&test);
        for forget in [true, false] {
            let _ = std::fs::remove_file(&goes_on);
            let id = id();
            let chat = test.chat(&id, &test.repo, None).await;
            let stopped = tokio::time::timeout(Duration::from_millis(50), test.replies(&chat));
            assert!(stopped.await.is_err());
            let (removed, ()) = tokio::join!(test.remove(&id, true, forget), async {
                tokio::time::sleep(Duration::from_millis(200)).await;
                std::fs::write(&goes_on, "").unwrap();
            });
            removed.unwrap();
            let folder = Path::new(&chat.at.path);
            assert!(!folder.exists() && test.branches().is_empty());
            // One whose chat stays is made for its next reply.
            assert_eq!(test.record(&id).is_some(), !forget);
            if !forget {
                test.replies(&chat).await.unwrap();
                assert!(folder.join("app/main.txt").exists());
            }
        }
    }

    #[tokio::test]
    async fn a_worktree_that_could_not_be_made_is_made_by_the_chats_next_reply() {
        let Some(test) = Test::new() else { return };
        let attributes = test.repo.join(".git/info/attributes");
        std::fs::write(&attributes, "app/main.txt filter=broken\n").unwrap();
        // What the filter left running works in the folder still as git gives up on it.
        let fails = "sleep 1.2 > /dev/null 2>&1 & false";
        run(&test.repo, &["config", "filter.broken.smudge", fails]);
        run(&test.repo, &["config", "filter.broken.required", "true"]);
        let id = id();
        let chat = test.chat(&id, &test.repo, None).await;
        let folder = Path::new(&chat.at.path);
        let says = "This chat's worktree could not be made. ";
        for _ in 0..2 {
            let error = test.replies(&chat).await.unwrap_err();
            assert!(error.starts_with(&format!("{says}Git:")), "{error}");
            assert!(test.record(&id).unwrap().removed && !folder.exists());
        }
        std::fs::remove_file(&attributes).unwrap();
        test.replies(&chat).await.unwrap();
        assert!(folder.join("app/main.txt").exists());
        assert_eq!(run(folder, &["branch", "--show-current"]), chat.own.branch);

        // What keeps one from being made at all is known before anything of it is.
        let second = super::tests::id();
        let chat = test.chat(&second, &test.repo, Some("later")).await;
        let error = test.replies(&chat).await.unwrap_err();
        assert_eq!(error, format!("{says}The branch later no longer exists."));
        assert!(test.record(&second).is_none() && test.making(&second).is_none());
        run(&test.repo, &["branch", "later"]);
        test.replies(&chat).await.unwrap();
        assert!(Path::new(&chat.at.path).join("app/main.txt").exists());
    }

    /// A request names the folder: none is made but where this app keeps them, under the name it gives
    /// the worktree of that id.
    #[tokio::test]
    async fn a_chats_worktree_goes_nowhere_else() {
        let Some(test) = Test::new() else { return };
        let id = id();
        let chat = test.chat(&id, &test.repo, None).await;
        let called = named("fix-login", &id).unwrap();
        let elsewhere = test.data.parent().unwrap().join(&called);
        let elsewhere = elsewhere.to_string_lossy().into_owned();
        let within = Place::Here.join(&chat.at.path, "app");
        let above = format!("{}/x/../../../{called}", test.base);
        for path in [&elsewhere, &within, &above] {
            let error = test.readies(&location(path), Some(&chat.own)).await;
            assert_eq!(
                error.unwrap_err(),
                format!("This chat's worktree could not be made. {path} is no place for this chat's worktree.")
            );
            assert!(!Path::new(path).exists());
        }
        // One that went on in another chat's worktree, on a branch of that, asks for none by it.
        for branch in ["main", "agent-studio/fix-login-000000", "agent-studio/-x"] {
            let own = Own {
                branch: branch.into(),
                ..chat.own.clone()
            };
            test.readies(&chat.at, Some(&own)).await.unwrap();
        }
        // Nor does one of its user's own worktrees.
        let own = Own {
            id: None,
            ..chat.own.clone()
        };
        test.readies(&chat.at, Some(&own)).await.unwrap();
        // The folder it was started in is gone, or in no repository.
        for folder in [test.repo.join("gone"), test.data.clone()] {
            let own = Own {
                folder: folder.to_string_lossy().into_owned(),
                ..chat.own.clone()
            };
            assert!(test.readies(&chat.at, Some(&own)).await.is_err());
        }
        assert!(!Path::new(&chat.at.path).exists() && test.branches().is_empty());
        assert!(all(&test.records()).is_empty());
    }

    /// Of a window's words and ids nothing leads out of the worktrees folder.
    #[test]
    fn a_worktree_is_called_after_its_chat() {
        // The same example as in src/lib/chat-worktrees.test.ts.
        let id = "3F2A9C1E-5b7d-4e21-9a40-c1d2e3f4a5b6";
        assert_eq!(named("fix-the-login", id).unwrap(), "fix-the-login-3f2a9c");
        for name in ["", "..", "a/b", "-x", "A b"] {
            assert!(named(name, id).is_err(), "{name}");
        }
        assert!(named("x", "../x").is_err());
    }

    /// The app ended while git made one, which goes on by itself, or ended with it.
    #[tokio::test]
    async fn what_an_app_that_ended_left_of_a_worktree_is_gone_on_with() {
        let Some(test) = Test::new() else { return };
        let id = id();
        let made = test.create(&id, &test.repo, None).await.unwrap();
        let (folder, place) = (PathBuf::from(&made.path), location(&made.path));
        let file = record_file(&test.records(), &id).unwrap();
        let ended = |record: Record| {
            let ended = Record {
                removed: true,
                making: true,
                ..record
            };
            save(&file, &ended).unwrap();
        };
        // Git finished it: it stays as it is, with the files that were yet to be copied, one of which
        // was half copied.
        ended(test.record(&id).unwrap());
        std::fs::write(folder.join("mine.txt"), "mine").unwrap();
        std::fs::remove_file(folder.join(".env")).unwrap();
        let half = PathBuf::from(beside(&made.path));
        std::fs::write(&half, "S").unwrap();
        // What somebody did there is told, and goes only with whoever was told.
        assert_eq!(test.held(&id).await.files, 1);
        let error = test.remove(&id, false, true).await.unwrap_err();
        assert!(error.contains("not committed"), "{error}");
        test.restore(&place).await.unwrap();
        assert!(folder.join("mine.txt").exists());
        let copied = std::fs::read_to_string(folder.join(".env")).unwrap();
        assert_eq!(
            copied,
            std::fs::read_to_string(test.repo.join(".env")).unwrap()
        );
        assert!(!half.exists());
        let record = test.record(&id).unwrap();
        assert!(!record.removed && !record.making);
        // Half of one is made anew: git keeps it locked until it checked everything out.
        ended(test.record(&id).unwrap());
        let asks = [
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "locked",
        ];
        let lock = run(&folder, &asks);
        // A program that works there, as git does, for a second and a half.
        let works = |does: &str| {
            let alias = format!("alias.works=!sleep 1.5; {does}");
            let mut git = std::process::Command::new("git");
            git.arg("-C").arg(&folder).args(["-c", &alias, "works"]);
            git.spawn().unwrap()
        };
        std::fs::write(&lock, "initializing").unwrap();
        // One git is still at is waited for, and stays.
        let mut git = works(&format!("rm '{}'", lock.replace('\\', "/")));
        test.restore(&place).await.unwrap();
        assert!(git.wait().unwrap().success() && folder.join("mine.txt").exists());
        ended(test.record(&id).unwrap());
        std::fs::write(&lock, "initializing").unwrap();
        std::fs::remove_file(folder.join("app/main.txt")).unwrap();
        let mut git = works("true");
        test.restore(&place).await.unwrap();
        assert!(
            git.try_wait().unwrap().is_some(),
            "nothing works there any more"
        );
        assert!(folder.join("app/main.txt").exists() && !folder.join("mine.txt").exists());
        assert_eq!(run(&folder, &["branch", "--show-current"]), made.branch);
        // So is one git had only begun with.
        ended(test.record(&id).unwrap());
        std::fs::remove_dir_all(&folder).unwrap();
        std::fs::create_dir(&folder).unwrap();
        test.restore(&place).await.unwrap();
        assert_eq!(run(&folder, &["status", "--porcelain"]), "");
        // Nothing is left of it with its chat.
        ended(test.record(&id).unwrap());
        std::fs::write(&half, "S").unwrap();
        test.remove(&id, false, true).await.unwrap();
        assert!(!folder.exists() && !half.exists() && test.branches().is_empty());
    }

    /// A chat stays without its worktree, and somebody puts something else where that was.
    #[tokio::test]
    async fn what_somebody_put_where_a_worktree_was_stays() {
        let Some(test) = Test::new() else { return };
        for making in [false, true] {
            let id = id();
            let made = test.create(&id, &test.repo, None).await.unwrap();
            let (folder, place) = (PathBuf::from(&made.path), location(&made.path));
            test.remove(&id, true, false).await.unwrap();
            // Also where the app ended as it made it again.
            let record = Record {
                making,
                ..test.record(&id).unwrap()
            };
            save(&record_file(&test.records(), &id).unwrap(), &record).unwrap();
            let refused = |error: String| {
                assert!(error.ends_with("holds something else now."), "{error}");
                assert!(folder.join("notes.txt").exists() && !folder.join(".env").exists());
            };
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("notes.txt"), "mine").unwrap();
            refused(test.restore(&place).await.unwrap_err());
            // Another repository is none of it either, though git answers there.
            run(&folder, &["init", "--quiet"]);
            refused(test.restore(&place).await.unwrap_err());
            // Nor is a worktree of this one that somebody made there themselves.
            std::fs::remove_dir_all(&folder).unwrap();
            let own = format!("own-{making}");
            run(
                &test.repo,
                &["worktree", "add", "-q", "-b", &own, &made.path],
            );
            std::fs::write(folder.join("notes.txt"), "mine").unwrap();
            refused(test.restore(&place).await.unwrap_err());
            // Also while git is at that one, which it says as it does of the app's own.
            let asks = [
                "rev-parse",
                "--path-format=absolute",
                "--git-path",
                "locked",
            ];
            std::fs::write(run(&folder, &asks), "initializing").unwrap();
            refused(test.restore(&place).await.unwrap_err());
            // And it is not removed with the chat.
            assert_eq!(test.held(&id).await, Held::default());
            test.remove(&id, true, true).await.unwrap();
            assert!(folder.join("notes.txt").exists() && test.record(&id).is_none());
            assert_eq!(run(&folder, &["branch", "--show-current"]), own);
        }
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
        let (id, makings) = (id(), Makings::default());
        let made = chat(&place, &base, &id, folder.clone(), Some("topic")).await;
        let at = made.at.path.clone();
        let comes = || {
            let known = std::future::ready(Ok(base.clone()));
            let places = (|| Ok(place.clone()), |_| known);
            readied(restored(
                &makings,
                &records,
                (&made.at, Some(&made.own)),
                places,
            ))
        };
        assert_eq!(
            at,
            format!("{base}/repo/fix-login-{}/app", &id.replace('-', "")[..6])
        );
        comes().await.unwrap();
        assert_eq!(
            shell(&format!("cat {at}/a.txt {at}/../.env; ls {base}/repo")),
            format!("topic\nS=1\nfix-login-{}", &id.replace('-', "")[..6])
        );
        let Ok(branches::Switched::Elsewhere { path }) =
            branches::switch(&place, &folder, &made.own.branch, None).await
        else {
            panic!("expected the chat's worktree")
        };
        assert_eq!(path, at);
        shell(&format!("echo more > {at}/more.txt"));
        let record = read(&record_file(&records, &id).unwrap()).unwrap().unwrap();
        assert_eq!(inspect(&record).await.unwrap().files, 1);
        let removes = |discard, forget| {
            let asked = Removal { discard, forget };
            remove(&makings, &records, &base, "e", &id, asked)
        };
        assert!(removes(false, true).await.is_err());
        removes(true, false).await.unwrap();
        comes().await.unwrap();
        assert_eq!(shell(&format!("cat {at}/a.txt")), "topic");
        // As one git finished after the app ended.
        let record = read(&record_file(&records, &id).unwrap()).unwrap().unwrap();
        let ended = Record {
            removed: true,
            making: true,
            ..record
        };
        save(&record_file(&records, &id).unwrap(), &ended).unwrap();
        shell(&format!("echo mine > {at}/mine.txt"));
        comes().await.unwrap();
        assert_eq!(shell(&format!("cat {at}/mine.txt")), "mine");
        // As one git was only half way through, which it says itself.
        save(&record_file(&records, &id).unwrap(), &ended).unwrap();
        shell(&format!(
            "cd {at} && rm a.txt && printf initializing > $(git rev-parse --path-format=absolute --git-path locked)"
        ));
        // While a program works there it is waited for.
        let mut works = std::process::Command::new("wsl.exe")
            .args(["--distribution", &distribution, "--cd", "~", "--exec"])
            .args(["bash", "-c"])
            .arg(format!(
                "cd {at} && touch {root}/begun && sleep 2 && touch {root}/over"
            ))
            .spawn()
            .unwrap();
        shell(&format!("until [ -e {root}/begun ]; do sleep 0.1; done"));
        comes().await.unwrap();
        shell(&format!("test -e {root}/over"));
        assert!(works.wait().unwrap().success());
        assert_eq!(shell(&format!("cat {at}/a.txt")), "topic");
        assert_eq!(shell(&format!("ls {at}")), "a.txt");
        // What somebody puts where it was stays, and an empty folder is in nobody's way.
        removes(true, false).await.unwrap();
        shell(&format!("mkdir -p {at} && echo other > {at}/mine.txt"));
        let refused = comes().await.unwrap_err();
        assert!(refused.ends_with("holds something else now."), "{refused}");
        assert_eq!(shell(&format!("cat {at}/mine.txt")), "other");
        let top = ended.root.clone();
        shell(&format!("rm -rf {top} && mkdir {top}"));
        comes().await.unwrap();
        assert_eq!(shell(&format!("cat {at}/a.txt")), "topic");
        removes(true, true).await.unwrap();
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

    /// The app from what a window reads of a folder to the reply that works in its chat's worktree.
    #[tokio::test]
    async fn the_app_has_a_chats_worktree_there_for_its_reply() {
        let Some(test) = Test::new() else { return };
        let theater = crate::sends::tests::Theater::open();
        theater.save(&[], |_| {});
        let (app, place) = (theater.app.clone(), theater.computer.clone());
        let folder = test.repo.join("app").to_string_lossy().into_owned();
        let id = id();
        let asks = |request| manage(app.clone(), place.clone(), request);
        let read = asks(Request::Branches {
            path: folder.clone(),
        });
        let read = read.await.unwrap();
        assert_eq!(read["current"], "main");
        let called = named("fix-login", &id).unwrap();
        let end = |end: &str| read["apart"][end].as_str().unwrap().to_owned();
        let path = format!("{}{called}{}", end("before"), end("after"));
        assert!(Path::new(&path).starts_with(theater.data.path()), "{path}");
        let at = |path: &str| serde_json::json!({"computerId": place, "environmentId": place, "path": path});
        let request = |chat: &str, path: &str, worktree: serde_json::Value| {
            serde_json::from_value::<crate::providers::RunRequest>(serde_json::json!({
                "runId": super::tests::id(), "conversationId": chat, "messages": [],
                "agent": {"provider": "claude", "model": "", "instructions": ""},
                "location": at(path), "worktree": worktree,
            }))
            .unwrap()
        };
        let own = |id: &str, called: &str| {
            serde_json::json!({"id": id, "folder": folder, "branch": format!("{BRANCHES}{called}"),
                "base": "main"})
        };

        // Whoever reads the chat's folder before its reply asked for the worktree waits for that.
        assert!(is_to_come(&app, &place, &path).await);
        assert!(!is_to_come(&app, &place, &folder).await);
        let reads = asks(Request::Branches { path: path.clone() });
        let replies = async {
            tokio::time::sleep(Duration::from_millis(150)).await;
            let asked = request(&id, &path, own(&id, &called));
            let made = crate::worktrees::for_reply(&app, &asked).unwrap();
            made.await.unwrap().unwrap().unwrap()
        };
        let (read, told) = tokio::join!(reads, replies);
        assert_eq!(read.unwrap()["current"], format!("{BRANCHES}{called}"));
        assert!(told.contains("started from main"), "{told}");
        assert!(!is_to_come(&app, &place, &path).await);
        // A reply that says nothing of it, as another device's of before 2.0.5, finds it too.
        let untold = |chat: &str, path: &str| {
            let asked = request(chat, path, serde_json::Value::Null);
            crate::worktrees::for_reply(&app, &asked).unwrap()
        };
        assert_eq!(untold(&id, &path).await.unwrap().unwrap(), Some(told));
        let gone = Request::Remove {
            id,
            discard: true,
            forget: true,
        };
        asks(gone).await.unwrap();
        assert!(!Path::new(&path).exists() && test.branches().is_empty());
        // Where none was made yet, the chat itself says what it asked for.
        let id = super::tests::id();
        let called = named("fix-login", &id).unwrap();
        let path = format!("{}{called}{}", end("before"), end("after"));
        let chat = serde_json::json!({
            "id": id, "title": "Fix the login", "settings": {"provider": "claude", "model": ""},
            "createdAt": "2026-12-28T12:00:00.000Z", "updatedAt": "2026-12-28T12:00:00.000Z",
            "location": at(&path), "worktree": own(&id, &called), "messages": [],
        });
        theater.save(&[chat], |_| {});
        let told = untold(&id, &path).await.unwrap().unwrap().unwrap();
        assert!(told.contains(&called), "{told}");
        assert!(Path::new(&path).join("main.txt").exists());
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
