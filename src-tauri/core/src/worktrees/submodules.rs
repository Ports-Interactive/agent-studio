//! Submodules in a chat's worktree. Each is a repository of its own, which git keeps within the folder it keeps of that
//! worktree, so that all of it goes with the worktree: commits, tags and stashes no remote has, what is staged, files. Git
//! tells of that only in part, and of nothing in one that was let go of, or in whose place something lies though it was
//! never brought there. So a worktree into which one was ever brought neither goes by itself nor to another chat: its user
//! says so, and is told of those that hold something (docs/decisions/worktrees-by-turns.md).
use super::{
    asks, branches, chats, index, is_staged, make_folder,
    own_files::{self, Lies},
    seen::LOOKING,
    text, Place,
};
use std::path::Path;

/// What git keeps of them, in the folder it keeps of the worktree.
pub(super) const KEPT: &str = "modules";

const UNREADABLE: &str = "Git answered with unreadable text.";

/// Those of the `folders` in `top` that hold anything, or cannot be read, and of files those that are there.
pub(super) async fn filled(
    place: &Place,
    top: &str,
    folders: &[String],
) -> Result<Vec<String>, String> {
    if folders.is_empty() {
        return Ok(Vec::new());
    }
    let Place::Wsl(distribution) = place else {
        let is_filled = |own: &&String| match std::fs::read_dir(Path::new(top).join(own)) {
            Ok(mut own) => own.next().is_some(),
            Err(error) => error.kind() != std::io::ErrorKind::NotFound,
        };
        return Ok(folders.iter().filter(is_filled).cloned().collect());
    };
    const LOOKS: &str = r#"
while IFS= read -r -d '' own; do
    [ -e "$1/$own" ] || [ -L "$1/$own" ] || continue
    if [ -n "$(ls -A -- "$1/$own" 2>/dev/null || echo unread)" ]; then printf '%s\0' "$own"; fi
done
printf 'all'"#;
    let said = asks(distribution, LOOKS, &[top], folders).await;
    let said = said.as_ref().and_then(|said| said.strip_suffix("all"));
    let all = said
        .ok_or(UNREADABLE)?
        .split('\0')
        .filter(|own| !own.is_empty());
    Ok(all.map(String::from).collect())
}

/// Those of a worktree, by where they go in it, which its commit says.
#[derive(Clone, Debug, Default, PartialEq, Hash)]
pub(super) struct Submodules {
    links: Vec<String>,
    /// All that lies there and in what git keeps of them, where that is known.
    lies: Lies,
}

/// Where the worktree is, by the folder git keeps of it and its own.
type At<'a> = (&'a str, &'a str);

impl Submodules {
    pub fn new(links: Vec<String>) -> Self {
        Self {
            links,
            lies: Lies::new(),
        }
    }

    /// Whether `path` is the place of one.
    pub fn has(&self, path: &[u8]) -> bool {
        self.links.iter().any(|link| link.as_bytes() == path)
    }

    /// Whether one was ever brought there, or something lies in the place of one.
    pub async fn are_there(&self, place: &Place, (kept, at): At<'_>) -> Result<bool, String> {
        Ok(!filled(place, kept, &[KEPT.into()]).await?.is_empty()
            || !filled(place, at, &self.links).await?.is_empty())
    }

    /// Notes all that lies in them, by which whatever comes to them later is found.
    pub async fn read(&mut self, place: &Place, (kept, at): At<'_>) -> Result<(), String> {
        let links = self.links.iter().map(|link| link.clone().into_bytes());
        let (there, own) = tokio::join!(
            own_files::each(place, at, links.collect()),
            own_files::each(place, kept, vec![KEPT.into()])
        );
        // One that was never brought there has no files, and that says so of its folder. Git writes its index anew whenever
        // somebody looks, and what is staged there has its content beside that.
        let all = there?.into_iter().chain(own?);
        let is_one =
            |(name, stamp): &(Vec<u8>, String)| !stamp.is_empty() && !name.ends_with(b"/index");
        self.lies = all.filter(is_one).collect();
        Ok(())
    }

    /// How many hold something that is nowhere else, or may, as far as git cannot say that they do not.
    pub async fn full(&self, place: &Place, (kept, at): At<'_>) -> Result<Vec<String>, String> {
        let mut full = Vec::new();
        let own = place.join(kept, KEPT);
        for name in repositories(place, &own).await? {
            let repository = place.join(&own, &name);
            // All its branches, tags and stashes are its own, and what is staged or begun, wherever its folder is.
            let asked = ["rev-list", "--count", "--all", "HEAD", "--not", "--remotes"];
            let env = [("GIT_DIR", &*repository)];
            let begun = chats::BEGUN.map(String::from);
            let (loose, is_staged, begun) = tokio::join!(
                text(place, kept, &asked, &env),
                is_staged(place, kept, &repository),
                filled(place, &repository, &begun)
            );
            if loose.as_deref() != Ok("0") || is_staged || !begun?.is_empty() {
                full.push(name);
            }
        }
        for link in filled(place, at, &self.links).await? {
            let there = place.join(at, &link);
            if !full.contains(&link) && !is_clean(place, &own, &there).await {
                full.push(link);
            }
        }
        Ok(full)
    }
}

/// Whether what lies at `there` is a submodule of which git keeps the repository in `own`, and nothing in it is anybody's, nor
/// in those it has itself.
async fn is_clean(place: &Place, own: &str, there: &str) -> bool {
    let of = chats::git_folder(place, there).await;
    if !of.is_ok_and(|of| place.inside(&of, own)) {
        return false;
    }
    let Ok(index) = index::of(place, there, &LOOKING).await else {
        return false;
    };
    let (changed, ignored, is_begun) = tokio::join!(
        branches::changed_in_all(place, there, &LOOKING),
        own_files::list(place, there, &LOOKING),
        chats::is_begun(place, there, &index),
    );
    let is_clean = changed.is_ok_and(|own| own.is_empty())
        && ignored.is_ok_and(|listed| listed.own.is_empty() && listed.links.is_empty())
        && is_begun == Ok(false);
    let Ok(within) = filled(place, there, &index.submodules.links).await else {
        return false;
    };
    if !is_clean {
        return false;
    }
    for link in within {
        let there = place.join(there, &link);
        if !Box::pin(self::is_clean(place, own, &there)).await {
            return false;
        }
    }
    true
}

/// The repositories git keeps of submodules in the folder `own`, those of their own submodules too, by their paths there.
async fn repositories(place: &Place, own: &str) -> Result<Vec<String>, String> {
    if let Place::Wsl(distribution) = place {
        const LISTS: &str = r#"[ -d "$1" ] || exit 0; cd -- "$1" && find . -type d -name objects -prune -printf '%h\0'"#;
        let said = asks(distribution, LISTS, &[own], &[]).await;
        let said = said.ok_or(UNREADABLE)?;
        let all = said.split('\0').filter_map(|own| own.strip_prefix("./"));
        return Ok(all.map(String::from).collect());
    }
    let own = own.to_owned();
    let work = move || {
        let (mut found, mut left) = (Vec::new(), vec![String::new()]);
        while let Some(name) = left.pop() {
            let at = Path::new(&own).join(&name);
            let is_one = at.join("objects").is_dir();
            if is_one {
                found.push(name.clone());
            }
            let folders = std::fs::read_dir(&at).into_iter().flatten().flatten();
            let folders = folders.filter(|entry| entry.file_type().is_ok_and(|own| own.is_dir()));
            let names = folders.map(|entry| entry.file_name().to_string_lossy().into_owned());
            // A repository has those of its own submodules in this one alone.
            let names = names.filter(|own| !is_one || own == KEPT);
            left.extend(names.map(|own| match name.is_empty() {
                true => own,
                false => format!("{name}/{own}"),
            }));
        }
        found
    };
    let found = crate::panics::spawn_blocking_tokio(work).await;
    found.map_err(|_| UNREADABLE.into())
}

/// Has the worktree `at` be as a new one, whose submodules were never brought there, once its user agreed that what is in
/// them goes, or it is known that nothing is. Git's own way takes them from the other worktrees as well, whose configuration
/// is the same.
pub(super) async fn let_go(
    place: &Place,
    (kept, at): At<'_>,
    submodules: &Submodules,
) -> Result<(), String> {
    for link in filled(place, at, &submodules.links).await? {
        own_files::drop(place, at, vec![link.clone()]).await?;
        let made = make_folder(place, &place.join(at, &link)).await;
        made.map_err(|()| format!("Cannot empty {link}."))?;
    }
    own_files::drop(place, kept, vec![KEPT.into()]).await
}
