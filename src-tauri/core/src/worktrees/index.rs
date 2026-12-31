//! What git knows of the files of a checkout, and what it says nothing of though it is not as it has it. Git goes by what it
//! wrote down as it looked at a file last, its size and the second it was written in. It looks at none it was told to pass
//! over, takes others for what a filter makes of them, and goes through a link to a folder on Windows as if what that leads to
//! lay there. Each of these hid somebody's work once.
use super::{
    command, git,
    own_files::{self, Written},
    remove_file, seen,
    submodules::Submodules,
    text, Place,
};
use std::collections::{BTreeSet, HashSet};
use std::process::Stdio;

const UNREADABLE: &str = "Git answered with unreadable text.";

pub(super) struct Index {
    pub submodules: Submodules,
    /// What tells it from any other: each file as it was staged last, which may be nowhere else.
    pub mark: String,
    /// Links to folders that stand where the project has some of its own.
    pub links: Vec<Vec<u8>>,
    /// All there is of repositories somebody made of such a folder.
    pub inner: Vec<Vec<u8>>,
    /// Files that are other ones than git takes them for, or gone.
    pub files: Vec<Vec<u8>>,
    /// Files it was told to pass over, whether or not they are as it has them.
    pub passed: Vec<Vec<u8>>,
}

impl Index {
    /// All of which git says nothing, by its paths there.
    pub fn untold(&self) -> Vec<Vec<u8>> {
        [&self.links[..], &self.inner, &self.files].concat()
    }
}

/// What git wrote down of a file.
struct Entry {
    /// How it is asked to take it: a small letter and an S say that it is to pass it over.
    tag: u8,
    /// The kind of file, its content and a number, as git reads them again.
    staged: Vec<u8>,
    path: Vec<u8>,
    written: Written,
}

impl Entry {
    fn is_submodule(&self) -> bool {
        self.staged.starts_with(b"160000")
    }
    fn is_passed(&self) -> bool {
        self.tag == b'S' || self.tag.is_ascii_lowercase()
    }
    /// Its content, by the name git has for that.
    fn id(&self) -> &str {
        let mut parts = self.staged.split(|byte| *byte == b' ');
        let id = parts.nth(1).and_then(|own| std::str::from_utf8(own).ok());
        id.unwrap_or_default()
    }
}

/// Those `said` tells of. After the path of each stand five lines on it.
fn entries(said: &[u8]) -> Option<Vec<Entry>> {
    const LINES: usize = 5;
    let mut all: Vec<Entry> = Vec::new();
    for part in said.split(|byte| *byte == 0) {
        let mut rest = part;
        if let Some(last) = all.last_mut() {
            let mut lines = part.split_inclusive(|byte| *byte == b'\n');
            let about: Vec<&[u8]> = lines.by_ref().take(LINES).collect();
            rest = &part[about.iter().map(|line| line.len()).sum()..];
            last.written = written(&about)?;
        }
        if rest.is_empty() {
            continue;
        }
        let end = rest.iter().position(|byte| *byte == b'\t')?;
        all.push(Entry {
            tag: *rest.first()?,
            staged: rest.get(2..end)?.to_vec(),
            path: rest[end + 1..].to_vec(),
            written: Written::default(),
        });
    }
    Some(all)
}

fn written(about: &[&[u8]]) -> Option<Written> {
    let numbers = |line: usize| {
        let line = std::str::from_utf8(about.get(line)?).ok()?;
        let numbers = line.split(|own: char| !own.is_ascii_digit());
        let numbers = numbers.filter_map(|own| own.parse::<u32>().ok());
        Some(numbers.collect::<Vec<_>>())
    };
    let (at, size) = (numbers(1)?, numbers(4)?);
    Some(Written {
        seconds: *at.first()?,
        rest: *at.get(1)?,
        size: *size.first()?,
    })
}

/// Of the checkout at `at`. `env`: how git is asked.
pub(super) async fn of(place: &Place, at: &str, env: &[(&str, &str)]) -> Result<Index, String> {
    let asked = ["ls-files", "-v", "--stage", "--debug", "-z"];
    let (known, filters) = tokio::join!(git(place, at, &asked, env, None), filters(place, at, env));
    let entries = entries(&known?).ok_or(UNREADABLE)?;
    let (mut submodules, mut folders) = (Vec::new(), BTreeSet::new());
    for own in &entries {
        let ends = own.path.iter().enumerate();
        let ends = ends.filter(|(_, own)| **own == b'/');
        folders.extend(ends.map(|(at, _)| own.path[..at].to_vec()));
        if own.is_submodule() {
            let path = String::from_utf8(own.path.clone());
            submodules.push(path.map_err(|_| UNREADABLE)?);
        }
    }
    let marks = entries.iter().map(|own| (own.tag, &own.staged, &own.path));
    let mark = seen::mark(&marks.collect::<Vec<_>>());
    let (links, folders) = own_files::apart(place, at, folders).await?;
    let inner = folders.iter().map(|own| [own, &b"/.git"[..]].concat());
    let inner = own_files::each(place, at, inner.collect()).await?;
    let inner = inner.into_iter().filter(|(_, stamp)| !stamp.is_empty());

    let plain: Vec<&Entry> = entries.iter().filter(|own| !own.is_submodule()).collect();
    let paths = plain.iter().map(|own| own.path.clone()).collect();
    let there = own_files::written(place, at, folders, paths).await?;
    let (passed, others): (Vec<&Entry>, _) = plain.iter().partition(|own| own.is_passed());
    let (are_there, are_gone): (Vec<&Entry>, _) =
        passed.iter().partition(|own| there.contains_key(&own.path));
    // Written within the same second as git wrote it, and as large, but at another moment of that.
    let is_taken_for_it = |own: &&Entry| {
        let (known, is) = (own.written, there.get(&own.path).copied());
        let is_so_far = |is: Written| (is.seconds, is.size) == (known.seconds, known.size);
        known.rest != 0 && is.is_some_and(|is| is_so_far(is) && is.rest != known.rest)
    };
    let doubted = others.into_iter().filter(is_taken_for_it);
    let doubted = doubted.chain(are_there).collect();
    let mut files = differing(place, at, env, doubted).await?;
    files.extend(stripped(place, at, env, (&plain, filters)).await?);
    // Those a sparse checkout left out are gone as its user has it.
    let is_sparse = !passed.is_empty() && is_sparse(place, at, env).await;
    if !is_sparse {
        files.extend(are_gone.iter().map(|own| own.path.clone()));
    }
    files.sort();
    files.dedup();
    let is_told = |own: &&Entry| own.tag != b'S' || !is_sparse;
    Ok(Index {
        submodules: Submodules::new(submodules),
        mark,
        links,
        inner: inner.map(|(name, _)| name).collect(),
        files,
        passed: passed
            .into_iter()
            .filter(is_told)
            .map(|own| own.path.clone())
            .collect(),
    })
}

async fn is_sparse(place: &Place, at: &str, env: &[(&str, &str)]) -> bool {
    let asked = ["config", "--type=bool", "core.sparseCheckout"];
    text(place, at, &asked, env).await.as_deref() == Ok("true")
}

/// Which of these are not what git has of them, by what is in them: so it is asked with an index that says nothing of when they
/// were written.
async fn differing(
    place: &Place,
    at: &str,
    env: &[(&str, &str)],
    files: Vec<&Entry>,
) -> Result<Vec<Vec<u8>>, String> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let kept = text(place, at, &["rev-parse", "--absolute-git-dir"], env).await?;
    let own = format!("agent-studio-{}.index", uuid::Uuid::new_v4().simple());
    let index = place.join(&kept, &own);
    let env = [env, &[("GIT_INDEX_FILE", &*index)]].concat();
    let known = files.iter();
    let known = known.map(|own| [&own.staged[..], b"\t", &own.path, b"\0"].concat());
    let known = known.collect::<Vec<_>>().concat();
    let said = async {
        let adds = ["update-index", "-z", "--index-info"];
        git(place, at, &adds, &env, Some(known)).await?;
        let asked = [
            "diff",
            "--name-only",
            "-z",
            "--no-ext-diff",
            "--no-renames",
            "--ignore-submodules=all",
        ];
        git(place, at, &asked, &env, None).await
    };
    let said = said.await;
    remove_file(place, &index).await;
    Ok(names(&said?).map(<[u8]>::to_vec).collect())
}

fn names(said: &[u8]) -> impl Iterator<Item = &[u8]> {
    said.split(|byte| *byte == 0).filter(|own| !own.is_empty())
}

/// The filters by which git takes a file for something else than it is, but for that of Git LFS, whose files it tells apart.
async fn filters(place: &Place, at: &str, env: &[(&str, &str)]) -> HashSet<Vec<u8>> {
    let asked = [
        "config",
        "-z",
        "--name-only",
        "--get-regexp",
        r"^filter\..*\.(clean|process)$",
    ];
    // It fails where there is none.
    let said = git(place, at, &asked, env, None).await.unwrap_or_default();
    let own = |name: &[u8]| {
        let name = name.strip_prefix(b"filter.")?;
        let end = name.iter().rposition(|byte| *byte == b'.')?;
        (name[..end] != *b"lfs").then(|| name[..end].to_vec())
    };
    names(&said).filter_map(own).collect()
}

/// Which of these files are not what a checkout would write of them, though git may take them for that: such a filter leaves
/// out what is its user's alone, as the results in a notebook.
async fn stripped(
    place: &Place,
    at: &str,
    env: &[(&str, &str)],
    (files, filters): (&[&Entry], HashSet<Vec<u8>>),
) -> Result<Vec<Vec<u8>>, String> {
    /// How many are looked at at a time.
    const TOGETHER: usize = 8;
    if filters.is_empty() {
        return Ok(Vec::new());
    }
    let paths = files.iter().map(|own| [&own.path[..], b"\0"].concat());
    let paths = paths.collect::<Vec<_>>().concat();
    let asked = ["check-attr", "-z", "--stdin", "filter"];
    let said = git(place, at, &asked, env, Some(paths)).await?;
    // Each path, what was asked and the answer.
    let said: Vec<&[u8]> = said.split(|byte| *byte == 0).collect();
    let (said, _) = said.as_chunks::<3>();
    let filtered = said.iter().filter(|own| filters.contains(own[2]));
    let filtered: HashSet<&[u8]> = filtered.map(|own| own[0]).collect();
    let files = files.iter().filter(|own| filtered.contains(&*own.path));
    let files: Vec<&&Entry> = files.collect();
    let mut others = Vec::new();
    for some in files.chunks(TOGETHER) {
        let looks = some.iter().map(|own| is_as_written(place, at, env, own));
        let looked = futures_util::future::join_all(looks.collect::<Vec<_>>()).await;
        let found = some.iter().zip(looked).filter(|(_, is_it)| !is_it);
        others.extend(found.map(|(own, _)| own.path.clone()));
    }
    Ok(others)
}

/// Whether a file is what a checkout writes of it, but for how its lines end. One that is not there git tells of.
async fn is_as_written(place: &Place, at: &str, env: &[(&str, &str)], own: &Entry) -> bool {
    let Ok(path) = std::str::from_utf8(&own.path) else {
        return false;
    };
    let named = format!("--path={path}");
    if *place != Place::Here {
        const LOOKS: &str = r#"cd -- "$1" && { [ ! -e "$2" ] || git cat-file --filters "$3" "$4" | cmp -s - "$2"; }"#;
        let mut looks = command(place, "sh", env);
        looks
            .args(["-c", LOOKS, "sh", at, path, &named, own.id()])
            .stdin(Stdio::null());
        let looked = looks.output().await;
        return looked.is_ok_and(|looked| looked.status.success());
    }
    let asked = ["cat-file", "--filters", &named, own.id()];
    let written = git(place, at, &asked, env, None).await;
    let is = match std::fs::read(std::path::Path::new(at).join(path)) {
        Ok(is) => is,
        Err(error) => return error.kind() == std::io::ErrorKind::NotFound,
    };
    let bare = |text: Vec<u8>| -> Vec<u8> {
        let text = text.into_iter();
        text.filter(|byte| *byte != b'\r').collect()
    };
    written.is_ok_and(|written| bare(written) == bare(is))
}

/// Has git pass over none of these any more.
pub(super) async fn looks_again(
    place: &Place,
    at: &str,
    env: &[(&str, &str)],
    passed: &[Vec<u8>],
) -> Result<(), String> {
    if passed.is_empty() {
        return Ok(());
    }
    let names = [passed.join(&0), vec![0]].concat();
    for looks in ["--no-assume-unchanged", "--no-skip-worktree"] {
        let asked = ["update-index", "-z", looks, "--stdin"];
        git(place, at, &asked, env, Some(names.clone())).await?;
    }
    Ok(())
}
