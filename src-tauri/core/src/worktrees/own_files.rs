//! The files of a chat's own in its worktree: what git ignores there and nothing built, as notes, reports,
//! pictures and an `.env` are. They stay with the chat as its worktree goes to another one or is removed
//! (slots.rs): in the chat's own folder, from where they come along to the next worktree it works in. What was
//! built is nobody's: it stays in the worktree, whose next chat goes on with it, and goes with that.
use super::{command, exists, git, Place};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;

/// Folders a tool makes for itself alone, by the names it gives them: nobody writes in one by hand. Whatever is not
/// told by this, by `BUILDS`, by `WITHIN` or by `SIGNATURE` counts as the chat's own: folders called `out`, `dist` or `Saved`
/// held reports, pages and saved games.
const TOOLS: [&str; 21] = [
    "node_modules",
    "bower_components",
    ".svelte-kit",
    ".next",
    ".nuxt",
    ".turbo",
    ".vite",
    ".angular",
    ".parcel-cache",
    ".nyc_output",
    ".expo",
    ".gradle",
    ".kotlin",
    ".dart_tool",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".tox",
    ".venv",
    // Without these a project's hooks are passed over, and nobody hears of it.
    ".husky/_",
];
/// The same of files, the last by how its name ends.
const FILES: [&str; 4] = [".eslintcache", ".stylelintcache", ".DS_Store", "Thumbs.db"];
const ENDS: &str = ".tsbuildinfo";
/// Folders a build makes, each beside one of the files it is built from: a name with a star is any that ends so.
const BUILDS: [(&str, &[&str]); 16] = [
    ("target", &["Cargo.toml", "pom.xml", "build.sbt"]),
    (
        "build",
        &[
            "build.gradle",
            "build.gradle.kts",
            "CMakeLists.txt",
            "pubspec.yaml",
        ],
    ),
    ("vendor", &["composer.json"]),
    ("_build", &["mix.exs"]),
    ("deps", &["mix.exs"]),
    (
        ".output",
        &["nuxt.config.ts", "nuxt.config.js", "nuxt.config.mjs"],
    ),
    (".build", &["Package.swift"]),
    ("Pods", &["Podfile"]),
    ("bin", &["*.csproj", "*.fsproj", "*.vbproj"]),
    ("obj", &["*.csproj", "*.fsproj", "*.vbproj"]),
    ("DerivedData", &["*.xcodeproj", "*.xcworkspace"]),
    ("Binaries", &["*.uproject", "*.uplugin"]),
    ("Intermediate", &["*.uproject", "*.uplugin"]),
    ("DerivedDataCache", &["*.uproject"]),
    ("Library", &["ProjectSettings"]),
    ("Temp", &["ProjectSettings"]),
];
/// What a tool puts into a folder it makes, whatever that is called. It finds all in there by where it made it, so that would not
/// work any more where it went along with a chat.
const WITHIN: [&str; 2] = ["CMakeCache.txt", "pyvenv.cfg"];
/// What the tag of a cache begins with, by which it says itself what it is (https://bford.info/cachedir). Cargo's and
/// many others' have one.
const TAG: &str = "CACHEDIR.TAG";
const SIGNATURE: &str = "Signature: 8a477f597d28d172789f06886806bc55";

const UNREADABLE: &str = "Git answered with unreadable text.";
const UNMOVED: &str = "Cannot move the files git ignores";

/// The folders on the way to an ignored file or folder, as git names one, that itself included where it is one.
fn folders(path: &str) -> impl Iterator<Item = &str> {
    let ends = path.match_indices('/').map(|(at, _)| at);
    ends.map(|end| &path[..end])
}

fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Whether the names on the way to an ignored file or folder tell that a tool made it.
pub(super) fn is_tool_s(path: &str) -> bool {
    let is_one = |folder: &str| {
        let mut befores = TOOLS.iter().filter_map(|own| folder.strip_suffix(own));
        befores.any(|before| before.is_empty() || before.ends_with('/'))
    };
    folders(path).any(is_one) || FILES.contains(&name(path)) || path.ends_with(ENDS)
}

/// What proves that an ignored file or folder was built, any of which will do: that these are there, or that these begin
/// as a tag does.
fn proofs(path: &str) -> (Vec<String>, Vec<String>) {
    let (mut beside, mut tags) = (Vec::new(), Vec::new());
    for folder in folders(path) {
        tags.push(format!("{folder}/{TAG}"));
        beside.extend(WITHIN.iter().map(|own| format!("{folder}/{own}")));
        let within = folder.strip_suffix(name(folder)).unwrap_or_default();
        let sources = BUILDS.iter().filter(|(own, _)| *own == name(folder));
        let sources = sources.flat_map(|(_, sources)| sources.iter());
        beside.extend(sources.map(|source| format!("{within}{source}")));
    }
    (beside, tags)
}

/// Whether something is there that `path` names, whose last name may begin with a star.
fn is_there(root: &Path, path: &str) -> bool {
    let Some(end) = name(path).strip_prefix('*') else {
        return root.join(path).exists();
    };
    let within = root.join(path.strip_suffix(name(path)).unwrap_or_default());
    let mut names = std::fs::read_dir(within).into_iter().flatten().flatten();
    names.any(|own| own.file_name().to_string_lossy().ends_with(end))
}

fn begins_as_tag(file: &Path) -> bool {
    use std::io::Read;
    let mut start = [0; SIGNATURE.len()];
    let read = std::fs::File::open(file).and_then(|mut file| file.read_exact(&mut start));
    read.is_ok() && start == *SIGNATURE.as_bytes()
}

/// Which of these ignored files and folders in `root`, as git names them, were built.
async fn built(place: &Place, root: &str, ignored: &[&str]) -> Result<HashSet<String>, String> {
    let (tools, others): (Vec<&str>, Vec<&str>) =
        ignored.iter().copied().partition(|path| is_tool_s(path));
    let mut built: HashSet<String> = tools.into_iter().map(String::from).collect();
    if *place != Place::Here {
        // Each with what proves it, told apart by a letter before each.
        let told = others.iter().flat_map(|path| {
            let (beside, tags) = proofs(path);
            let beside = beside.into_iter().map(|own| format!("b{own}"));
            let tags = tags.into_iter().map(|own| format!("t{own}"));
            std::iter::once(format!("p{path}"))
                .chain(beside)
                .chain(tags)
        });
        let told: Vec<String> = told.collect();
        if !told.is_empty() {
            built.extend(script(place, &["built", root, SIGNATURE], &told).await?);
        }
        return Ok(built);
    }
    let root = Path::new(root);
    let is_proven = |path: &&str| {
        let (beside, tags) = proofs(path);
        beside.iter().any(|own| is_there(root, own))
            || tags.iter().any(|own| begins_as_tag(&root.join(own)))
    };
    built.extend(others.into_iter().filter(is_proven).map(String::from));
    Ok(built)
}

/// A path git tells of, as this computer's own system has it.
fn relative(path: &[u8]) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        std::ffi::OsStr::from_bytes(path).into()
    }
    #[cfg(not(unix))]
    String::from_utf8_lossy(path).into_owned().into()
}

/// Which folders of a checkout are links to others, of those it was asked for.
struct Links {
    root: PathBuf,
    known: HashMap<Vec<u8>, bool>,
}

impl Links {
    fn of(root: &str) -> Self {
        Self {
            root: root.into(),
            known: HashMap::new(),
        }
    }

    fn is_one(&mut self, folder: &[u8]) -> bool {
        if let Some(is) = self.known.get(folder) {
            return *is;
        }
        let own = std::fs::symlink_metadata(self.root.join(relative(folder)));
        let is = own.is_ok_and(|own| own.file_type().is_symlink());
        self.known.insert(folder.to_vec(), is);
        is
    }

    /// Where the first one on the way to `path` ends in that. What lies beyond is no more of this folder.
    fn on_the_way(&mut self, path: &[u8]) -> Option<usize> {
        let ends = path.iter().enumerate().filter(|(_, own)| **own == b'/');
        let mut ends = ends.map(|(at, _)| at);
        ends.find(|end| self.is_one(&path[..*end]))
    }
}

/// Runs `work` off the threads that answer.
async fn aside<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    let done = crate::panics::spawn_blocking_tokio(work).await;
    done.map_err(|_| UNREADABLE.into())
}

/// These `paths` in `root`, each that goes through a link to a folder as that link alone. Git for Windows goes on in there and
/// tells of what it finds, which is somebody else's.
pub(super) async fn as_they_lie(
    place: &Place,
    root: &str,
    paths: HashSet<Vec<u8>>,
) -> Result<HashSet<Vec<u8>>, String> {
    if *place != Place::Here || !cfg!(windows) || paths.is_empty() {
        return Ok(paths);
    }
    let mut links = Links::of(root);
    let own = move |mut path: Vec<u8>| {
        path.truncate(links.on_the_way(&path).unwrap_or(path.len()));
        path
    };
    aside(move || paths.into_iter().map(own).collect()).await
}

/// Those of these `folders` in `root` that are links, but for ones git tells of itself, and those that lie there. What lies
/// beyond a link is neither.
pub(super) async fn apart(
    place: &Place,
    root: &str,
    folders: BTreeSet<Vec<u8>>,
) -> Result<(Vec<Vec<u8>>, Vec<Vec<u8>>), String> {
    if *place != Place::Here {
        return Ok((Vec::new(), folders.into_iter().collect()));
    }
    let mut links = Links::of(root);
    let work = move || {
        let (mut own, mut others) = (Vec::new(), Vec::new());
        for folder in folders {
            let path = [&folder, &b"/"[..]].concat();
            match links.on_the_way(&path) {
                None => others.push(folder),
                Some(end) if end == folder.len() && cfg!(windows) => own.push(folder),
                Some(_) => {}
            }
        }
        (own, others)
    };
    aside(work).await
}

/// When a file was written, by the seconds since 1970 and the billionths after that, and how large it is, as git counts both.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Written {
    pub seconds: u32,
    pub rest: u32,
    pub size: u32,
}

/// The same of each of the `files` of a checkout that is there. The checkout has these `folders`, none of which is a link.
pub(super) async fn written(
    place: &Place,
    root: &str,
    folders: Vec<Vec<u8>>,
    files: Vec<Vec<u8>>,
) -> Result<HashMap<Vec<u8>, Written>, String> {
    if *place != Place::Here {
        let files = files.into_iter().map(String::from_utf8);
        let files = files.collect::<Result<Vec<_>, _>>();
        let told = script(place, &["written", root], &files.map_err(|_| UNREADABLE)?).await?;
        let read = |own: &String| {
            let mut parts = own.splitn(3, ' ');
            let (size, at) = (parts.next()?.parse::<u64>().ok()?, parts.next()?);
            let (seconds, rest) = at.split_once('.').unwrap_or((at, "0"));
            let written = Written {
                seconds: seconds.parse::<i64>().ok()? as u32,
                rest: format!("{rest:0<9}").get(..9)?.parse().ok()?,
                size: size as u32,
            };
            Some((parts.next()?.as_bytes().to_vec(), written))
        };
        return Ok(told.iter().filter_map(read).collect());
    }
    let root = PathBuf::from(root);
    let work = move || {
        let mut all = HashMap::new();
        // Their folders tell of all at once.
        for folder in std::iter::once(Vec::new()).chain(folders) {
            let entries = std::fs::read_dir(root.join(relative(&folder)));
            for entry in entries.into_iter().flatten().flatten() {
                let Some(own) = entry.metadata().ok().filter(|own| !own.is_dir()) else {
                    continue;
                };
                let at = own.modified().ok();
                let at = at.and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
                let at = at.unwrap_or_default();
                let written = Written {
                    seconds: at.as_secs() as u32,
                    rest: at.subsec_nanos(),
                    size: own.len() as u32,
                };
                let name = entry.file_name();
                let mut path = folder.clone();
                if !path.is_empty() {
                    path.push(b'/');
                }
                path.extend(name.to_string_lossy().as_bytes());
                all.insert(path, written);
            }
        }
        all
    };
    aside(work).await
}

/// Links that were taken away, by where each stood and where it leads, so that they can be put back.
pub(super) struct Taken(Vec<(PathBuf, PathBuf)>);

/// Takes these links in `root` away, and nothing of where they lead.
pub(super) async fn takes_links(
    place: &Place,
    root: &str,
    links: Vec<Vec<u8>>,
) -> Result<Taken, String> {
    if *place != Place::Here || links.is_empty() {
        return Ok(Taken(Vec::new()));
    }
    let root = PathBuf::from(root);
    let work = move || -> std::io::Result<Taken> {
        let mut taken = Taken(Vec::new());
        for link in links {
            let at = root.join(relative(&link));
            let to = std::fs::read_link(&at)?;
            if let Err(error) = crate::linking::remove_link(&at) {
                taken.comes_back();
                return Err(error);
            }
            taken.0.push((at, to));
        }
        Ok(taken)
    };
    let taken = aside(work).await?;
    taken.map_err(|_| "Cannot take away a link in the worktree.".into())
}

impl Taken {
    /// Has them be there again, where nothing else is by now.
    pub fn comes_back(&self) {
        for (at, to) in &self.0 {
            let _ = std::fs::remove_dir(at);
            let _ = crate::linking::make_link(to, at, true);
        }
    }
}

/// Removes the links in these folders of the worktree at `at` that lead out of it to another folder, as to the packages or the
/// checkout of somebody else. It has its place at `root`, which is what those in it lead to.
pub(super) async fn keeps_within(
    place: &Place,
    (at, root): (&str, &str),
    folders: Vec<String>,
) -> Result<(), String> {
    if folders.is_empty() {
        return Ok(());
    }
    if *place != Place::Here {
        let done = script(place, &["within", at, root], &folders).await;
        return done.map(|_| ());
    }
    let (own, root) = (at.to_owned(), root.to_owned());
    let work = move || {
        let mut left: Vec<PathBuf> = folders
            .iter()
            .map(|folder| Path::new(&own).join(folder))
            .collect();
        while let Some(folder) = left.pop() {
            // Nobody gets anywhere through one that cannot be read.
            let entries = std::fs::read_dir(&folder).into_iter().flatten().flatten();
            for entry in entries {
                let (kind, path) = (entry.file_type()?, entry.path());
                if kind.is_dir() {
                    left.push(path);
                } else if kind.is_symlink() && is_of_folder(&kind, &path) {
                    let to = led(&folder, &std::fs::read_link(&path)?);
                    let to = to.to_string_lossy();
                    let is_in = |own: &String| Place::Here.inside(&to, own);
                    if ![&own, &root].into_iter().any(is_in) {
                        crate::linking::remove_link(&path)?;
                    }
                }
            }
        }
        Ok(())
    };
    here(work, at).await
}

/// Whether a link leads to a folder. One to a file, as to a program, leads nobody on.
#[cfg(windows)]
fn is_of_folder(kind: &std::fs::FileType, _: &Path) -> bool {
    use std::os::windows::fs::FileTypeExt;
    kind.is_symlink_dir()
}

#[cfg(not(windows))]
fn is_of_folder(_: &std::fs::FileType, at: &Path) -> bool {
    std::fs::metadata(at).is_ok_and(|to| to.is_dir())
}

/// Where a link in `folder` leads, by the names it has.
fn led(folder: &Path, to: &Path) -> PathBuf {
    let mut led = folder.to_path_buf();
    for part in to.components() {
        match part {
            Component::ParentDir => _ = led.pop(),
            Component::CurDir => {}
            part => led.push(part),
        }
    }
    led
}

/// What tells a file from any other that may stand in its place later: its size, when it was written, when anything of it
/// changed last, and its number. Whoever puts another there can give it all but the last.
fn stamp(at: &Path, own: &std::fs::Metadata) -> String {
    let written = own.modified().ok();
    let written = written.and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
    let written = written.unwrap_or_default().as_nanos();
    format!("{}-{written}-{}", own.len(), changed(at, own))
}

#[cfg(unix)]
fn changed(_: &Path, own: &std::fs::Metadata) -> String {
    use std::os::unix::fs::MetadataExt;
    format!("{}.{}-{}", own.ctime(), own.ctime_nsec(), own.ino())
}

#[cfg(windows)]
fn changed(at: &Path, _: &std::fs::Metadata) -> String {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        FileBasicInfo, FileIdInfo, GetFileInformationByHandleEx, FILE_BASIC_INFO,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO,
        FILE_READ_ATTRIBUTES,
    };
    let file = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(at);
    let Ok(file) = file else {
        return String::new();
    };
    let (mut info, mut own) = (FILE_BASIC_INFO::default(), FILE_ID_INFO::default());
    let sizes = (size_of::<FILE_BASIC_INFO>(), size_of::<FILE_ID_INFO>());
    // What a disk does not tell stays 0.
    // SAFETY: the handle is open for as long as `file` is, and both are of the sizes that are told.
    unsafe {
        let (handle, into) = (file.as_raw_handle(), (&raw mut info).cast());
        GetFileInformationByHandleEx(handle, FileBasicInfo, into, sizes.0 as u32);
        GetFileInformationByHandleEx(handle, FileIdInfo, (&raw mut own).cast(), sizes.1 as u32);
    }
    let number = u128::from_le_bytes(own.FileId.Identifier);
    format!("{}-{number:x}", info.ChangeTime)
}

/// What lies in a folder: each file with what tells it from any other that may stand there later (`stamp`).
pub(super) type Lies = Vec<(Vec<u8>, String)>;

/// All that lies in `root` at these paths, each file of a folder by itself, with its stamp. A file that is not there, as
/// one that was deleted since the last commit, has none.
pub(super) async fn each(place: &Place, root: &str, paths: Vec<Vec<u8>>) -> Result<Lies, String> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let mut each = if *place != Place::Here {
        let paths = paths.into_iter().map(String::from_utf8);
        let paths = paths.collect::<Result<Vec<_>, _>>();
        let told = script(place, &["each", root], &paths.map_err(|_| UNREADABLE)?).await?;
        let told = told.iter().filter_map(|own| own.split_once(" ./"));
        let told = told.map(|(stamp, path)| (path.as_bytes().to_vec(), stamp.to_owned()));
        told.collect()
    } else {
        let root = root.to_owned();
        let work = move || -> std::io::Result<Lies> {
            let mut each = Vec::new();
            let mut left: Vec<(PathBuf, Vec<u8>)> = Vec::new();
            left.extend(paths.into_iter().map(|mut own| {
                own.pop_if(|end| *end == b'/');
                (relative(&own), own)
            }));
            while let Some((path, name)) = left.pop() {
                let at = Path::new(&root).join(&path);
                match std::fs::symlink_metadata(&at) {
                    Ok(own) if own.is_dir() => {
                        for entry in std::fs::read_dir(&at)? {
                            let own = entry?.file_name();
                            let mut name = name.clone();
                            name.push(b'/');
                            name.extend(own.to_string_lossy().as_bytes());
                            left.push((path.join(&own), name));
                        }
                    }
                    Ok(own) => each.push((name, stamp(&at, &own))),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        each.push((name, String::new()));
                    }
                    Err(error) => return Err(error),
                }
            }
            Ok(each)
        };
        let read = crate::panics::spawn_blocking_tokio(work).await;
        read.ok().and_then(Result::ok).ok_or(UNREADABLE)?
    };
    each.sort();
    each.dedup();
    Ok(each)
}

/// Whether `path` names something in the folder it is relative to.
fn is_within(path: &str) -> bool {
    let mut parts = Path::new(path).components();
    parts.clone().next().is_some() && parts.all(|part| matches!(part, Component::Normal(_)))
}

/// What git ignores in a worktree, by its paths there.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Listed {
    /// The files and folders of the chat's own.
    pub own: Vec<String>,
    /// Links to what was built elsewhere, as to the packages of another checkout.
    pub links: Vec<String>,
    /// Folders of what was built there.
    pub built: Vec<String>,
}

/// What git ignores in the worktree at `root`. `env`: how git is asked.
pub(super) async fn list(
    place: &Place,
    root: &str,
    env: &[(&str, &str)],
) -> Result<Listed, String> {
    let asked = [
        "status",
        "--porcelain=v1",
        "-z",
        "--no-renames",
        "--ignored",
        "--untracked-files=normal",
        // Git tells nothing here of what they ignore, and cannot look at them in a worktree that lies aside.
        "--ignore-submodules=all",
    ];
    let said = git(place, root, &asked, env, None).await?;
    let said = String::from_utf8(said).map_err(|_| UNREADABLE)?;
    let ignored = said.split('\0').filter_map(|own| own.strip_prefix("!! "));
    let mut ignored: Vec<&str> = ignored.filter(|own| is_within(own)).collect();
    let plain = |own: &str| own.trim_end_matches('/').to_owned();
    let mut links = Links::of(root);
    if *place == Place::Here {
        ignored.retain(|own| links.on_the_way(plain(own).as_bytes()).is_none());
    }
    let built = built(place, root, &ignored).await?;
    let mut listed = Listed::default();
    for path in ignored {
        let own = plain(path);
        // Windows calls a link to a folder one. Elsewhere git tells of it as of a file.
        let of = match built.contains(path) {
            true if *place == Place::Here && links.is_one(own.as_bytes()) => &mut listed.links,
            true if path.ends_with('/') => &mut listed.built,
            true => continue,
            false => &mut listed.own,
        };
        of.push(own);
    }
    Ok(listed)
}

/// Those of `files` in `root` that are the same in `top`, the checkout every worktree gets them from.
pub(super) async fn same(place: &Place, root: &str, top: &str, files: Vec<String>) -> Vec<String> {
    if files.is_empty() {
        return files;
    }
    if *place != Place::Here {
        return script(place, &["same", root, top], &files)
            .await
            .unwrap_or_default();
    }
    let (root, top) = (root.to_owned(), top.to_owned());
    let work = move || {
        let is_same = |file: &String| {
            let (own, other) = (Path::new(&root).join(file), Path::new(&top).join(file));
            let is_file = std::fs::symlink_metadata(&own).is_ok_and(|own| own.is_file());
            is_file && crate::linking::same_content(&own, &other).unwrap_or(false)
        };
        files.into_iter().filter(is_same).collect()
    };
    crate::panics::spawn_blocking_tokio(work)
        .await
        .unwrap_or_default()
}

/// Runs the script that does the same in a distribution, over `files`, and answers what it printed.
async fn script(place: &Place, args: &[&str], files: &[String]) -> Result<Vec<String>, String> {
    let failed = || format!("{UNMOVED}.");
    let source = crate::wsl::embedded_script(include_str!("../worktree-own.sh"));
    let mut command = command(place, "bash", &[]);
    command
        .args(["-c", &source, "agent-studio"])
        .args(args)
        .stdin(Stdio::piped());
    let mut child = command.spawn().map_err(|_| failed())?;
    if let Some(mut stdin) = child.stdin.take() {
        let list: String = files.iter().map(|file| format!("{file}\0")).collect();
        tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            let _ = stdin.write_all(list.as_bytes()).await;
        });
    }
    let output = child.wait_with_output().await.map_err(|_| failed())?;
    if !output.status.success() {
        return Err(failed());
    }
    let printed = String::from_utf8(output.stdout).map_err(|_| UNREADABLE)?;
    let printed = printed.split('\0').filter(|own| !own.is_empty());
    Ok(printed.map(str::to_owned).collect())
}

/// Runs `work` over the files of this computer's own system, off the threads that answer.
async fn here(
    work: impl FnOnce() -> std::io::Result<()> + Send + 'static,
    from: &str,
) -> Result<(), String> {
    let done = crate::panics::spawn_blocking_tokio(work).await;
    match done {
        Ok(Ok(())) => Ok(()),
        _ => Err(format!("{UNMOVED} from {from}.")),
    }
}

/// Moves `files` from one folder to another. Nothing there is replaced: what is there already, and differs,
/// goes to `aside`. One that was moved before is not looked for.
pub(super) async fn out(
    place: &Place,
    (from, to, aside): (&str, &str, &str),
    files: Vec<String>,
) -> Result<(), String> {
    if files.is_empty() {
        return Ok(());
    }
    if *place != Place::Here {
        let done = script(place, &["out", from, to, aside], &files).await;
        return done.map(|_| ());
    }
    let (source, to, aside) = (from.to_owned(), to.to_owned(), aside.to_owned());
    let mut links = Links::of(from);
    let work = move || {
        for file in files.iter().filter(|file| is_within(file)) {
            let own = Path::new(&source).join(file);
            let is_away = links.on_the_way(file.as_bytes()).is_some();
            if is_away || std::fs::symlink_metadata(&own).is_err() {
                continue;
            }
            let to = Path::new(&to).join(file);
            if let Some(within) = to.parent() {
                std::fs::create_dir_all(within)?;
            }
            crate::linking::adopt(&own, &to, &Path::new(&aside).join(file))?;
        }
        Ok(())
    };
    here(work, from).await
}

/// Moves all the folder `from` holds into `to`, and leaves nothing of it, as `out` moves files.
pub(super) async fn back(place: &Place, from: &str, to: &str, aside: &str) -> Result<(), String> {
    if !exists(place, from).await {
        return Ok(());
    }
    if *place != Place::Here {
        let done = script(place, &["back", from, to, aside], &[]).await;
        return done.map(|_| ());
    }
    let (source, to, aside) = (from.to_owned(), to.to_owned(), aside.to_owned());
    let work = move || crate::linking::adopt(source.as_ref(), to.as_ref(), aside.as_ref());
    here(work, from).await
}

/// Removes `files` from the folder `from`, as those of a chat that was deleted.
pub(super) async fn drop(place: &Place, from: &str, files: Vec<String>) -> Result<(), String> {
    if files.is_empty() {
        return Ok(());
    }
    if *place != Place::Here {
        let done = script(place, &["drop", from], &files).await;
        return done.map(|_| ());
    }
    let (source, mut links) = (from.to_owned(), Links::of(from));
    let work = move || {
        for file in files.iter().filter(|file| is_within(file)) {
            // What lies beyond a link is somebody else's.
            if links.on_the_way(file.as_bytes()).is_some() {
                continue;
            }
            let own = Path::new(&source).join(file);
            match std::fs::symlink_metadata(&own) {
                Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(&own)?,
                Ok(_) => std::fs::remove_file(&own).or_else(|_| std::fs::remove_dir(&own))?,
                Err(_) => {}
            }
        }
        Ok(())
    };
    here(work, from).await
}

#[cfg(test)]
mod tests {
    use super::super::tests::{git_available, repository, run};
    use super::*;

    /// Git names a folder it ignores as one, whatever comes to it later.
    #[tokio::test]
    async fn each_file_is_told_from_what_stands_there_later() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_string_lossy().into_owned();
        let write = |name: &str, says: &str| {
            let file = dir.path().join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, says).unwrap();
        };
        let lies = async || {
            let paths = ["notes/", "a.txt", "gone.txt"].map(|own| own.as_bytes().to_vec());
            each(&Place::Here, &root, paths.into()).await.unwrap()
        };
        let named = |lies: &[(Vec<u8>, String)]| {
            let names = lies.iter().map(|(own, _)| String::from_utf8(own.clone()));
            names.collect::<Result<Vec<_>, _>>().unwrap().join(" ")
        };
        write("a.txt", "a");
        write("notes/one.md", "one");
        write("notes/deep/two.md", "two");
        let first = lies().await;
        assert_eq!(
            named(&first),
            "a.txt gone.txt notes/deep/two.md notes/one.md"
        );
        assert_eq!((lies().await, &*first[1].1), (first.clone(), ""));
        write("notes/deep/three.md", "three");
        let more = lies().await;
        assert_eq!(more.len(), 5);
        // The same name and size, written later.
        let file = std::fs::File::options()
            .write(true)
            .open(dir.path().join("notes/one.md"))
            .unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(1);
        file.set_modified(later).unwrap();
        let changed = lies().await;
        assert!(named(&changed) == named(&more) && changed != more);
        // Another one of the same name, size and time.
        std::thread::sleep(std::time::Duration::from_millis(20));
        write("notes/one.md", "two");
        let file = std::fs::File::options()
            .write(true)
            .open(dir.path().join("notes/one.md"))
            .unwrap();
        file.set_modified(later).unwrap();
        let another = lies().await;
        assert!(named(&another) == named(&changed) && another != changed);
    }

    /// Whoever puts another one there can have the system say of it that it changed at the same time, as programs that bring
    /// files back do.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_file_is_told_from_another_with_all_the_same_times() {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::{
            FileBasicInfo, GetFileInformationByHandleEx, SetFileInformationByHandle,
            FILE_BASIC_INFO, FILE_READ_ATTRIBUTES, FILE_WRITE_ATTRIBUTES,
        };
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_string_lossy().into_owned();
        let (file, other) = (dir.path().join("a.md"), dir.path().join("other.md"));
        let size = size_of::<FILE_BASIC_INFO>() as u32;
        let opens = |file: &Path| {
            let mut opens = std::fs::File::options();
            opens.access_mode(FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES);
            opens.open(file).unwrap()
        };
        let times = |file: &Path| {
            let (file, mut own) = (opens(file), FILE_BASIC_INFO::default());
            let into = (&raw mut own).cast();
            // SAFETY: the file is open, and what is told is of that size.
            let is_told = unsafe {
                GetFileInformationByHandleEx(file.as_raw_handle(), FileBasicInfo, into, size)
            };
            assert_ne!(is_told, 0);
            (own.ChangeTime, own)
        };
        let lies = async || {
            each(&Place::Here, &root, vec![b"a.md".to_vec()])
                .await
                .unwrap()
        };
        std::fs::write(&file, "one").unwrap();
        std::fs::write(&other, "two").unwrap();
        let (was, (changed, own)) = (lies().await, times(&file));
        assert_eq!(was, lies().await);
        std::fs::remove_file(&file).unwrap();
        std::fs::rename(&other, &file).unwrap();
        // SAFETY: the same.
        let is_set = unsafe {
            let own = (&raw const own).cast();
            SetFileInformationByHandle(opens(&file).as_raw_handle(), FileBasicInfo, own, size)
        };
        assert!(is_set != 0 && times(&file).0 == changed);
        assert_ne!(was, lies().await);
    }

    /// Each folder that is there, with what is in it, and whether it was built.
    const FOUND: [(&str, &str, bool); 36] = [
        ("ui/node_modules/", "a.js", true),
        (".svelte-kit/", "a.js", true),
        (".husky/_/", "h", true),
        ("web/.husky/_/", "h", true),
        ("scripts/__pycache__/", "a.pyc", true),
        // Beside what it is built from, and as its tag says.
        ("target/", "debug/a.pdb", true),
        ("App/bin/", "a.dll", true),
        ("App/obj/", "a.dll", true),
        ("Game/Intermediate/", "a.obj", true),
        ("Game/Plugins/One/Binaries/", "a.dll", true),
        ("android/app/build/", "a.apk", true),
        ("kept-cache/", TAG, true),
        ("ios/Pods/", "a.h", true),
        ("phone/build/", "a.apk", true),
        ("shop/vendor/", "autoload.php", true),
        ("talk/_build/", "a.beam", true),
        ("talk/deps/", "a.ex", true),
        // By what it has in it.
        ("cmake-build-debug/", "CMakeCache.txt", true),
        ("tools/env/", "pyvenv.cfg", true),
        // What somebody called theirs like that.
        (".cache/", "a.md", false),
        (".output/", "a.md", false),
        ("Pods/", "a.md", false),
        ("vendor/", "a.md", false),
        ("own.husky/_/", "a.md", false),
        ("_/", "a.md", false),
        ("notes/target/", "a.md", false),
        ("tools/bin/", "run.sh", false),
        ("Saved/", "SaveGames/campaign.sav", false),
        ("Game/Saved/", "SaveGames/campaign.sav", false),
        ("out/", "costs.txt", false),
        ("dist/", "index.html", false),
        ("build/", "notes.md", false),
        ("targets/", "a.txt", false),
        ("notes/", "a.md", false),
        // One that only has a file of the tag's name.
        ("files/", TAG, false),
        ("Library/", "a.md", false),
    ];

    /// The files that prove some of them, by where they are and what they say.
    fn found() -> Vec<(String, &'static str)> {
        let beside = [
            "Cargo.toml",
            "App/App.csproj",
            "Game/Game.uproject",
            "Game/Plugins/One/One.uplugin",
            "android/app/build.gradle.kts",
            "ios/Podfile",
            "phone/pubspec.yaml",
            "shop/composer.json",
            "talk/mix.exs",
        ];
        let within = FOUND.iter().map(|(folder, file, _)| {
            let says = match *folder {
                "kept-cache/" => "Signature: 8a477f597d28d172789f06886806bc55\n# Mine.\n",
                _ => "handwritten",
            };
            (format!("{folder}{file}"), says)
        });
        let beside = beside.iter().map(|file| (file.to_string(), ""));
        within.chain(beside).collect()
    }

    fn told_of(built: &HashSet<String>) {
        for (folder, _, is_built) in FOUND {
            assert_eq!(built.contains(folder), is_built, "{folder}");
        }
        // A file is none of the folders it is called like.
        for (file, is_built) in [
            ("tsconfig.tsbuildinfo", true),
            ("ui/Thumbs.db", true),
            ("ui/PhotoThumbs.db", false),
            ("target", false),
            (".env", false),
        ] {
            assert_eq!(built.contains(file), is_built, "{file}");
        }
        // Git names what lies in such a folder by itself where something else there is committed.
        assert!(built.contains("ui/node_modules/a/b.js") && !built.contains("notes/target/a.md"));
    }

    fn asked() -> Vec<&'static str> {
        let files = [
            "tsconfig.tsbuildinfo",
            "ui/Thumbs.db",
            "ui/PhotoThumbs.db",
            "target",
            ".env",
            "ui/node_modules/a/b.js",
            "notes/target/a.md",
        ];
        FOUND
            .iter()
            .map(|(folder, ..)| *folder)
            .chain(files)
            .collect()
    }

    #[tokio::test]
    async fn what_a_build_made_is_told_by_what_proves_it() {
        let dir = tempfile::tempdir().unwrap();
        for (file, says) in found() {
            let file = dir.path().join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, says).unwrap();
        }
        let root = dir.path().to_string_lossy();
        told_of(&built(&Place::Here, &root, &asked()).await.unwrap());
    }

    #[test]
    fn nothing_is_named_that_lies_elsewhere() {
        assert!(is_within("notes/a.txt") && is_within("notes/"));
        for other in ["", "../a", "notes/../../a", "/etc/passwd"] {
            assert!(!is_within(other), "{other}");
        }
    }

    fn read(path: impl AsRef<Path>) -> String {
        std::fs::read_to_string(path).unwrap_or_default()
    }

    #[tokio::test]
    async fn a_chat_s_own_files_go_with_it_and_come_back() {
        if !git_available() {
            return;
        }
        let (dir, repo) = repository();
        run(&repo, &["reset", "-q", "--hard"]);
        run(&repo, &["clean", "-fdq"]);
        std::fs::write(
            repo.join(".gitignore"),
            "build/\n.env\n/artifacts/\n/kept-cache/\n",
        )
        .unwrap();
        run(&repo, &["commit", "-qam", "ignore more"]);
        std::fs::create_dir_all(repo.join("artifacts/notes")).unwrap();
        std::fs::write(repo.join("artifacts/notes/a.md"), "mine").unwrap();
        std::fs::create_dir_all(repo.join("kept-cache")).unwrap();
        std::fs::write(repo.join("kept-cache/CACHEDIR.TAG"), SIGNATURE).unwrap();
        let root = repo.to_string_lossy().into_owned();
        let mut own = list(&Place::Here, &root, &[]).await.unwrap().own;
        own.sort();
        assert_eq!(own, [".env", "artifacts", "build"]);
        own.retain(|own| own != "build");

        let to = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
        let (chat, aside) = (to("chat"), to("chat.own"));
        out(&Place::Here, (&root, &chat, &aside), own.clone())
            .await
            .unwrap();
        assert!(!repo.join("artifacts").exists() && !repo.join(".env").exists());
        assert!(repo.join("build/out.bin").exists() && repo.join("kept-cache").exists());
        assert_eq!(read(dir.path().join("chat/artifacts/notes/a.md")), "mine");
        // Asked for again, as where the app ended in between, there is nothing left to move.
        out(&Place::Here, (&root, &chat, &aside), own.clone())
            .await
            .unwrap();

        // What the next checkout has of itself stays, and the chat's own that differs goes aside.
        std::fs::create_dir_all(repo.join("artifacts/notes")).unwrap();
        std::fs::write(repo.join("artifacts/notes/a.md"), "theirs").unwrap();
        back(&Place::Here, &chat, &root, &aside).await.unwrap();
        assert!(!Path::new(&chat).exists());
        assert_eq!(read(repo.join("artifacts/notes/a.md")), "theirs");
        assert_eq!(
            read(dir.path().join("chat.own/artifacts/notes/a.md")),
            "mine"
        );
        assert_eq!(read(repo.join(".env")), "SECRET=kept-local\n");
        back(&Place::Here, &chat, &root, &aside).await.unwrap();

        drop(&Place::Here, &root, own).await.unwrap();
        assert!(!repo.join("artifacts").exists() && !repo.join(".env").exists());
        assert!(repo.join("app/main.txt").exists());
    }

    /// The same in a distribution, through its script.
    #[tokio::test]
    #[ignore = "needs a WSL distribution named by AGENT_STUDIO_TEST_WSL"]
    async fn wsl_moves_a_chat_s_own_files_as_well() {
        let Ok(distribution) = std::env::var("AGENT_STUDIO_TEST_WSL") else {
            return;
        };
        let place = Place::Wsl(distribution);
        let base = format!("/tmp/agent-studio-own-{}", uuid::Uuid::new_v4().simple());
        let shell = |script: String| {
            let mut command = command(&place, "bash", &[]);
            command.args(["-c", &script]).stdin(Stdio::null());
            async move {
                let output = command.output().await.unwrap();
                let said = String::from_utf8_lossy(&output.stdout).into_owned();
                assert!(
                    output.status.success(),
                    "{}",
                    String::from_utf8_lossy(&output.stderr)
                );
                said
            }
        };
        shell(format!("set -e; mkdir -p {base}/r && cd {base}/r && git init -q && git config user.email t@localhost && git config user.name T && printf 'build/\\n.env\\n/art/\\n/cache/\\n' > .gitignore && git add -A && git commit -qm first && mkdir -p build cache 'art/two words' && printf x > build/a && printf '{SIGNATURE}' > cache/CACHEDIR.TAG && printf mine > 'art/two words/a' && printf S=1 > .env && printf 'cmake' > CMakeLists.txt && git add CMakeLists.txt && git commit -qm second")).await;
        let (root, chat, aside) = (
            format!("{base}/r"),
            format!("{base}/c"),
            format!("{base}/c.own"),
        );
        let mut own = list(&place, &root, &[]).await.unwrap().own;
        own.sort();
        assert_eq!(own, [".env", "art"]);
        for _ in 0..2 {
            out(&place, (&root, &chat, &aside), own.clone())
                .await
                .unwrap();
        }
        let there = |name: &str| {
            format!(
                "cd {base}/{name} && find . -type f -not -path './.git/*' | sort | tr '\\n' ' '"
            )
        };
        assert_eq!(
            shell(there("r")).await,
            "./.gitignore ./CMakeLists.txt ./build/a ./cache/CACHEDIR.TAG "
        );
        assert_eq!(shell(there("c")).await, "./.env ./art/two words/a ");
        shell(format!(
            "mkdir -p '{root}/art/two words' && printf theirs > '{root}/art/two words/a'"
        ))
        .await;
        let lies = async || {
            let paths = ["art", "gone"].map(|own| own.as_bytes().to_vec());
            each(&place, &root, paths.into()).await.unwrap()
        };
        let before = lies().await;
        let named: Vec<_> = before.iter().map(|(own, _)| own.as_slice()).collect();
        assert_eq!(named, [b"art/two words/a".as_slice(), b"gone"]);
        assert_eq!((lies().await, &*before[1].1), (before.clone(), ""));
        shell(format!("printf theirs > '{root}/art/two words/a'")).await;
        assert_ne!(lies().await, before);
        for _ in 0..2 {
            back(&place, &chat, &root, &aside).await.unwrap();
        }
        assert!(!exists(&place, &chat).await);
        assert_eq!(
            shell(format!(
                "cat '{root}/art/two words/a' '{aside}/art/two words/a'"
            ))
            .await,
            "theirsmine"
        );
        drop(&place, &root, own).await.unwrap();
        assert_eq!(
            shell(there("r")).await,
            "./.gitignore ./CMakeLists.txt ./build/a ./cache/CACHEDIR.TAG "
        );
        // What proves that something was built proves it there as well.
        let files = found().into_iter().map(|(file, says)| {
            format!("mkdir -p \"$(dirname '{file}')\" && printf '{says}' > '{file}'")
        });
        let files: Vec<String> = files.collect();
        shell(format!(
            "mkdir -p {base}/b && cd {base}/b && {}",
            files.join(" && ")
        ))
        .await;
        let root = format!("{base}/b");
        told_of(&built(&place, &root, &asked()).await.unwrap());
        shell(format!("rm -rf {base}")).await;
    }
}
