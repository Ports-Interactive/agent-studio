//! The texts of memories, for a window that shows, changes and deletes them where they are: on this
//! computer, in one of its WSL distributions, or for another device through the relay
//! (`manage_memories`). Read are also the instructions and skills a reply was given or used, but
//! only files of a memory folder are ever written or deleted, never one a link in it leads out to,
//! and none that changed since its reader saw it: another chat may be writing it. No agent can be
//! held off a file, so each is looked at again right before it changes, one is taken aside before
//! it is deleted, and nothing comes back over another.
use super::{folder_of, is_list, is_memory, lines::place_of, slashed, told};
use crate::context_files::{led_to, tokens::tokens, Agent};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

/// How many characters of a text show how it begins.
const BEGINS: usize = 600;

/// What is said of a file that is not there, which any other trouble with one is not.
pub const GONE: &str = "This file is not there any more.";
const NO_MEMORY: &str = "This file is no memory.";
pub(crate) const CHANGED: &str = "This memory was changed meanwhile.";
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
    /// Where it lies, as the system that has it writes that, with the links on the way to its folder
    /// followed: accounts that share their projects each name one memory by a folder of their own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lies: Option<String>,
    /// What it says of itself in its head.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// All it says, head and all.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// How it begins below its head, where not all of it was asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub begins: Option<String>,
    /// About how many tokens all of it takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u64>,
    /// How many memories its folder has, for one of them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub among: Option<usize>,
    /// The memories of its folder that lead to it, where all of it was asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub named: Option<Vec<String>>,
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

pub(crate) fn version(text: &str) -> String {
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
        let place = own.clone();
        let stays = crate::panics::spawn_blocking(move || place.stays()).await;
        stays.map_err(|error| error.to_string())??;
        Ok(own)
    }

    /// Fails for one that lies out of its folder: a link within that may lead anywhere.
    fn stays(&self) -> Result<(), String> {
        let root = self.list.parent().and_then(real).ok_or(GONE)?;
        match stays(&self.file, &root) {
            true => Ok(()),
            false => Err(NO_MEMORY.into()),
        }
    }
}

/// Whether a folder lies in a WSL distribution, which followed the links on the way to it itself.
fn is_shared(folder: &Path) -> bool {
    folder.starts_with("\\\\wsl.localhost\\")
}

/// Where a folder really lies.
pub(crate) fn real(folder: &Path) -> Option<PathBuf> {
    match is_shared(folder) {
        true => Some(folder.to_owned()),
        false => std::fs::canonicalize(folder).ok(),
    }
}

/// Where a file lies, or would, with the links on the way to its folder followed. One that is a link
/// itself keeps its own name: that is what is written over and deleted here, and not what it leads to.
fn lies(place: &Path) -> Option<String> {
    let folder = real(place.parent()?)?;
    let own = folder.join(place.file_name()?);
    Some(as_written(&own.to_string_lossy()))
}

/// A path without the mark Windows puts before a long one.
pub(crate) fn as_written(path: &str) -> String {
    match path.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => path.strip_prefix(r"\\?\").unwrap_or(path).to_owned(),
    }
}

/// A path as a distribution writes it, whose files Windows reads as those of a share. One it reaches on
/// a disk of Windows stays as Windows names it.
fn from_its_root(path: String) -> String {
    let inside = path.strip_prefix(r"\\wsl.localhost\");
    let inside = inside.and_then(|rest| rest.split_once('\\'));
    let inside = inside.map(|(_, inside)| format!("/{}", inside.replace('\\', "/")));
    inside.unwrap_or(path)
}

/// Whether a file lies in the folder that is really `root`.
pub(crate) fn stays(file: &Path, root: &Path) -> bool {
    match is_shared(root) {
        true => file.starts_with(root),
        false => lies_in(file, root),
    }
}

/// Whether a file lies in the folder `root`, which names no link, once every link on the way to it is
/// followed. One that is not there, or whose folder is not, is told by where it would come to lie.
pub(super) fn lies_in(file: &Path, root: &Path) -> bool {
    let mut there = file
        .ancestors()
        .map(|own| (own, std::fs::canonicalize(own)));
    let found = there.find_map(|(own, real)| Some((own, real.ok()?)));
    found.is_some_and(|(own, real)| {
        let rest = file.strip_prefix(own).unwrap_or(Path::new(""));
        real.join(rest).starts_with(root)
    })
}

/// One change of a memory at a time: two windows may ask for the same.
pub(crate) fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where this computer reads the folder or file at `path`, which a CLI in the distribution `wsl`,
/// if in any, calls so. One inside a distribution is found by that one, which alone can follow its
/// links. A path that does not say where it begins leads nowhere.
pub async fn here(wsl: Option<&str>, path: &str) -> Option<PathBuf> {
    match wsl {
        Some(distribution) => {
            let own = slashed(path).trim_end_matches('/').to_owned();
            followed(distribution, &[own]).await.pop().flatten()
        }
        None => on_this(path),
    }
}

fn on_this(path: &str) -> Option<PathBuf> {
    let place = PathBuf::from(super::watch::from_git_bash(path));
    place.is_absolute().then_some(place)
}

/// Folders inside a distribution, with every link on the way to each followed there: the folders of a
/// linked account are links, which Windows cannot follow through the distribution's share. All of
/// them are asked for at once, since each question to a distribution takes from a tenth of a second
/// to a whole one on a busy computer.
#[cfg(windows)]
pub(crate) async fn followed(distribution: &str, paths: &[String]) -> Vec<Option<PathBuf>> {
    // One line for each, empty for one that is not there.
    const FOLLOW: &str = "for own; do readlink -f -- \"$own\" || echo; done";
    let said = lines_of(distribution, FOLLOW, paths).await;
    let place = |own: Option<String>| shared(distribution, &own?);
    said.into_iter().map(place).collect()
}

/// Where these links of a distribution lead by now, all asked at once: nowhere for one that is broken, and none for
/// what is no link any more.
#[cfg(windows)]
pub(crate) async fn links(distribution: &str, paths: &[String]) -> Vec<Option<Option<PathBuf>>> {
    const FOLLOW: &str = "for own; do if [ -L \"$own\" ]; then readlink -f -- \"$own\" || echo; else echo -; fi; done";
    let said = lines_of(distribution, FOLLOW, paths).await;
    let place = |own: Option<String>| match own.as_deref() {
        Some("-") => None,
        own => Some(own.and_then(|own| shared(distribution, own))),
    };
    said.into_iter().map(place).collect()
}

/// The line `script` says of each of these paths in a distribution.
#[cfg(windows)]
async fn lines_of(distribution: &str, script: &str, paths: &[String]) -> Vec<Option<String>> {
    // As much as a command line of Windows holds, with room for the rest of it.
    const LINE: usize = 24_000;
    let named = |path: &&String| crate::folders::validate_path(path, true).is_ok();
    let asked: Vec<&String> = paths.iter().filter(named).collect();
    let mut found: std::collections::HashMap<&String, String> = Default::default();
    let mut from = 0;
    while from < asked.len() {
        let mut long = 0;
        let many = asked[from..].iter().take_while(|path| {
            long += path.len() + 3;
            long < LINE
        });
        let some = &asked[from..from + many.count().max(1)];
        from += some.len();
        let mut command = tokio::process::Command::new("wsl.exe");
        command
            .args([
                "--distribution",
                distribution,
                "--exec",
                "sh",
                "-c",
                script,
                "sh",
            ])
            .args(some)
            .creation_flags(0x0800_0000)
            .kill_on_drop(true)
            .stdin(std::process::Stdio::null());
        let Ok(output) = command.output().await else {
            continue;
        };
        let said = String::from_utf8(output.stdout).unwrap_or_default();
        let said: Vec<&str> = said.lines().collect();
        if said.len() == some.len() {
            let said = said.into_iter().map(str::to_owned);
            found.extend(some.iter().copied().zip(said));
        }
    }
    paths.iter().map(|path| found.get(path).cloned()).collect()
}
#[cfg(not(windows))]
pub(crate) async fn followed(_: &str, paths: &[String]) -> Vec<Option<PathBuf>> {
    vec![None; paths.len()]
}
#[cfg(not(windows))]
pub(crate) async fn links(_: &str, paths: &[String]) -> Vec<Option<Option<PathBuf>>> {
    vec![Some(None); paths.len()]
}
#[cfg(not(windows))]
pub(crate) fn shared(_: &str, _: &str) -> Option<PathBuf> {
    None
}

/// Where Windows reads what a distribution calls `real`.
#[cfg(windows)]
pub(crate) fn shared(distribution: &str, real: &str) -> Option<PathBuf> {
    // The others no Windows program can say.
    let said = real.starts_with('/')
        && !real.contains(|c: char| c.is_control() || "\\:*?\"<>|".contains(c));
    if !said {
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

/// What follows the home folder in a path that names it as a shell does.
pub(crate) fn after_home(path: &str) -> Option<&str> {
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
pub(crate) fn home_here() -> Option<String> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    Some(slashed(&home.to_string_lossy()))
}

/// The files of `paths` where this computer reads them.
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
    let paths = paths.iter().map(whole);
    let Some(distribution) = wsl else {
        return paths.map(|path| on_this(&path)).collect();
    };
    let paths: Vec<String> = paths.map(|path| slashed(&path)).collect();
    let parts = |path: &String| {
        let (folder, name) = path.rsplit_once('/')?;
        Some((folder.to_owned(), name.to_owned()))
    };
    let mut folders: Vec<String> = Vec::new();
    for (folder, _) in paths.iter().filter_map(parts) {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    let real = followed(distribution, &folders).await;
    let lies = |path: &String| {
        let (folder, name) = parts(path)?;
        let at = folders.iter().position(|own| *own == folder)?;
        Some(real.get(at)?.as_ref()?.join(name))
    };
    paths.iter().map(lies).collect()
}

pub(crate) fn text_of(path: &Path) -> Result<String, String> {
    let info = std::fs::metadata(path).map_err(|_| GONE.to_string())?;
    if !info.is_file() {
        return Err(NO_MEMORY.into());
    }
    let bytes = std::fs::read(path).map_err(|_| GONE.to_string())?;
    String::from_utf8(bytes).map_err(|_| "This file is no text.".into())
}

impl File {
    /// One that says `text`, with all of it where that is asked for.
    fn says(path: String, text: String, whole: bool, place: &Path) -> Self {
        let modified = std::fs::metadata(place).and_then(|info| info.modified());
        let since = modified.map(|at| at.duration_since(std::time::UNIX_EPOCH));
        let (about, body) = told(&text);
        let begins = (!whole).then(|| body.trim_start().chars().take(BEGINS).collect());
        Self {
            lies: lies(place),
            about,
            begins,
            tokens: Some(tokens(&text, agent_of(&path))),
            among: None,
            named: None,
            path,
            version: Some(version(&text)),
            text: whole.then_some(text),
            modified: since
                .ok()
                .and_then(Result::ok)
                .map(|since| since.as_millis() as u64),
            error: None,
        }
    }

    /// As it is told whoever asked for it of the distribution `wsl`, if of any.
    fn of(self, wsl: Option<&str>) -> Self {
        let lies = match wsl {
            Some(_) => self.lies.map(from_its_root),
            None => self.lies,
        };
        Self { lies, ..self }
    }

    fn fails(path: String, error: &str) -> Self {
        Self {
            path,
            lies: None,
            about: None,
            text: None,
            begins: None,
            tokens: None,
            among: None,
            named: None,
            version: None,
            modified: None,
            error: Some(error.into()),
        }
    }
}

fn read(path: String, place: Option<PathBuf>, whole: bool) -> File {
    if !is_read(&path) {
        return File::fails(path, NO_MEMORY);
    }
    let Some(place) = place else {
        return File::fails(path, GONE);
    };
    match text_of(&place) {
        Ok(text) => File::says(path, text, whole, &place),
        // One that is gone is still told by where it lay.
        Err(error) => File {
            lies: lies(&place),
            ..File::fails(path, &error)
        },
    }
}

/// Whose models read a file, by where it lies and what it is called.
fn agent_of(path: &str) -> Agent {
    let path = slashed(path).to_lowercase();
    let is_codex = ["/.codex/", "/profiles/codex/", "/agents."];
    match is_codex.iter().any(|own| path.contains(own)) {
        true => Agent::Codex,
        false => Agent::Claude,
    }
}

/// What a file is called, as links name it: they mind no case.
fn called(file: &Path) -> String {
    let name = file.file_name().unwrap_or_default();
    name.to_string_lossy().to_lowercase()
}

/// The memories in the folder of the one at `place`, by their names. The lists agents keep of them are none, nor is
/// a link that leads out of there.
fn beside_in(place: &Path) -> Vec<PathBuf> {
    let Some(folder) = place.parent() else {
        return Vec::new();
    };
    // Where a link leads in a distribution only that can tell.
    let root = real(folder).filter(|_| !is_shared(folder));
    let stays = |file: &std::fs::DirEntry| match file.file_type() {
        Ok(kind) if !kind.is_symlink() => true,
        Ok(_) => root.as_ref().is_some_and(|root| stays(&file.path(), root)),
        Err(_) => false,
    };
    let is_one = |file: &PathBuf| {
        let name = called(file);
        name.ends_with(".md") && name != "memory.md" && !name.starts_with('.')
    };
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let files = files.filter(stays).map(|file| file.path());
    let mut all: Vec<PathBuf> = files.filter(is_one).collect();
    all.sort();
    all
}

/// Those of them that lead to the one at `place`.
fn naming(place: &Path, all: &[PathBuf]) -> Vec<String> {
    let there: std::collections::HashSet<String> = all.iter().map(|file| called(file)).collect();
    let own = called(place);
    let others = all.iter().filter(|other| called(other) != own);
    let names = others.filter(|other| {
        let text = text_of(other);
        text.is_ok_and(|text| led_to(&text, &called(other), &there).contains(&own))
    });
    let stem = |file: &PathBuf| Some(file.file_stem()?.to_string_lossy().into_owned());
    names.filter_map(stem).collect()
}

/// Reads each of `files` where it lies, with where the list of its folder does for a memory: one a
/// link in its folder leads out to is none.
fn read_each(files: Vec<(String, Option<PathBuf>, Option<PathBuf>)>, whole: bool) -> Vec<File> {
    let mut roots: std::collections::HashMap<PathBuf, Option<PathBuf>> = Default::default();
    let mut is_in = |file: &Path, list: &Path| {
        let Some(folder) = list.parent() else {
            return true;
        };
        let root = roots.entry(folder.to_owned());
        let root = root.or_insert_with(|| real(folder));
        root.as_deref().is_none_or(|root| stays(file, root))
    };
    let mut folders: std::collections::HashMap<PathBuf, Vec<PathBuf>> = Default::default();
    let files = files.into_iter().map(|(path, place, list)| {
        let both = place.as_deref().zip(list.as_deref());
        if !both.is_none_or(|(place, list)| is_in(place, list)) {
            return File::fails(path, NO_MEMORY);
        }
        // Of one in a folder of memories, those around it.
        let own = place.clone().filter(|_| list.is_some());
        let file = read(path, place, whole);
        let Some((own, folder)) = own.as_deref().and_then(|own| Some((own, own.parent()?))) else {
            return file;
        };
        let all = folders.entry(folder.to_owned());
        let all = all.or_insert_with(|| beside_in(own));
        File {
            among: Some(all.len()),
            named: (whole && file.error.is_none()).then(|| naming(own, all)),
            ..file
        }
    });
    files.collect()
}

/// `text` in a file beside the one it takes the place of, so that nobody reads half of it.
pub(crate) fn beside(place: &Path, text: &str) -> Result<tempfile::NamedTempFile, String> {
    let folder = place.parent().ok_or(GONE)?;
    let mut beside = tempfile::NamedTempFile::new_in(folder).map_err(unsaved)?;
    std::io::Write::write_all(&mut beside, text.as_bytes()).map_err(unsaved)?;
    Ok(beside)
}

fn unsaved(error: std::io::Error) -> String {
    format!("This memory could not be saved: {error}")
}

/// Has the file at `place` say `text` while it is still at the version `was`.
pub(crate) fn write(place: &Path, text: &str, was: &str) -> Result<(), String> {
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
pub(crate) fn delete(place: &Path, was: &str) -> Result<String, String> {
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

/// Where the first link to `name` stands in a line of a list: `[Words](name.md)`, however that says its path, or
/// `[[name]]`.
fn link_in(line: &str, name: &str) -> Option<std::ops::Range<usize>> {
    let leads = |target: &str| {
        let own = target.trim();
        let own = match own.strip_prefix('<') {
            Some(own) => own.split('>').next(),
            None => own.split(" \"").next(),
        };
        let own = own.and_then(|own| own.split('#').next()).unwrap_or(target);
        own.strip_prefix("./").unwrap_or(own) == name
    };
    for (at, _) in line.match_indices("](") {
        let target = &line[at + 2..];
        // A name may have such a sign itself.
        let whole = target
            .strip_prefix(name)
            .filter(|rest| rest.starts_with(')'));
        let Some(end) = whole.map(|_| name.len()).or(target.find(')')) else {
            break;
        };
        if whole.is_some() || leads(&target[..end]) {
            return Some(line[..at].rfind('[')?..at + 2 + end + 1);
        }
    }
    let stem = name.strip_suffix(".md").unwrap_or(name);
    line.match_indices("[[").find_map(|(at, _)| {
        let end = line[at..].find("]]")?;
        let own = line[at + 2..at + end].split(['|', '#']).next()?.trim();
        (own == stem || own == name).then_some(at..at + end + 2)
    })
}

/// How many links a line of a list has.
fn count_links(line: &str) -> usize {
    line.matches("](").count() + line.matches("[[").count()
}

/// Whether a line of a list leads to `name`, and nowhere else.
pub(crate) fn leads_alone(line: &str, name: &str) -> bool {
    link_in(line, name).is_some() && count_links(line) < 2
}

/// Whether a list names the memory `name`.
pub(crate) fn names(list: &str, name: &str) -> bool {
    list.lines().any(|line| link_in(line, name).is_some())
}

/// `line` of a list without its links to `name`: none where it names no other. No answer where it
/// does not name that one.
fn unlisted(line: &str, name: &str) -> Option<Option<String>> {
    let mut own = line.to_owned();
    while let Some(link) = link_in(&own, name) {
        if count_links(&own) < 2 {
            return Some(None);
        }
        let (mut before, mut after) = (&own[..link.start], &own[link.end..]);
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
fn relist<T>(
    list: &Path,
    mut change: impl FnMut(&mut Vec<String>) -> Option<T>,
) -> Result<Option<T>, ()> {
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
pub(crate) fn take_off(list: &Path, name: &str) -> Result<Vec<Listed>, ()> {
    take_off_with(list, name, &mut |_| Ok(())).map_err(drop)
}

/// A list as a memory is about to go off it: the lines that name that, what all of it says and what it is to say.
pub(crate) struct Taken<'a> {
    pub lines: &'a [Listed],
    pub was: &'a str,
    pub now: &'a str,
}

/// The same with `before`, which hears of that before it is so, each time anew where somebody wrote the list
/// meanwhile. Where it fails they stay.
pub(crate) fn take_off_with(
    list: &Path,
    name: &str,
    before: &mut dyn FnMut(Taken) -> Result<(), String>,
) -> Result<Vec<Listed>, String> {
    let mut failed = None;
    let taken = relist(list, |lines| {
        let was = lines.join("\n");
        let listed = takes_off(lines, name);
        if !listed.is_empty() {
            let taken = Taken {
                lines: &listed,
                was: &was,
                now: &lines.join("\n"),
            };
            failed = before(taken).err();
        }
        (!listed.is_empty() && failed.is_none()).then_some(listed)
    });
    match failed {
        Some(why) => Err(why),
        None => Ok(taken.map_err(|()| LISTED)?.unwrap_or_default()),
    }
}

/// Takes the lines out that name a memory, and answers them.
fn takes_off(lines: &mut Vec<String>, name: &str) -> Vec<Listed> {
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
    // The last line went, which had no end. That of the one before it stays whole.
    let ends = |line: &String| line.ends_with('\r');
    if lines.last() != left.last() && left.last().is_some_and(ends) {
        left.push(String::new());
    }
    *lines = left;
    listed
}

/// The same with the text of a list: none where it does not name that memory.
pub(crate) fn taken_off(text: &str, name: &str) -> Option<String> {
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    let taken = takes_off(&mut lines, name);
    (!taken.is_empty()).then(|| lines.join("\n"))
}

/// Puts the memory `name` back on the list by the lines that named it, where they were if the list still
/// has its lines. One that names others too and is another by now stays so: they may have gone
/// meanwhile, and the link stands on a line of its own.
pub(crate) fn put_on(list: &Path, name: &str, listed: &[Listed]) -> Result<(), ()> {
    relist(list, |lines| puts_on(lines, name, listed, None))?;
    Ok(())
}

/// The same with the text of a list, none where nothing of it changes: `was` is all it said before they went.
pub(crate) fn listed_again(text: &str, name: &str, listed: &[Listed], was: &str) -> Option<String> {
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    puts_on(&mut lines, name, listed, Some(was))?;
    Some(lines.join("\n"))
}

fn puts_on(
    lines: &mut Vec<String>,
    name: &str,
    listed: &[Listed],
    was: Option<&str>,
) -> Option<()> {
    // Whoever put it there since knows better.
    if lines.iter().any(|line| link_in(line, name).is_some()) {
        return None;
    }
    for own in listed {
        let left = own.now.as_ref();
        // Two may read alike under two headings: the nearer to where it was is the one.
        let alike = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| Some(*line) == left);
        let at = alike.map(|(at, _)| at).min_by_key(|at| at.abs_diff(own.at));
        let back = match (left, at) {
            (Some(_), Some(at)) => {
                lines[at] = own.was.clone();
                continue;
            }
            (Some(_), None) => {
                let link = link_in(&own.was, name).map(|link| &own.was[link]);
                let ends = if own.was.ends_with('\r') { "\r" } else { "" };
                format!("- {}{ends}", link.unwrap_or(name))
            }
            (None, _) => own.was.clone(),
        };
        // Where it stood, or among those it stood among where others went or came since.
        let place = was.and_then(|was| {
            let was: Vec<&str> = was.lines().collect();
            let now = lines.iter().map(|line| line.trim_end_matches('\r'));
            place_of(own.at, &was, &now.collect::<Vec<_>>())
        });
        let end = usize::from(lines.last().is_some_and(String::is_empty));
        let at = place.unwrap_or(own.at).min(lines.len() - end);
        // One without an end behind one that has its own was the last, and is again.
        let is_behind = at > 0 && lines[at - 1].ends_with('\r') && !back.ends_with('\r');
        if is_behind && lines[at..].iter().all(String::is_empty) {
            lines.truncate(at);
        }
        lines.insert(at, back);
    }
    (!listed.is_empty()).then_some(())
}

/// The memory at `place`, still as its reader saw it.
pub(crate) fn unchanged(place: &Path, was: &str) -> Result<String, String> {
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
pub(crate) async fn home(wsl: Option<&str>) -> Result<String, String> {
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
    let of = |name: &String| skill_places(name, folder.as_deref(), home.trim_end_matches('/'));
    let paths: Vec<Vec<String>> = names.iter().map(of).collect();
    let all = paths.concat();
    let mut places = places(wsl, &all).await.into_iter();
    let found = crate::panics::spawn_blocking(move || {
        let found = paths.into_iter().map(|paths| {
            let places: Vec<_> = places.by_ref().take(paths.len()).collect();
            let mut each = paths.into_iter().zip(places);
            let own = each.find_map(|(path, place)| {
                let own = read(path, Some(place?), true);
                // One that is there and is no text is the one its agent had, and no other.
                let is_there = !matches!(own.error.as_deref(), Some(GONE | NO_MEMORY));
                is_there.then_some(own)
            });
            // One that comes with its CLI has no file.
            let none = File::fails(String::new(), "");
            own.unwrap_or(File {
                error: None,
                ..none
            })
        });
        found.collect()
    });
    found.await.map_err(|error| error.to_string())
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
            // Where the folder of each memory lies is asked for with them.
            let list = |path: &String| {
                let path = slashed(path);
                folder_of(&path).map(|root| format!("{root}/MEMORY.md"))
            };
            let lists: Vec<Option<String>> = paths.iter().map(list).collect();
            let asked = paths.iter().chain(lists.iter().flatten()).cloned();
            let mut places = places(wsl, &asked.collect::<Vec<_>>()).await;
            let mut found = places.split_off(paths.len()).into_iter();
            let files = paths.into_iter().zip(places).zip(lists);
            let files = files.map(|((path, place), list)| {
                let list = list.and_then(|_| found.next().flatten());
                (path, place, list)
            });
            let files: Vec<_> = files.collect();
            let files = crate::panics::spawn_blocking(move || read_each(files, whole));
            let files = files.await.map_err(ran)?.into_iter();
            Ok(json!(files.map(|file| file.of(wsl)).collect::<Vec<_>>()))
        }
        Request::Skills { names, folder } => {
            let files = skills(wsl, names, folder).await?.into_iter();
            Ok(json!(files.map(|file| file.of(wsl)).collect::<Vec<_>>()))
        }
        Request::Write { path, text, was } => {
            let place = Place::of(wsl, &path).await?;
            let saved = crate::panics::spawn_blocking(move || {
                let _turn = turn();
                write(&place.file, &text, &was)?;
                // What it says from here on another may have written.
                Ok::<File, String>(File::says(path, text, true, &place.file))
            });
            Ok(json!(saved.await.map_err(ran)??.of(wsl)))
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
                let back = put_on(&place.list, &place.name, &listed);
                Ok::<Back, String>(Back {
                    file: File::says(path, text, true, &place.file),
                    trouble: back.err().map(|_| UNLISTED),
                })
            });
            let back = back.await.map_err(ran)??;
            Ok(json!(Back {
                file: back.file.of(wsl),
                ..back
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_path_is_told_as_the_system_that_has_it_writes_it() {
        let shared = r"\\wsl.localhost\Ubuntu\home\me\a.md";
        for (path, written, inside) in [
            (r"\\?\C:\me\a.md", r"C:\me\a.md", r"C:\me\a.md"),
            (
                r"\\?\UNC\server\me\a.md",
                r"\\server\me\a.md",
                r"\\server\me\a.md",
            ),
            // An agent of Windows calls one of a distribution as Windows does, and which one it is.
            (
                r"\\?\UNC\wsl.localhost\Ubuntu\home\me\a.md",
                shared,
                "/home/me/a.md",
            ),
            (shared, shared, "/home/me/a.md"),
            ("/home/me/a.md", "/home/me/a.md", "/home/me/a.md"),
        ] {
            let file = |wsl: Option<&str>| {
                let lies = Some(as_written(path));
                let file = File::fails(String::new(), "");
                File { lies, ..file }.of(wsl).lies
            };
            assert_eq!(file(None).as_deref(), Some(written));
            assert_eq!(file(Some("Ubuntu")).as_deref(), Some(inside));
        }
    }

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
    fn a_memory_comes_back_on_a_list_that_went_on_without_it() {
        let dir = tempfile::tempdir().unwrap();
        let list = dir.path().join("MEMORY.md");
        let text = || std::fs::read_to_string(&list).unwrap();
        let was = "- Top\n- [A](a.md), [B](b.md) — both\n- [A](a.md) — again\n";
        std::fs::write(&list, was).unwrap();
        let listed = take_off(&list, "a.md").unwrap();
        assert_eq!(text(), "- Top\n- [B](b.md) — both\n");
        put_on(&list, "a.md", &listed).unwrap();
        assert_eq!(text(), was);

        // Two lines that read alike once it is off them: it comes back to its own.
        let alike = "## One\n- [B](b.md)\n## Two\n- [A](a.md), [B](b.md)\n";
        std::fs::write(&list, alike).unwrap();
        let listed = take_off(&list, "a.md").unwrap();
        put_on(&list, "a.md", &listed).unwrap();
        assert_eq!(text(), alike);
        std::fs::write(&list, was).unwrap();

        // The other was forgotten too, and must not come back with it.
        let listed = take_off(&list, "a.md").unwrap();
        take_off(&list, "b.md").unwrap();
        assert_eq!(text(), "- Top\n");
        put_on(&list, "a.md", &listed).unwrap();
        assert_eq!(text(), "- Top\n- [A](a.md)\n- [A](a.md) — again\n");
        // An agent named it anew: that stays as it is.
        put_on(&list, "a.md", &listed).unwrap();
        assert_eq!(text(), "- Top\n- [A](a.md)\n- [A](a.md) — again\n");
    }

    /// The last line of a list may have no end, which is no half one of the line before it as that goes.
    #[test]
    fn the_last_line_goes_with_its_end() {
        let dir = tempfile::tempdir().unwrap();
        let list = dir.path().join("MEMORY.md");
        let text = || std::fs::read_to_string(&list).unwrap();
        for (was, left) in [
            ("- Top\n- [A](a.md)", "- Top"),
            ("- Top\n- [A](a.md)\n", "- Top\n"),
            ("- Top\r\n- [A](a.md)", "- Top\r\n"),
            ("- Top\r\n- [A](a.md)\r\n", "- Top\r\n"),
            (
                "- [A](a.md) \u{2014} one\r\n- [A](a.md)\r\n- Top\r\n",
                "- Top\r\n",
            ),
            (
                "- Top\r\n- [A](a.md) \u{2014} one\r\n- [A](a.md)",
                "- Top\r\n",
            ),
            ("- Top\r\n- [A](a.md), [B](b.md)", "- Top\r\n- [B](b.md)"),
        ] {
            std::fs::write(&list, was).unwrap();
            let listed = take_off(&list, "a.md").unwrap();
            assert_eq!(text(), left, "{was:?}");
            put_on(&list, "a.md", &listed).unwrap();
            assert_eq!(text(), was, "{was:?}");
        }
    }

    #[test]
    fn a_line_loses_its_links_to_one_memory_alone() {
        let of = |line: &str| unlisted(line, "a.md");
        assert_eq!(of("- [B](b.md) — like [A](aa.md)"), None);
        assert_eq!(of("- [A](a.md) — see [A again](a.md)"), Some(None));
        assert_eq!(of("- [[a]] — how"), Some(None));
        assert_eq!(of("- [[aa]], [B](b.md#a.md)"), None);
        let odd = unlisted("- [A](a(1).md), [B](b.md)", "a(1).md");
        assert_eq!(odd, Some(Some("- [B](b.md)".into())));
        for (line, left) in [
            ("- [A](a.md), [B](b.md) — both", "- [B](b.md) — both"),
            ("- [B](b.md), [A](a.md) — both", "- [B](b.md) — both"),
            ("- [A](a.md), [B](b.md), [A](a.md)\r", "- [B](b.md)\r"),
            // However a list writes them.
            ("- [A](./a.md#how), [B](b.md)", "- [B](b.md)"),
            ("- [A](<a.md>), [B](b.md)", "- [B](b.md)"),
            ("- [A](a.md \"Of a\"), [[b]]", "- [[b]]"),
            ("- [[a]], [[a|Again]], [B](b.md)", "- [B](b.md)"),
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
