//! Host-owned undo checkpoints. The caller supplies identities only, never paths or patches: which files of
//! a checkpoint it means it says by the names a look at that told. What an Undo took back comes back by its
//! receipt.
use crate::{
    protocol::file_changes::{FilePatch, Snapshot},
    providers::RunRequest,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    path: PathBuf,
    before: Option<String>,
    after: Option<String>,
    /// What the reply's recorded edits call it, for telling which of them are undone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    names: Vec<String>,
    /// The files a rename made one share it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    group: Option<usize>,
    /// The receipt of the Undo that took it back, empty from a release that gave none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    undone: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Record {
    conversation: String,
    run: String,
    scope: String,
    root: PathBuf,
    files: Vec<Entry>,
    state: String,
    /// The chat's own folder, where that leads to a worktree chats have by turns (worktrees/slots.rs). It is
    /// saved in place of the one it led to then, which can be another chat's later, and read as the one it
    /// leads to by now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    leads: Option<PathBuf>,
}
/// What an Undo did, or would do.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    /// The files it is about by their names, those left to undo while there are any.
    files: Vec<String>,
    /// Every one of them is undone.
    pub undone: bool,
    parts: Vec<Part>,
    /// What brings back what this Undo took.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receipt: Option<String>,
    /// How the replies are marked in their chat now, for an interface that shows a copy of it.
    pub marks: Vec<crate::relay_sync::undone::Marked>,
    #[serde(skip)]
    pub found: Vec<Found>,
    /// The replies whose files changed now, or since one that was cut short.
    #[serde(skip)]
    pub went: Vec<Went>,
}

/// A reply some files of which were undone, or brought back.
#[derive(Clone, Debug, PartialEq)]
pub struct Went {
    pub run: String,
    pub back: bool,
}

/// A file as Undo has it, with the name it had before where a reply renamed it: both go together.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Part {
    name: String,
    /// What the replies' recorded edits call it.
    paths: Vec<String>,
    undone: bool,
    /// It is not as the reply left it, so it cannot be undone.
    changed: bool,
}

/// What of a reply is undone, by its checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub run: String,
    pub files: Vec<String>,
    pub all: bool,
}

fn read(path: &Path) -> Result<Option<String>, String> {
    let file = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("Cannot read a file for Undo".into()),
    };
    if !file
        .metadata()
        .map_err(|_| "Cannot inspect a file")?
        .is_file()
    {
        return Err("Undo supports regular files only".into());
    }
    let mut bytes = Vec::new();
    (&file)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read a file for Undo")?;
    if bytes.contains(&0) {
        return Err("Undo supports text files only".into());
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| "Undo supports UTF-8 text files only".into())
}

/// Reject traversal, links/reparse points and files outside the verified working directory.
fn checked(root: &Path, path: &Path) -> Result<PathBuf, String> {
    if root
        .canonicalize()
        .map_err(|_| "The working folder is unavailable")?
        != root
    {
        return Err("The working folder changed since this response".into());
    }
    let relative = path
        .strip_prefix(root)
        .map_err(|_| "An edited file is outside this chat's working folder")?;
    if relative.as_os_str().is_empty() {
        return Err("Invalid Undo file path".into());
    }
    let mut result = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err("Invalid Undo file path".into());
        };
        if name.to_string_lossy().contains(':')
            || name.to_string_lossy().eq_ignore_ascii_case(".git")
        {
            return Err("Protected file path".into());
        }
        result.push(name);
        match std::fs::symlink_metadata(&result) {
            Ok(meta) => {
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if meta.file_attributes() & 0x400 != 0 {
                        return Err("Undo cannot follow file links".into());
                    }
                }
                if meta.file_type().is_symlink() {
                    return Err("Undo cannot follow file links".into());
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err("Cannot inspect an Undo path".into()),
        }
    }
    if !result.parent().is_some_and(Path::is_dir) {
        return Err("An edited file's directory is unavailable".into());
    }
    Ok(result)
}

fn reverse(current: Option<&str>, patch: &FilePatch) -> Result<Option<String>, String> {
    let hunks = patch
        .hunks
        .as_ref()
        .ok_or("A complete diff was not recorded for every file")?;
    if (patch.kind == "deleted") != current.is_none() {
        return Err("A file no longer matches the recorded edit".into());
    }
    let mut lines: Vec<String> = current
        .unwrap_or_default()
        .split_inclusive('\n')
        .map(String::from)
        .collect();
    for h in hunks.iter().rev() {
        let mut old = Vec::<String>::new();
        let mut new = Vec::<String>::new();
        let mut previous = ' ';
        for line in &h.lines {
            if line == "\\ No newline at end of file" {
                if previous != '+' {
                    old.last_mut().ok_or("Invalid diff")?.pop();
                }
                if previous != '-' {
                    new.last_mut().ok_or("Invalid diff")?.pop();
                }
                continue;
            }
            previous = line.chars().next().ok_or("Invalid diff")?;
            let value = format!("{}\n", &line[1..]);
            match previous {
                ' ' => {
                    old.push(value.clone());
                    new.push(value);
                }
                '-' => old.push(value),
                '+' => new.push(value),
                _ => return Err("Invalid diff".into()),
            }
        }
        if old.len() as u64 != h.old_lines || new.len() as u64 != h.new_lines {
            return Err("Invalid diff counts".into());
        }
        let index = if h.new_lines == 0 {
            h.new_start
        } else {
            h.new_start.checked_sub(1).ok_or("Invalid diff position")?
        } as usize;
        let end = index
            .checked_add(new.len())
            .ok_or("Invalid diff position")?;
        if lines.get(index..end) != Some(new.as_slice()) {
            return Err("A file no longer matches the recorded edit".into());
        }
        lines.splice(index..end, old);
    }
    let value = lines.concat();
    if patch.kind == "added" {
        if !value.is_empty() {
            return Err("The newly added file has other content".into());
        }
        Ok(None)
    } else {
        Ok(Some(value))
    }
}

/// How a reply's edits name the folder of its chat.
#[derive(Clone, Copy, Default)]
struct Reported<'a> {
    root: Option<&'a str>,
    /// It leads to the folder the reply worked in (`Record::leads`).
    leads: bool,
}

impl<'a> Reported<'a> {
    /// The rest of a path within it.
    fn within<'b>(&self, path: &'b str) -> Option<&'b str> {
        let root = self.root?.trim_end_matches(['/', '\\']);
        if let Some(rest) = path.strip_prefix(&format!("{}/", self.root?.trim_end_matches('/'))) {
            return Some(rest);
        }
        // Whatever else leads out of it is refused below, but this link is the app's own.
        let (own, rest) = (path.get(..root.len())?, path.get(root.len()..)?);
        let plain = |path: &str| match cfg!(windows) {
            true => path.replace('\\', "/").to_lowercase(),
            false => path.to_owned(),
        };
        let rest = rest.strip_prefix(['/', '\\'])?;
        (self.leads && plain(own) == plain(root)).then_some(rest)
    }
}

fn path_for(root: &Path, reported: Reported, value: &str) -> Result<PathBuf, String> {
    if crate::protocol::file_changes::private_path(value) {
        return Err("Undo does not record private files".into());
    }
    let path = Path::new(value);
    let path = if let Some(relative) = reported.within(value) {
        root.join(relative)
    } else if path.is_absolute() {
        // Inspect the original spelling before canonicalizing: otherwise an ancestor
        // symlink could disappear from the checked path even inside the working folder.
        for ancestor in path.ancestors() {
            if let Ok(meta) = std::fs::symlink_metadata(ancestor) {
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if meta.file_attributes() & 0x400 != 0 {
                        return Err("Undo cannot follow file links".into());
                    }
                }
                if meta.file_type().is_symlink() {
                    return Err("Undo cannot follow file links".into());
                }
            }
        }
        // Windows canonical paths have a device prefix; normalize a recorded absolute path
        // through its parent without following a potentially missing/deleted leaf.
        let parent = path
            .parent()
            .ok_or("Invalid file path")?
            .canonicalize()
            .map_err(|_| "An edited directory is unavailable")?;
        parent.join(path.file_name().ok_or("Invalid file path")?)
    } else {
        root.join(path)
    };
    checked(root, &path)
}

fn checkpoint(
    root: PathBuf,
    reported: Reported,
    snapshot: &Snapshot,
) -> Result<Vec<Entry>, String> {
    let mut states: BTreeMap<PathBuf, (Option<String>, Option<String>)> = BTreeMap::new();
    let mut names: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
    let mut called = |path: &Path, name: &str| {
        let names = names.entry(path.into()).or_default();
        if !names.iter().any(|known| known == name) {
            names.push(name.into());
        }
    };
    // The files each rename made one.
    let mut groups: Vec<BTreeSet<PathBuf>> = Vec::new();
    for edit in snapshot.edits.iter().rev() {
        for patch in edit.files.iter().rev() {
            let path = path_for(&root, reported, &patch.path)?;
            called(&path, &patch.path);
            if !states.contains_key(&path) {
                let content = read(&path)?;
                states.insert(path.clone(), (content.clone(), content));
            }
            let current = states.get(&path).unwrap().0.as_deref();
            let original = reverse(current, patch)?;
            if let Some(previous) = &patch.previous_path {
                let name = previous;
                let previous = path_for(&root, reported, previous)?;
                if previous != path {
                    called(&previous, name);
                    let mut one = BTreeSet::from([path.clone(), previous.clone()]);
                    groups.retain(|group| {
                        let apart = group.is_disjoint(&one);
                        if !apart {
                            one.extend(group.iter().cloned());
                        }
                        apart
                    });
                    groups.push(one);
                    if !states.contains_key(&previous) {
                        let content = read(&previous)?;
                        states.insert(previous.clone(), (content.clone(), content));
                    }
                    if states[&previous].0.is_some() {
                        return Err("A rename's original path is occupied".into());
                    }
                    states.get_mut(&previous).unwrap().0 = original;
                    states.get_mut(&path).unwrap().0 = None;
                    continue;
                }
            }
            states.get_mut(&path).unwrap().0 = original;
        }
    }
    Ok(states
        .into_iter()
        .filter(|(_, (a, b))| a != b)
        .map(|(path, (before, after))| Entry {
            names: names.remove(&path).unwrap_or_default(),
            group: groups.iter().position(|group| group.contains(&path)),
            undone: None,
            path,
            before,
            after,
        })
        .collect())
}

fn save(path: &Path, record: &Record) -> Result<(), String> {
    match &record.leads {
        Some(own) => write_json(path, &record.at(own.clone())),
        None => write_json(path, record),
    }
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let bytes = serde_json::to_vec(value).map_err(|_| "Cannot encode Undo checkpoint")?;
    let parent = path.parent().ok_or("Invalid checkpoint path")?;
    std::fs::create_dir_all(parent).map_err(|_| "Cannot create Undo storage")?;
    let mut file =
        tempfile::NamedTempFile::new_in(parent).map_err(|_| "Cannot prepare Undo checkpoint")?;
    file.write_all(&bytes)
        .map_err(|_| "Cannot save Undo checkpoint")?;
    file.as_file()
        .sync_all()
        .map_err(|_| "Cannot flush Undo checkpoint")?;
    file.persist(path)
        .map_err(|_| "Cannot finish Undo checkpoint")?;
    Ok(())
}

/// The distribution a chat of the profile works in, whose files Windows reaches by its share.
fn shared_by(profile: &crate::profiles::Profile) -> Option<&str> {
    let own = profile.distribution.as_deref();
    own.or(profile.folder_distribution.as_deref())
}

pub async fn capture(
    app: &crate::App,
    request: &RunRequest,
    snapshot: &Snapshot,
) -> Result<(), String> {
    let Some(conversation) = &request.conversation_id else {
        return Ok(());
    };
    if snapshot.edits.is_empty() {
        return Ok(());
    }
    let data = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Cannot locate Undo storage")?;
    let profile = crate::profiles::current();
    let dedicated = crate::standalone::lookup(
        &data,
        conversation,
        &request.agent.provider,
        request.location.as_ref(),
    )? == Some(crate::standalone::Directory::Dedicated);
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut reported = request.location.as_ref().map(|l| l.path.clone());
    // Where the chat's own folder leads to a worktree, that is where it worked.
    let location = request.location.as_ref();
    let works_in = location.map(|own| crate::worktrees::works_in(&data, own));
    let leads = reported
        .clone()
        .filter(|own| works_in.as_ref() != Some(own));
    let on_windows = async |path: &str| -> Result<PathBuf, String> {
        match shared_by(&profile) {
            Some(distribution) => crate::folders::windows_path(distribution, path).await,
            None => Ok(PathBuf::from(path)),
        }
    };
    let folder = if let Some(distribution) = &profile.distribution {
        #[cfg(windows)]
        {
            if reported.is_none() {
                let suffix = if dedicated {
                    format!("standalone/{conversation}")
                } else {
                    "runtime".into()
                };
                let mut command = tokio::process::Command::new("wsl.exe");
                command
                    .args([
                        "--distribution",
                        distribution,
                        "--exec",
                        "bash",
                        "-c",
                        "printf '%s/.local/share/%s/%s' \"$HOME\" \"$1\" \"$2\"",
                        "studio-undo",
                        &profile.namespace,
                        &suffix,
                    ])
                    .creation_flags(0x08000000)
                    .kill_on_drop(true);
                let output = command
                    .output()
                    .await
                    .map_err(|_| "Cannot locate Undo folder")?;
                if !output.status.success() {
                    return Err("Cannot locate Undo folder".into());
                }
                reported =
                    Some(String::from_utf8(output.stdout).map_err(|_| "Invalid Undo folder")?);
            }
            let works_in = works_in.as_deref().or(reported.as_deref());
            on_windows(works_in.unwrap_or_default()).await?
        }
        #[cfg(not(windows))]
        {
            let _ = distribution;
            return Err("Managed WSL Undo requires Windows".into());
        }
    } else if let Some(works_in) = &works_in {
        on_windows(works_in).await?
    } else if dedicated {
        data.join("standalone").join(conversation)
    } else {
        data.join("chat-runtime")
    };
    let root = folder
        .canonicalize()
        .map_err(|_| "The working folder is unavailable")?;
    let named = Reported {
        root: reported.as_deref(),
        leads: leads.is_some(),
    };
    let files = checkpoint(root.clone(), named, snapshot)?;
    let record = Record {
        leads: match &leads {
            // As it is named and not as it is reached: that is another worktree by the time of an Undo.
            Some(own) => Some(match shared_by(&profile) {
                Some(distribution) => crate::memories::files::shared(distribution, own)
                    .ok_or("The working folder is unavailable")?,
                None => PathBuf::from(own),
            }),
            None => None,
        },
        conversation: conversation.clone(),
        run: request.run_id.clone(),
        scope: crate::providers::sessions::location_scope(
            &request.agent.provider,
            request.location.as_ref(),
        )?
        .text,
        root,
        files,
        state: "ready".into(),
    };
    save(
        &data.join("undo").join(format!("{}.json", request.run_id)),
        &record,
    )
}

fn write_content(path: &Path, content: Option<&str>) -> Result<(), String> {
    if let Some(content) = content {
        let permissions = std::fs::metadata(path).ok().map(|m| m.permissions());
        let mut file = tempfile::NamedTempFile::new_in(path.parent().ok_or("Invalid file path")?)
            .map_err(|_| "Cannot prepare restored file")?;
        file.write_all(content.as_bytes())
            .map_err(|_| "Cannot restore file")?;
        if let Some(permissions) = permissions {
            file.as_file()
                .set_permissions(permissions)
                .map_err(|_| "Cannot preserve file permissions")?;
        }
        file.as_file()
            .sync_all()
            .map_err(|_| "Cannot flush restored file")?;
        file.persist(path)
            .map_err(|_| "Cannot replace restored file")?;
    } else if path.exists() {
        std::fs::remove_file(path).map_err(|_| "Cannot remove the added file")?;
    }
    Ok(())
}

/// One Undo, or the taking back of one. Whoever asks names replies and files as a look at them told, never
/// paths to write or what to write there: those are the checkpoints' alone.
pub struct Ask<'a> {
    /// The replies whose edits it is about, in the order they were made.
    pub runs: &'a [String],
    /// The files it takes back, by the names of their parts; all of them where it names none.
    pub files: Option<&'a [String]>,
    /// The Undo whose files come back, by its receipt.
    pub back: Option<&'a str>,
    /// Without it nothing changes.
    pub commit: bool,
}

/// A checkpoint as it is saved, and where.
struct Held {
    file: PathBuf,
    record: Record,
}

/// What one Undo does, written down before it changes a file, so that one that was cut short is finished
/// before anything else is undone.
#[derive(Serialize, Deserialize)]
struct Journal {
    receipt: String,
    back: bool,
    writes: Vec<Swap>,
    /// The entries whose files it undoes or brings back: a reply's run, and which of its files.
    entries: Vec<(String, usize)>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Swap {
    root: PathBuf,
    path: PathBuf,
    from: Side,
    to: Side,
}
/// The content of a file on one side of a reply's edits.
#[derive(Clone, Serialize, Deserialize)]
struct Side {
    run: String,
    file: usize,
    before: bool,
}

type Records = BTreeMap<String, Held>;

impl Side {
    fn content<'a>(&self, records: &'a Records) -> Result<&'a Option<String>, String> {
        let held = records.get(&self.run);
        let entry = held.and_then(|held| held.record.files.get(self.file));
        let entry = entry.ok_or("Invalid Undo checkpoint")?;
        Ok(if self.before {
            &entry.before
        } else {
            &entry.after
        })
    }
}

impl Record {
    /// The same with its folder at `root`.
    fn at(&self, root: PathBuf) -> Self {
        let moved = |entry: &Entry| Entry {
            path: match entry.path.strip_prefix(&self.root) {
                Ok(within) => root.join(within),
                Err(_) => entry.path.clone(),
            },
            ..entry.clone()
        };
        Self {
            files: self.files.iter().map(moved).collect(),
            root,
            ..self.clone()
        }
    }

    /// Tells each file that is undone, as releases before files could be chosen told it of all at once.
    fn settle(&mut self) -> Result<(), String> {
        let told = self.files.iter().any(|entry| entry.undone.is_some());
        let whole = self.state == "undone";
        if !whole && (told || self.state != "applying") {
            return Ok(());
        }
        for entry in self.files.iter_mut().filter(|entry| entry.undone.is_none()) {
            // One such a release began and never finished left some of the files restored.
            if whole || read(&checked(&self.root, &entry.path)?)? == entry.before {
                entry.undone = Some(String::new());
            }
        }
        Ok(())
    }

    fn all_undone(&self) -> bool {
        self.files.iter().all(|entry| entry.undone.is_some())
    }

    /// An earlier release finishes what is "applying" from either side of each file, so it takes back the
    /// rest of a reply some files of which are undone.
    fn state(&self) -> &'static str {
        match self.files.iter().any(|entry| entry.undone.is_some()) {
            _ if self.all_undone() => "undone",
            true => "applying",
            false => "ready",
        }
    }

    /// A file as it is told, from the folder of the chat on.
    fn name(&self, entry: &Entry) -> String {
        let path = entry.path.strip_prefix(&self.root);
        path.unwrap_or(&entry.path).to_string_lossy().into_owned()
    }

    /// What of the reply is undone, by the names its edits have for the files.
    fn found(&self) -> Found {
        let undone = self.files.iter().filter(|entry| entry.undone.is_some());
        let names = undone.flat_map(|entry| match entry.names.is_empty() {
            true => vec![self.name(entry).replace('\\', "/")],
            false => entry.names.clone(),
        });
        let mut files: Vec<String> = Vec::new();
        for name in names {
            if !files.contains(&name) {
                files.push(name);
            }
        }
        Found {
            run: self.run.clone(),
            files,
            all: self.all_undone(),
        }
    }
}

/// What tells one file from another: Windows knows it whatever the case of its name.
fn key(path: &Path) -> String {
    let path = path.to_string_lossy();
    if cfg!(windows) {
        path.to_lowercase()
    } else {
        path.into_owned()
    }
}

fn journal_of(data: &Path, conversation: &str) -> PathBuf {
    let folder = data.join("undo").join("pending");
    folder.join(format!("{conversation}.json"))
}

fn load(data: &Path, run: &str) -> Result<Option<Held>, String> {
    let file = data.join("undo").join(format!("{run}.json"));
    let Some(text) = read(&file)? else {
        return Ok(None);
    };
    let mut record: Record = serde_json::from_str(&text).map_err(|_| "Invalid Undo checkpoint")?;
    // The chat had a worktree of its own then, in the folder that leads to one of those chats have by turns since.
    if record.leads.is_none() {
        let own = crate::memories::files::as_written(&record.root.to_string_lossy());
        record.leads = crate::worktrees::is_led(data, &own).then(|| own.into());
    }
    // Its chat may have another worktree by now, or none, in which nothing can be undone.
    let reached = record.leads.as_deref().map(crate::folders::reached);
    let real = reached.and_then(|own| own.canonicalize().ok());
    let record = match real {
        Some(real) => record.at(real),
        None => record,
    };
    Ok(Some(Held { file, record }))
}

/// Notes what `journal` did in the checkpoints, and is done with it.
fn note(journal: &Journal, records: &mut Records, file: &Path) -> Result<(), String> {
    for (run, at) in &journal.entries {
        let held = records.get_mut(run);
        let entry = held.and_then(|held| held.record.files.get_mut(*at));
        let entry = entry.ok_or("Invalid Undo checkpoint")?;
        entry.undone = (!journal.back).then(|| journal.receipt.clone());
    }
    for held in records.values_mut() {
        if journal
            .entries
            .iter()
            .any(|(run, _)| *run == held.record.run)
        {
            held.record.state = held.record.state().into();
            save(&held.file, &held.record)?;
        }
    }
    std::fs::remove_file(file).map_err(|_| "Cannot finish Undo".into())
}

impl Journal {
    fn went(&self) -> Vec<Went> {
        let mut went: Vec<Went> = Vec::new();
        for (run, _) in &self.entries {
            if went.iter().all(|known| known.run != *run) {
                went.push(Went {
                    run: run.clone(),
                    back: self.back,
                });
            }
        }
        went
    }
}

/// Finishes the Undo of the chat that was cut short, if one was. A file somebody changed since stays.
fn finish(data: &Path, conversation: &str) -> Result<Vec<Went>, String> {
    let file = journal_of(data, conversation);
    let Some(text) = read(&file)? else {
        return Ok(Vec::new());
    };
    let journal: Journal = serde_json::from_str(&text).map_err(|_| "Invalid Undo checkpoint")?;
    let mut records = Records::new();
    for (run, _) in &journal.entries {
        if !records.contains_key(run) {
            // One whose checkpoint is gone has nothing to be finished by.
            let Some(held) = load(data, run)? else {
                std::fs::remove_file(&file).map_err(|_| "Cannot finish Undo")?;
                return Ok(Vec::new());
            };
            records.insert(run.clone(), held);
        }
    }
    for write in &journal.writes {
        // Where the folder of its chat leads now, not where it did.
        let own = records.get(&write.from.run).map(|held| &held.record);
        let own = own.filter(|own| own.leads.is_some());
        let own = own.and_then(|own| Some((&own.root, &own.files.get(write.from.file)?.path)));
        let (root, path) = own.unwrap_or((&write.root, &write.path));
        checked(root, path)?;
        if read(path)? == *write.from.content(&records)? {
            write_content(path, write.to.content(&records)?.as_deref()).map_err(|e| {
                format!("{e}. Some files may already be restored; retry to finish Undo.")
            })?;
        }
    }
    note(&journal, &mut records, &file)?;
    Ok(journal.went())
}

/// Changes every file or none of them.
fn change(
    data: &Path,
    conversation: &str,
    journal: &Journal,
    records: &mut Records,
) -> Result<(), String> {
    let file = journal_of(data, conversation);
    write_json(&file, journal)?;
    let mut done: Vec<&Swap> = Vec::new();
    let mut failed = None;
    for write in &journal.writes {
        let went = checked(&write.root, &write.path).and_then(|_| {
            if read(&write.path)? != *write.from.content(records)? {
                return Err("A file changed meanwhile".into());
            }
            write_content(&write.path, write.to.content(records)?.as_deref())
        });
        if let Err(error) = went {
            failed = Some(error);
            break;
        }
        done.push(write);
    }
    let Some(error) = failed else {
        return note(journal, records, &file);
    };
    for write in done.into_iter().rev() {
        let returned = write.from.content(records);
        let returned = returned.and_then(|before| write_content(&write.path, before.as_deref()));
        if returned.is_err() {
            return Err(format!(
                "{error}. Some files may already be restored; retry to finish Undo."
            ));
        }
    }
    let _ = std::fs::remove_file(&file);
    Err(format!("{error}. No file was changed."))
}

/// The entries of one file, in the order of the replies that edited it: which checkpoint, and which of its
/// files.
type Chain = Vec<(usize, usize)>;

/// Files that are undone together: one alone, or one with the name it had before.
struct Unit {
    name: String,
    chains: Vec<Chain>,
}

struct Looked {
    held: Vec<Held>,
    units: Vec<Unit>,
}

impl Looked {
    fn of(held: Vec<Held>) -> Self {
        let mut chains: BTreeMap<String, Chain> = BTreeMap::new();
        for (which, own) in held.iter().enumerate() {
            for (at, entry) in own.record.files.iter().enumerate() {
                chains
                    .entry(key(&entry.path))
                    .or_default()
                    .push((which, at));
            }
        }
        // Files belong together that a reply renamed, or that are called the same in the folder of the chat
        // and in the worktree it moved to.
        let mut units: Vec<Unit> = Vec::new();
        let entry = |(which, at): (usize, usize)| &held[which].record.files[at];
        for chain in chains.into_values() {
            let last = chain[chain.len() - 1];
            let name = held[last.0].record.name(entry(last));
            let is_one = |unit: &Unit| {
                let mut others = unit.chains.iter().flatten();
                unit.name == name
                    || others.any(|other| {
                        chain.iter().any(|own| {
                            let group = entry(*own).group;
                            own.0 == other.0 && group.is_some() && group == entry(*other).group
                        })
                    })
            };
            let (with, apart): (Vec<Unit>, Vec<Unit>) = units.into_iter().partition(is_one);
            let mut whole: Vec<Chain> = with.into_iter().flat_map(|unit| unit.chains).collect();
            whole.push(chain);
            // It is called what it is called now, or was last.
            let newest = whole.iter().map(|chain| chain[chain.len() - 1]);
            let named = newest.max_by_key(|own| (entry(*own).after.is_some(), own.0));
            let named = named.unwrap_or(last);
            units = apart;
            units.push(Unit {
                name: held[named.0].record.name(entry(named)),
                chains: whole,
            });
        }
        units.sort_by(|a, b| a.name.cmp(&b.name));
        Self { held, units }
    }

    fn entry(&self, (which, at): (usize, usize)) -> &Entry {
        &self.held[which].record.files[at]
    }

    /// The entries of `chain` that `counts`, if any.
    fn those(&self, chain: &Chain, counts: impl Fn(&Entry) -> bool) -> Option<Chain> {
        let those = chain.iter().copied().filter(|own| counts(self.entry(*own)));
        let those: Chain = those.collect();
        (!those.is_empty()).then_some(those)
    }

    /// What undoing the entries of `chain` changes, or with `back` bringing them back. Fails where the file
    /// is not as they left it.
    fn write(&self, chain: &Chain, back: bool) -> Result<Swap, String> {
        let (first, last) = (chain[0], chain[chain.len() - 1]);
        let side = |own: (usize, usize), before: bool| Side {
            run: self.held[own.0].record.run.clone(),
            file: own.1,
            before,
        };
        let (from, to) = match back {
            false => (side(last, false), side(first, true)),
            true => (side(first, true), side(last, false)),
        };
        let is = match back {
            false => &self.entry(last).after,
            true => &self.entry(first).before,
        };
        let (root, path) = (&self.held[last.0].record.root, &self.entry(last).path);
        checked(root, path)?;
        let follow = chain.windows(2);
        let mut follow = follow.map(|two| (self.entry(two[0]), self.entry(two[1])));
        if read(path)? != *is || follow.any(|(one, next)| one.after != next.before) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            return Err(match back {
                false => {
                    format!("{name} has changed since this response. Undo was not applied.")
                }
                true => format!("{name} has changed since Undo. Nothing was brought back."),
            });
        }
        Ok(Swap {
            root: root.clone(),
            path: path.clone(),
            from,
            to,
        })
    }

    fn part(&self, unit: &Unit) -> Part {
        let entries = || unit.chains.iter().flatten().map(|own| self.entry(*own));
        let mut paths: Vec<String> = Vec::new();
        for name in entries().flat_map(|entry| &entry.names) {
            if !paths.contains(name) {
                paths.push(name.clone());
            }
        }
        let left = unit.chains.iter();
        let left: Vec<Chain> = left
            .filter_map(|chain| self.those(chain, |entry| entry.undone.is_none()))
            .collect();
        Part {
            name: unit.name.clone(),
            paths,
            undone: left.is_empty(),
            changed: left.iter().any(|chain| self.write(chain, false).is_err()),
        }
    }

    fn preview(&self, receipt: Option<String>) -> Preview {
        let parts: Vec<Part> = self.units.iter().map(|unit| self.part(unit)).collect();
        let undone = parts.iter().all(|part| part.undone);
        let listed = parts.iter().filter(|part| undone || !part.undone);
        Preview {
            files: listed.map(|part| part.name.clone()).collect(),
            undone,
            parts,
            receipt,
            marks: Vec::new(),
            found: self.held.iter().map(|held| held.record.found()).collect(),
            went: Vec::new(),
        }
    }
}

/// Takes back what the replies of `ask` edited, brings back what an Undo took, or only tells which files
/// that would be. The chat works in one of the places `scopes` names, or did before it moved to a worktree of
/// it.
pub fn apply(
    data: &Path,
    conversation: &str,
    scopes: &[crate::providers::sessions::Fingerprint],
    ask: &Ask,
) -> Result<Preview, String> {
    uuid::Uuid::parse_str(conversation).map_err(|_| "Invalid conversation id")?;
    let finished = finish(data, conversation)?;
    let mut preview = looked_at(data, conversation, scopes, ask)?;
    preview.went.extend(finished);
    Ok(preview)
}

fn looked_at(
    data: &Path,
    conversation: &str,
    scopes: &[crate::providers::sessions::Fingerprint],
    ask: &Ask,
) -> Result<Preview, String> {
    let alone = ask.runs.len() == 1;
    let mut held = Vec::new();
    for run in ask.runs {
        uuid::Uuid::parse_str(run).map_err(|_| "Invalid run id")?;
        let Some(mut own) = load(data, run)? else {
            continue;
        };
        let record = &own.record;
        let here = scopes.iter().any(|scope| scope.matches(&record.scope));
        if record.conversation != conversation || record.run != *run || !here {
            if alone {
                return Err(
                    "Undo checkpoint belongs to a different conversation or computer".into(),
                );
            }
            continue;
        }
        own.record.settle()?;
        if alone || !own.record.files.is_empty() {
            held.push(own);
        }
    }
    if held.is_empty() {
        return Err("No complete Undo checkpoint is available on this computer for that response. Older responses, private files, shell edits, and incomplete diffs cannot be undone here.".into());
    }
    let looked = Looked::of(held);
    if looked.units.is_empty() {
        return Err("This response has no reversible file changes".into());
    }
    let mut chosen: Vec<Chain> = Vec::new();
    match (ask.back, ask.files) {
        (Some(receipt), _) => {
            let chains = looked.units.iter().flat_map(|unit| &unit.chains);
            chosen.extend(chains.filter_map(|chain| {
                looked.those(chain, |entry| entry.undone.as_deref() == Some(receipt))
            }));
        }
        // A look at each file says of it alone that it changed.
        (None, Some(_)) if !ask.commit => return Ok(looked.preview(None)),
        (None, files) => {
            if let Some(name) = files
                .into_iter()
                .flatten()
                .find(|name| looked.units.iter().all(|unit| unit.name != **name))
            {
                return Err(format!(
                    "{name} is no longer among these edits. Reopen Undo."
                ));
            }
            let units = looked.units.iter();
            let units = units.filter(|unit| files.is_none_or(|files| files.contains(&unit.name)));
            let chains = units.flat_map(|unit| &unit.chains);
            chosen.extend(
                chains.filter_map(|chain| looked.those(chain, |entry| entry.undone.is_none())),
            );
        }
    }
    // Every file is looked at before any of them changes.
    let back = ask.back.is_some();
    let writes = chosen.iter().map(|chain| looked.write(chain, back));
    let writes = writes.collect::<Result<Vec<Swap>, String>>()?;
    if !ask.commit || writes.is_empty() {
        return Ok(looked.preview(None));
    }
    let Looked { held, .. } = &looked;
    let entries = chosen.iter().flatten();
    let entries = entries.map(|(which, at)| (held[*which].record.run.clone(), *at));
    let journal = Journal {
        receipt: uuid::Uuid::new_v4().to_string(),
        back,
        writes,
        entries: entries.collect(),
    };
    let order: Vec<String> = held.iter().map(|held| held.record.run.clone()).collect();
    let mut records: Records = order.iter().cloned().zip(looked.held).collect();
    change(data, conversation, &journal, &mut records)?;
    let held = order.iter().filter_map(|run| records.remove(run)).collect();
    let mut preview = Looked::of(held).preview((!back).then(|| journal.receipt.clone()));
    preview.went = journal.went();
    Ok(preview)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::file_changes::{Edit, Hunk};
    use crate::providers::sessions::Fingerprint;
    fn place(name: &str) -> Fingerprint {
        Fingerprint::of(&[("path", name.into()), ("computer", "here".into())]).unwrap()
    }
    fn undo(
        data: &Path,
        conversation: &str,
        run: &str,
        at: &str,
        commit: bool,
    ) -> Result<Preview, String> {
        let runs = [run.to_owned()];
        let ask = Ask {
            runs: &runs,
            files: None,
            back: None,
            commit,
        };
        apply(data, conversation, &[place(at)], &ask)
    }
    fn patch(path: &str, before: &str, after: &str) -> FilePatch {
        FilePatch {
            path: path.into(),
            previous_path: None,
            kind: "modified".into(),
            hunks: Some(vec![Hunk {
                old_start: 1,
                old_lines: 1,
                new_start: 1,
                new_lines: 1,
                lines: vec![format!("-{before}"), format!("+{after}")],
            }]),
        }
    }
    fn fixture() -> (tempfile::TempDir, String, String) {
        (
            tempfile::tempdir().unwrap(),
            uuid::Uuid::new_v4().to_string(),
            uuid::Uuid::new_v4().to_string(),
        )
    }
    /// A chat's folder, whose replies edited it one after another.
    struct Desk {
        dir: tempfile::TempDir,
        conversation: String,
        runs: Vec<String>,
    }
    impl Desk {
        fn new() -> Self {
            let (dir, conversation, _) = fixture();
            std::fs::create_dir(dir.path().join("project")).unwrap();
            Self {
                dir,
                conversation,
                runs: Vec::new(),
            }
        }
        fn write(&self, file: &str, content: &str) {
            std::fs::write(self.dir.path().join("project").join(file), content).unwrap();
        }
        fn read(&self, file: &str) -> Option<String> {
            std::fs::read_to_string(self.dir.path().join("project").join(file)).ok()
        }
        fn replies(&mut self, patches: Vec<FilePatch>) -> String {
            let run = uuid::Uuid::new_v4().to_string();
            record(self.dir.path(), &self.conversation, &run, patches);
            self.runs.push(run.clone());
            run
        }
        fn ask(
            &self,
            runs: &[String],
            files: Option<&[&str]>,
            back: Option<&str>,
            commit: bool,
        ) -> Result<Preview, String> {
            let files = files.map(|files| files.iter().map(|file| file.to_string()).collect());
            let files: Option<Vec<String>> = files;
            let ask = Ask {
                runs,
                files: files.as_deref(),
                back,
                commit,
            };
            apply(
                self.dir.path(),
                &self.conversation,
                &[place("project")],
                &ask,
            )
        }
        fn saved(&self, run: &str) -> serde_json::Value {
            let file = self.dir.path().join("undo").join(format!("{run}.json"));
            serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
        }
        fn save(&self, run: &str, record: &serde_json::Value) {
            let file = self.dir.path().join("undo").join(format!("{run}.json"));
            std::fs::write(file, record.to_string()).unwrap();
        }
        fn is_pending(&self) -> bool {
            journal_of(self.dir.path(), &self.conversation).exists()
        }
    }
    /// Each part by its name, and whether it is undone or changed.
    fn parts(preview: &Preview) -> Vec<(&str, bool, bool)> {
        let parts = preview.parts.iter();
        parts
            .map(|part| (&*part.name, part.undone, part.changed))
            .collect()
    }
    fn record(root: &Path, conversation: &str, run: &str, patches: Vec<FilePatch>) {
        let project = root.join("project").canonicalize().unwrap();
        let snapshot = Snapshot {
            revision: 1,
            edits: vec![Edit {
                id: "edit".into(),
                files: patches,
            }],
        };
        let files = checkpoint(project.clone(), Reported::default(), &snapshot).unwrap();
        save(
            &root.join("undo").join(format!("{run}.json")),
            &Record {
                conversation: conversation.into(),
                run: run.into(),
                scope: place("project").text,
                root: project,
                files,
                state: "ready".into(),
                leads: None,
            },
        )
        .unwrap();
    }
    #[test]
    fn refuses_later_edits_before_writing_any_files_then_undoes_idempotently() {
        let (dir, conversation, run) = fixture();
        let project = dir.path().join("project");
        std::fs::create_dir(&project).unwrap();
        std::fs::write(project.join("a.txt"), "after\n").unwrap();
        std::fs::write(project.join("b.txt"), "after\n").unwrap();
        record(
            dir.path(),
            &conversation,
            &run,
            vec![
                patch("a.txt", "before", "after"),
                patch("b.txt", "before", "after"),
            ],
        );
        let preview = undo(dir.path(), &conversation, &run, "project", false).unwrap();
        assert_eq!(preview.files.len(), 2);
        assert_eq!(
            std::fs::read_to_string(project.join("a.txt")).unwrap(),
            "after\n"
        );
        std::fs::write(project.join("b.txt"), "user edit\n").unwrap();
        assert!(undo(dir.path(), &conversation, &run, "project", true)
            .unwrap_err()
            .contains("changed"));
        assert_eq!(
            std::fs::read_to_string(project.join("a.txt")).unwrap(),
            "after\n"
        );
        std::fs::write(project.join("b.txt"), "after\n").unwrap();
        assert!(undo(dir.path(), &conversation, &run, "other", true).is_err());
        assert!(undo(
            dir.path(),
            &uuid::Uuid::new_v4().to_string(),
            &run,
            "project",
            true
        )
        .is_err());
        assert!(
            undo(dir.path(), &conversation, &run, "project", true)
                .unwrap()
                .undone
        );
        assert_eq!(
            std::fs::read_to_string(project.join("a.txt")).unwrap(),
            "before\n"
        );
        std::fs::write(project.join("a.txt"), "later user work").unwrap();
        assert!(
            undo(dir.path(), &conversation, &run, "project", true)
                .unwrap()
                .undone
        );
        assert_eq!(
            std::fs::read_to_string(project.join("a.txt")).unwrap(),
            "later user work"
        );
    }
    #[test]
    fn reverses_add_delete_rename_and_repeated_edits_without_final_newline() {
        let mut added = patch("new.txt", "", "new");
        added.kind = "added".into();
        added.hunks = Some(vec![Hunk {
            old_start: 0,
            old_lines: 0,
            new_start: 1,
            new_lines: 1,
            lines: vec!["+new".into(), "\\ No newline at end of file".into()],
        }]);
        assert_eq!(reverse(Some("new"), &added).unwrap(), None);
        assert!(reverse(Some("new\nextra\n"), &added).is_err());
        let deleted = FilePatch {
            path: "deleted.txt".into(),
            kind: "deleted".into(),
            previous_path: None,
            hunks: Some(vec![Hunk {
                old_start: 1,
                old_lines: 1,
                new_start: 0,
                new_lines: 0,
                lines: vec!["-deleted".into()],
            }]),
        };
        assert_eq!(reverse(None, &deleted).unwrap(), Some("deleted\n".into()));
        let (dir, conversation, run) = fixture();
        let project = dir.path().join("project");
        std::fs::create_dir(&project).unwrap();
        std::fs::write(project.join("new.txt"), "new").unwrap();
        std::fs::write(project.join("renamed.txt"), "final\n").unwrap();
        let mut renamed = patch("renamed.txt", "original", "middle");
        renamed.kind = "renamed".into();
        renamed.previous_path = Some("old.txt".into());
        record(
            dir.path(),
            &conversation,
            &run,
            vec![
                added,
                deleted,
                renamed,
                patch("renamed.txt", "middle", "final"),
            ],
        );
        undo(dir.path(), &conversation, &run, "project", true).unwrap();
        assert!(!project.join("new.txt").exists());
        assert!(!project.join("renamed.txt").exists());
        assert_eq!(
            std::fs::read_to_string(project.join("old.txt")).unwrap(),
            "original\n"
        );
        assert_eq!(
            std::fs::read_to_string(project.join("deleted.txt")).unwrap(),
            "deleted\n"
        );
    }
    #[test]
    fn rejects_incomplete_private_traversal_and_outside_paths() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        for path in ["../outside", ".git/config", ".env", "auth.json"] {
            assert!(
                path_for(&root, Reported::default(), path).is_err(),
                "{path}"
            );
        }
        assert!(checked(&root, &root.parent().unwrap().join("other.txt")).is_err());
        let mut p = patch("a", "before", "after");
        p.hunks = None;
        assert!(reverse(Some("after\n"), &p).is_err());
    }
    #[test]
    fn large_files_and_many_files_are_undone() {
        // Past the 512,000 bytes a file and 32 files earlier releases allowed.
        let (dir, conversation, run) = fixture();
        let project = dir.path().join("project");
        std::fs::create_dir(&project).unwrap();
        let large = "x".repeat(600_000);
        std::fs::write(project.join("large.txt"), format!("{large}\nafter\n")).unwrap();
        let mut patches = vec![FilePatch {
            path: "large.txt".into(),
            previous_path: None,
            kind: "modified".into(),
            hunks: Some(vec![Hunk {
                old_start: 2,
                old_lines: 1,
                new_start: 2,
                new_lines: 1,
                lines: vec!["-before".into(), "+after".into()],
            }]),
        }];
        for index in 0..40 {
            std::fs::write(project.join(format!("f{index}.txt")), "after\n").unwrap();
            patches.push(patch(&format!("f{index}.txt"), "before", "after"));
        }
        record(dir.path(), &conversation, &run, patches);
        let preview = undo(dir.path(), &conversation, &run, "project", true).unwrap();
        assert_eq!(preview.files.len(), 41);
        assert_eq!(
            std::fs::read_to_string(project.join("large.txt")).unwrap(),
            format!("{large}\nbefore\n")
        );
        assert_eq!(
            std::fs::read_to_string(project.join("f39.txt")).unwrap(),
            "before\n"
        );
    }
    #[test]
    fn an_interrupted_transaction_finishes_only_from_known_states() {
        let (dir, conversation, run) = fixture();
        let project = dir.path().join("project");
        std::fs::create_dir(&project).unwrap();
        std::fs::write(project.join("a.txt"), "after\n").unwrap();
        record(
            dir.path(),
            &conversation,
            &run,
            vec![patch("a.txt", "before", "after")],
        );
        let path = dir.path().join("undo").join(format!("{run}.json"));
        let mut r: Record = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        r.state = "applying".into();
        save(&path, &r).unwrap();
        std::fs::write(project.join("a.txt"), "before\n").unwrap();
        assert!(
            undo(dir.path(), &conversation, &run, "project", true)
                .unwrap()
                .undone
        );
    }

    #[test]
    fn chosen_files_are_undone_and_brought_back_alone() {
        let mut desk = Desk::new();
        for file in ["a.txt", "b.txt", "c.txt"] {
            desk.write(file, "after\n");
        }
        let files = ["a.txt", "b.txt", "c.txt"];
        let run = desk.replies(files.map(|file| patch(file, "before", "after")).into());
        let runs = [run.clone()];
        // One its user changed since is told of, and keeps nobody from undoing the others.
        desk.write("c.txt", "own\n");
        let look = desk.ask(&runs, Some(&[]), None, false).unwrap();
        let (left, changed) = (("a.txt", false, false), ("c.txt", false, true));
        assert_eq!(parts(&look), [left, ("b.txt", false, false), changed]);
        assert!(desk
            .ask(&runs, None, None, false)
            .unwrap_err()
            .contains("c.txt has changed"));
        assert!(desk
            .ask(&runs, Some(&["a.txt", "c.txt"]), None, true)
            .is_err());
        assert_eq!(
            desk.read("a.txt").unwrap(),
            "after\n",
            "none of them changed"
        );
        assert!(desk
            .ask(&runs, Some(&["../a.txt"]), None, true)
            .unwrap_err()
            .contains("no longer"));

        let undone = desk.ask(&runs, Some(&["a.txt"]), None, true).unwrap();
        assert_eq!(
            parts(&undone),
            [("a.txt", true, false), ("b.txt", false, false), changed]
        );
        assert_eq!(
            (undone.undone, &undone.files),
            (false, &vec!["b.txt".into(), "c.txt".into()])
        );
        assert_eq!(
            undone.found,
            [Found {
                run: run.clone(),
                files: vec!["a.txt".into()],
                all: false
            }]
        );
        assert_eq!(
            undone.went,
            [Went {
                run: run.clone(),
                back: false
            }]
        );
        assert_eq!(
            (desk.read("a.txt").unwrap(), desk.read("b.txt").unwrap()),
            ("before\n".into(), "after\n".into())
        );

        let second = desk.ask(&runs, Some(&["b.txt"]), None, true).unwrap();
        // Each Undo brings back what it took, whatever was undone besides.
        let receipt = undone.receipt.unwrap();
        let back = desk.ask(&runs, None, Some(&receipt), true).unwrap();
        assert_eq!(
            parts(&back),
            [("a.txt", false, false), ("b.txt", true, false), changed]
        );
        assert_eq!(
            (desk.read("a.txt").unwrap(), desk.read("b.txt").unwrap()),
            ("after\n".into(), "before\n".into())
        );
        assert_eq!(back.receipt, None);
        assert_eq!(back.went, [Went { run, back: true }]);
        // Once is enough.
        assert_eq!(
            desk.ask(&runs, None, Some(&receipt), true).unwrap().went,
            []
        );
        // What its user wrote since is not written over.
        desk.write("b.txt", "own\n");
        let error = desk
            .ask(&runs, None, second.receipt.as_deref(), true)
            .unwrap_err();
        assert_eq!(
            error,
            "b.txt has changed since Undo. Nothing was brought back."
        );
        assert!(!desk.is_pending());
    }
    #[test]
    fn a_renamed_file_goes_back_whole_and_made_and_deleted_ones_come_again() {
        let mut desk = Desk::new();
        desk.write("new.txt", "new\n");
        desk.write("renamed.txt", "after\n");
        desk.write("other.txt", "after\n");
        let hunk = |old: u64, new: u64, line: &str| Hunk {
            old_start: old,
            old_lines: old,
            new_start: new,
            new_lines: new,
            lines: vec![line.into()],
        };
        let of = |path: &str, kind: &str, hunk: Hunk| FilePatch {
            path: path.into(),
            kind: kind.into(),
            previous_path: None,
            hunks: Some(vec![hunk]),
        };
        let mut renamed = patch("renamed.txt", "before", "after");
        renamed.kind = "renamed".into();
        renamed.previous_path = Some("old.txt".into());
        let run = desk.replies(vec![
            of("new.txt", "added", hunk(0, 1, "+new")),
            of("gone.txt", "deleted", hunk(1, 0, "-gone")),
            renamed,
            patch("other.txt", "before", "after"),
        ]);
        let runs = [run];
        let look = desk.ask(&runs, Some(&[]), None, false).unwrap();
        let named: Vec<&str> = look.parts.iter().map(|part| &*part.name).collect();
        assert_eq!(named, ["gone.txt", "new.txt", "other.txt", "renamed.txt"]);
        let mut paths = look.parts[3].paths.clone();
        paths.sort();
        assert_eq!(paths, ["old.txt", "renamed.txt"]);
        let undone = desk
            .ask(
                &runs,
                Some(&["gone.txt", "new.txt", "renamed.txt"]),
                None,
                true,
            )
            .unwrap();
        let all = ["new.txt", "gone.txt", "old.txt", "renamed.txt", "other.txt"];
        let there = |desk: &Desk| all.map(|file| desk.read(file));
        let of = |text: &str| Some(text.to_owned());
        assert_eq!(
            there(&desk),
            [None, of("gone\n"), of("before\n"), None, of("after\n")]
        );
        desk.ask(&runs, None, undone.receipt.as_deref(), true)
            .unwrap();
        assert_eq!(
            there(&desk),
            [of("new\n"), None, None, of("after\n"), of("after\n")]
        );
    }
    #[test]
    fn the_edits_of_a_whole_chat_are_undone_together() {
        let mut desk = Desk::new();
        desk.write("a.txt", "one\n");
        desk.write("b.txt", "after\n");
        let first = desk.replies(vec![
            patch("a.txt", "zero", "one"),
            patch("b.txt", "before", "after"),
        ]);
        desk.write("a.txt", "two\n");
        let second = desk.replies(vec![patch("a.txt", "one", "two")]);
        let nothing = uuid::Uuid::new_v4().to_string();
        let runs = [first.clone(), nothing, second.clone()];
        // By itself the first reply's file is no longer as it left it.
        let look = desk.ask(&runs[..1], Some(&[]), None, false).unwrap();
        assert_eq!(
            parts(&look),
            [("a.txt", false, true), ("b.txt", false, false)]
        );
        let look = desk.ask(&runs, Some(&[]), None, false).unwrap();
        assert_eq!(
            parts(&look),
            [("a.txt", false, false), ("b.txt", false, false)]
        );
        // What was undone before stays so when the whole is brought back.
        desk.ask(&runs[2..], None, None, true).unwrap();
        assert_eq!(desk.read("a.txt").unwrap(), "one\n");
        let whole = desk.ask(&runs, None, None, true).unwrap();
        assert!(whole.undone);
        assert_eq!(
            whole
                .found
                .iter()
                .map(|found| found.all)
                .collect::<Vec<_>>(),
            [true, true]
        );
        assert_eq!(
            (desk.read("a.txt").unwrap(), desk.read("b.txt").unwrap()),
            ("zero\n".into(), "before\n".into())
        );
        let back = desk
            .ask(&runs, None, whole.receipt.as_deref(), true)
            .unwrap();
        assert_eq!(
            (desk.read("a.txt").unwrap(), desk.read("b.txt").unwrap()),
            ("one\n".into(), "after\n".into())
        );
        assert_eq!(
            back.found.iter().map(|found| found.all).collect::<Vec<_>>(),
            [false, true]
        );
        // Both replies' edits of a file go in one step.
        let mut desk = Desk::new();
        desk.write("a.txt", "one\n");
        desk.replies(vec![patch("a.txt", "zero", "one")]);
        desk.write("a.txt", "two\n");
        desk.replies(vec![patch("a.txt", "one", "two")]);
        let runs = desk.runs.clone();
        let whole = desk.ask(&runs, Some(&["a.txt"]), None, true).unwrap();
        assert_eq!(desk.read("a.txt").unwrap(), "zero\n");
        desk.ask(&runs, None, whole.receipt.as_deref(), true)
            .unwrap();
        assert_eq!(desk.read("a.txt").unwrap(), "two\n");
        // Unless somebody else edited it between them.
        let mut desk = Desk::new();
        desk.write("a.txt", "one\n");
        desk.replies(vec![patch("a.txt", "zero", "one")]);
        desk.write("a.txt", "three\n");
        desk.replies(vec![patch("a.txt", "own", "three")]);
        let look = desk.ask(&desk.runs, Some(&[]), None, false).unwrap();
        assert_eq!(parts(&look), [("a.txt", false, true)]);
    }
    #[test]
    fn one_that_was_cut_short_is_finished_before_anything_else() {
        let mut desk = Desk::new();
        for file in ["a.txt", "b.txt", "c.txt"] {
            desk.write(file, "after\n");
        }
        let files = ["a.txt", "b.txt", "c.txt"];
        let run = desk.replies(files.map(|file| patch(file, "before", "after")).into());
        let side = |file: usize, before: bool| Side {
            run: run.clone(),
            file,
            before,
        };
        let project = desk.dir.path().join("project").canonicalize().unwrap();
        let journal = |back: bool| Journal {
            receipt: "it".into(),
            back,
            writes: (0..2)
                .map(|at| Swap {
                    root: project.clone(),
                    path: project.join(files[at]),
                    from: side(at, back),
                    to: side(at, !back),
                })
                .collect(),
            entries: vec![(run.clone(), 0), (run.clone(), 1)],
        };
        let cut_short = |desk: &Desk, back: bool| {
            write_json(
                &journal_of(desk.dir.path(), &desk.conversation),
                &journal(back),
            )
            .unwrap();
        };
        // The first of two files was restored when the app ended.
        cut_short(&desk, false);
        desk.write("a.txt", "before\n");
        let runs = [run.clone()];
        let look = desk.ask(&runs, Some(&[]), None, false).unwrap();
        assert_eq!(
            parts(&look),
            [
                ("a.txt", true, false),
                ("b.txt", true, false),
                ("c.txt", false, false)
            ]
        );
        assert_eq!(desk.read("b.txt").unwrap(), "before\n");
        assert_eq!(
            look.went,
            [Went {
                run: run.clone(),
                back: false
            }]
        );
        assert!(!desk.is_pending());
        // The same as they are brought back, and one written in since is left alone.
        cut_short(&desk, true);
        desk.write("a.txt", "own\n");
        let look = desk.ask(&runs, Some(&[]), None, false).unwrap();
        assert_eq!(
            parts(&look),
            [
                ("a.txt", false, true),
                ("b.txt", false, false),
                ("c.txt", false, false)
            ]
        );
        assert_eq!(
            (desk.read("a.txt").unwrap(), desk.read("b.txt").unwrap()),
            ("own\n".into(), "after\n".into())
        );
    }
    #[test]
    fn a_file_that_cannot_be_written_leaves_the_others_as_they_were() {
        let mut desk = Desk::new();
        desk.write("a.txt", "after\n");
        desk.write("b.txt", "after\n");
        let run = desk.replies(vec![
            patch("a.txt", "before", "after"),
            patch("b.txt", "before", "after"),
        ]);
        let mut held = load(desk.dir.path(), &run).unwrap().unwrap();
        let looked = Looked::of(vec![load(desk.dir.path(), &run).unwrap().unwrap()]);
        let writes = looked.units.iter().flat_map(|unit| &unit.chains);
        let mut writes: Vec<Swap> = writes
            .map(|chain| looked.write(chain, false).unwrap())
            .collect();
        // Its folder went as the files were being changed.
        writes[1].path = writes[1].root.join("gone").join("b.txt");
        let journal = Journal {
            receipt: "it".into(),
            back: false,
            writes,
            entries: vec![(run.clone(), 0), (run.clone(), 1)],
        };
        held.record.settle().unwrap();
        let mut records = Records::from([(run.clone(), held)]);
        let error =
            change(desk.dir.path(), &desk.conversation, &journal, &mut records).unwrap_err();
        assert!(error.ends_with("No file was changed."), "{error}");
        assert_eq!(desk.read("a.txt").unwrap(), "after\n");
        assert!(!desk.is_pending());
        assert_eq!(desk.saved(&run)["state"], "ready");
    }
    #[test]
    fn checkpoints_go_between_this_release_and_earlier_ones() {
        // What a release before this one saved: the paths and both sides of each file, and no more.
        let earlier = |record: &serde_json::Value, state: &str| {
            let mut record = record.clone();
            record["state"] = state.into();
            for file in record["files"].as_array_mut().unwrap() {
                let file = file.as_object_mut().unwrap();
                file.retain(|name, _| ["path", "before", "after"].contains(&name.as_str()));
            }
            record
        };
        let mut desk = Desk::new();
        desk.write("a.txt", "after\n");
        desk.write("b.txt", "after\n");
        let run = desk.replies(vec![
            patch("a.txt", "before", "after"),
            patch("b.txt", "before", "after"),
        ]);
        let runs = [run.clone()];
        let whole = desk.saved(&run);
        desk.save(&run, &earlier(&whole, "ready"));
        let undone = desk.ask(&runs, Some(&["a.txt"]), None, true).unwrap();
        assert_eq!(undone.found[0].files, ["a.txt"], "named from the folder on");
        // An earlier release takes "applying" for one that was cut short, each file on either of its two
        // sides, and finishes it.
        assert_eq!(desk.saved(&run)["state"], "applying");
        desk.write("b.txt", "before\n");
        desk.save(&run, &earlier(&whole, "undone"));
        let look = desk.ask(&runs, Some(&[]), None, false).unwrap();
        assert!(look.undone);
        // Neither has a receipt, so neither comes back by one.
        assert_eq!(desk.ask(&runs, None, Some("x"), true).unwrap().went, []);
        // One such a release left half done: what is restored is, and the rest is still to undo.
        desk.write("b.txt", "after\n");
        desk.save(&run, &earlier(&whole, "applying"));
        let look = desk.ask(&runs, Some(&[]), None, false).unwrap();
        assert_eq!(
            parts(&look),
            [("a.txt", true, false), ("b.txt", false, false)]
        );
        let undone = desk.ask(&runs, None, None, true).unwrap();
        assert!(undone.undone);
        assert_eq!(desk.saved(&run)["state"], "undone");
        desk.ask(&runs, None, undone.receipt.as_deref(), true)
            .unwrap();
        assert_eq!(desk.saved(&run)["state"], "applying");
    }

    /// A file may tell of the folder it is in, which stays as it is while its path is told by the chat's own folder.
    #[test]
    fn a_file_that_names_its_folder_is_restored_as_it_was() {
        use crate::worktrees::{names::Names, Place};
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let trees = dir.path().join("agent-studio-worktrees/app");
        let (at, own) = (trees.join("16"), trees.join("docs-bca321"));
        std::fs::create_dir_all(&at).unwrap();
        let slashes = |path: &Path| path.to_str().unwrap().replace('\\', "/");
        let (real, own) = (slashes(&at), slashes(&own));
        let names = Names::new(&Place::Here, &own, &real, &[]).unwrap();
        for (before, after) in [
            ("old".into(), format!("new {real}")),
            (format!("old {real}"), "new".into()),
        ] {
            let line = json!({"method": "item/completed", "params": {"threadId": "root", "item": {
                "id": "1", "type": "fileChange", "status": "completed", "changes": [{
                    "path": format!("{real}/a.md"), "kind": {"type": "update"},
                    "diff": format!("@@ -1 +1 @@\n-{before}\n+{after}\n"),
                }],
            }}});
            std::fs::write(at.join("a.md"), format!("{after}\n")).unwrap();
            let said = serde_json::from_str(&names.said(line.to_string())).unwrap();
            let mut decoder = crate::protocol::file_changes::FileChangeDecoder::default();
            let snapshot = decoder.codex_server(&said).unwrap();
            assert_eq!(snapshot.edits[0].files[0].path, format!("{own}/a.md"));
            let reported = Reported {
                root: Some(&own),
                leads: true,
            };
            let files = checkpoint(at.canonicalize().unwrap(), reported, &snapshot).unwrap();
            assert_eq!(files[0].before.as_deref(), Some(&*format!("{before}\n")));
            assert_eq!(files[0].after.as_deref(), Some(&*format!("{after}\n")));
        }
    }
}
