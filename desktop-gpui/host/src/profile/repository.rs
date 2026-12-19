//! A synthetic profile often lives beneath the checkout running its tests.
//! Stop Git at that boundary, even for a fixture without a repository. Both
//! chat and comparison worktrees can be linked to a project inside the profile.
use super::{cli_directory, plain, ROOT};
use std::{
    fs,
    path::{Component, Path, PathBuf},
    process::Command,
};

const OUTSIDE: &str = "Choose a project inside the test profile.";
const TREES: &str = "agent-studio-worktrees";
type Checked = Result<(), String>;

pub(super) fn configure(command: &mut Command, root: &Path) {
    command
        .env("GIT_CEILING_DIRECTORIES", root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", root.join("home/.fixture-gitconfig"))
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_CONFIG_COUNT", "6")
        .env("GIT_CONFIG_KEY_0", "core.hooksPath")
        .env("GIT_CONFIG_VALUE_0", root.join("home/.fixture-no-hooks"))
        .env("GIT_CONFIG_KEY_1", "core.fsmonitor")
        .env("GIT_CONFIG_VALUE_1", "false")
        .env("GIT_CONFIG_KEY_2", "credential.helper")
        .env("GIT_CONFIG_VALUE_2", "")
        .env("GIT_CONFIG_KEY_3", "core.longpaths")
        .env("GIT_CONFIG_VALUE_3", "true")
        .env("GIT_CONFIG_KEY_4", "commit.gpgsign")
        .env("GIT_CONFIG_VALUE_4", "false")
        .env("GIT_CONFIG_KEY_5", "gc.auto")
        .env("GIT_CONFIG_VALUE_5", "0");
}

fn under(root: &Path, path: &Path) -> bool {
    path != root && path.starts_with(root)
}

pub(super) fn safe(relative: &Path) -> bool {
    relative.components().all(|component| {
        let Component::Normal(part) = component else {
            return false;
        };
        let name = part.to_string_lossy();
        !cfg!(windows) || (!name.contains(':') && !name.ends_with(['.', ' ']))
    })
}

fn exists(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(OUTSIDE.into()),
    }
}

/// Validate components before opening a target or allowing Git to create it.
/// A canonicalize-only check misses a redirection in a missing tree's parent.
pub(super) fn directories(root: &Path, path: &Path) -> Checked {
    let relative = path.strip_prefix(root).map_err(|_| OUTSIDE)?;
    if !safe(relative) {
        return Err(OUTSIDE.into());
    }
    let mut part = root.to_path_buf();
    for name in relative {
        part.push(name);
        if !exists(&part)? {
            break;
        }
        if !plain(&part, true) {
            return Err(OUTSIDE.into());
        }
    }
    Ok(())
}

fn contents(file: &Path) -> Result<String, String> {
    if !plain(file, false) {
        return Err(OUTSIDE.into());
    }
    fs::read_to_string(file).map_err(|_| OUTSIDE.into())
}

struct Projects<'a>(&'a Path);

impl Projects<'_> {
    fn projects(&self) -> PathBuf {
        self.0.join("projects")
    }

    fn worktree(&self, path: &Path) -> bool {
        under(&self.0.join("worktrees"), path)
            || path.strip_prefix(self.projects()).is_ok_and(|relative| {
                relative.ancestors().skip(1).any(|parent| {
                    parent
                        .file_name()
                        .is_some_and(|s| s.eq_ignore_ascii_case(TREES))
                })
            })
    }

    // Accept a Git-created .git file only with a reciprocal registration inside
    // the project. The common repository cannot itself redirect to another one.
    fn linked(&self, file: &Path) -> Checked {
        let spec = contents(file)?;
        let admin = Path::new(spec.trim_end().strip_prefix("gitdir: ").ok_or(OUTSIDE)?);
        let worktrees = admin.parent().ok_or(OUTSIDE)?;
        let common = worktrees.parent().ok_or(OUTSIDE)?;
        if !worktrees.ends_with("worktrees")
            || !common.ends_with(".git")
            || !under(&self.projects(), common)
        {
            return Err(OUTSIDE.into());
        }
        directories(self.0, admin)?;
        if Path::new(contents(&admin.join("commondir"))?.trim_end()) != Path::new("../..")
            || Path::new(contents(&admin.join("gitdir"))?.trim_end()) != file
        {
            return Err(OUTSIDE.into());
        }
        self.repository(common)
    }

    fn repository(&self, git: &Path) -> Checked {
        if !under(&self.projects(), git) || !plain(git, true) {
            return Err(OUTSIDE.into());
        }
        for child in ["refs", "objects/info", "worktrees"] {
            directories(self.0, &git.join(child))?;
        }
        for redirect in [
            "commondir",
            "objects/info/alternates",
            "objects/info/http-alternates",
        ] {
            if exists(&git.join(redirect))? {
                return Err(OUTSIDE.into());
            }
        }
        let config = git.join("config");
        if exists(&config)? {
            for line in contents(&config)?.lines() {
                let line = line.trim_start().to_ascii_lowercase();
                if line.starts_with("[include")
                    || line
                        .split_once('=')
                        .is_some_and(|(k, _)| k.trim() == "worktree")
                {
                    return Err(OUTSIDE.into());
                }
            }
        }
        Ok(())
    }

    fn check(&self, path: &Path) -> Checked {
        if !under(&self.projects(), path) && !self.worktree(path) {
            return Err(OUTSIDE.into());
        }
        directories(self.0, path)?;
        // Git looks upwards first. Do not pass it an unchecked .git file in a
        // nested folder or let a non-repository inherit the enclosing checkout.
        for folder in path.ancestors().take_while(|dir| *dir != self.0) {
            let git = folder.join(".git");
            if exists(&git)? {
                return if plain(&git, true) {
                    self.repository(&git)
                } else {
                    self.linked(&git)
                };
            }
        }
        Ok(())
    }

    fn base(&self, path: &Path) -> Checked {
        if !under(&self.projects(), path) {
            return Err(OUTSIDE.into());
        }
        self.check(path)?;
        if !path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(TREES))
        {
            directories(self.0, &path.join(TREES))?;
        }
        Ok(())
    }
}

fn fixtures(check: impl FnOnce(Projects<'_>) -> Checked) -> Checked {
    if cli_directory().is_none() {
        return Ok(());
    }
    check(Projects(ROOT.get().ok_or(OUTSIDE)?))
}

pub(crate) fn project(path: &str) -> Checked {
    fixtures(|scope| {
        let path = Path::new(path);
        scope.check(path)?;
        if under(&scope.projects(), path) {
            return Ok(());
        }
        // A chat can start from a folder within an existing linked checkout.
        // Only accept a tree registered back to a project, never an arbitrary
        // path in the record directory.
        if scope.worktree(path)
            && path
                .ancestors()
                .take_while(|dir| *dir != scope.0)
                .any(|dir| plain(&dir.join(".git"), false))
        {
            return Ok(());
        }
        Err(OUTSIDE.into())
    })
}

pub(crate) fn base(folder: &str) -> Checked {
    fixtures(|scope| scope.base(Path::new(folder)))
}

pub(crate) fn git(dir: &str) -> Checked {
    fixtures(|scope| scope.check(Path::new(dir)))
}

pub(crate) fn record<'a>(
    remote: bool,
    prefix: &str,
    sources: [&str; 2],
    roots: impl IntoIterator<Item = &'a String>,
) -> Checked {
    fixtures(|scope| {
        if remote || !safe(Path::new(prefix)) {
            return Err(OUTSIDE.into());
        }
        for source in sources {
            scope.check(Path::new(source))?;
        }
        for tree in roots {
            let tree = Path::new(tree);
            if !scope.worktree(tree) {
                return Err(OUTSIDE.into());
            }
            scope.check(tree)?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_tail_does_not_mask_an_escape_or_an_external_git_link() {
        let area = tempfile::tempdir().unwrap();
        let scope = Projects(area.path());
        let project = scope.projects().join("branch test");
        fs::create_dir_all(&project).unwrap();
        scope.check(&project).unwrap();
        scope.base(&project).unwrap();
        assert!(scope.check(&project.join("../../outside")).is_err());
        assert!(scope.check(&area.path().join("projects2/name")).is_err());
        assert!(scope.base(&area.path().join("worktrees/root")).is_err());
        assert!(scope.worktree(&area.path().join("worktrees/a/preview")));
        assert!(scope.worktree(&project.join("agent-studio-worktrees/a")));
        assert!(!scope.worktree(&project));
        let git = project.join(".git");
        fs::write(&git, "gitdir: ../foreign/metadata").unwrap();
        assert!(scope.check(&project).is_err());
        fs::remove_file(&git).unwrap();
        fs::create_dir_all(git.join("objects/info")).unwrap();
        scope.check(&project).unwrap();
        fs::write(git.join("objects/info/alternates"), "outside").unwrap();
        assert!(scope.check(&project).is_err());
    }
}
