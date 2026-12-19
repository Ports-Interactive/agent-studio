//! The two locations are resolved inside the worker after approval. No path
//! from a request, renderer, environment name or rollout parent is opened.
use super::{Approvals, Transfer, UNSAFE};
use crate::{
    history::{self, Entry},
    profile, profiles,
};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Component, Path, PathBuf},
};

type Result<T> = std::result::Result<T, String>;

fn name(component: &std::ffi::OsStr) -> bool {
    component.to_str().is_some_and(|part| {
        !part.is_empty()
            && !part.ends_with([' ', '.'])
            && !part
                .chars()
                .any(|c| c.is_control() || matches!(c, ':' | '\\' | '/'))
    })
}
fn relative(path: &Path) -> bool {
    path.components()
        .all(|part| matches!(part,Component::Normal(value) if name(value)))
}
fn missing(path: &Path) -> bool {
    path.symlink_metadata()
        .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
}

/// Only an exact distribution share from an approved local login can
/// extend a transfer outside a verified local volume. Never accept paths
/// beginning with a server or volume supplied by session metadata.
#[derive(Default)]
struct Volume(Option<PathBuf>);
impl Volume {
    fn folder(&self, path: &Path) -> bool {
        let Some(base) = &self.0 else {
            return history::directory(path);
        };
        path.strip_prefix(base).is_ok_and(relative)
            && path
                .ancestors()
                .take_while(|dir| dir.starts_with(base))
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .all(|dir| profile::plain(dir, true))
    }
    fn read(&self, path: &Path) -> Result<(Entry, File)> {
        if !path.parent().is_some_and(|dir| self.folder(dir)) || !path.file_name().is_some_and(name)
        {
            return Err(UNSAFE.into());
        }
        Entry::inspect_plain(path).map_err(|_| UNSAFE.into())
    }
}

struct Directory {
    volume: Volume,
    root: PathBuf,
    marker: Option<(PathBuf, String)>,
}
impl Directory {
    async fn resolve(profile: &profiles::Profile, provider: &str) -> Result<Self> {
        profiles::scope(profile.clone(), async {
            crate::authority::check()?;
            crate::terminal::check(provider)?;
            if let Some(distribution) = profile.distribution.as_deref() {
                if cfg!(test) || profile::cli_directory().is_some() || crate::installed::active() {
                    return Err(UNSAFE.into());
                }
                let terminal = profile.terminal.is_some();
                let (managed, config, share, _) =
                    crate::context::wsl_transfer_paths(distribution, profile, provider, terminal)
                        .await?;
                Self::linux(profile, provider, managed, config, share.ok_or(UNSAFE)?)
            } else {
                let base = &super::super::local()?.root;
                let root = if profile.terminal.is_some() {
                    super::super::target(profile, provider)?.join(format!(".{provider}"))
                } else {
                    let root = crate::context::native_profile_root(provider).await?;
                    if !root.starts_with(base) {
                        return Err(UNSAFE.into());
                    }
                    root
                };
                Ok(Self {
                    volume: Volume::default(),
                    root,
                    marker: None,
                })
            }
        })
        .await
    }
    fn linux(
        profile: &profiles::Profile,
        provider: &str,
        managed: PathBuf,
        config: PathBuf,
        base: PathBuf,
    ) -> Result<Self> {
        let distribution = profile.distribution.as_deref().ok_or(UNSAFE)?;
        let expected = PathBuf::from(format!(r"\\wsl.localhost\{distribution}"));
        if !cfg!(windows) || base != expected || !name(distribution.as_ref()) {
            return Err(UNSAFE.into());
        }
        let linux = |path: &Path| -> Result<PathBuf> {
            let relative_path = path.strip_prefix("/").map_err(|_| UNSAFE)?;
            if !relative(relative_path) || relative_path.as_os_str().is_empty() {
                return Err(UNSAFE.into());
            }
            Ok(base.join(relative_path))
        };
        let root = linux(&config)?;
        let managed = linux(&managed)?;
        let namespace = managed.parent().ok_or(UNSAFE)?;
        let home = namespace.ancestors().nth(3).ok_or(UNSAFE)?;
        if namespace != home.join(".local/share").join(&profile.namespace)
            || !root.starts_with(home)
            || root == home
            || profile.terminal.is_some() == root.starts_with(namespace)
        {
            return Err(UNSAFE.into());
        }
        let private = namespace.join("profiles").join(provider).join(&profile.id);
        if profile.terminal.is_none() {
            let expected = if profile.isolated && !profile.linked() {
                private.clone()
            } else {
                managed.join(format!(".{provider}"))
            };
            if expected != root || (profile.isolated && profile.distribution_owner.is_none()) {
                return Err(UNSAFE.into());
            }
        }
        // Both forms of the private account (linked to this computer or
        // detached) must still have the original Linux ownership record.
        let marker = profile
            .distribution_owner
            .as_ref()
            .filter(|_| profile.isolated)
            .map(|owner| (private.join(".studio-owner"), format!("{owner}\n")));
        Ok(Self {
            volume: Volume(Some(base)),
            root,
            marker,
        })
    }
    fn check(&self) -> Result<()> {
        if !self.volume.folder(&self.root) {
            return Err(UNSAFE.into());
        }
        if let Some((file, expected)) = &self.marker {
            let (entry, mut handle) = self.volume.read(file)?;
            let mut text = String::new();
            if entry.size != expected.len() as u64
                || handle.read_to_string(&mut text).is_err()
                || &text != expected
                || self.volume.read(file)?.0 != entry
            {
                return Err(UNSAFE.into());
            }
        }
        Ok(())
    }
    fn file(&self, path: &Path) -> Result<(Entry, File)> {
        if !path.strip_prefix(&self.root).is_ok_and(relative) {
            return Err(UNSAFE.into());
        }
        self.volume.read(path)
    }
    /// Match the native name exactly. Looking only in the original date
    /// directory can leave two rollouts for a single Codex thread.
    fn locate(&self, provider: &str, id: &str) -> Result<Option<PathBuf>> {
        if !uuid::Uuid::parse_str(id).is_ok_and(|v| v.to_string() == id) {
            return Err(UNSAFE.into());
        }
        let claude = provider == "claude";
        let folders: &[(&str, usize)] = if claude {
            &[("projects", 1)]
        } else {
            // The CLI addresses both trees by thread ID. An existing
            // archived record must not acquire a second, active alias.
            &[("sessions", 3), ("archived_sessions", 3)]
        };
        let suffix = if claude {
            format!("{id}.jsonl")
        } else {
            format!("-{id}.jsonl")
        };
        let mut found = None;
        let mut todo: Vec<_> = folders
            .iter()
            .map(|(folder, depth)| (self.root.join(folder), *depth))
            .filter(|(folder, _)| !missing(folder))
            .collect();
        while let Some((dir, depth)) = todo.pop() {
            if !self.volume.folder(&dir) {
                return Err(UNSAFE.into());
            }
            for entry in fs::read_dir(dir).map_err(|_| UNSAFE)? {
                let entry = entry.map_err(|_| UNSAFE)?;
                let kind = entry.file_type().map_err(|_| UNSAFE)?;
                let path = entry.path();
                if depth > 0 && kind.is_dir() && profile::plain(&path, true) {
                    if !name(&entry.file_name()) {
                        continue;
                    }
                    todo.push((path, depth - 1));
                    continue;
                }
                let filename = entry.file_name();
                let filename = filename.to_string_lossy();
                let matched = if claude {
                    filename == suffix
                } else {
                    filename.starts_with("rollout-") && filename.ends_with(&suffix)
                };
                if matched
                    && (!kind.is_file()
                        || !profile::plain(&path, false)
                        || !name(&entry.file_name())
                        || found.replace(path).is_some())
                {
                    return Err(
                        "Check duplicate or linked transcripts before transferring this session."
                            .into(),
                    );
                }
            }
        }
        Ok(found)
    }
    fn ensure(&self, path: &Path) -> Result<()> {
        self.check()?;
        let mut dir = self.root.clone();
        let folders = path.strip_prefix(&self.root).map_err(|_| UNSAFE)?;
        if !relative(folders) {
            return Err(UNSAFE.into());
        }
        for folder in folders.components() {
            dir.push(folder.as_os_str());
            if missing(&dir) {
                fs::create_dir(&dir).map_err(|_| UNSAFE)?;
            }
            if !self.volume.folder(&dir) {
                return Err(UNSAFE.into());
            }
        }
        Ok(())
    }
}

pub(crate) struct Locations {
    active: Approvals,
    provider: String,
    from: Directory,
    to: Directory,
}
impl Transfer {
    pub(crate) async fn resolve(self) -> Result<Locations> {
        self.active.check()?;
        self.resolve_import(None).await
    }

    pub(crate) async fn resolve_import(self, retained: Option<PathBuf>) -> Result<Locations> {
        self.active.check()?;
        let from = if let Some(root) = retained {
            // Only history::reopen can select this private directory. No
            // caller may use a retained record to redirect a named account.
            let imports = super::super::local()?.root.join("imports/device");
            if self.provider != "codex"
                || !self.source.id.is_empty()
                || self.source.terminal.is_some()
                || self.source.distribution.is_some()
                || root.parent() != Some(imports.as_path())
            {
                return Err(UNSAFE.into());
            }
            Directory {
                volume: Volume::default(),
                root,
                marker: None,
            }
        } else {
            Directory::resolve(&self.source, &self.provider).await?
        };
        self.active.check()?;
        let to = Directory::resolve(&self.destination, &self.provider).await?;
        self.active.check()?;
        Ok(Locations {
            active: self.active,
            provider: self.provider,
            from,
            to,
        })
    }
}

pub(crate) struct Import {
    id: String,
    destination: PathBuf,
    original: Entry,
}
pub(crate) enum Destination {
    Exists(Entry, File),
    New(Import),
}
impl Locations {
    pub(crate) fn provider(&self) -> &str {
        &self.provider
    }
    pub(crate) fn target(&self) -> &Path {
        &self.to.root
    }
    pub(crate) fn check(&self) -> Result<()> {
        self.active.check()?;
        self.from.check()?;
        self.to.check()?;
        if self.from.root.starts_with(&self.to.root) || self.to.root.starts_with(&self.from.root) {
            return Err(UNSAFE.into());
        }
        Ok(())
    }
    pub(crate) fn source(&self, id: &str) -> Result<Option<(Entry, File)>> {
        self.check()?;
        self.from
            .locate(&self.provider, id)?
            .map(|path| self.from.file(&path))
            .transpose()
    }
    pub(crate) fn confirm(&self, entry: &Entry, existing: bool) -> Result<()> {
        self.active.check()?;
        let directory = if existing { &self.to } else { &self.from };
        if directory.file(&entry.path)?.0 != *entry {
            return Err(UNSAFE.into());
        }
        Ok(())
    }
    pub(crate) fn destination(&self, entry: Entry, id: &str) -> Result<Destination> {
        self.check()?;
        let part = entry
            .path
            .strip_prefix(&self.from.root)
            .map_err(|_| UNSAFE)?;
        if !relative(part) {
            return Err(UNSAFE.into());
        }
        let destination = self.to.root.join(history::active_rollout(part)?);
        if let Some(other) = self.to.locate("codex", id)? {
            if other != destination {
                return Err("This thread already has a different rollout in the selected profile. Both copies were preserved.".into());
            }
            let (existing, file) = self.to.file(&other)?;
            return Ok(Destination::Exists(existing, file));
        }
        Ok(Destination::New(Import {
            id: id.to_owned(),
            destination,
            original: entry,
        }))
    }
    pub(crate) fn stage(&self, import: Import, copy: &tempfile::NamedTempFile) -> Result<()> {
        self.check()?;
        let parent = import.destination.parent().ok_or(UNSAFE)?;
        self.to.ensure(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|_| UNSAFE)?;
        io::copy(&mut copy.reopen().map_err(|_| UNSAFE)?, file.as_file_mut())
            .map_err(|_| UNSAFE)?;
        file.as_file().sync_all().map_err(|_| UNSAFE)?;
        self.confirm(&import.original, false)?;
        if self.to.locate("codex", &import.id)?.is_some() || !self.to.volume.folder(parent) {
            return Err(UNSAFE.into());
        }
        self.active.check()?;
        crate::durable::persist_noclobber(file, &import.destination).map_err(|_| UNSAFE)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_non_local_and_ambiguous_relative_paths() {
        for value in [
            "../sessions",
            "sessions/../outside",
            "/root",
            "sessions/owner:stream",
            "sessions/name.",
        ] {
            assert!(!relative(Path::new(value)), "{value}");
        }
        assert!(relative(Path::new(
            "sessions/2026/12/19/rollout-data.jsonl"
        )));
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("profiles");
        fs::create_dir(&root).unwrap();
        let directory = Directory {
            volume: Volume::default(),
            root: root.clone(),
            marker: None,
        };
        assert!(directory.ensure(&root.join("sessions/2026")).is_ok());
        let outside = temp.path().join("unrelated");
        assert!(directory.ensure(&outside).is_err());
        assert!(!outside.exists());
        let marker = root.join(".studio-owner");
        fs::write(&marker, "changed").unwrap();
        let expected = "original\n";
        let guarded = Directory {
            marker: Some((marker.clone(), expected.into())),
            ..directory
        };
        assert!(guarded.ensure(&root.join("sessions/2025")).is_err());
        assert!(!root.join("sessions/2025").exists());
        fs::write(marker, expected).unwrap();
        assert!(guarded.check().is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn linux_uses_only_the_selected_share_and_owner_without_opening_a_distribution() {
        use serde_json::json;
        let grant=serde_json::from_value(json!({
            "environment":"host","distribution":["linux","Demo"],
            "account":"owner","provider":"codex","permissions":{"accountChanges":false,"extensionChanges":false}
        })).unwrap();
        let terminal = profiles::Profile {
            terminal: Some(crate::terminal::Login(grant)),
            provider: "codex".into(),
            distribution: Some("Demo".into()),
            namespace: "studio".into(),
            id: "connection".into(),
            isolated: true,
            ..Default::default()
        };
        let private = profiles::Profile {
            terminal: None,
            distribution_owner: Some("connection:linux:owner".into()),
            ..terminal.clone()
        };
        let prefix = PathBuf::from(r"\\wsl.localhost\Demo");
        let managed = "/home/test/.local/share/studio/home";
        let resolve = |profile: &profiles::Profile, config: &str, share: &Path| {
            Directory::linux(
                profile,
                "codex",
                managed.into(),
                config.into(),
                share.into(),
            )
        };
        let chosen = resolve(&terminal, "/home/test/.codex", &prefix).unwrap();
        assert_eq!(chosen.root, prefix.join("home/test/.codex"));
        assert!(chosen.marker.is_none());
        let custom = resolve(&terminal, "/home/test/custom-codex", &prefix).unwrap();
        assert_eq!(custom.root, prefix.join("home/test/custom-codex"));
        let root = "/home/test/.local/share/studio/profiles/codex/connection";
        let directory = resolve(&private, root, &prefix).unwrap();
        assert_eq!(
            directory.marker,
            Some((
                directory.root.join(".studio-owner"),
                "connection:linux:owner\n".into()
            ))
        );
        assert!(resolve(&private, root, Path::new(r"\\wsl.localhost\Other")).is_err());
        for path in [
            root,
            "/home/test/.local/share/studio/home/.codex",
            "/other/path",
            "/home/test/../root",
            "/home/test/alternate:stream",
            "/home/test",
        ] {
            assert!(resolve(&terminal, path, &prefix).is_err(), "{path}");
        }
        for path in [
            "/home/test/.codex",
            "/home/test/.local/share/studio/profiles/codex/other",
            "/home/test/.local/share/studio/profiles/claude/connection",
        ] {
            assert!(resolve(&private, path, &prefix).is_err(), "{path}");
        }
    }
}
