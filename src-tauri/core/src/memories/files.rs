//! The texts of memories, for a window that shows, changes and deletes them where they are: on this
//! computer, in one of its WSL distributions, or for another device through the relay
//! (`manage_memories`). Read are also the instructions and skills a reply was given or used, but
//! only files of a memory folder are ever written or deleted, never one a link in it leads out to,
//! and none that changed since its reader saw it: another chat may be writing it. No agent can be
//! held off a file, so each is looked at again right before it changes, one is taken aside before
//! it is deleted, and nothing comes back over another.
use super::{folder_of, is_list, is_memory, slashed, told};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

const GONE: &str = "This file is not there any more.";
const NO_MEMORY: &str = "This file is no memory.";
const CHANGED: &str = "This memory was changed meanwhile.";
const LISTED: &str = "MEMORY.md still names it.";
const UNLISTED: &str = "MEMORY.md does not name it.";

/// A line of a folder's list of memories that names one, for the memory to come back with it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Listed {
    /// Which line of the list it was.
    pub at: usize,
    pub was: String,
    /// What the line became, where it names others too. None where it is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(
    tag = "op",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Request {
    /// What each of these files is about, and all it says with `whole`.
    Read {
        paths: Vec<String>,
        #[serde(default)]
        whole: bool,
    },
    /// Where the skills of these names lie for a chat that works in `folder`, and what each is about.
    Skills {
        names: Vec<String>,
        #[serde(default)]
        folder: Option<String>,
    },
    /// Has a memory say `text`, which its reader made of the version `was`.
    Write {
        path: String,
        text: String,
        was: String,
    },
    /// Deletes a memory that is still at the version `was`, and takes it off its folder's list.
    Forget { path: String, was: String },
    /// Brings one back that was deleted, on the list too.
    Restore {
        path: String,
        text: String,
        #[serde(default)]
        listed: Vec<Listed>,
    },
}

/// What is left of a memory that was deleted, for it to come back.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Forgotten {
    pub text: String,
    /// The lines that named it, in their order.
    pub listed: Vec<Listed>,
    /// What went otherwise than it should.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trouble: Option<&'static str>,
}

/// A file as it is now.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct File {
    /// As it was asked for.
    pub path: String,
    /// What it says of itself in its head.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// All it says, head and all.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Which version of it this is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// When it was written last, in milliseconds since 1970.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// A memory that came back.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Back {
    #[serde(flatten)]
    pub file: File,
    /// What went otherwise than it should.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trouble: Option<&'static str>,
}

fn version(text: &str) -> String {
    let hash = Sha256::digest(text.as_bytes());
    hash[..12]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Whether a window may read this file: what an agent is told of itself, by what it is called.
fn is_read(path: &str) -> bool {
    let path = slashed(path);
    let name = path.rsplit('/').next().unwrap_or(&path).to_lowercase();
    let ends = path.rsplit('.').next().unwrap_or_default();
    let text = ends.eq_ignore_ascii_case("md") || ends.eq_ignore_ascii_case("mdc");
    let parts: Vec<&str> = path.split('/').collect();
    let rule = parts.windows(2).any(|two| two == [".claude", "rules"]);
    let named = matches!(
        name.as_str(),
        "skill.md" | "agents.md" | "agents.override.md"
    );
    text && !parts.contains(&"..") && (is_memory(&path) || rule || named)
}

/// A memory a window may change, where this computer has it.
#[derive(Clone)]
struct Place {
    file: PathBuf,
    /// The list its folder keeps of the memories in it, and what that calls this one.
    list: PathBuf,
    name: String,
}

impl Place {
    /// Finds the memory at `path`, as a CLI in the distribution `wsl`, if in any, calls it.
    async fn of(wsl: Option<&str>, path: &str) -> Result<Self, String> {
        let path = slashed(path);
        let root = folder_of(&path).filter(|_| is_read(&path));
        let root = root.ok_or(NO_MEMORY)?;
        let both = [path.clone(), format!("{root}/MEMORY.md")];
        let mut places = places(wsl, &both).await.into_iter().flatten();
        let (Some(file), Some(list)) = (places.next(), places.next()) else {
            return Err(GONE.into());
        };
        let name = path[root.len() + 1..].to_owned();
        let own = Self { file, list, name };
        // A distribution followed the links itself.
        let (place, followed) = (own.clone(), wsl.is_some());
        let stays = crate::panics::spawn_blocking(move || place.stays(followed)).await;
        stays.map_err(|error| error.to_string())??;
        Ok(own)
    }

    /// Fails for one that lies out of its folder: a link within that may lead anywhere.
    fn stays(&self, followed: bool) -> Result<(), String> {
        let real = |path: &Path| match followed {
            true => Some(path.to_owned()),
            false => std::fs::canonicalize(path).ok(),
        };
        let root = self.list.parent().and_then(real).ok_or(GONE)?;
        // One that is not there is told by where it would come to lie.
        let beside = || Some(real(self.file.parent()?)?.join(self.file.file_name()?));
        match real(&self.file).or_else(beside) {
            Some(file) if file.starts_with(root) => Ok(()),
            _ => Err(NO_MEMORY.into()),
        }
    }
}

/// One change of a memory at a time: two windows may ask for the same.
fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where this computer reads the folder or file at `path`, which a CLI in the distribution `wsl`,
/// if in any, calls so. One inside a distribution is found by that one, which alone can follow its
/// links. A path that does not say where it begins leads nowhere.
pub async fn here(wsl: Option<&str>, path: &str) -> Option<PathBuf> {
    match wsl {
        Some(distribution) => followed(distribution, slashed(path).trim_end_matches('/')).await,
        None => on_this(path),
    }
}

fn on_this(path: &str) -> Option<PathBuf> {
    let place = PathBuf::from(super::watch::from_git_bash(path));
    place.is_absolute().then_some(place)
}

/// A folder inside a distribution, with every link on the way to it followed there: the folders of a
/// linked account are links, which Windows cannot follow through the distribution's share.
#[cfg(windows)]
async fn followed(distribution: &str, path: &str) -> Option<PathBuf> {
    crate::folders::validate_path(path, true).ok()?;
    let mut command = tokio::process::Command::new("wsl.exe");
    command
        .args([
            "--distribution",
            distribution,
            "--exec",
            "readlink",
            "-f",
            "--",
        ])
        .arg(path)
        .creation_flags(0x0800_0000)
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null());
    let output = command.output().await.ok()?;
    let real = String::from_utf8(output.stdout).ok()?;
    let real = real.trim_end_matches(['\r', '\n']);
    // These names no Windows program can say.
    let said = real.starts_with('/')
        && !real.contains(|c: char| c.is_control() || "\\:*?\"<>|".contains(c));
    if !output.status.success() || !said {
        return None;
    }
    // A folder of Windows itself, as a distribution mounts its drives.
    let drive = real
        .strip_prefix("/mnt/")
        .and_then(|rest| rest.split_once('/'));
    let own =
        drive.filter(|(drive, _)| drive.len() == 1 && drive.as_bytes()[0].is_ascii_alphabetic());
    Some(match own {
        Some((drive, rest)) => PathBuf::from(format!("{drive}:\\{}", rest.replace('/', "\\"))),
        None => PathBuf::from(format!(
            "\\\\wsl.localhost\\{distribution}{}",
            real.replace('/', "\\")
        )),
    })
}
#[cfg(not(windows))]
async fn followed(_: &str, _: &str) -> Option<PathBuf> {
    None
}

/// What follows the home folder in a path that names it as a shell does.
pub(super) fn after_home(path: &str) -> Option<&str> {
    let names = [
        "~",
        "$HOME",
        "${HOME}",
        "$env:USERPROFILE",
        "$env:HOME",
        "%USERPROFILE%",
    ];
    let rest = names.iter().find_map(|name| path.strip_prefix(name))?;
    rest.starts_with(['/', '\\']).then_some(rest)
}

/// The home folder on this computer itself.
pub(super) fn home_here() -> Option<String> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    Some(slashed(&home.to_string_lossy()))
}

/// The files of `paths` where this computer reads them: a distribution is asked once for each
/// folder.
async fn places(wsl: Option<&str>, paths: &[String]) -> Vec<Option<PathBuf>> {
    let at_home = paths.iter().any(|path| after_home(path).is_some());
    let home = match at_home {
        true => home(wsl).await.unwrap_or_default(),
        false => String::new(),
    };
    let whole = |path: &String| match after_home(path) {
        Some(rest) => format!("{}{rest}", home.trim_end_matches(['/', '\\'])),
        None => path.clone(),
    };
    let paths: Vec<String> = paths.iter().map(whole).collect();
    if wsl.is_none() {
        return paths.iter().map(|path| on_this(path)).collect();
    }
    let mut known: std::collections::HashMap<String, Option<PathBuf>> = Default::default();
    let mut places = Vec::with_capacity(paths.len());
    for path in &paths {
        let path = slashed(path);
        let Some((folder, name)) = path.rsplit_once('/') else {
            places.push(None);
            continue;
        };
        if !known.contains_key(folder) {
            let found = here(wsl, folder).await;
            known.insert(folder.to_owned(), found);
        }
        let place = known.get(folder).cloned().flatten();
        places.push(place.map(|folder| folder.join(name)));
    }
    places
}

fn text_of(path: &Path) -> Result<String, String> {
    let info = std::fs::metadata(path).map_err(|_| GONE.to_string())?;
    if !info.is_file() {
        return Err(NO_MEMORY.into());
    }
    let bytes = std::fs::read(path).map_err(|_| GONE.to_string())?;
    String::from_utf8(bytes).map_err(|_| "This file is no text.".into())
}

fn read(path: String, place: Option<PathBuf>, whole: bool) -> File {
    let mut file = File {
        path,
        about: None,
        text: None,
        version: None,
        modified: None,
        error: None,
    };
    let text = match (is_read(&file.path), &place) {
        (true, Some(place)) => text_of(place),
        (true, None) => Err(GONE.into()),
        (false, _) => Err(NO_MEMORY.into()),
    };
    match text {
        Ok(text) => {
            file.about = told(&text).0;
            file.version = Some(version(&text));
            file.text = whole.then_some(text);
            let modified = place.and_then(|place| std::fs::metadata(place).ok()?.modified().ok());
            let since = modified.and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
            file.modified = since.map(|since| since.as_millis() as u64);
        }
        Err(error) => file.error = Some(error),
    }
    file
}

/// `text` in a file beside the one it takes the place of, so that nobody reads half of it.
fn beside(place: &Path, text: &str) -> Result<tempfile::NamedTempFile, String> {
    let folder = place.parent().ok_or(GONE)?;
    let mut beside = tempfile::NamedTempFile::new_in(folder).map_err(unsaved)?;
    std::io::Write::write_all(&mut beside, text.as_bytes()).map_err(unsaved)?;
    Ok(beside)
}

fn unsaved(error: std::io::Error) -> String {
    format!("This memory could not be saved: {error}")
}

/// Has the file at `place` say `text` while it is still at the version `was`.
fn write(place: &Path, text: &str, was: &str) -> Result<(), String> {
    unchanged(place, was)?;
    let beside = beside(place, text)?;
    // Looked at once more right before it changes.
    unchanged(place, was)?;
    beside
        .persist(place)
        .map_err(|error| unsaved(error.error))?;
    Ok(())
}

/// Deletes the memory at `place` while it is still at the version `was`, and answers what it said.
/// It is taken aside first: what goes is the very file that was looked at, not one an agent put in
/// its place since.
fn delete(place: &Path, was: &str) -> Result<String, String> {
    let failed = |error: std::io::Error| match error.kind() {
        ErrorKind::NotFound => GONE.to_owned(),
        _ => format!("This memory could not be deleted: {error}"),
    };
    unchanged(place, was)?;
    let folder = place.parent().ok_or(GONE)?;
    let aside = tempfile::Builder::new()
        .prefix(".forgotten-")
        .tempfile_in(folder);
    let aside = aside.map_err(failed)?.into_temp_path();
    std::fs::rename(place, &aside).map_err(failed)?;
    match text_of(&aside).ok().filter(|text| version(text) == was) {
        Some(text) => Ok(text),
        None => {
            // An agent wrote it in that moment: it stays, unless that one wrote it again since.
            if let Err(error) = aside.persist_noclobber(place) {
                if !place.exists() {
                    let _ = error.path.keep();
                }
            }
            Err(CHANGED.into())
        }
    }
}

/// `line` of a list without its links to `name`: none where it names no other. No answer where it
/// does not name that one.
fn unlisted(line: &str, name: &str) -> Option<Option<String>> {
    let target = format!("]({name})");
    let mut own = line.to_owned();
    while let Some(at) = own.find(&target) {
        if own.matches("](").count() < 2 {
            return Some(None);
        }
        let from = own[..at].rfind('[')?;
        let (mut before, mut after) = (&own[..from], &own[at + target.len()..]);
        match after.strip_prefix(", ") {
            Some(rest) => after = rest,
            None => before = before.strip_suffix(", ").unwrap_or(before),
        }
        own = format!("{before}{after}");
    }
    (own != line).then_some(Some(own))
}

/// Changes a folder's list by what `change` makes of its lines, and answers what that says, none
/// where nothing changes. A list that is not there has no lines. Fails with the list as it was, as
/// for one that cannot be read.
fn relist<T>(list: &Path, change: impl Fn(&mut Vec<String>) -> Option<T>) -> Result<Option<T>, ()> {
    // An agent may write it at any time: what it wrote is read and changed instead.
    for _ in 0..8 {
        let text = match std::fs::read(list) {
            Ok(bytes) => Some(String::from_utf8(bytes).map_err(|_| ())?),
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(_) => return Err(()),
        };
        let own = text.as_deref().unwrap_or_default();
        let mut lines: Vec<String> = own.split('\n').map(str::to_owned).collect();
        let Some(answer) = change(&mut lines) else {
            return Ok(None);
        };
        let lines = lines.join("\n");
        let written = match &text {
            Some(text) => write(list, &lines, &version(text)).is_ok(),
            None => beside(list, &lines).is_ok_and(|own| own.persist_noclobber(list).is_ok()),
        };
        if written {
            return Ok(Some(answer));
        }
    }
    Err(())
}

/// Takes the memory `name` off its folder's list, and answers the lines that named it.
fn take_off(list: &Path, name: &str) -> Result<Vec<Listed>, ()> {
    let taken = relist(list, |lines| {
        let mut listed: Vec<Listed> = Vec::new();
        let mut left: Vec<String> = Vec::with_capacity(lines.len());
        for (at, was) in lines.iter().enumerate() {
            let Some(now) = unlisted(was, name) else {
                left.push(was.clone());
                continue;
            };
            left.extend(now.clone());
            let was = was.clone();
            listed.push(Listed { at, was, now });
        }
        *lines = left;
        (!listed.is_empty()).then_some(listed)
    })?;
    Ok(taken.unwrap_or_default())
}

/// Puts the lines `listed` back on the list, where they were if the list still has its lines.
fn put_on(list: &Path, listed: &[Listed]) -> Result<(), ()> {
    relist(list, |lines| {
        let before = lines.clone();
        for own in listed {
            if lines.contains(&own.was) {
                continue;
            }
            let now = own.now.as_ref();
            match lines.iter().position(|line| Some(line) == now) {
                Some(at) => lines[at] = own.was.clone(),
                None => lines.insert(own.at.min(lines.len()), own.was.clone()),
            }
        }
        (*lines != before).then_some(())
    })?;
    Ok(())
}

/// The memory at `place`, still as its reader saw it.
fn unchanged(place: &Path, was: &str) -> Result<String, String> {
    let text = text_of(place)?;
    match version(&text) == was {
        true => Ok(text),
        false => Err(CHANGED.into()),
    }
}

/// Where a skill may lie: beside the project's own instructions, from the chat's folder up, and in
/// the computer's Claude and agent folders.
fn skill_places(name: &str, folder: Option<&str>, home: &str) -> Vec<String> {
    let named = !name.is_empty()
        && name != ".."
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c));
    if !named {
        return vec![];
    }
    let folder = folder.map(slashed);
    let mut folders: Vec<&str> = Vec::new();
    let mut at = folder.as_deref().map(|folder| folder.trim_end_matches('/'));
    while let Some(own) = at.filter(|own| own.contains('/')) {
        folders.push(own);
        at = own.rsplit_once('/').map(|(up, _)| up);
    }
    folders.push(home);
    let roots = [".claude/skills", ".agents/skills", ".codex/skills"];
    let each = folders.iter();
    each.flat_map(|folder| {
        roots
            .iter()
            .map(move |root| format!("{folder}/{root}/{name}/SKILL.md"))
    })
    .collect()
}

/// The home folder of whoever runs the CLIs, as they name it.
pub(super) async fn home(wsl: Option<&str>) -> Result<String, String> {
    match wsl {
        Some(distribution) => {
            let profile = crate::profiles::current();
            let (home, ..) = crate::context::wsl_paths(distribution, &profile, "claude").await?;
            Ok(home.to_string_lossy().into_owned())
        }
        None => home_here().ok_or("Cannot locate the home folder".into()),
    }
}

async fn skills(
    wsl: Option<&str>,
    names: Vec<String>,
    folder: Option<String>,
) -> Result<Vec<File>, String> {
    let home = home(wsl).await?;
    let mut found = Vec::with_capacity(names.len());
    for name in names {
        let paths = skill_places(&name, folder.as_deref(), home.trim_end_matches('/'));
        let mut own = None;
        // A distribution finds a folder that is there alone.
        for path in paths {
            let place = places(wsl, std::slice::from_ref(&path)).await.remove(0);
            let Some(place) = place else { continue };
            let read = crate::panics::spawn_blocking(move || read(path, Some(place), true)).await;
            let read = read.map_err(|error| error.to_string())?;
            if read.error.is_none() {
                own = Some(read);
                break;
            }
        }
        // One that comes with its CLI has no file.
        found.push(own.unwrap_or(File {
            path: String::new(),
            about: None,
            text: None,
            version: None,
            modified: None,
            error: None,
        }));
    }
    Ok(found)
}

/// Answers a window's request about the memories of one of this computer's environments.
pub async fn manage(
    app: crate::App,
    environment_id: String,
    request: Request,
) -> Result<Value, String> {
    let wsl = crate::folders::environment_distribution(&app, &environment_id)?;
    answer(wsl.as_deref(), request).await
}

pub(super) async fn answer(wsl: Option<&str>, request: Request) -> Result<Value, String> {
    let ran = |error: tokio::task::JoinError| error.to_string();
    match request {
        Request::Read { paths, whole } => {
            let places = places(wsl, &paths).await;
            let files = crate::panics::spawn_blocking(move || {
                let files = paths.into_iter().zip(places);
                files
                    .map(|(path, place)| read(path, place, whole))
                    .collect::<Vec<File>>()
            });
            Ok(json!(files.await.map_err(ran)?))
        }
        Request::Skills { names, folder } => Ok(json!(skills(wsl, names, folder).await?)),
        Request::Write { path, text, was } => {
            let place = Place::of(wsl, &path).await?;
            let saved = crate::panics::spawn_blocking(move || {
                let _turn = turn();
                write(&place.file, &text, &was)?;
                Ok::<File, String>(read(path, Some(place.file), true))
            });
            Ok(json!(saved.await.map_err(ran)??))
        }
        Request::Forget { path, was } => {
            // The list itself says where all others are.
            if is_list(&path) {
                return Err(NO_MEMORY.into());
            }
            let place = Place::of(wsl, &path).await?;
            let forgot = crate::panics::spawn_blocking(move || {
                let _turn = turn();
                let text = delete(&place.file, &was)?;
                let listed = take_off(&place.list, &place.name);
                Ok::<Forgotten, String>(Forgotten {
                    text,
                    trouble: listed.is_err().then_some(LISTED),
                    listed: listed.unwrap_or_default(),
                })
            });
            Ok(json!(forgot.await.map_err(ran)??))
        }
        Request::Restore { path, text, listed } => {
            let place = Place::of(wsl, &path).await?;
            let back = crate::panics::spawn_blocking(move || {
                let _turn = turn();
                let saved = beside(&place.file, &text)?.persist_noclobber(&place.file);
                saved.map_err(|error| match error.error.kind() {
                    ErrorKind::AlreadyExists => CHANGED.to_string(),
                    _ => unsaved(error.error),
                })?;
                let trouble = put_on(&place.list, &listed).err().map(|_| UNLISTED);
                let file = read(path, Some(place.file), true);
                Ok::<Back, String>(Back { file, trouble })
            });
            Ok(json!(back.await.map_err(ran)??))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_list_an_agent_writes_meanwhile_keeps_what_it_wrote() {
        let dir = tempfile::tempdir().unwrap();
        let list = dir.path().join("MEMORY.md");
        std::fs::write(&list, "- [A](a.md)\n- [B](b.md)\n").unwrap();
        let times = Cell::new(0);
        let listed = relist(&list, |lines| {
            times.set(times.get() + 1);
            if times.get() == 1 {
                std::fs::write(&list, "- [New](new.md)\n- [A](a.md)\n").unwrap();
            }
            let at = lines.iter().position(|line| line == "- [A](a.md)")?;
            Some(lines.remove(at))
        });
        assert_eq!(
            (listed, times.get()),
            (Ok(Some("- [A](a.md)".to_owned())), 2)
        );
        let text = std::fs::read_to_string(&list).unwrap();
        assert_eq!(text, "- [New](new.md)\n");
        // One that is written again each time is left to whoever writes it.
        let never = relist(&list, |lines| {
            times.set(times.get() + 1);
            std::fs::write(&list, times.get().to_string()).unwrap();
            lines.push("mine".into());
            Some(())
        });
        assert_eq!(never, Err(()));
        let text = std::fs::read_to_string(&list).unwrap();
        assert_eq!(text, times.get().to_string());
    }

    #[test]
    fn a_line_loses_its_links_to_one_memory_alone() {
        let of = |line: &str| unlisted(line, "a.md");
        assert_eq!(of("- [B](b.md) — like [A](aa.md)"), None);
        assert_eq!(of("- [A](a.md) — see [A again](a.md)"), Some(None));
        for (line, left) in [
            ("- [A](a.md), [B](b.md) — both", "- [B](b.md) — both"),
            ("- [B](b.md), [A](a.md) — both", "- [B](b.md) — both"),
            ("- [A](a.md), [B](b.md), [A](a.md)\r", "- [B](b.md)\r"),
        ] {
            assert_eq!(of(line), Some(Some(left.to_owned())), "{line}");
        }
    }

    #[test]
    fn what_changed_before_it_goes_stays() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.md");
        std::fs::write(&file, "one").unwrap();
        assert_eq!(delete(&file, &version("zero")), Err(CHANGED.into()));
        assert_eq!(write(&file, "two", &version("zero")), Err(CHANGED.into()));
        assert_eq!(delete(&file, &version("one")), Ok("one".into()));
        assert_eq!(delete(&file, &version("one")), Err(GONE.into()));
        // Nothing is left of what stood beside it for a moment.
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
