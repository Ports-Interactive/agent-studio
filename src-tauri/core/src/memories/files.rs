//! The texts of memories, for a window that shows, changes and deletes them where they are: on this
//! computer, in one of its WSL distributions, or for another device through the relay
//! (`manage_memories`). Read are also the instructions and skills a reply was given or used, but
//! only files of a memory folder are ever written or deleted, and never one that changed since its
//! reader saw it: another chat may be writing it.
use super::{folder_of, is_list, is_memory, slashed, told};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const GONE: &str = "This file is not there any more.";
const NO_MEMORY: &str = "This file is no memory.";
const CHANGED: &str = "This memory was changed meanwhile.";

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
        listed: Option<Listed>,
    },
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

/// Whether a window may write or delete it.
fn is_written(path: &str) -> bool {
    let path = slashed(path);
    is_read(&path) && folder_of(&path).is_some()
}

/// Where this computer reads the folder or file at `path`, which a CLI in the distribution `wsl`,
/// if in any, calls so. One inside a distribution is found by that one, which alone can follow its
/// links.
pub async fn here(wsl: Option<&str>, path: &str) -> Option<PathBuf> {
    match wsl {
        Some(distribution) => followed(distribution, slashed(path).trim_end_matches('/')).await,
        None => Some(PathBuf::from(super::watch::from_git_bash(path))),
    }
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
fn after_home(path: &str) -> Option<&str> {
    let rest = path.strip_prefix('~').or(path.strip_prefix("$HOME"))?;
    rest.starts_with(['/', '\\']).then_some(rest)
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
        let own = |path: String| PathBuf::from(super::watch::from_git_bash(&path));
        return paths.into_iter().map(own).map(Some).collect();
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

/// Writes `text` in a file beside the one it takes the place of, so that nobody reads half of it.
fn write(place: &Path, text: &str) -> Result<(), String> {
    let failed = |error: std::io::Error| format!("This memory could not be saved: {error}");
    let folder = place.parent().ok_or(GONE)?;
    let mut beside = tempfile::NamedTempFile::new_in(folder).map_err(failed)?;
    std::io::Write::write_all(&mut beside, text.as_bytes()).map_err(failed)?;
    beside.persist(place).map_err(|error| failed(error.error))?;
    Ok(())
}

/// The list of a folder's memories, and its name there.
fn list_of(place: &Path) -> PathBuf {
    place.with_file_name("MEMORY.md")
}

/// `line` of a list without its link to `name`: none where that was all it named.
fn unlisted(line: &str, name: &str) -> Option<Option<String>> {
    let target = format!("]({name})");
    let at = line.find(&target)?;
    let links = line.matches("](").count();
    if links < 2 {
        return Some(None);
    }
    let from = line[..at].rfind('[')?;
    let (mut before, mut after) = (&line[..from], &line[at + target.len()..]);
    match after.strip_prefix(", ") {
        Some(rest) => after = rest,
        None => before = before.strip_suffix(", ").unwrap_or(before),
    }
    Some(Some(format!("{before}{after}")))
}

/// Takes the memory at `place` off its folder's list, and says which line named it.
fn take_off(place: &Path) -> Option<Listed> {
    let name = place.file_name()?.to_str()?;
    let list = list_of(place);
    let text = text_of(&list).ok()?;
    let mut lines: Vec<&str> = text.split('\n').collect();
    let (at, now) = lines
        .iter()
        .enumerate()
        .find_map(|(at, line)| Some((at, unlisted(line, name)?)))?;
    let was = lines[at].to_owned();
    match &now {
        Some(now) => lines[at] = now,
        None => {
            lines.remove(at);
        }
    }
    write(&list, &lines.join("\n")).ok()?;
    Some(Listed { at, was, now })
}

/// Puts the line `listed` back on the list, where it was if the list still has its lines.
fn put_on(place: &Path, listed: &Listed) -> Result<(), String> {
    let list = list_of(place);
    let text = text_of(&list).unwrap_or_default();
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.contains(&listed.was.as_str()) {
        return Ok(());
    }
    let now = listed.now.as_deref();
    match lines.iter().position(|line| Some(*line) == now) {
        Some(at) => lines[at] = &listed.was,
        None => lines.insert(listed.at.min(lines.len()), &listed.was),
    }
    write(&list, &lines.join("\n"))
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
async fn home(wsl: Option<&str>) -> Result<String, String> {
    match wsl {
        Some(distribution) => {
            let profile = crate::profiles::current();
            let (home, ..) = crate::context::wsl_paths(distribution, &profile, "claude").await?;
            Ok(home.to_string_lossy().into_owned())
        }
        None => {
            let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
            let home = home.ok_or("Cannot locate the home folder")?;
            Ok(slashed(&home.to_string_lossy()))
        }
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
    let one = |path: String| async move {
        if !is_written(&path) {
            return Err(NO_MEMORY.to_string());
        }
        let place = places(wsl, std::slice::from_ref(&path)).await.remove(0);
        place.map(|place| (path, place)).ok_or(GONE.to_string())
    };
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
            let (path, place) = one(path).await?;
            let saved = crate::panics::spawn_blocking(move || {
                unchanged(&place, &was)?;
                write(&place, &text)?;
                Ok::<File, String>(read(path, Some(place), true))
            });
            Ok(json!(saved.await.map_err(ran)??))
        }
        Request::Forget { path, was } => {
            // The list itself says where all others are.
            if is_list(&path) {
                return Err(NO_MEMORY.into());
            }
            let (_, place) = one(path).await?;
            let forgot = crate::panics::spawn_blocking(move || {
                let text = unchanged(&place, &was)?;
                std::fs::remove_file(&place)
                    .map_err(|error| format!("This memory could not be deleted: {error}"))?;
                Ok::<Value, String>(json!({ "text": text, "listed": take_off(&place) }))
            });
            forgot.await.map_err(ran)?
        }
        Request::Restore { path, text, listed } => {
            let (path, place) = one(path).await?;
            let back = crate::panics::spawn_blocking(move || {
                if place.exists() {
                    return Err(CHANGED.to_string());
                }
                write(&place, &text)?;
                if let Some(listed) = &listed {
                    put_on(&place, listed)?;
                }
                Ok(read(path, Some(place), true))
            });
            Ok(json!(back.await.map_err(ran)??))
        }
    }
}
