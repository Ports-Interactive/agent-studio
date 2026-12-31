//! What lies in a worktree that may be nowhere else. Nothing of one is given up but what was seen in it twice: where its
//! user was told of it, or it was found that there is nothing, and once it lies aside, where nobody comes to it any more
//! (`chats::steps_out`). So whatever came in between is found, whoever brought it.
use super::{
    aside_by, branches, chats, git, index, make_folder,
    own_files::{self, Lies},
    remove_empty, remove_file,
    submodules::Submodules,
    text, Place,
};
use std::collections::{BTreeSet, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

/// How git is asked of a worktree that may go, whatever its user has it do otherwise.
pub(super) const LOOKING: [(&str, &str); 5] = {
    let [reads] = branches::READING;
    [
        reads,
        // It looks at each file itself. What watches them for it in some projects may have missed one, and would be there for
        // every worktree that is ever looked at.
        ("core.fsmonitor", ""),
        // It runs no program of the project's, which could write something there that nobody looks at any more.
        ("core.hooksPath", "/dev/null"),
        // It leaves submodules alone, which it does not find in a worktree that lies aside, and fails half way.
        ("submodule.recurse", "false"),
        // It takes no file it writes for one that never changes.
        ("core.ignoreStat", "false"),
    ]
};

/// What is in a checkout that its commit has not, and what tells each of that from anything that lies there later.
#[derive(Debug, PartialEq, Hash)]
pub(super) struct Seen {
    /// What git tells that nobody committed, and what it was told to pass over, by its paths. One of these may have no file, as
    /// where that is staged alone, or a folder with others in its place.
    pub changed: BTreeSet<Vec<u8>>,
    /// What it ignores and nothing built, of which a folder is one.
    pub own: BTreeSet<Vec<u8>>,
    /// The files that lie there.
    lies: Lies,
    /// Each file as it was staged last.
    index: String,
    /// What lies in its submodules, and in what git keeps of them.
    pub submodules: Submodules,
    /// What is begun there, by what git keeps of it.
    begun: Lies,
    /// The commit it is at.
    head: Option<String>,
}

impl Seen {
    /// Of the worktree at `at` of which git keeps the folder `kept`. `env`: how git is asked. `with_own`: also what it
    /// ignores.
    pub async fn of(
        place: &Place,
        (kept, at): (&str, &str),
        env: &[(&str, &str)],
        with_own: bool,
    ) -> Result<Self, String> {
        let own = async {
            match with_own {
                true => own_files::list(place, at, env)
                    .await
                    .map(|listed| [listed.own, listed.links].concat()),
                false => Ok(Vec::new()),
            }
        };
        let begun = chats::BEGUN.map(|own| own.as_bytes().to_vec()).to_vec();
        let (changed, own, index, begun, head) = tokio::join!(
            branches::changed_by_place(place, at, env),
            own,
            index::of(place, at, env),
            own_files::each(place, kept, begun),
            commit(place, at, env)
        );
        let (mut index, mut begun) = (index?, begun?);
        begun.retain(|(_, stamp)| !stamp.is_empty());
        let changed: BTreeSet<Vec<u8>> = changed?.into_iter().chain(index.untold()).collect();
        let own: BTreeSet<Vec<u8>> = own?.into_iter().map(String::into_bytes).collect();
        index.submodules.read(place, (kept, at)).await?;
        let lies = changed.iter().chain(&own).cloned().collect();
        Ok(Self {
            lies: own_files::each(place, at, lies).await?,
            changed,
            own,
            index: index.mark,
            submodules: index.submodules,
            begun,
            head,
        })
    }

    /// How many files that is, for whoever reads of it. Those in a submodule are its own, of which `full` hold something.
    pub fn count(&self, full: &[String]) -> usize {
        fn within(path: &[u8]) -> impl Iterator<Item = &[u8]> {
            let ends = path.iter().enumerate().filter(|(_, own)| **own == b'/');
            ends.map(|(at, _)| &path[..at]).chain([path])
        }
        let is_submodule = |path: &[u8]| self.submodules.has(path);
        let files = self.lies.iter().map(|(file, _)| &**file);
        let files = files.filter(|file| !within(file).any(is_submodule));
        let files: BTreeSet<&[u8]> = files.collect();
        let there: BTreeSet<&[u8]> = files.iter().flat_map(|file| within(file)).collect();
        // One that is staged is one beside what lies in a folder in its place. A folder is what lies in it.
        let is_bare = |path: &&Vec<u8>| match path.strip_suffix(b"/") {
            Some(folder) => !there.contains(folder),
            None => !files.contains(&***path),
        };
        let bare = self.changed.iter().filter(is_bare);
        let own = self.own.iter().filter(|path| !there.contains(&***path));
        let bare = bare.chain(own).map(|path| &**path);
        let others: BTreeSet<&[u8]> = bare.chain(full.iter().map(|own| own.as_bytes())).collect();
        files.len() + others.len()
    }
}

/// All there is in a folder, as of a worktree of which git cannot tell what is whose.
pub(super) async fn all_of(place: &Place, at: &str) -> Result<Lies, String> {
    own_files::each(place, at, vec![Vec::new()]).await
}

/// What lies in a `folder` that has a chat's own files and is none of these: every file but those git ignores by the rules of
/// the `commit` its worktree was at and by those of this computer, as it ignored them there. Where git cannot tell that is all
/// of them.
pub(super) async fn others(
    place: &Place,
    (repository, commit): (&str, &str),
    folder: &str,
) -> Result<Lies, String> {
    let mut all = all_of(place, folder).await?;
    all.retain(|(_, stamp)| !stamp.is_empty());
    if all.is_empty() {
        return Ok(all);
    }
    let plain = |name: &Vec<u8>| name.strip_prefix(b"/").unwrap_or(name).to_vec();
    let asked: Vec<u8> = all
        .iter()
        .flat_map(|(name, _)| [plain(name), vec![0]].concat())
        .collect();
    // It fails as well where it ignores none of them.
    let said = ignored(place, (repository, commit), asked)
        .await
        .unwrap_or_default();
    let ignored: HashSet<&[u8]> = names(&said).collect();
    all.retain(|(name, _)| !ignored.contains(&*plain(name)));
    Ok(all)
}

/// Which of the files that are `asked` for by their names git ignores by the rules of that commit, and by none that somebody
/// wrote since: so it is asked in a folder that has nothing.
async fn ignored(
    place: &Place,
    (repository, commit): (&str, &str),
    asked: Vec<u8>,
) -> Result<Vec<u8>, String> {
    let own = format!("agent-studio-{}", uuid::Uuid::new_v4().simple());
    let own = place.join(repository, &own);
    let index = format!("{own}.index");
    let env = aside_by(repository, &own);
    let env = [&env[..], &[("GIT_INDEX_FILE", &*index)]].concat();
    if make_folder(place, &own).await != Ok(true) {
        return Err(format!("Cannot make the folder {own}."));
    }
    let said = async {
        let tree = git(place, &own, &["ls-tree", "-r", "-z", commit], &env, None).await?;
        let name = |own: &[u8]| {
            own.splitn(2, |byte| *byte == b'\t')
                .last()
                .map(<[u8]>::to_vec)
        };
        let is_rules = |own: &&[u8]| {
            let name = name(own).unwrap_or_default();
            name == b".gitignore" || name.ends_with(b"/.gitignore")
        };
        let rules: Vec<&[u8]> = names(&tree).filter(is_rules).collect();
        if !rules.is_empty() {
            let lines = |all: Vec<Vec<u8>>| Some([all.join(&0), vec![0]].concat());
            let known = lines(rules.iter().map(|own| own.to_vec()).collect());
            let adds = ["update-index", "-z", "--index-info"];
            git(place, &own, &adds, &env, known).await?;
            // Git reads rules that lie nowhere, as those of a file a checkout is told to leave out.
            let known = lines(rules.iter().filter_map(|own| name(own)).collect());
            let marks = ["update-index", "-z", "--skip-worktree", "--stdin"];
            git(place, &own, &marks, &env, known).await?;
        }
        git(
            place,
            &own,
            &["check-ignore", "-z", "--stdin"],
            &env,
            Some(asked),
        )
        .await
    };
    let said = said.await;
    remove_empty(place, &own).await;
    remove_file(place, &index).await;
    said
}

fn names(said: &[u8]) -> impl Iterator<Item = &[u8]> {
    said.split(|byte| *byte == 0).filter(|own| !own.is_empty())
}

/// All that would be lost with the checkout at `at` but for what git ignores, as one number, by which it is known again: where
/// git cannot tell what of it that is, all there is. `kept`: the folder git keeps of it. `env`: how git is asked.
pub(super) async fn lies(
    place: &Place,
    (kept, at): (&Result<String, String>, &str),
    env: &[(&str, &str)],
) -> Result<u64, String> {
    let seen = match kept {
        Ok(kept) => Seen::of(place, (kept, at), env, false).await,
        Err(error) => Err(error.clone()),
    };
    match seen {
        Ok(seen) => Ok(number(&seen)),
        Err(_) => all_of(place, at).await.map(|all| number(&all)),
    }
}

/// The same of a worktree that is where it belongs.
pub(super) async fn lies_in(place: &Place, at: &str) -> Result<u64, String> {
    let kept = chats::git_folder(place, at).await;
    lies(place, (&kept, at), &LOOKING).await
}

/// The commit a worktree is at.
pub(super) async fn commit(place: &Place, at: &str, env: &[(&str, &str)]) -> Option<String> {
    let asked = ["rev-parse", "--verify", "--quiet", "HEAD^{commit}"];
    let commit = text(place, at, &asked, env).await.ok()?;
    (!commit.is_empty()).then_some(commit)
}

/// What tells this from anything that lies there later.
pub(super) fn number(what: &impl Hash) -> u64 {
    let mut number = DefaultHasher::new();
    what.hash(&mut number);
    number.finish()
}

/// The same for a window, whose numbers are not as large.
pub(super) fn mark(what: &impl Hash) -> String {
    format!("{:x}", number(what))
}
