//! A test transcript, including paths reported by the fixture CLI, must never
//! inspect another application or project. Check components before probing the
//! target. Account profiles normally contain only the synthetic history files.
use super::{
    cli_directory, plain,
    repository::{directories, safe},
    ROOT,
};
use std::path::Path;

const OUTSIDE: &str = "Choose a folder inside the test profile.";

struct Scope<'a>(&'a Path);
impl Scope<'_> {
    fn relative<'a>(&self, path: &'a Path) -> Option<&'a Path> {
        // A 1.x checkpoint stores the canonical folder. Windows prefixes these
        // paths with the extended device syntax, unlike the original request.
        let relative = path.strip_prefix(self.0).ok().or_else(|| {
            let canonical = self.0.canonicalize().ok()?;
            path.strip_prefix(canonical).ok()
        })?;
        (!relative.as_os_str().is_empty() && safe(relative)).then_some(relative)
    }
    fn project(&self, path: &Path) -> bool {
        let Some(relative) = self.relative(path) else {
            return false;
        };
        (relative == Path::new("chat-runtime")
            || ["projects", "standalone", "worktrees"].iter().any(|dir| {
                relative
                    .strip_prefix(dir)
                    .is_ok_and(|tail| !tail.as_os_str().is_empty())
            }))
            && directories(self.0, &self.0.join(relative)).is_ok()
    }
    fn file(&self, path: &Path) -> bool {
        self.relative(path).is_some_and(|relative| {
            let absolute = self.0.join(relative);
            absolute
                .parent()
                .is_some_and(|parent| directories(self.0, parent).is_ok())
                && plain(&absolute, false)
        })
    }
    fn history(&self, path: &Path) -> bool {
        let Some(relative) = self.relative(path) else {
            return false;
        };
        (relative.starts_with("home/.claude")
            || relative.starts_with("profiles/claude")
            || relative.starts_with("fixture-history/.claude")
            || relative.starts_with("imports/device"))
            && directories(self.0, &self.0.join(relative)).is_ok()
    }
}

fn permits(check: impl FnOnce(Scope<'_>) -> bool) -> bool {
    cli_directory().is_none() || ROOT.get().is_some_and(|root| check(Scope(root)))
}

pub(crate) fn folder(path: &Path) -> Result<(), String> {
    if permits(|s| s.project(path)) {
        Ok(())
    } else {
        Err(OUTSIDE.into())
    }
}
pub(crate) fn file(path: &Path) -> bool {
    permits(|s| s.file(path))
}
pub(crate) fn image(path: &Path) -> bool {
    permits(|s| path.parent().is_some_and(|dir| s.project(dir)) && s.file(path))
}
pub(crate) fn history(path: &Path) -> bool {
    permits(|s| s.history(path))
}
pub(crate) fn available(cwd: &str) -> bool {
    cli_directory().is_none() || folder(Path::new(cwd)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn qa_history_and_working_roots_stay_separate() {
        let area = tempfile::tempdir().unwrap();
        let root = area.path().join("profile");
        let scope = Scope(&root);
        let projects = root.join("projects/Apples");
        let source = root.join("profiles/claude/local/projects");
        fs::create_dir_all(&projects).unwrap();
        fs::create_dir_all(&source).unwrap();
        let outside = area.path().join("outside.txt");
        fs::write(&outside, "unchanged").unwrap();
        let record = source.join("thread.jsonl");
        fs::write(&record, "synthetic").unwrap();
        assert!(scope.history(&source));
        assert!(scope.file(&record));
        assert!(!scope.history(&projects));
        assert!(scope.project(&projects));
        assert!(scope.project(&projects.canonicalize().unwrap()));
        assert!(scope.project(&root.join("chat-runtime")));
        assert!(scope.project(&root.join("standalone/chat")));
        assert!(!scope.project(&root.join("projects")));
        assert!(!scope.project(&source));
        assert!(!scope.project(&root.join("projects/missing/../../profiles")));
        assert!(!scope.project(area.path()));
        assert!(!scope.file(&outside));
        assert!(!scope.file(&source.join("../../../../../outside.txt")));
        #[cfg(unix)]
        {
            let link = projects.join("link");
            std::os::unix::fs::symlink(area.path(), &link).unwrap();
            assert!(!scope.project(&link));
            assert!(!scope.file(&link.join("outside.txt")));
        }
    }
}
