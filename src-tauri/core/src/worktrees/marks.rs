//! Which checkout stands somewhere. Neither its place tells, nor its repository, nor what git calls the folder it keeps of
//! it: somebody can take one away and have git put another there, which gets the very name of the one before. So the app
//! leaves a mark of its own in that folder as it makes one. It goes with the folder, and stays with the checkout wherever
//! that is moved.
use super::{asks, names, Place};
use std::path::{Path, PathBuf};

/// In the folder git keeps of a worktree.
const FILE: &str = "agent-studio";

/// What a checkout says of itself.
#[derive(Debug, PartialEq)]
pub(super) enum Says {
    /// It is the one that was marked so.
    Mark(String),
    /// It is one the app did not mark, or none: whatever stands there is somebody's.
    Nothing,
    /// That cannot be told, as where the disk of its repository is not there now.
    Unread,
}

/// The folder git keeps of the worktree at `root` on this computer's own system, as the worktree itself tells.
pub(super) fn kept(root: &Path) -> Option<PathBuf> {
    told(root).ok().flatten().filter(|kept| kept.is_dir())
}

/// The same whether that is there or not. None where nothing says so.
fn told(root: &Path) -> std::io::Result<Option<PathBuf>> {
    let file = root.join(".git");
    let is_file = match std::fs::metadata(&file) {
        Ok(own) => own.is_file(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => return Err(error),
    };
    if !is_file {
        return Ok(None);
    }
    let said = std::fs::read(file)?;
    let said = String::from_utf8_lossy(&said).into_owned();
    let kept = said.trim().strip_prefix("gitdir: ");
    Ok(kept.map(|kept| root.join(kept)))
}

pub(super) async fn read(place: &Place, root: &str) -> Says {
    match place {
        Place::Here => {
            let Ok(kept) = told(Path::new(root)) else {
                return Says::Unread;
            };
            let Some(kept) = kept else {
                return Says::Nothing;
            };
            match std::fs::read_to_string(kept.join(FILE)) {
                Ok(mark) => Says::Mark(mark.trim().to_owned()),
                // Git keeps them in a folder of the repository's own.
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    let repository = kept.ancestors().nth(2);
                    match repository.is_some_and(Path::is_dir) {
                        true => Says::Nothing,
                        false => Says::Unread,
                    }
                }
                Err(_) => Says::Unread,
            }
        }
        Place::Wsl(distribution) => {
            const READS: &str = r#"
if [ ! -e "$1" ]; then echo none; exit; fi
ls -A -- "$1" > /dev/null || exit 1
if [ ! -f "$1/.git" ]; then echo none; exit; fi
own=$(sed -n 's/^gitdir: //p' -- "$1/.git") || exit 1
if [ -z "$own" ]; then echo none; exit; fi
case $own in /*) ;; *) own=$1/$own ;; esac
[ -d "${own%/*/*}" ] || exit 1
if [ -e "$own/$2" ]; then printf 'mark '; cat -- "$own/$2"; else echo none; fi"#;
            let said = asks(distribution, READS, &[root, FILE], &[]).await;
            match said.as_deref().map(str::trim) {
                Some("none") => Says::Nothing,
                Some(said) => said
                    .strip_prefix("mark ")
                    .map_or(Says::Unread, |mark| Says::Mark(mark.to_owned())),
                None => Says::Unread,
            }
        }
    }
}

/// Where git has the checkout that stands at `root`, wherever that is by now: what it keeps of it names that place.
pub(super) async fn place_of(place: &Place, root: &str) -> Option<String> {
    let file = match place {
        Place::Here => {
            let kept = kept(Path::new(root))?;
            let said = std::fs::read_to_string(kept.join("gitdir")).ok()?;
            kept.join(said.trim()).to_string_lossy().into_owned()
        }
        Place::Wsl(distribution) => {
            const NAMES: &str = r#"
own=$(sed -n 's/^gitdir: //p' -- "$1/.git") || exit 1
case $own in /*) ;; *) own=$1/$own ;; esac
said=$(cat -- "$own/gitdir") || exit 1
case $said in /*) ;; *) said=$own/$said ;; esac
printf '%s' "$said""#;
            asks(distribution, NAMES, &[root], &[]).await?
        }
    };
    names::within(&file)
}

/// Marks the worktree at `root`, and tells how, or that it could not.
pub(super) async fn write(place: &Place, root: &str) -> Option<String> {
    let mark = uuid::Uuid::new_v4().simple().to_string();
    let is_marked = match place {
        Place::Here => {
            kept(Path::new(root)).is_some_and(|own| std::fs::write(own.join(FILE), &mark).is_ok())
        }
        Place::Wsl(distribution) => {
            const WRITES: &str = r#"
own=$(sed -n 's/^gitdir: //p' -- "$1/.git") || exit 1
case $own in /*) ;; *) own=$1/$own ;; esac
[ -d "$own" ] && printf '%s' "$3" > "$own/$2""#;
            let args = [root, FILE, &mark];
            asks(distribution, WRITES, &args, &[]).await.is_some()
        }
    };
    is_marked.then_some(mark)
}
