use super::*;
use sessions::Transcript;

#[derive(Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
struct Recovery {
    owner: Owner,
    projects: bool,
    sessions: Vec<Transcript>,
}

pub(super) struct Plan {
    next: Option<Recovery>,
    new_journal: bool,
}

fn same(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        fn normal(path: &Path) -> String {
            let text = path.to_string_lossy().replace('/', "\\");
            text.strip_prefix(r"\\?\").unwrap_or(&text).to_lowercase()
        }
        normal(a) == normal(b)
    } else {
        a == b
    }
}

/// Only the exact links created for this connection qualify. A junction
/// or symbolic link to any other location remains intact and blocks a move.
fn managed_link(link: &Path, target: &Path, marked: bool) -> Result<bool> {
    match link.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(_) => Err(UNSAFE.into()),
        Ok(meta) if meta.file_type().is_symlink() => {
            let expected = fs::read_link(link).is_ok_and(|dest| same(&dest, target));
            if expected && !marked {
                return Err(OWNERSHIP.into());
            }
            if marked && !expected {
                return Err(UNSAFE.into());
            }
            Ok(expected)
        }
        Ok(meta) if profile::plain(link, meta.is_dir()) => Ok(false),
        Ok(_) => Err(UNSAFE.into()),
    }
}

impl Plan {
    pub(super) fn inspect(scope: &Scope<'_>) -> Result<Self> {
        scope.verify()?;
        let marked = scope.owner.marked(&scope.root)?;
        let journal = scope.root.join(JOURNAL);
        let saved: Option<Recovery> = if absent(&journal) {
            None
        } else {
            if !marked {
                return Err(OWNERSHIP.into());
            }
            let bytes = history::read_index(&journal).map_err(|_| UNSAFE)?;
            Some(serde_json::from_slice(&bytes).map_err(|_| RECOVER)?)
        };
        let mut projects = false;
        let mut linked = false;
        for name in scope.kind.dirs.iter().chain(scope.kind.files) {
            if managed_link(&scope.root.join(name), &scope.shared.join(name), marked)? {
                projects |= *name == "projects";
                linked = true;
            }
        }
        if !linked && saved.is_none() {
            return Ok(Self {
                next: None,
                new_journal: false,
            });
        }
        let project_copy = projects || saved.as_ref().is_some_and(|entry| entry.projects);
        let sessions = if project_copy {
            if scope.kind.provider != "claude" {
                return Err(RECOVER.into());
            }
            let files = sessions::plan(scope.data, scope.profile, &scope.shared.join("projects"))?;
            let here = scope.root.join("projects");
            if !projects && !absent(&here) {
                if !history::directory(&here) {
                    return Err(UNSAFE.into());
                }
                for item in &files {
                    item.check_destination(&here)?;
                }
            }
            files
        } else {
            vec![]
        };
        // Derive the entire plan afresh. Never trust the journal's paths,
        // selectors or fingerprints to name a source or a destination.
        let next = Recovery {
            owner: scope.owner.clone(),
            projects: project_copy,
            sessions,
        };
        if saved.as_ref().is_some_and(|entry| entry != &next) {
            return Err(RECOVER.into());
        }
        Ok(Self {
            next: Some(next),
            new_journal: saved.is_none(),
        })
    }

    fn begin(&self, scope: &Scope<'_>) -> Result<()> {
        if self.new_journal {
            write_new(
                &scope.root.join(JOURNAL),
                self.next.as_ref().ok_or(RECOVER)?,
            )?;
        }
        Ok(())
    }

    fn disconnect(scope: &Scope<'_>, name: &str, folder: bool) -> Result<()> {
        let entry = scope.root.join(name);
        if managed_link(&entry, &scope.shared.join(name), true)? {
            let result = if folder && cfg!(windows) {
                fs::remove_dir(entry)
            } else {
                fs::remove_file(entry)
            };
            result.map_err(|_| WRITE)?;
        }
        Ok(())
    }

    pub(super) fn commit(self, scope: &Scope<'_>) -> Result<()> {
        let Some(plan) = &self.next else {
            return Ok(());
        };
        scope.verify()?;
        if !scope.owner.marked(&scope.root)? {
            return Err(OWNERSHIP.into());
        }
        self.begin(scope)?;
        if plan.projects {
            let directory = scope.root.join("projects");
            Self::disconnect(scope, "projects", true)?;
            ensure_folder(&directory)?;
            let source = scope.shared.join("projects");
            for item in &plan.sessions {
                item.copy(&source, &directory)?;
            }
        }
        for name in scope.kind.dirs {
            if *name != "projects" {
                Self::disconnect(scope, name, true)?;
            }
        }
        for name in scope.kind.files {
            Self::disconnect(scope, name, false)?;
        }
        fs::remove_file(scope.root.join(JOURNAL)).map_err(|_| WRITE)?;
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn interrupt(self, scope: &Scope<'_>) -> Result<()> {
        self.begin(scope)?;
        Self::disconnect(scope, "projects", true)
    }
}

/// Check both sides of the inherited merge before any name moves. Walk only
/// the private entries about to be moved and matching names at the target.
/// In particular a pre-existing junction in a destination subdirectory must
/// never turn a profile merge into writes outside either profile.
fn plain_entry(path: &Path) -> Result<()> {
    if absent(path) {
        return Ok(());
    }
    if history::directory(path) || history::open(path).is_ok() {
        return Ok(());
    }
    Err(UNSAFE.into())
}

fn adoption(root: &Path, source: &Path, name: &str, directory: bool) -> Result<()> {
    let aside = root.join(linking::SET_ASIDE);
    let from = root.join(name);
    let to = source.join(name);
    if !absent(&to) {
        if directory {
            if !history::directory(&to) {
                return Err(UNSAFE.into());
            }
        } else if history::open(&to).is_err() {
            return Err(UNSAFE.into());
        }
    }
    if absent(&from) {
        return Ok(());
    }
    if !absent(&aside) && !history::directory(&aside) {
        return Err(UNSAFE.into());
    }
    let mut pending = vec![(from, to, aside.join(name))];
    while let Some((from, to, aside)) = pending.pop() {
        plain_entry(&from)?;
        plain_entry(&to)?;
        plain_entry(&aside)?;
        if history::directory(&from) {
            for entry in fs::read_dir(from).map_err(|_| UNSAFE)? {
                let child = entry.map_err(|_| UNSAFE)?;
                let name = child.file_name();
                pending.push((child.path(), to.join(&name), aside.join(&name)));
            }
        }
    }
    Ok(())
}

pub(super) fn can_attach(scope: &Scope<'_>) -> Result<()> {
    scope.verify()?;
    let marked = scope.owner.marked(&scope.root)?;
    if !absent(&scope.root.join(JOURNAL)) {
        return Err(RECOVER.into());
    }
    for (names, directory) in [(scope.kind.dirs, true), (scope.kind.files, false)] {
        for name in names {
            let private = scope.root.join(name);
            let shared = scope.shared.join(name);
            if managed_link(&private, &shared, marked)? {
                if !absent(&shared) {
                    if directory {
                        if !history::directory(&shared) {
                            return Err(UNSAFE.into());
                        }
                    } else if history::open(&shared).is_err() {
                        return Err(UNSAFE.into());
                    }
                }
                continue;
            }
            adoption(&scope.root, &scope.shared, name, directory)?;
            if *name == "projects" && !absent(&private) {
                let sessions = sessions::plan(scope.data, scope.profile, &private)?;
                sessions::check_shared(&sessions, &shared)?;
            }
        }
    }
    Ok(())
}
