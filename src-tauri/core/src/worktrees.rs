//! Git worktrees that keep the runs of a comparison apart (docs/promises/worktrees.md). Each run of the
//! same task works in a worktree of its own, made from one snapshot of the chosen folder that holds
//! its uncommitted and untracked files, so every run starts from what the user sees and none
//! touches another's files or the folder itself. Worktrees live in this app's data, never in the
//! repository, where a dev server that watches it would react to them, each on a branch of its own.
//! The host records the worktrees it made, so a window names a comparison and a run, never a path.
//! The branch or worktree a chat starts in is in `branches` and `chats` (docs/promises/worktrees.md).
//! On this computer's own system the user can keep new worktrees in a folder of their own instead, on
//! a disk with room for them (Settings → Worktrees), and none starts that cannot fit (`room`). Chats
//! can have worktrees by turns (`slots`), what is a chat's own stays with it as its worktree goes
//! (`own_files`), and those of finished chats go (`tending`; docs/decisions/worktrees-by-turns.md).
//! What else is known of a chat's folder by its git is here too: its files (`files`) and its pull
//! requests on GitHub (`pulls`).
mod branches;
pub mod chats;
pub mod files;
mod guests;
mod index;
pub mod making;
mod marks;
pub mod names;
mod own_files;
pub mod pulls;
mod room;
mod seen;
mod slots;
mod submodules;
pub mod tending;
#[cfg(windows)]
mod watchers;

use crate::memories::files::as_written;
use seen::LOOKING;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

const VERSION: u32 = 1;
const NOT_A_REPOSITORY: &str = "Compare needs a git repository, or Standalone.";
/// The folder the user chose for new worktrees, in app data.
const SETTING: &str = "worktree-folder.json";
/// The folder made in the one the user chose, which holds everything this app makes there.
const MADE: &str = "agent-studio-worktrees";
/// The snapshot commit is git's object, written by no one: it names this app as its author.
const AUTHOR: [&str; 4] = [
    "-c",
    "user.name=Agent Studio",
    "-c",
    "user.email=agent-studio@localhost",
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Record {
    version: u32,
    environment_id: String,
    /// The WSL distribution the folder is in; none on this computer's own system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    distribution: Option<String>,
    /// The folder the comparison started in.
    source: String,
    /// The repository's top folder, and the chosen folder's place in it, such as `app/`.
    top: String,
    prefix: String,
    snapshot: String,
    worktrees: Vec<Tree>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Tree {
    root: String,
    branch: String,
    /// Whether this app made its folder and branch, which neither existed before: only then
    /// does removing it remove them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    made: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    removed: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Created {
    pub snapshot: String,
    pub worktrees: Vec<Worktree>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Worktree {
    /// Where the run works: the worktree's own copy of the chosen folder.
    pub path: String,
    pub branch: String,
}

/// A file a run changed, from the snapshot to what its worktree holds now.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub path: String,
    /// added, modified, deleted or changed (its type).
    pub status: String,
}

/// Has git take paths longer than Windows takes from most programs: worktrees sit deeper than the
/// repositories they are of.
const LONG: [&str; 2] = ["-c", "core.longpaths=true"];

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Place {
    /// This computer's own system.
    Here,
    /// A WSL distribution this computer manages.
    Wsl(String),
}

impl Place {
    fn of(record: &Record) -> Self {
        record.distribution.clone().map_or(Place::Here, Place::Wsl)
    }
    fn join(&self, base: &str, rest: &str) -> String {
        let rest = rest.trim_matches('/');
        if rest.is_empty() {
            return base.to_string();
        }
        match self {
            Place::Here => Path::new(base)
                .join(rest.replace('/', std::path::MAIN_SEPARATOR_STR))
                .to_string_lossy()
                .into_owned(),
            Place::Wsl(_) => format!("{}/{rest}", base.trim_end_matches('/')),
        }
    }
    /// A path git reported, as this place's own programs write it.
    fn native(&self, path: &str) -> String {
        if cfg!(windows) && *self == Place::Here {
            path.replace('/', "\\")
        } else {
            path.to_string()
        }
    }
    /// Whether two paths name one folder.
    fn is_same(&self, one: &str, other: &str) -> bool {
        self.inside(one, other) && self.inside(other, one)
    }
    /// Whether `path` is `root` or a folder inside it.
    fn inside(&self, path: &str, root: &str) -> bool {
        match self {
            Place::Here => {
                let fold = |p: &str| {
                    let p = as_written(p).replace('\\', "/");
                    let p = p.trim_end_matches('/').to_string();
                    if cfg!(windows) {
                        p.to_lowercase()
                    } else {
                        p
                    }
                };
                let (path, root) = (fold(path), fold(root));
                path == root || path.starts_with(&format!("{root}/"))
            }
            Place::Wsl(_) => {
                let root = root.trim_end_matches('/');
                path == root || path.starts_with(&format!("{root}/"))
            }
        }
    }
}

fn command(place: &Place, program: &str, env: &[(&str, &str)]) -> tokio::process::Command {
    let mut command = match place {
        Place::Here => {
            let mut command = tokio::process::Command::new(program);
            command.envs(env.iter().copied());
            command
        }
        Place::Wsl(distribution) => {
            let mut command = tokio::process::Command::new("wsl.exe");
            command.args(["--distribution", distribution, "--cd", "~", "--exec", "env"]);
            command.args(env.iter().map(|(k, v)| format!("{k}={v}")));
            command.arg(program);
            command
        }
    };
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    command
        .kill_on_drop(true)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// Runs git in `dir` and returns its output. Git never asks for anything here. `env`: what else its environment has, and by a
/// name with a dot what one of its settings is for just this.
pub(crate) async fn git(
    place: &Place,
    dir: &str,
    args: &[&str],
    env: &[(&str, &str)],
    input: Option<Vec<u8>>,
) -> Result<Vec<u8>, String> {
    let (settings, mut env): (Vec<_>, Vec<_>) =
        env.iter().partition(|(name, _)| name.contains('.'));
    let settings = settings.iter().map(|(name, is)| format!("{name}={is}"));
    env.push(("GIT_TERMINAL_PROMPT", "0"));
    // What git answers is read here, and shown in the app's own language.
    env.push(("LANGUAGE", "en"));
    let mut command = command(place, "git", &env);
    command
        .args(
            LONG.iter()
                .filter(|_| cfg!(windows) && *place == Place::Here),
        )
        .args(settings.flat_map(|own| ["-c".to_owned(), own]))
        .arg("-C")
        .arg(dir)
        .args(args)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    let mut child = command.spawn().map_err(|error| {
        match (place, error.kind()) {
            (Place::Here, std::io::ErrorKind::NotFound) => "Git is not installed on this computer.",
            (Place::Wsl(_), std::io::ErrorKind::NotFound) => "WSL is not available.",
            _ => "Cannot start Git.",
        }
        .to_string()
    })?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        // Written beside the read of git's answer, which a large patch could otherwise block.
        tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            let _ = stdin.write_all(&input).await;
        });
    }
    let output = child
        .wait_with_output()
        .await
        .map_err(|_| "Git stopped unexpectedly.")?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    if matches!(place, Place::Wsl(_)) && output.status.code() == Some(127) {
        return Err("Git is not installed in this WSL distribution.".into());
    }
    Err(git_error(&output.stderr))
}

async fn text(
    place: &Place,
    dir: &str,
    args: &[&str],
    env: &[(&str, &str)],
) -> Result<String, String> {
    let output = git(place, dir, args, env, None).await?;
    Ok(String::from_utf8(output)
        .map_err(|_| "Git answered with unreadable text.")?
        .trim_end_matches(['\n', '\r'])
        .to_string())
}

/// What a failure says when the disk git writes to is full.
const DISK_FULL: &str = "Git: No space left on device.";
/// How many of git's reasons a failure names before it counts the rest.
const REASONS: usize = 3;

/// Git's own reasons: its `fatal:` and `error:` lines, else its first line. Git names each file it
/// could not write, so a disk that filled up says so once, and a long list names its first reasons
/// and counts the rest.
fn git_error(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    if text.contains("No space left on device") {
        return DISK_FULL.into();
    }
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let reasons: Vec<&str> = lines
        .iter()
        .filter_map(|line| {
            line.strip_prefix("fatal:")
                .or_else(|| line.strip_prefix("error:"))
                .map(str::trim)
        })
        .collect();
    let reasons = if reasons.is_empty() {
        lines.into_iter().take(1).collect()
    } else {
        reasons
    };
    let more = reasons.len().saturating_sub(REASONS);
    let mut reason: String = reasons[..reasons.len().min(REASONS)]
        .join("; ")
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    if more > 0 {
        reason.push_str(&format!("; and {more} more"));
    }
    if reason.is_empty() {
        "Git failed.".into()
    } else {
        format!("Git: {reason}")
    }
}

/// What a script prints that runs in a distribution, which reads each of `over` from its input, with a NUL behind it. None
/// where it failed, or the distribution did not answer: what is printed then are Windows' own words.
async fn asks(distribution: &str, script: &str, args: &[&str], over: &[String]) -> Option<String> {
    let mut command = command(&Place::Wsl(distribution.into()), "bash", &[]);
    command.args(["-c", script, "bash"]).args(args);
    command.stdin(Stdio::piped());
    let mut child = command.spawn().ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        let over: String = over.iter().map(|own| format!("{own}\0")).collect();
        // Written beside the read of what it prints, which a long list could otherwise block.
        tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            let _ = stdin.write_all(over.as_bytes()).await;
        });
    }
    let output = child.wait_with_output().await.ok()?;
    let said = output.status.success().then_some(output.stdout)?;
    String::from_utf8(said).ok()
}

/// Runs a program other than git in a WSL distribution, and tells whether it succeeded.
async fn wsl_run(distribution: &str, program: &str, args: &[&str]) -> bool {
    let mut command = command(&Place::Wsl(distribution.into()), program, &[]);
    command.args(args).stdin(Stdio::null());
    command
        .output()
        .await
        .map(|output| output.status.success())
        .unwrap_or(false)
}

async fn exists(place: &Place, path: &str) -> bool {
    match place {
        Place::Here => Path::new(path).exists(),
        Place::Wsl(distribution) => wsl_run(distribution, "test", &["-e", path]).await,
    }
}

/// Whether somebody deleted the folder `path`. One whose whole disk is not there now is another matter.
async fn is_gone(place: &Place, path: &str) -> bool {
    if exists(place, path).await {
        return false;
    }
    let mut within = names::within(path);
    while let Some(folder) = within {
        if exists(place, &folder).await {
            return !has_disks(&folder);
        }
        // One that is a link leads to somewhere that is not there now, as one in which a disk is mounted does.
        if slots::is_link(place, &folder).await {
            return false;
        }
        within = names::within(&folder);
    }
    false
}

/// Whether disks have their folders in `folder` on another system than Windows, or it is that of one, which is there without
/// its disk as well.
fn has_disks(folder: &str) -> bool {
    let names: Vec<&str> = folder.split('/').filter(|own| !own.is_empty()).collect();
    matches!(
        names[..],
        ["Volumes" | "media" | "mnt"]
            | ["media" | "mnt", _]
            | ["run", "media"]
            | ["run", "media", _]
    )
}

async fn is_file(place: &Place, path: &str) -> bool {
    match place {
        Place::Here => Path::new(path).is_file(),
        Place::Wsl(distribution) => wsl_run(distribution, "test", &["-f", path]).await,
    }
}

/// Whether a folder holds nothing but the file by which git knows a worktree.
async fn holds_nothing(place: &Place, path: &str) -> bool {
    match place {
        Place::Here => std::fs::read_dir(path).is_ok_and(|all| {
            let mut names = all.map(|own| own.map(|own| own.file_name()));
            names.all(|name| name.is_ok_and(|name| name == ".git"))
        }),
        Place::Wsl(distribution) => {
            const LOOKS: &str = r#"[ -z "$(ls -A -- "$1" | grep -vxF .git)" ]"#;
            wsl_run(distribution, "sh", &["-c", LOOKS, "sh", path]).await
        }
    }
}

/// What a small file says, where it is there.
async fn contents(place: &Place, path: &str) -> Option<String> {
    match place {
        Place::Here => std::fs::read_to_string(path).ok(),
        Place::Wsl(_) => {
            let mut command = command(place, "cat", &[]);
            command.arg("--").arg(path).stdin(Stdio::null());
            let output = command.output().await.ok()?;
            let said = output.status.success().then_some(output.stdout)?;
            String::from_utf8(said).ok()
        }
    }
}

/// Makes the folder `path`, and tells whether it did: not where there is one already, whoever made that.
async fn make_folder(place: &Place, path: &str) -> Result<bool, ()> {
    match place {
        Place::Here => {
            let path = Path::new(path);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|_| ())?;
            }
            match std::fs::create_dir(path) {
                Ok(()) => Ok(true),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
                Err(_) => Err(()),
            }
        }
        Place::Wsl(distribution) => {
            const MAKES: &str = r#"mkdir -p -- "$(dirname -- "$1")" && mkdir -- "$1""#;
            if wsl_run(distribution, "sh", &["-c", MAKES, "sh", path]).await {
                return Ok(true);
            }
            match exists(place, path).await {
                true => Ok(false),
                false => Err(()),
            }
        }
    }
}

/// Whether two paths lead to one folder, there or yet to come, as where one of them goes through a link.
async fn is_one(place: &Place, one: &str, other: &str) -> bool {
    if place.is_same(one, other) {
        return true;
    }
    match place {
        Place::Here => {
            let real = |path: &str| {
                let path = Path::new(path);
                let within = std::fs::canonicalize(path.parent()?).ok()?;
                Some(within.join(path.file_name()?))
            };
            real(one).is_some_and(|one| real(other) == Some(one))
        }
        Place::Wsl(distribution) => {
            const LOOKS: &str =
                r#"one=$(readlink -f -- "$1") && [ "$one" = "$(readlink -f -- "$2")" ]"#;
            wsl_run(distribution, "sh", &["-c", LOOKS, "sh", one, other]).await
        }
    }
}

/// Whether git's name `known` of a worktree is that of the one at `root`, which the app may name by another way there.
async fn is_that(place: &Place, known: &str, root: &str) -> bool {
    let called = |path: &str| path.rsplit(['/', '\\']).next().map(str::to_lowercase);
    called(known) == called(root) && is_one(place, known, root).await
}

/// Whether somebody has the folder `path` itself open, as a shell of Git for Windows has the one it stands in. Windows moves
/// that all the same, and only that.
#[cfg(windows)]
fn is_open(path: &str) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::{
        Foundation::ERROR_SHARING_VIOLATION, Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS,
    };
    let mut alone = std::fs::OpenOptions::new();
    alone.read(true).share_mode(0);
    let opened = alone.custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(path);
    let refused = Some(ERROR_SHARING_VIOLATION as i32);
    opened.is_err_and(|error| error.raw_os_error() == refused)
}

/// Whether a program works in the folder `path` or below it, or has a file there open or in its memory or runs from it, as
/// far as Linux and macOS tell. Windows moves none of these, which tells by itself, but for a folder that only is open.
async fn is_in_use(place: &Place, path: &str) -> bool {
    // Both tell of folders by their real paths. Only Linux has /proc, and every Mac comes with lsof. One listing of all
    // is a moment's work, where a program for each file would take seconds.
    const LOOKS: &str = r#"
root=$(cd -- "$1" && pwd -P) || exit 1
if [ -d /proc/self ]; then
    ls -l /proc/[0-9]*/cwd /proc/[0-9]*/exe /proc/[0-9]*/fd 2>/dev/null | sed -n 's/^l.* -> \//\//p'
    sed -n 's/^[^/]*\//\//p' /proc/[0-9]*/maps 2>/dev/null
else
    lsof -nP -F n 2>/dev/null | sed -n 's/^n//p'
fi | ROOT="$root/" awk 'index($0 "/", ENVIRON["ROOT"]) == 1 { is_in = 1; exit } END { exit !is_in }'"#;
    #[cfg(windows)]
    if *place == Place::Here {
        watchers::end(path).await;
        return is_open(path);
    }
    let mut command = command(place, "sh", &[]);
    command.args(["-c", LOOKS, "sh", path]).stdin(Stdio::null());
    let output = command.output().await;
    output.is_ok_and(|output| output.status.success())
}

/// Removes a folder that holds nothing, and no other.
async fn remove_empty(place: &Place, path: &str) -> bool {
    match place {
        Place::Here => std::fs::remove_dir(path).is_ok(),
        Place::Wsl(distribution) => wsl_run(distribution, "rmdir", &["--", path]).await,
    }
}

/// Gives a file or folder another name, where nothing has that yet. Windows moves no folder a program works in.
async fn rename(place: &Place, from: &str, to: &str) -> bool {
    match place {
        Place::Here => std::fs::symlink_metadata(to).is_err() && std::fs::rename(from, to).is_ok(),
        Place::Wsl(distribution) => {
            const MOVES: &str = r#"[ ! -e "$2" ] && [ ! -L "$2" ] && mv -T -- "$1" "$2""#;
            wsl_run(distribution, "sh", &["-c", MOVES, "sh", from, to]).await
        }
    }
}

/// Where a folder is for the moment in which it is looked whether a program works in it.
fn looking(path: &str) -> String {
    format!("{path}.looking")
}

/// Whether the folder `path` is there. The checkout that has this `mark` is put back where it was being looked at as the app
/// ended. Whatever else is called so is somebody's.
async fn is_left(place: &Place, path: &str, mark: Option<&str>) -> bool {
    exists(place, path).await
        || is_aside(place, path, mark).await && rename(place, &looking(path), path).await
}

/// Whether the checkout that has this `mark` and belongs at `path` lies aside.
async fn is_aside(place: &Place, path: &str, mark: Option<&str>) -> bool {
    let looking = looking(path);
    match mark {
        Some(mark) => marks::read(place, &looking).await == marks::Says::Mark(mark.into()),
        // One an earlier app made has none, but git still has it where it was.
        None => match marks::place_of(place, &looking).await {
            Some(own) => is_one(place, &own, path).await,
            None => false,
        },
    }
}

/// Puts a folder that stepped aside for a moment back. Whoever looked at it in between lets go of it soon.
async fn comes_back(place: &Place, from: &str, to: &str) -> bool {
    for _ in 0..300 {
        if rename(place, from, to).await {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    false
}

/// Has git tell of the files of a worktree that lies at `at` for a moment, by `kept`, the folder it keeps of
/// that itself: by the file in the worktree that leads there, it would write down where that is now.
fn aside_by<'a>(kept: &'a str, at: &'a str) -> Vec<(&'a str, &'a str)> {
    let it: [(&str, &str); 2] = [("GIT_DIR", kept), ("GIT_WORK_TREE", at)];
    [&it[..], &LOOKING].concat()
}

/// Removes the folder at `root`, following no link out of it: git's own removal leaves a folder
/// that holds a junction, as a chat may make one to share installed packages. Whole or not at
/// all: one a program still uses cannot be moved aside on Windows, and stays as it is.
async fn take_away(place: &Place, base: &str, root: &str) -> bool {
    clears_asides(place, base, root).await
        && (!exists(place, root).await || takes(place, base, root, root).await)
}

/// What a folder is called while it is removed, beside where it was: before some letters that tell since when, in
/// milliseconds since 1970, and others that nobody calls anything by.
const REMOVING: &str = ".removing-";
const LETTERS: usize = 32;
const SINCE: usize = 12;

/// Where the folder at `root` is while it is removed.
fn removing(root: &str) -> String {
    let own = uuid::Uuid::new_v4().simple().to_string();
    let own = &own[..LETTERS - SINCE];
    format!("{root}{REMOVING}{:0SINCE$x}{own}", slots::now())
}

/// Since when the folder that is called so is on its way out, where the app called it that: `letters` stand at its end.
fn since(letters: &str) -> Option<u64> {
    let is_one = |own: u8| matches!(own, b'0'..=b'9' | b'a'..=b'f');
    if letters.len() != LETTERS || !letters.bytes().all(is_one) {
        return None;
    }
    let since = u64::from_str_radix(&letters[..SINCE], 16).ok()?;
    (since <= slots::now()).then_some(since)
}

/// Whether no file in the folder `path` was made or written after that moment, as far as can be told: whoever came to one
/// that was on its way out left it there.
async fn is_untouched(place: &Place, path: &str, since: u64) -> bool {
    if let Place::Wsl(distribution) = place {
        const LOOKS: &str =
            r#"[ -z "$(find "$1" ! -type d -newermt "@$2" -print -quit || echo unread)" ]"#;
        let since = format!("{}.{:03}", since / 1000, since % 1000);
        return wsl_run(distribution, "bash", &["-c", LOOKS, "bash", path, &since]).await;
    }
    // Of one that was written just before that, the system may tell the same moment.
    let since = std::time::UNIX_EPOCH + Duration::from_millis(since + 1);
    let mut left = vec![PathBuf::from(path)];
    let work = move || -> std::io::Result<bool> {
        while let Some(folder) = left.pop() {
            for entry in std::fs::read_dir(folder)? {
                let entry = entry?;
                if entry.file_type()?.is_dir() {
                    left.push(entry.path());
                    continue;
                }
                let own = entry.metadata()?;
                let written = own.modified()?;
                if written >= since || own.created().is_ok_and(|made| made >= since) {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    };
    let looked = crate::panics::spawn_blocking_tokio(work).await;
    looked.is_ok_and(|looked| looked.unwrap_or(false))
}

/// Removes the folder that lies at `from` and belongs at `root`: whole or not at all.
async fn takes(place: &Place, base: &str, from: &str, root: &str) -> bool {
    let aside = removing(root);
    made_here(place, base, from)
        && rename(place, from, &aside).await
        && remove_folder(place, base, &aside).await
}

/// Removes what is left of the folder at `root` where the app ended as it removed that. What somebody came to since stays.
async fn clears_asides(place: &Place, base: &str, root: &str) -> bool {
    let begins = format!("{root}{REMOVING}");
    let left: Vec<String> = match place {
        Place::Here => {
            let path = Path::new(&begins);
            let Some((within, name)) = path.parent().zip(path.file_name()) else {
                return true;
            };
            let name = name.to_string_lossy();
            let all = std::fs::read_dir(within).into_iter().flatten().flatten();
            let all = all.map(|own| own.file_name().to_string_lossy().into_owned());
            let all = all.filter_map(|own| own.strip_prefix(&*name).map(String::from));
            all.collect()
        }
        Place::Wsl(distribution) => {
            const LISTS: &str = r#"for own in "$1"*; do if [ -d "$own" ]; then printf '%s\0' "${own#"$1"}"; fi; done"#;
            let Some(said) = asks(distribution, LISTS, &[&begins], &[]).await else {
                return false;
            };
            said.split('\0').map(String::from).collect()
        }
    };
    let mut is_clear = true;
    for letters in left {
        let Some(since) = since(&letters) else {
            continue;
        };
        let own = format!("{begins}{letters}");
        if is_untouched(place, &own, since).await {
            is_clear &= remove_folder(place, base, &own).await;
        }
    }
    is_clear
}

/// Has a worktree lie where nobody comes to it any more, and tells where that is. It was looked at before, but whoever
/// worked in it until then may have written something last, which is found there.
async fn steps_aside(place: &Place, root: &str) -> Option<String> {
    let looking = looking(root);
    rename(place, root, &looking).await.then_some(looking)
}

/// Removes the worktree at `root` that lies `aside`, where it `goes`, and has it come back otherwise. Whether it went.
async fn ends(place: &Place, base: &str, (aside, root): (&str, &str), goes: bool) -> bool {
    let removing = removing(root);
    if goes && rename(place, aside, &removing).await {
        return remove_folder(place, base, &removing).await;
    }
    comes_back(place, aside, root).await;
    false
}

/// The folder the `repository` keeps of the worktree that was at `root`, which is not there any more.
async fn kept_of(place: &Place, repository: &str, root: &str) -> Option<String> {
    if let Place::Wsl(distribution) = place {
        const FINDS: &str = r#"
root=$(readlink -m -- "$2")
for own in "$1"/worktrees/*/; do
    said=$(cat -- "$own"gitdir 2>/dev/null) || continue
    case $said in /*) ;; *) said=$own$said ;; esac
    if [ "$(readlink -m -- "$(dirname -- "$said")")" = "$root" ]; then printf '%s' "${own%/}"; exit; fi
done"#;
        let kept = asks(distribution, FINDS, &[repository, root], &[]).await;
        return kept.filter(|kept| !kept.is_empty());
    }
    let all = std::fs::read_dir(Path::new(repository).join("worktrees"));
    for own in all.into_iter().flatten().flatten().map(|own| own.path()) {
        // It names the file by which the worktree names the repository.
        let said = std::fs::read_to_string(own.join("gitdir")).unwrap_or_default();
        let at = own.join(said.trim());
        let at = at.parent().map(Path::to_string_lossy).unwrap_or_default();
        if !said.is_empty() && is_one(place, &at, root).await {
            return Some(own.to_string_lossy().into_owned());
        }
    }
    None
}

/// Removes git's own record of the worktree at `root`, whose folder somebody took away, unless that holds what may be nowhere
/// else: a submodule, a file that is staged, a commit no branch has, what is begun there. It may stand somewhere else by now,
/// where it needs that record, and git lets go of it by itself later. One git was never through with holds nothing of
/// anybody's.
async fn forget_missing(place: &Place, repository: &str, root: &str) {
    let Some(kept) = kept_of(place, repository, root).await else {
        return;
    };
    let env = [("GIT_DIR", &*kept)];
    let loose = [
        "rev-list",
        "--count",
        "HEAD",
        "--not",
        "--branches",
        "--tags",
        "--remotes",
        "--",
    ];
    let holds: Vec<String> = [submodules::KEPT]
        .iter()
        .chain(&chats::BEGUN)
        .map(|own| own.to_string())
        .collect();
    let (is_half, filled, is_staged, loose) = tokio::join!(
        chats::is_begun_by(place, &kept),
        submodules::filled(place, &kept, &holds),
        is_staged(place, repository, &kept),
        text(place, repository, &loose, &env)
    );
    let is_empty =
        filled.is_ok_and(|filled| filled.is_empty()) && !is_staged && loose.as_deref() == Ok("0");
    if is_half || is_empty {
        forget_worktree(place, repository, root).await;
    }
}

/// Whether something is staged that the commit has not, in the checkout of which git keeps the folder `kept`, or may be. Git is
/// asked in `dir`, which may have a file called HEAD.
async fn is_staged(place: &Place, dir: &str, kept: &str) -> bool {
    // Whoever has git tell nothing of a submodule may have staged one all the same.
    let asked = [
        "diff-index",
        "--cached",
        "--quiet",
        "--ignore-submodules=none",
        "HEAD",
        "--",
    ];
    let env = [&[("GIT_DIR", kept)][..], &LOOKING].concat();
    git(place, dir, &asked, &env, None).await.is_err()
}

/// Removes git's own record of the worktree at `root`, whose folder is gone. Never through a link, which would
/// be to a worktree that is there.
async fn forget_worktree(place: &Place, repository: &str, root: &str) {
    if slots::is_link(place, root).await {
        return;
    }
    if !exists(place, root).await {
        let args = ["worktree", "remove", "--force", "--force", root];
        let _ = git(place, repository, &args, &[], None).await;
        return;
    }
    // Somebody made one of theirs there since.
    if is_file(place, &place.join(root, ".git")).await {
        return;
    }
    // What stands there is what stayed of its chat, or somebody else's. Git takes that for a worktree that is broken, and
    // keeps its record: only that goes, as git removes one itself.
    match place {
        Place::Here => {
            let (repository, root) = (PathBuf::from(repository), PathBuf::from(root));
            let forgets = move || forget_record(&repository, &root);
            let _ = crate::panics::spawn_blocking_tokio(forgets).await;
        }
        Place::Wsl(distribution) => {
            const FORGETS: &str = r#"
for own in "$1"/worktrees/*/; do
    said=$(cat "$own"gitdir 2>/dev/null) || continue
    case $said in /*) ;; *) said=$own$said ;; esac
    if [ "$(readlink -f -- "$(dirname -- "$said")")" = "$(readlink -f -- "$2")" ]; then rm -rf -- "$own"; fi
done"#;
            wsl_run(distribution, "sh", &["-c", FORGETS, "sh", repository, root]).await;
        }
    }
}

/// Removes the folder in which the `repository` keeps its record of the worktree at `root`.
fn forget_record(repository: &Path, root: &Path) {
    let Ok(real) = std::fs::canonicalize(root) else {
        return;
    };
    let all = std::fs::read_dir(repository.join("worktrees"));
    for own in all.into_iter().flatten().flatten().map(|own| own.path()) {
        // It names the file by which the worktree names the repository.
        let said = std::fs::read_to_string(own.join("gitdir")).unwrap_or_default();
        let named = own.join(said.trim());
        let named = named.parent().filter(|_| !said.trim().is_empty());
        if named.is_some_and(|at| std::fs::canonicalize(at).is_ok_and(|at| at == real)) {
            let _ = std::fs::remove_dir_all(own);
        }
    }
}

async fn copy_file(place: &Place, from: &str, to: &str) -> bool {
    match place {
        Place::Here => std::fs::copy(from, to).is_ok(),
        Place::Wsl(distribution) => wsl_run(distribution, "cp", &["-f", "--", from, to]).await,
    }
}

async fn remove_file(place: &Place, path: &str) {
    match place {
        Place::Here => {
            let _ = std::fs::remove_file(path);
        }
        Place::Wsl(distribution) => {
            wsl_run(distribution, "rm", &["-f", "--", path]).await;
        }
    }
}

/// Whether `path` is a folder inside one this app keeps worktrees in: `base`, its own, or the one
/// it made in a folder its user chose, now or before.
fn made_here(place: &Place, base: &str, path: &str) -> bool {
    if path.split(['/', '\\']).any(|part| part == "..") {
        return false;
    }
    let within = |root: &str| place.inside(path, root) && !place.inside(root, path);
    within(base)
        || (*place == Place::Here
            && Path::new(path)
                .ancestors()
                .skip(1)
                .find(|folder| {
                    folder
                        .file_name()
                        .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(MADE))
                })
                .is_some_and(|folder| within(&folder.to_string_lossy())))
}

/// The top folder of the worktree `path` lies in, as far as the path tells by itself: in a folder this app
/// keeps worktrees in, each repository has one with those of its chats, and beside these lie those of
/// comparisons' runs. None for any other path.
fn worktree_of(app: &crate::App, place: &Place, path: &str) -> Option<String> {
    worktree_in(&records(app).ok()?, &app.config().identifier, place, path)
}

/// The same of the app `identifier`, whose own folder for them on this computer's system is `own`.
fn worktree_in(own: &Path, identifier: &str, place: &Place, path: &str) -> Option<String> {
    if path.split(['/', '\\']).any(|part| part == "..") {
        return None;
    }
    match place {
        Place::Here => {
            let keeps = |folder: &&Path| {
                let name = folder.file_name();
                name.is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(MADE))
                    || place.is_same(&folder.to_string_lossy(), &own.to_string_lossy())
            };
            let folders: Vec<&Path> = Path::new(path).ancestors().collect();
            let at = folders.iter().position(keeps)?;
            let root = folders[at.checked_sub(2).or(at.checked_sub(1))?];
            Some(root.to_string_lossy().into_owned())
        }
        Place::Wsl(_) => {
            let keeps = format!("/.local/share/{identifier}/worktrees/");
            let from = path.find(&keeps)? + keeps.len();
            let within = path[from..].trim_end_matches('/');
            let mut ends = within.match_indices('/').map(|(at, _)| from + at).skip(1);
            let end = ends.next().unwrap_or(from + within.len());
            (!within.is_empty()).then(|| path[..end].to_owned())
        }
    }
}

/// The place a chat works at and the worktree it works in, for one that works in any of the app's.
fn kept_at(app: &crate::App, location: &crate::folders::ChatLocation) -> Option<(Place, String)> {
    let place = crate::folders::environment_distribution(app, &location.environment_id).ok()?;
    let place = place.map_or(Place::Here, Place::Wsl);
    let root = worktree_of(app, &place, &location.path)?;
    Some((place, root))
}

/// Keeps the worktree a reply works in from being taken or removed for as long as this is held. Links may lead to others from
/// its folder: until that was looked at it may work in any (guests.rs).
pub fn hold(app: &crate::App, request: &crate::providers::RunRequest) -> Option<making::Hold> {
    let location = request.location.as_ref()?;
    let place = crate::folders::environment_distribution(app, &location.environment_id).ok()?;
    let place = place.map_or(Place::Here, Place::Wsl);
    let named = worktree_of(app, &place, &location.path);
    let hold = making::Makings::of(app).hold(&location.environment_id, place, named);
    let chat = request.conversation_id.clone().unwrap_or_default();
    let noted = guests::notes(app.clone(), chat, location.clone(), hold.weak());
    crate::runtime::spawn(crate::panics::caught(async move {
        noted.await;
        Ok::<(), String>(())
    }));
    Some(hold)
}

/// A path Windows tells of, as its own programs write it.
fn written(path: &Path) -> String {
    as_written(&path.to_string_lossy())
}

/// The path `path` of this computer's own system by its real names, whatever links are on the way. None where nothing is
/// there.
fn real(path: &str) -> Option<String> {
    Some(written(&std::fs::canonicalize(path).ok()?))
}

/// Where `path` goes on this computer's own system: by each link on the way, and last where it ends, all by their real
/// names. Also where nothing is there for now, by the links that are. None where that cannot be told. `plain`: folders that
/// are known to be there and no links.
fn ways(path: &str, plain: &mut HashSet<PathBuf>) -> Option<Vec<String>> {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    use std::path::Component;
    // The disk a path is on, and the names from there, the first of them last.
    let parts = |path: &Path| {
        let (mut from, mut names) = (PathBuf::new(), Vec::new());
        for part in path.components() {
            match part {
                Component::Prefix(_) | Component::RootDir => from.push(part),
                Component::CurDir => {}
                Component::ParentDir | Component::Normal(_) => {
                    names.push(part.as_os_str().to_owned())
                }
            }
        }
        names.reverse();
        (from, names)
    };
    // By the real names of what is there, and then by these.
    let real = |there: &Path, names: PathBuf| {
        let there = std::fs::canonicalize(there).ok()?;
        Some(written(
            &there
                .components()
                .chain(names.components())
                .collect::<PathBuf>(),
        ))
    };
    let (mut there, mut left) = parts(&std::path::absolute(as_written(path)).ok()?);
    // What is not there is told by its names.
    let (mut absent, mut ways, mut links) = (PathBuf::new(), Vec::new(), 0);
    if std::fs::symlink_metadata(&there).is_err() {
        return Some(vec![as_written(path)]);
    }
    while let Some(name) = left.pop() {
        if name == ".." {
            if !absent.pop() {
                there.pop();
            }
            continue;
        }
        let next = there.join(&name);
        if !absent.as_os_str().is_empty() {
            absent.push(name);
            continue;
        }
        if plain.contains(&next) {
            there = next;
            continue;
        }
        let is_link = match std::fs::symlink_metadata(&next) {
            Ok(own) => own.file_type().is_symlink(),
            Err(error) if matches!(error.kind(), NotFound | NotADirectory) => {
                absent.push(name);
                continue;
            }
            Err(_) => return None,
        };
        let to = match is_link {
            true => std::fs::read_link(&next).ok()?,
            false => PathBuf::new(),
        };
        // A disk that is mounted in a folder is no link.
        if !is_link || to.to_string_lossy().starts_with(r"\\?\Volume{") {
            plain.insert(next.clone());
            there = next;
            continue;
        }
        // So many lead to each other in a circle, as systems count.
        links += 1;
        if links > 40 {
            return None;
        }
        ways.push(real(
            &there,
            [&name].into_iter().chain(left.iter().rev()).collect(),
        )?);
        let to = there.join(PathBuf::from(written(&to)));
        let (from, mut names) = parts(&std::path::absolute(to).ok()?);
        left.append(&mut names);
        there = from;
    }
    ways.push(real(&there, absent)?);
    Some(ways)
}

/// Removes a folder this app made for worktrees, and nothing outside the folders it keeps them in.
async fn remove_folder(place: &Place, base: &str, path: &str) -> bool {
    if !made_here(place, base, path) {
        return false;
    }
    match place {
        Place::Here => {
            let path = PathBuf::from(path);
            crate::panics::spawn_blocking_tokio(move || std::fs::remove_dir_all(path).is_ok())
                .await
                .unwrap_or(false)
        }
        Place::Wsl(distribution) => wsl_run(distribution, "rm", &["-rf", "--", path]).await,
    }
}

struct Snapshot {
    top: String,
    prefix: String,
    commit: String,
}

/// A commit of everything `folder`'s repository holds now, uncommitted and untracked files
/// included, made through an index of its own so the user's index, stash and files stay as
/// they are. Ignored files stay out, as git leaves them out.
async fn snapshot(place: &Place, folder: &str) -> Result<Snapshot, String> {
    let top = text(place, folder, &["rev-parse", "--show-toplevel"], &[])
        .await
        .map_err(|error| {
            if error.starts_with("Git: not a git repository") || error.contains("not a git") {
                NOT_A_REPOSITORY.to_string()
            } else {
                error
            }
        })?;
    if top.is_empty() {
        return Err(NOT_A_REPOSITORY.into());
    }
    let prefix = text(place, folder, &["rev-parse", "--show-prefix"], &[]).await?;
    let head = text(
        place,
        &top,
        &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"],
        &[],
    )
    .await
    .ok()
    .filter(|head| !head.is_empty());
    let git_path = |name: String| {
        let top = top.clone();
        async move {
            text(
                place,
                &top,
                &["rev-parse", "--path-format=absolute", "--git-path", &name],
                &[],
            )
            .await
        }
    };
    let index = git_path("index".into()).await?;
    let temporary = git_path(format!(
        "agent-studio-snapshot-{}.index",
        uuid::Uuid::new_v4().simple()
    ))
    .await?;
    // Starting from the user's index only spares git rereading unchanged files; an empty
    // repository has none.
    if exists(place, &index).await {
        copy_file(place, &index, &temporary).await;
    }
    let env = [("GIT_INDEX_FILE", temporary.as_str())];
    let staged = async {
        git(place, &top, &["add", "--all"], &env, None).await?;
        text(place, &top, &["write-tree"], &env).await
    }
    .await;
    remove_file(place, &temporary).await;
    let tree = staged?;
    let mut args = AUTHOR.to_vec();
    args.extend([
        "commit-tree",
        &tree,
        "-m",
        "Agent Studio comparison snapshot",
    ]);
    if let Some(head) = &head {
        args.extend(["-p", head]);
    }
    let commit = text(place, &top, &args, &[]).await?;
    Ok(Snapshot {
        top,
        prefix,
        commit,
    })
}

/// The paths of the files `include` copies, each ended by a NUL.
async fn included(place: &Place, top: &str) -> Result<Vec<u8>, String> {
    let list = place.join(top, ".worktreeinclude");
    if !exists(place, &list).await {
        return Ok(Vec::new());
    }
    let asked = [
        "ls-files",
        "-z",
        "--others",
        "--ignored",
        "--exclude-from=.worktreeinclude",
    ];
    git(place, top, &asked, &[], None).await
}

/// Files the repository's `.worktreeinclude` names that git leaves out of its commits (such as
/// `.env`), copied from the checkout at `top` into each new worktree, as Claude Code copies them
/// into its own. A file a worktree has already stays its own.
async fn include(place: &Place, top: &str, roots: Vec<String>) -> Result<(), String> {
    let files = included(place, top).await?;
    if files.is_empty() {
        return Ok(());
    }
    match place {
        Place::Here => {
            let top = PathBuf::from(top);
            crate::panics::spawn_blocking_tokio(move || copy_included(&top, &roots, &files))
                .await
                .map_err(|_| "Cannot copy the files .worktreeinclude names.")?
        }
        Place::Wsl(_) => {
            let script = crate::wsl::embedded_script(include_str!("worktree-include.sh"));
            let mut command = command(place, "bash", &[]);
            // `command` ends with `env bash`: the script and its arguments follow as data.
            command
                .args(["-c", &script, "agent-studio", top])
                .args(&roots)
                .stdin(Stdio::piped());
            let mut child = command
                .spawn()
                .map_err(|_| "Cannot copy the files .worktreeinclude names.")?;
            if let Some(mut stdin) = child.stdin.take() {
                tokio::spawn(async move {
                    use tokio::io::AsyncWriteExt;
                    let _ = stdin.write_all(&files).await;
                });
            }
            let output = child
                .wait_with_output()
                .await
                .map_err(|_| "Cannot copy the files .worktreeinclude names.")?;
            if output.status.success() {
                Ok(())
            } else {
                Err("Cannot copy the files .worktreeinclude names.".into())
            }
        }
    }
}

fn copy_included(top: &Path, roots: &[String], files: &[u8]) -> Result<(), String> {
    for name in files.split(|b| *b == 0).filter(|name| !name.is_empty()) {
        let Ok(name) = std::str::from_utf8(name) else {
            continue;
        };
        let relative = Path::new(name);
        if relative.is_absolute()
            || relative
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            continue;
        }
        let source = top.join(relative);
        // Links are skipped, as Claude Code skips them: one could lead out of the repository.
        match std::fs::symlink_metadata(&source) {
            Ok(meta) if meta.file_type().is_file() => {}
            _ => continue,
        }
        for root in roots {
            let target = Path::new(root).join(relative);
            if target.exists() {
                continue;
            }
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|_| format!("Cannot copy {name} into a worktree."))?;
            }
            copy_whole(&source, root, &target)
                .map_err(|_| format!("Cannot copy {name} into a worktree."))?;
        }
    }
    Ok(())
}

/// Where a file is copied to first that goes to the worktree at `root`, as worktree-include.sh has it.
fn beside(root: &str) -> String {
    format!("{root}.copying")
}

/// Copies a file to `target` in the worktree at `root` so that no half of it is ever there, whatever ends
/// the app meanwhile: it is written beside the worktree, on the same disk, and moved in whole.
fn copy_whole(source: &Path, root: &str, target: &Path) -> std::io::Result<()> {
    let beside = beside(root);
    let copied = std::fs::copy(source, &beside).and_then(|_| std::fs::rename(&beside, target));
    if copied.is_err() {
        let _ = std::fs::remove_file(&beside);
    }
    copied
}

fn record_file(records: &Path, comparison_id: &str) -> Result<PathBuf, String> {
    let id = uuid::Uuid::parse_str(comparison_id).map_err(|_| "Invalid comparison id")?;
    Ok(records.join(format!("{id}.json")))
}

fn read(file: &Path) -> Result<Option<Record>, String> {
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("Cannot read this comparison's worktrees.".into()),
    };
    let record: Record = serde_json::from_slice(&bytes)
        .map_err(|_| "This comparison's record of its worktrees is invalid; it was kept.")?;
    if record.version != VERSION {
        return Err("This comparison's worktrees were made by another release.".into());
    }
    Ok(Some(record))
}

fn save(file: &Path, record: &Record) -> Result<(), String> {
    let folder = file
        .parent()
        .ok_or("Cannot save this comparison's worktrees.")?;
    let mut temporary = tempfile::NamedTempFile::new_in(folder)
        .map_err(|_| "Cannot save this comparison's worktrees.")?;
    std::io::Write::write_all(
        &mut temporary,
        &serde_json::to_vec_pretty(record)
            .map_err(|_| "Cannot save this comparison's worktrees.")?,
    )
    .map_err(|_| "Cannot save this comparison's worktrees.")?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|_| "Cannot save this comparison's worktrees.")?;
    temporary
        .persist(file)
        .map_err(|_| "Cannot save this comparison's worktrees.")?;
    Ok(())
}

fn data(app: &crate::App) -> Result<PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map_err(|_| "Cannot locate the app data directory".into())
}

fn records(app: &crate::App) -> Result<PathBuf, String> {
    Ok(data(app)?.join("worktrees"))
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Setting {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
}

/// The folder the user chose for new worktrees of this computer's own system, if they chose one.
fn chosen(data: &Path) -> Option<String> {
    let bytes = std::fs::read(data.join(SETTING)).ok()?;
    serde_json::from_slice::<Setting>(&bytes)
        .ok()?
        .folder
        .filter(|folder| !folder.is_empty())
}

/// The folder this app keeps worktrees in within the one its user chose, which may be it.
fn made_in(folder: &str) -> String {
    let named = Path::new(folder)
        .file_name()
        .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(MADE));
    if named {
        folder.to_string()
    } else {
        Place::Here.join(folder, MADE)
    }
}

/// Where new worktrees of this computer's own system go, as Settings shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    /// The folder the user chose, when they chose one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chosen: Option<String>,
    /// The folder they go in.
    pub path: String,
}

pub async fn folder(app: &crate::App) -> Result<Folder, String> {
    let chosen = chosen(&data(app)?);
    let path = match &chosen {
        Some(folder) => made_in(folder),
        None => records(app)?.to_string_lossy().into_owned(),
    };
    Ok(Folder { chosen, path })
}

/// Keeps new worktrees of this computer's own system in `folder`, or in app data again without
/// one. Worktrees made before stay where they are.
pub async fn set_folder(app: crate::App, folder: Option<String>) -> Result<Folder, String> {
    set_folder_at(&data(&app)?, folder).await?;
    self::folder(&app).await
}

async fn set_folder_at(data: &Path, folder: Option<String>) -> Result<(), String> {
    let folder = folder
        .map(|folder| folder.trim().to_string())
        .filter(|folder| !folder.is_empty());
    if let Some(folder) = &folder {
        crate::folders::validate_path(folder, !cfg!(windows))?;
        let path = PathBuf::from(folder);
        if !crate::panics::spawn_blocking_tokio(move || path.is_dir())
            .await
            .unwrap_or(false)
        {
            return Err("This folder is not there.".into());
        }
        // A checkout's own files would hold the worktrees, and its snapshots copy them.
        if text(&Place::Here, folder, &["rev-parse", "--show-toplevel"], &[])
            .await
            .is_ok_and(|top| !top.is_empty())
        {
            return Err("This folder is in a git repository.".into());
        }
    }
    const FAILED: &str = "Cannot save the worktrees folder.";
    let file = data.join(SETTING);
    let Some(folder) = folder else {
        return match std::fs::remove_file(&file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(FAILED.into()),
            _ => Ok(()),
        };
    };
    std::fs::create_dir_all(data).map_err(|_| FAILED)?;
    let bytes = serde_json::to_vec_pretty(&Setting {
        folder: Some(folder),
    })
    .map_err(|_| FAILED)?;
    let mut temporary = tempfile::NamedTempFile::new_in(data).map_err(|_| FAILED)?;
    std::io::Write::write_all(&mut temporary, &bytes).map_err(|_| FAILED)?;
    temporary.as_file().sync_all().map_err(|_| FAILED)?;
    temporary.persist(&file).map_err(|_| FAILED)?;
    Ok(())
}

/// Where new worktrees of a place go: in the folder its user chose for them on this computer's own
/// system, else where `base` keeps them.
async fn new_base(app: &crate::App, place: &Place) -> Result<String, String> {
    if *place == Place::Here {
        if let Some(folder) = chosen(&data(app)?) {
            return Ok(made_in(&folder));
        }
    }
    base(app, place).await
}

/// Where a place keeps this app's worktrees: app data here, and the app's own folder in a WSL
/// distribution's home. Those made in a folder the user chose are removed from there as well
/// (`made_here`).
async fn base(app: &crate::App, place: &Place) -> Result<String, String> {
    match place {
        Place::Here => Ok(records(app)?.to_string_lossy().into_owned()),
        Place::Wsl(distribution) => {
            let mut command = command(place, "printenv", &[]);
            command.arg("HOME").stdin(Stdio::null());
            let output = command
                .output()
                .await
                .map_err(|_| "Cannot reach this WSL distribution.")?;
            let home = String::from_utf8(output.stdout).unwrap_or_default();
            let home = home.trim_end_matches(['\n', '\r']);
            if !output.status.success() || !home.starts_with('/') {
                return Err(format!("Cannot find the home folder in {distribution}."));
            }
            Ok(format!(
                "{}/.local/share/{}/worktrees",
                home.trim_end_matches('/'),
                app.config().identifier
            ))
        }
    }
}

/// Makes `count` worktrees of `path`'s repository for a comparison, each from one snapshot.
pub async fn create(
    app: crate::App,
    environment_id: String,
    path: String,
    comparison_id: String,
    count: u32,
) -> Result<Created, String> {
    let distribution = crate::folders::environment_distribution(&app, &environment_id)?;
    crate::folders::validate_path(&path, distribution.is_some() || !cfg!(windows))?;
    if path.is_empty() {
        return Err(NOT_A_REPOSITORY.into());
    }
    let place = distribution.clone().map_or(Place::Here, Place::Wsl);
    let base = new_base(&app, &place).await?;
    create_at(
        &records(&app)?,
        &base,
        place,
        environment_id,
        path,
        &comparison_id,
        count,
    )
    .await
}

async fn create_at(
    records: &Path,
    base: &str,
    place: Place,
    environment_id: String,
    path: String,
    comparison_id: &str,
    count: u32,
) -> Result<Created, String> {
    if count == 0 {
        return Err("A comparison needs at least one run.".into());
    }
    let file = record_file(records, comparison_id)?;
    std::fs::create_dir_all(records).map_err(|_| "Cannot prepare the worktrees folder.")?;
    if file.exists() {
        return Err("This comparison already has its worktrees.".into());
    }
    let snapshot = snapshot(&place, &path).await?;
    room::check(
        &place,
        &snapshot.top,
        &snapshot.commit,
        u64::from(count),
        base,
    )
    .await?;
    let short = &comparison_id.replace('-', "")[..8];
    let mut record = Record {
        version: VERSION,
        environment_id,
        distribution: match &place {
            Place::Here => None,
            Place::Wsl(distribution) => Some(distribution.clone()),
        },
        source: path,
        top: snapshot.top,
        prefix: snapshot.prefix,
        snapshot: snapshot.commit,
        worktrees: (1..=count)
            .map(|n| Tree {
                root: place.join(base, &format!("{short}-{n}")),
                branch: format!("agent-studio/compare-{short}-{n}"),
                made: false,
                removed: false,
            })
            .collect(),
    };
    // Recorded before the first worktree, so Remove finds whatever a failure leaves.
    save(&file, &record)?;
    let made = async {
        for index in 0..record.worktrees.len() {
            let tree = record.worktrees[index].clone();
            // A folder or branch of that name is someone else's: nothing of it is touched.
            let branch = format!("refs/heads/{}", tree.branch);
            if exists(&place, &tree.root).await
                || git(
                    &place,
                    &record.top,
                    &["rev-parse", "--verify", "--quiet", &branch],
                    &[],
                    None,
                )
                .await
                .is_ok()
            {
                return Err(format!("{} or its branch already exists.", tree.root));
            }
            // Whatever the attempt leaves, even when it fails half way, is this app's.
            record.worktrees[index].made = true;
            save(&file, &record)?;
            let (branch, root) = (&*tree.branch, &*tree.root);
            let args = ["worktree", "add", "-b", branch, root, &record.snapshot];
            git(&place, &record.top, &args, &[], None).await?;
        }
        let roots = record.worktrees.iter().map(|t| t.root.clone()).collect();
        include(&place, &record.top, roots).await
    }
    .await;
    let _ = save(&file, &record);
    if let Err(error) = made {
        // A comparison that could not start leaves nothing behind.
        remove_trees(&place, base, &mut record).await;
        if record.worktrees.iter().all(|t| t.removed) {
            let _ = std::fs::remove_file(&file);
        } else {
            let _ = save(&file, &record);
        }
        return Err(error);
    }
    Ok(Created {
        snapshot: record.snapshot.clone(),
        worktrees: record
            .worktrees
            .iter()
            .map(|tree| Worktree {
                path: place.join(&tree.root, &record.prefix),
                branch: tree.branch.clone(),
            })
            .collect(),
    })
}

/// The files a run changed since the snapshot and, with `apply`, those changes put into the
/// folder the comparison started in, as uncommitted changes. A folder changed since the
/// snapshot in the same places refuses them whole, with git's reasons.
pub async fn changes(
    app: crate::App,
    comparison_id: String,
    run: usize,
    apply: bool,
) -> Result<Vec<Change>, String> {
    changes_at(&records(&app)?, &comparison_id, run, apply).await
}

async fn changes_at(
    records: &Path,
    comparison_id: &str,
    run: usize,
    apply: bool,
) -> Result<Vec<Change>, String> {
    let file = record_file(records, comparison_id)?;
    let record = read(&file)?.ok_or("This comparison has no worktrees on this computer.")?;
    let tree = record
        .worktrees
        .get(run)
        .filter(|tree| !tree.removed)
        .ok_or("This run's worktree was removed.")?;
    let place = Place::of(&record);
    let result = result_tree(&place, &tree.root).await?;
    let names = git(
        &place,
        &tree.root,
        &[
            "diff",
            "--name-status",
            "-z",
            "--no-renames",
            &record.snapshot,
            &result,
        ],
        &[],
        None,
    )
    .await?;
    let changes = parse_changes(&names);
    if !apply || changes.is_empty() {
        return Ok(changes);
    }
    let patch = git(
        &place,
        &tree.root,
        &[
            "diff",
            "--binary",
            "--full-index",
            "--no-renames",
            &record.snapshot,
            &result,
        ],
        &[],
        None,
    )
    .await?;
    git(
        &place,
        &record.top,
        &["apply", "--whitespace=nowarn", "-"],
        &[],
        Some(patch),
    )
    .await?;
    Ok(changes)
}

/// The tree a worktree holds now, its uncommitted and untracked files included, read through an
/// index of its own so the worktree's own stays as the run left it.
async fn result_tree(place: &Place, root: &str) -> Result<String, String> {
    let git_path = |name: String| async move {
        text(
            place,
            root,
            &["rev-parse", "--path-format=absolute", "--git-path", &name],
            &[],
        )
        .await
    };
    let index = git_path("index".into()).await?;
    let temporary = git_path(format!(
        "agent-studio-result-{}.index",
        uuid::Uuid::new_v4().simple()
    ))
    .await?;
    if exists(place, &index).await {
        copy_file(place, &index, &temporary).await;
    }
    let env = [("GIT_INDEX_FILE", temporary.as_str())];
    let tree = async {
        git(place, root, &["add", "--all"], &env, None).await?;
        text(place, root, &["write-tree"], &env).await
    }
    .await;
    remove_file(place, &temporary).await;
    tree
}

fn parse_changes(output: &[u8]) -> Vec<Change> {
    let mut fields = output
        .split(|b| *b == 0)
        .filter(|field| !field.is_empty())
        .map(|field| String::from_utf8_lossy(field).into_owned());
    let mut changes = Vec::new();
    while let (Some(status), Some(path)) = (fields.next(), fields.next()) {
        let status = match status.chars().next() {
            Some('A') => "added",
            Some('D') => "deleted",
            Some('T') => "changed",
            _ => "modified",
        };
        changes.push(Change {
            path,
            status: status.into(),
        });
    }
    changes
}

/// Removes a comparison's worktrees and their branches. The changes in them go with them.
pub async fn remove(app: crate::App, comparison_id: String) -> Result<(), String> {
    let records = records(&app)?;
    let file = record_file(&records, &comparison_id)?;
    let Some(record) = read(&file)? else {
        return Ok(());
    };
    let base = base(&app, &Place::of(&record)).await?;
    remove_at(&records, &base, &comparison_id).await
}

async fn remove_at(records: &Path, base: &str, comparison_id: &str) -> Result<(), String> {
    let file = record_file(records, comparison_id)?;
    let Some(mut record) = read(&file)? else {
        return Ok(());
    };
    let place = Place::of(&record);
    let failed = remove_trees(&place, base, &mut record).await;
    if record.worktrees.iter().all(|tree| tree.removed) {
        std::fs::remove_file(&file).map_err(|_| "Cannot forget this comparison's worktrees.")?;
    } else {
        save(&file, &record)?;
    }
    failed.map_or(Ok(()), Err)
}

async fn remove_trees(place: &Place, base: &str, record: &mut Record) -> Option<String> {
    let mut failed = None;
    let top = record.top.clone();
    for tree in record.worktrees.iter_mut().filter(|tree| !tree.removed) {
        if !tree.made {
            tree.removed = true;
            continue;
        }
        if let Err(error) = git(
            place,
            &top,
            &["worktree", "remove", "--force", &tree.root],
            &[],
            None,
        )
        .await
        {
            // Never made, already gone, or holding what git will not remove (submodules): only
            // the folder this app made is left to remove.
            if exists(place, &tree.root).await && !remove_folder(place, base, &tree.root).await {
                failed.get_or_insert(error);
                continue;
            }
        }
        let _ = git(place, &top, &["worktree", "prune"], &[], None).await;
        let _ = git(place, &top, &["branch", "-D", &tree.branch], &[], None).await;
        tree.removed = true;
    }
    failed
}

/// What a reply learns of the worktree its chat works in, once that is there.
#[derive(Debug)]
pub struct Ready {
    /// What its agent reads about it.
    pub note: Option<String>,
    /// The names of its folder, where chats have such worktrees by turns.
    pub names: Option<std::sync::Arc<names::Names>>,
}

/// Has the worktree a reply's chat works in there, which is made beside whatever else the reply waits for
/// first, and answers what the reply learns about it. None for a chat that works in none of the app's.
pub fn for_reply(
    app: &crate::App,
    request: &crate::providers::RunRequest,
) -> Option<tokio::task::JoinHandle<Result<Ready, String>>> {
    let chat = request.conversation_id.as_deref();
    let chat = chat.filter(|_| request.tools_enabled())?;
    let location = request.location.clone()?;
    // One that works anywhere else has nothing to wait for, and there is nothing to tell of it.
    let (place, root) = kept_at(app, &location)?;
    // It is on its way from here on: whoever stops this reply and deletes its chat finds it so.
    let own = request.own_worktree.clone();
    let made = chats::restore(app, place, (&location, &root), own, chat);
    let app = app.clone();
    Some(crate::runtime::spawn(crate::panics::caught(async move {
        let made = match made {
            Ok(made) => made.await,
            Err(error) => Err(error),
        };
        made.map_err(chats::unmade)?;
        let data = data(&app)?;
        Ok(Ready {
            note: note(&data, &location).await,
            names: chats::names(&data, &location).map(std::sync::Arc::new),
        })
    })))
}

/// The folder a chat's programs work in: the worktree its own folder leads to, where it has one of those chats
/// have by turns, since what is built holds the name of the folder it was built in.
pub fn works_in(data: &Path, location: &crate::folders::ChatLocation) -> String {
    let names = chats::names(data, location);
    names.map_or_else(|| location.path.clone(), |names| names.real(&location.path))
}

/// The two names of the folder `location` tells of (names.rs), for whoever answers with paths a program found there:
/// what others keep of them has to name the chat's own.
pub fn names_of(data: &Path, location: &crate::folders::ChatLocation) -> Option<names::Names> {
    chats::names(data, location)
}

/// Where the folder `path` of the environment lies, for whoever kept it and runs a program there now: in the worktree
/// it leads to, where it is in the folder of a chat that has one of those chats have by turns.
pub fn lies(data: &Path, environment_id: &str, path: &str) -> String {
    let lies = chats::lies(data, environment_id, path).unwrap_or_else(|| path.to_owned());
    let reached = crate::folders::reached(Path::new(&lies));
    reached.to_string_lossy().into_owned()
}

/// Whether the folder `path`, as this computer reaches it, is a chat's own that leads to such a worktree now.
pub fn is_led(data: &Path, path: &str) -> bool {
    crate::folders::reached(Path::new(path)) != Path::new(path) || chats::is_led(data, path)
}

/// What a reply learns when it works in a worktree this app made, a comparison's or its chat's
/// own, read from this computer's record of them, never from the window.
async fn note(data: &Path, location: &crate::folders::ChatLocation) -> Option<String> {
    match comparison_note(data, location) {
        Some(note) => Some(note),
        None => chats::note(data, location).await,
    }
}

fn comparison_note(data: &Path, location: &crate::folders::ChatLocation) -> Option<String> {
    let records = data.join("worktrees");
    let (source, tree) = run_at(&records, &location.environment_id, &location.path)?;
    (!tree.removed).then(|| format!(
        "This conversation is one run of a comparison: the same task runs several times, each in a git worktree of its own. This one works on branch {}, made from a snapshot of {source} with its uncommitted changes. Keep all work in this worktree: don't push, merge, rebase or switch branches, and don't change {source} or other worktrees.",
        tree.branch
    ))
}

/// The same where the app keeps its records.
fn run_of(app: &crate::App, environment_id: &str, path: &str) -> Option<(String, Tree)> {
    run_at(&records(app).ok()?, environment_id, path)
}

/// The worktree a comparison's run works in at `path`, or did, with the folder that was compared.
fn run_at(records: &Path, environment_id: &str, path: &str) -> Option<(String, Tree)> {
    let entries = std::fs::read_dir(records).ok()?;
    let files = entries.flatten().map(|entry| entry.path());
    files
        .filter(|file| file.extension().and_then(|e| e.to_str()) == Some("json"))
        .filter_map(|file| read(&file).ok().flatten())
        .filter(|record| record.environment_id == environment_id)
        .find_map(|record| {
            let place = Place::of(&record);
            let mut trees = record.worktrees.into_iter();
            let own = trees.find(|tree| place.inside(path, &tree.root))?;
            Some((record.source, own))
        })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(super) fn git_available() -> bool {
        std::process::Command::new("git")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    }

    /// Its folder is there without it on Linux, and on a Mac the one all of them are in.
    #[test]
    fn a_folder_that_would_be_a_disk_s_says_nothing_of_what_is_on_that() {
        for own in [
            "/Volumes",
            "/mnt",
            "/mnt/work/",
            "/media/me",
            "/run/media/me",
        ] {
            assert!(has_disks(own), "{own}");
        }
        for own in [
            "/",
            "/Volumes/Work",
            "/mnt/work/trees",
            "/home/mnt",
            "C:",
            r"C:\mnt",
        ] {
            assert!(!has_disks(own), "{own}");
        }
    }

    /// As git is that goes on with a checkout though the app ended.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_program_at_work_in_a_folder_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let within = dir.path().join("fix/app");
        for folder in [&within, &dir.path().join("fi")] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let is_used = |name: &str| {
            let path = dir.path().join(name).to_string_lossy().into_owned();
            async move { is_in_use(&Place::Here, &path).await }
        };
        assert!(!is_used("fix").await);
        let mut sleeps = std::process::Command::new("sleep");
        let mut works = sleeps.arg("60").current_dir(&within).spawn().unwrap();
        assert!(is_used("fix").await && !is_used("fi").await);
        works.kill().unwrap();
        works.wait().unwrap();
        assert!(!is_used("fix").await);
        // One that writes there from somewhere else.
        let log = std::fs::File::create(within.join("active.log")).unwrap();
        assert!(is_used("fix").await && !is_used("fi").await);
        drop(log);
        assert!(!is_used("fix").await);
    }

    /// Has a rebase stop before its first step, by what every system has: a Mac's `sed` takes other options.
    pub(super) const STOPS: &str =
        "sequence.editor=f() { { echo break; cat \"$1\"; } > \"$1.new\" && \
         mv \"$1.new\" \"$1\"; }; f";

    pub(super) fn run(dir: &Path, args: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=Test", "-c", "user.email=test@localhost"])
            .args(["-c", "core.autocrlf=false", "-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_string()
    }

    /// A repository with a commit, a staged change, an unstaged change, an untracked file, an
    /// ignored file and an ignored file .worktreeinclude names.
    pub(super) fn repository() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("project");
        std::fs::create_dir_all(repo.join("app")).unwrap();
        run(&repo, &["init", "-q"]);
        run(&repo, &["config", "core.autocrlf", "false"]);
        std::fs::write(repo.join(".gitignore"), "build/\n.env\n").unwrap();
        std::fs::write(repo.join(".worktreeinclude"), ".env\n").unwrap();
        std::fs::write(repo.join("app/main.txt"), "one\n").unwrap();
        std::fs::write(repo.join("app/staged.txt"), "staged\n").unwrap();
        run(&repo, &["add", "-A"]);
        run(&repo, &["commit", "-q", "-m", "first"]);
        std::fs::write(repo.join("app/staged.txt"), "staged twice\n").unwrap();
        run(&repo, &["add", "app/staged.txt"]);
        std::fs::write(repo.join("app/main.txt"), "one\ntwo\n").unwrap();
        std::fs::write(repo.join("app/new.txt"), "untracked\n").unwrap();
        std::fs::create_dir_all(repo.join("build")).unwrap();
        std::fs::write(repo.join("build/out.bin"), "ignored").unwrap();
        std::fs::write(repo.join(".env"), "SECRET=kept-local\n").unwrap();
        (dir, repo)
    }

    /// Makes a hook of the repository's own fail.
    pub(super) fn failing_hook(repo: &Path, name: &str) {
        hook(repo, name, "exit 1");
    }

    /// Has a hook of the repository's own run `script`.
    pub(super) fn hook(repo: &Path, name: &str, script: &str) {
        let hook = repo.join(".git/hooks").join(name);
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        std::fs::write(&hook, format!("#!/bin/sh\n{script}\n")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    pub(super) fn location(path: &str) -> crate::folders::ChatLocation {
        serde_json::from_value(serde_json::json!({
            "computerId": uuid::Uuid::new_v4().to_string(),
            "environmentId": "e",
            "path": path,
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn runs_start_from_what_the_folder_holds_and_leave_it_alone() {
        if !git_available() {
            return;
        }
        let (dir, repo) = repository();
        let status_before = run(&repo, &["status", "--porcelain"]);
        let records = dir.path().join("data").join("worktrees");
        let base = records.to_string_lossy().into_owned();
        let id = uuid::Uuid::new_v4().to_string();
        let created = create_at(
            &records,
            &base,
            Place::Here,
            "e".into(),
            repo.join("app").to_string_lossy().into_owned(),
            &id,
            2,
        )
        .await
        .unwrap();
        assert_eq!(created.worktrees.len(), 2);
        for worktree in &created.worktrees {
            // The chosen folder inside the repository maps to the same folder in each worktree.
            let folder = Path::new(&worktree.path);
            assert!(folder.ends_with("app"), "{}", worktree.path);
            assert_eq!(
                std::fs::read_to_string(folder.join("main.txt")).unwrap(),
                "one\ntwo\n"
            );
            assert_eq!(
                std::fs::read_to_string(folder.join("staged.txt")).unwrap(),
                "staged twice\n"
            );
            assert_eq!(
                std::fs::read_to_string(folder.join("new.txt")).unwrap(),
                "untracked\n"
            );
            let top = folder.parent().unwrap();
            assert!(!top.join("build").exists());
            // .worktreeinclude brings what git ignores.
            assert_eq!(
                std::fs::read_to_string(top.join(".env")).unwrap(),
                "SECRET=kept-local\n"
            );
            assert!(worktree.branch.starts_with("agent-studio/compare-"));
        }
        // The user's own folder, index and staged state are untouched.
        assert_eq!(run(&repo, &["status", "--porcelain"]), status_before);
        assert_eq!(
            run(&repo, &["diff", "--cached", "--name-only"]),
            "app/staged.txt"
        );
        assert!(!run(&repo, &["branch", "--list", "agent-studio/*"]).is_empty());

        // The note a run's reply reads names its own branch.
        let told = note(
            records.parent().unwrap(),
            &location(&created.worktrees[1].path),
        )
        .await
        .unwrap();
        assert!(told.contains(&created.worktrees[1].branch), "{told}");
        assert!(note(
            records.parent().unwrap(),
            &location(&repo.to_string_lossy())
        )
        .await
        .is_none());

        // Run 1 edits, adds and deletes files; nothing changed in run 2.
        let first = Path::new(&created.worktrees[0].path);
        std::fs::write(first.join("main.txt"), "one\ntwo\nthree\n").unwrap();
        std::fs::write(first.join("added.txt"), "added\n").unwrap();
        std::fs::remove_file(first.join("new.txt")).unwrap();
        let changes = changes_at(&records, &id, 0, false).await.unwrap();
        let mut seen: Vec<_> = changes
            .iter()
            .map(|c| (c.path.as_str(), c.status.as_str()))
            .collect();
        seen.sort();
        assert_eq!(
            seen,
            [
                ("app/added.txt", "added"),
                ("app/main.txt", "modified"),
                ("app/new.txt", "deleted"),
            ]
        );
        assert!(changes_at(&records, &id, 1, false)
            .await
            .unwrap()
            .is_empty());
        // Previewing changes nothing in the folder.
        assert_eq!(run(&repo, &["status", "--porcelain"]), status_before);

        // Applying puts the run's changes into the folder as uncommitted changes, leaving its
        // index as it was.
        changes_at(&records, &id, 0, true).await.unwrap();
        assert_eq!(
            std::fs::read_to_string(repo.join("app/main.txt")).unwrap(),
            "one\ntwo\nthree\n"
        );
        assert_eq!(
            std::fs::read_to_string(repo.join("app/added.txt")).unwrap(),
            "added\n"
        );
        assert!(!repo.join("app/new.txt").exists());
        assert_eq!(
            run(&repo, &["diff", "--cached", "--name-only"]),
            "app/staged.txt"
        );
        // Applying again refuses whole: the folder no longer matches the snapshot there.
        let error = changes_at(&records, &id, 0, true).await.unwrap_err();
        assert!(error.starts_with("Git:"), "{error}");

        // Removing takes the worktrees, their branches and the record.
        remove_at(&records, &base, &id).await.unwrap();
        for worktree in &created.worktrees {
            assert!(!Path::new(&worktree.path).exists());
        }
        assert!(run(&repo, &["branch", "--list", "agent-studio/*"]).is_empty());
        assert!(!record_file(&records, &id).unwrap().exists());
        assert!(note(
            records.parent().unwrap(),
            &location(&created.worktrees[0].path)
        )
        .await
        .is_none());
        // Removing again is nothing to do.
        remove_at(&records, &base, &id).await.unwrap();
    }

    #[tokio::test]
    async fn a_folder_outside_git_or_a_failed_worktree_leaves_nothing() {
        if !git_available() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        let records = dir.path().join("data").join("worktrees");
        let base = records.to_string_lossy().into_owned();
        let id = uuid::Uuid::new_v4().to_string();
        let error = create_at(
            &records,
            &base,
            Place::Here,
            "e".into(),
            plain.to_string_lossy().into_owned(),
            &id,
            2,
        )
        .await
        .unwrap_err();
        // A temporary folder can sit inside a repository of its own on a developer's machine.
        if error == NOT_A_REPOSITORY {
            assert!(!record_file(&records, &id).unwrap().exists());
        }

        // The second worktree's branch exists already: the first is removed again.
        let (_repo_dir, repo) = repository();
        let id = uuid::Uuid::new_v4().to_string();
        let short = &id.replace('-', "")[..8];
        run(
            &repo,
            &["branch", &format!("agent-studio/compare-{short}-2")],
        );
        let error = create_at(
            &records,
            &base,
            Place::Here,
            "e".into(),
            repo.to_string_lossy().into_owned(),
            &id,
            2,
        )
        .await
        .unwrap_err();
        assert!(error.contains("already exists"), "{error}");
        assert!(!Path::new(&base).join(format!("{short}-1")).exists());
        assert!(!record_file(&records, &id).unwrap().exists());
        assert!(run(
            &repo,
            &[
                "branch",
                "--list",
                &format!("agent-studio/compare-{short}-1")
            ]
        )
        .is_empty());
        // The branch that was there first is still there.
        assert!(!run(
            &repo,
            &[
                "branch",
                "--list",
                &format!("agent-studio/compare-{short}-2")
            ]
        )
        .is_empty());
    }

    /// The same inside a WSL distribution, through wsl.exe and the fixed copy script. Run with
    /// AGENT_STUDIO_TEST_WSL=<distribution> and `--ignored`; everything it makes is under /tmp.
    #[tokio::test]
    #[ignore = "needs a WSL distribution named by AGENT_STUDIO_TEST_WSL"]
    async fn wsl_runs_work_in_worktrees_inside_the_distribution() {
        let Ok(distribution) = std::env::var("AGENT_STUDIO_TEST_WSL") else {
            return;
        };
        let shell = |script: &str| {
            std::process::Command::new("wsl.exe")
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
                .unwrap()
        };
        let text =
            |output: std::process::Output| String::from_utf8_lossy(&output.stdout).into_owned();
        let root = format!(
            "/tmp/agent-studio-worktrees-{}",
            uuid::Uuid::new_v4().simple()
        );
        let setup = shell(&format!(
            "set -e; mkdir -p {root}/repo/app && cd {root}/repo && git init -q && git config user.email t@localhost && git config user.name T && printf 'one\\n' > app/a.txt && printf '.env\\n' > .gitignore && printf '.env\\n' > .worktreeinclude && git add -A && git commit -qm first && printf 'two\\n' >> app/a.txt && printf 'S=1\\n' > .env && printf 'new\\n' > app/new.txt"
        ));
        assert!(
            setup.status.success(),
            "{}",
            String::from_utf8_lossy(&setup.stderr)
        );
        let dir = tempfile::tempdir().unwrap();
        let records = dir.path().join("worktrees");
        let base = format!("{root}/worktrees");
        let id = uuid::Uuid::new_v4().to_string();
        // The room is read inside the distribution, the folder not made yet, and its checkout is
        // measured through wsl.exe.
        let wsl = Place::Wsl(distribution.clone());
        assert!(room::free(&wsl, &base).await.is_some_and(|free| free > 0));
        let measured = room::checkout(&wsl, &format!("{root}/repo"), "HEAD")
            .await
            .unwrap();
        assert_eq!(measured, 3 * 4096, "a.txt, .gitignore, .worktreeinclude");
        let created = create_at(
            &records,
            &base,
            Place::Wsl(distribution.clone()),
            "e".into(),
            format!("{root}/repo/app"),
            &id,
            2,
        )
        .await
        .unwrap();
        let first = &created.worktrees[0].path;
        assert_eq!(
            first,
            &format!("{base}/{}-1/app", &id.replace('-', "")[..8])
        );
        assert_eq!(
            text(shell(&format!(
                "cat {first}/a.txt {first}/new.txt {}/../.env",
                created.worktrees[1].path
            ))),
            "one\ntwo\nnew\nS=1\n"
        );
        assert!(shell(&format!("printf 'three\\n' >> {first}/a.txt"))
            .status
            .success());
        assert_eq!(
            changes_at(&records, &id, 0, true).await.unwrap(),
            [Change {
                path: "app/a.txt".into(),
                status: "modified".into()
            }]
        );
        assert_eq!(
            text(shell(&format!("cat {root}/repo/app/a.txt"))),
            "one\ntwo\nthree\n"
        );
        remove_at(&records, &base, &id).await.unwrap();
        assert_eq!(
            text(shell(&format!(
                "ls {base} | wc -l; git -C {root}/repo branch --list 'agent-studio/*' | wc -l"
            ))),
            "0\n0\n"
        );
        shell(&format!("rm -rf {root}"));
    }

    #[test]
    fn included_files_never_leave_the_repository() {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path().join("top");
        let root = dir.path().join("tree");
        std::fs::create_dir_all(top.join("config")).unwrap();
        std::fs::write(top.join("config/.env"), "a").unwrap();
        std::fs::write(dir.path().join("outside"), "b").unwrap();
        let roots = [root.to_string_lossy().into_owned()];
        copy_included(
            &top,
            &roots,
            b"config/.env\0../outside\0/etc/passwd\0missing\0",
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("config/.env")).unwrap(),
            "a"
        );
        // A file the worktree has already stays its own.
        std::fs::write(top.join("config/.env"), "changed").unwrap();
        copy_included(&top, &roots, b"config/.env\0").unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("config/.env")).unwrap(),
            "a"
        );
        // Only config/ was made: nothing outside the repository, nothing absolute, no missing file.
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
    }

    #[test]
    fn a_path_tells_which_worktree_it_lies_in() {
        let wsl = Place::Wsl("Ubuntu".into());
        let of = |path: &str| worktree_in(Path::new(""), "studio", &wsl, path);
        let kept = "/home/a/.local/share/studio/worktrees";
        let own = format!("{kept}/app/fix-1a2b3c");
        assert_eq!(of(&own).as_ref(), Some(&own));
        assert_eq!(of(&format!("{own}/")).as_ref(), Some(&own));
        assert_eq!(of(&format!("{own}/src/lib")).as_ref(), Some(&own));
        // A comparison's run lies beside the folders of repositories.
        let run = format!("{kept}/0a1b2c3d-1");
        assert_eq!(of(&run), Some(run));
        for other in [
            kept,
            "/home/a/app",
            "/home/a/.local/share/other/worktrees/app/fix",
            &format!("{kept}/app/../../fix"),
        ] {
            assert_eq!(of(other), None, "{other}");
        }
        // Here, also in a folder its user chose, now or before.
        let here = |parts: &[&str]| {
            let root = if cfg!(windows) { r"C:\" } else { "/" };
            parts
                .iter()
                .fold(PathBuf::from(root), |path, part| path.join(part))
        };
        let data = here(&["data", "worktrees"]);
        let of = |path: &Path| {
            let own = worktree_in(&data, "studio", &Place::Here, &path.to_string_lossy());
            own.map(PathBuf::from)
        };
        for kept in [data.clone(), here(&["trees", MADE])] {
            let own = kept.join("app").join("fix-1a2b3c");
            assert_eq!(of(&own), Some(own.clone()));
            assert_eq!(of(&own.join("src").join("lib")), Some(own));
            assert_eq!(of(&kept.join("0a1b2c3d-1")), Some(kept.join("0a1b2c3d-1")));
            assert_eq!(of(&kept), None);
        }
        assert_eq!(of(&here(&["code", "app"])), None);
    }

    #[test]
    fn places_join_and_contain_paths_as_their_system_does() {
        let wsl = Place::Wsl("Ubuntu".into());
        assert_eq!(wsl.join("/home/a/w/1", "app/"), "/home/a/w/1/app");
        assert_eq!(wsl.join("/home/a/w/1", ""), "/home/a/w/1");
        assert!(wsl.inside("/home/a/w/1/app", "/home/a/w/1"));
        assert!(!wsl.inside("/home/a/w/10", "/home/a/w/1"));
        assert!(Place::Here.inside(&Place::Here.join("/data/w/1", "src/app"), "/data/w/1"));
        assert!(!Place::Here.inside("/data/w/12", "/data/w/1"));
        // Also by the names Windows has for long ones.
        let long = [
            (r"\\?\D:\w\1\app", r"D:\w\1"),
            (r"D:\w\1", r"\\?\d:\w\1"),
            (r"\\?\UNC\server\w\1", r"\\server\w"),
        ];
        for (path, root) in long.into_iter().filter(|_| cfg!(windows)) {
            assert!(Place::Here.inside(path, root), "{path}");
        }
        assert_eq!(
            parse_changes(b"M\0a.txt\0A\0b c.txt\0D\0d.txt\0T\0e\0"),
            [
                Change {
                    path: "a.txt".into(),
                    status: "modified".into()
                },
                Change {
                    path: "b c.txt".into(),
                    status: "added".into()
                },
                Change {
                    path: "d.txt".into(),
                    status: "deleted".into()
                },
                Change {
                    path: "e".into(),
                    status: "changed".into()
                },
            ]
        );
        assert_eq!(
            git_error(
                b"hint: x\nerror: patch failed: a.txt:1\nerror: a.txt: patch does not apply\n"
            ),
            "Git: patch failed: a.txt:1; a.txt: patch does not apply"
        );
        assert_eq!(git_error(b""), "Git failed.");
    }

    #[test]
    fn git_names_a_full_disk_once_and_counts_long_lists() {
        // As git checks out until the disk is full: a line for each file it could not write.
        let mut full: String = (0..2000)
            .map(|n| format!("error: unable to write file art/{n}.png\n"))
            .collect();
        full.push_str(
            "error: unable to create file art/x.png: No space left on device\nfatal: could not reset index file to revision 'HEAD'.\n",
        );
        assert_eq!(git_error(full.as_bytes()), DISK_FULL);
        let many: String = (1..=5)
            .map(|n| format!("error: {n}.txt: patch does not apply\n"))
            .collect();
        assert_eq!(
            git_error(many.as_bytes()),
            "Git: 1.txt: patch does not apply; 2.txt: patch does not apply; 3.txt: patch does not apply; and 2 more"
        );
    }

    #[tokio::test]
    async fn a_comparison_that_cannot_fit_makes_nothing() {
        if !git_available() {
            return;
        }
        let (dir, repo) = repository();
        let status = run(&repo, &["status", "--porcelain"]);
        let records = dir.path().join("data").join("worktrees");
        let base = records.to_string_lossy().into_owned();
        let id = uuid::Uuid::new_v4().to_string();
        let _disk = room::Disk::with(4096, &base);
        let error = create_at(
            &records,
            &base,
            Place::Here,
            "e".into(),
            repo.to_string_lossy().into_owned(),
            &id,
            3,
        )
        .await
        .unwrap_err();
        assert!(
            error.starts_with("3 worktrees of this folder need ")
                && error.ends_with(
                    " has 1 MB free. Settings → Worktrees can keep new ones on another disk."
                ),
            "{error}"
        );
        // No record, worktree or branch, and the folder as it was.
        assert!(!record_file(&records, &id).unwrap().exists());
        assert_eq!(std::fs::read_dir(&records).unwrap().count(), 0);
        assert!(run(&repo, &["branch", "--list", "agent-studio/*"]).is_empty());
        assert_eq!(run(&repo, &["status", "--porcelain"]), status);
    }

    #[test]
    fn only_folders_made_for_worktrees_are_removed() {
        let base = if cfg!(windows) {
            r"C:\data\worktrees"
        } else {
            "/data/worktrees"
        };
        let inside = |path: &str| made_here(&Place::Here, base, path);
        assert!(inside(&Place::Here.join(base, "abcd1234-1")));
        assert!(!inside(base));
        assert!(!inside(
            &Place::Here.join(base, "abcd1234-1/../../elsewhere")
        ));
        // In the folder made in one the user chose, whatever the user chose now.
        let made = if cfg!(windows) {
            r"E:\work\agent-studio-worktrees"
        } else {
            "/mnt/e/work/agent-studio-worktrees"
        };
        assert!(inside(&Place::Here.join(made, "bluevox/fix-a1b2c3")));
        assert!(inside(
            &Place::Here.join(made, "bluevox/fix-a1b2c3.removing")
        ));
        assert!(!inside(made));
        assert!(!inside(if cfg!(windows) {
            r"E:\work\bluevox"
        } else {
            "/mnt/e/work/bluevox"
        }));
        // The folder made in a chosen one, unless the user chose such a folder itself.
        assert!(made_in(made).ends_with(MADE));
        assert_eq!(made_in(made), made);
        assert_eq!(
            made_in(if cfg!(windows) { r"E:\" } else { "/mnt/e" }),
            if cfg!(windows) {
                r"E:\agent-studio-worktrees"
            } else {
                "/mnt/e/agent-studio-worktrees"
            }
        );
        // WSL keeps its worktrees in its own folder alone.
        let wsl = Place::Wsl("Ubuntu".into());
        assert!(!made_here(
            &wsl,
            "/home/a/.local/share/x/worktrees",
            "/home/a/agent-studio-worktrees/b"
        ));
    }

    #[tokio::test]
    async fn the_chosen_folder_is_one_outside_every_repository() {
        if !git_available() {
            return;
        }
        let (dir, repo) = repository();
        let data = dir.path().join("data");
        let plain = dir.path().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        let path = |p: &Path| Some(p.to_string_lossy().into_owned());
        assert_eq!(
            set_folder_at(&data, path(&repo.join("app"))).await,
            Err("This folder is in a git repository.".into())
        );
        assert_eq!(
            set_folder_at(&data, path(&dir.path().join("missing"))).await,
            Err("This folder is not there.".into())
        );
        assert!(set_folder_at(&data, Some("relative".into())).await.is_err());
        assert_eq!(chosen(&data), None);
        // A temporary folder can sit inside a repository of its own on a developer's machine.
        if set_folder_at(&data, path(&plain)).await.is_ok() {
            assert_eq!(chosen(&data), path(&plain));
            set_folder_at(&data, None).await.unwrap();
            assert_eq!(chosen(&data), None);
        }
    }
}
