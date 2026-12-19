//! Keep the privileged operation create-only and independent of existing
//! settings. Only the ordinary writer may inspect or preserve prior files.
use super::*;
use std::{
    ffi::OsString,
    fs::{self, File},
    io::ErrorKind,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
};
use windows_sys::Win32::Storage::FileSystem::{
    GetFinalPathNameByHandleW, MoveFileExW, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    FILE_SHARE_READ,
};

fn staging(data: &Path, id: Uuid) -> PathBuf {
    data.join("tmp").join(format!(".context-links-{id}"))
}

fn normal_path(path: &Path) -> String {
    let name = path.to_string_lossy().replace('/', "\\");
    name.strip_prefix(r"\\?\").unwrap_or(&name).to_lowercase()
}

/// Do not follow an existing junction, or leave an unlocked ancestor
/// available for a rename or reparse point change while making a link.
fn hold(path: &Path) -> Result<File> {
    let handle = File::options()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| UNSAFE)?;
    let meta = handle.metadata().map_err(|_| UNSAFE)?;
    if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(UNSAFE.into());
    }
    let mut name = vec![0; 32768];
    // SAFETY: we own the directory handle and the Windows-sized UTF-16 buffer.
    let len = unsafe {
        GetFinalPathNameByHandleW(
            handle.as_raw_handle(),
            name.as_mut_ptr(),
            name.len() as u32,
            0,
        )
    } as usize;
    if len == 0
        || len >= name.len()
        || normal_path(path) != normal_path(Path::new(&OsString::from_wide(&name[..len])))
    {
        return Err(UNSAFE.into());
    }
    Ok(handle)
}

fn absent(path: &Path) -> bool {
    path.symlink_metadata()
        .is_err_and(|error| error.kind() == ErrorKind::NotFound)
}

fn pinned(data: &Path, stage: &Path, source: &Path, synthetic: bool) -> Result<Vec<File>> {
    if !history::directory(data) {
        return Err(UNSAFE.into());
    }
    let mut pins = data
        .ancestors()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(hold)
        .collect::<Result<Vec<_>>>()?;
    for path in [
        data.join("tmp").as_path(),
        stage,
        data.join("home").as_path(),
        source,
    ] {
        pins.push(hold(path)?);
    }
    let (wanted, forbidden) = if synthetic {
        (".studio-qa", ".studio-native")
    } else {
        (".studio-native", ".studio-qa")
    };
    if !profile::plain(&data.join(".studio-gpui"), false)
        || !profile::plain(&data.join(wanted), false)
        || [forbidden, ".studio-installed-clis", ".studio-service"]
            .iter()
            .any(|f| !absent(&data.join(f)))
        || fs::read_dir(stage).map_err(|_| UNSAFE)?.next().is_some()
    {
        return Err(UNSAFE.into());
    }
    Ok(pins)
}

fn prepare(
    data: &Path,
    kind: &linking::Shared,
    id: Uuid,
    synthetic: bool,
    mut create: impl FnMut(&Path, &Path) -> std::io::Result<()>,
) -> Result<()> {
    let stage = staging(data, id);
    let source = source(data, kind);
    let _pins = pinned(data, &stage, &source, synthetic)?;
    for name in kind.files {
        let entry = stage.join(name);
        // Only create new links to fixed names, never follow, rename, replace
        // or open the target app's settings or instructions while elevated.
        if !absent(&entry) {
            return Err(UNSAFE.into());
        }
        create(&source.join(name), &entry).map_err(|_| REFUSED)?;
    }
    Ok(())
}

pub(super) fn create_links(data: &Path, kind: &linking::Shared, id: Uuid) -> Result<()> {
    prepare(data, kind, id, false, |target, entry| {
        std::os::windows::fs::symlink_file(target, entry)
    })
}

pub(super) struct Prepared {
    kind: &'static linking::Shared,
    pub(super) id: Uuid,
    directory: PathBuf,
}

fn points_to(link: &Path, target: &Path) -> bool {
    link.symlink_metadata()
        .is_ok_and(|m| m.file_type().is_symlink())
        && fs::read_link(link).is_ok_and(|dest| normal_path(&dest) == normal_path(target))
}

/// Win32's move without MOVEFILE_REPLACE_EXISTING protects an intervening
/// user edit. Normalize the extended path too, as for transcript staging.
fn move_new(from: &Path, to: &Path) -> std::io::Result<()> {
    fn wide(path: &Path) -> Vec<u16> {
        let mut name = OsString::from(r"\\?\");
        if path
            .as_os_str()
            .encode_wide()
            .take(4)
            .eq(r"\\?\".encode_utf16())
        {
            name.clear();
        }
        name.push(path);
        name.encode_wide().chain(Some(0)).collect()
    }
    let (from, to) = (wide(from), wide(to));
    // SAFETY: both paths are local and the NUL-terminated buffers outlive the call.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn file_or_absent(path: &Path) -> bool {
    absent(path) || history::open(path).is_ok()
}

impl Prepared {
    pub(super) fn new(data: &Path, kind: &'static linking::Shared) -> Result<Self> {
        if !history::directory(&data.join("tmp")) {
            return Err(UNSAFE.into());
        }
        let id = Uuid::new_v4();
        let directory = staging(data, id);
        fs::create_dir(&directory).map_err(|_| UNSAFE)?;
        Ok(Self {
            kind,
            id,
            directory,
        })
    }

    pub(super) fn dry_run(&self, data: &Path) -> Result<()> {
        prepare(data, self.kind, self.id, true, |_, _| Ok(()))
    }

    pub(super) fn install(&self, target: &Target) -> Result<()> {
        self.install_verified(target, points_to)
    }

    fn install_verified(
        &self,
        target: &Target,
        verified: impl Fn(&Path, &Path) -> bool,
    ) -> Result<()> {
        let backup = target.profile.join(linking::SET_ASIDE);
        if self.kind != target.kind
            || !history::directory(&self.directory)
            || !history::directory(&target.profile)
            || !history::directory(&target.source)
            || !(absent(&backup) || history::directory(&backup))
        {
            return Err(UNSAFE.into());
        }
        for name in self.kind.files {
            let entry = target.profile.join(name);
            let source = target.source.join(name);
            if !verified(&self.directory.join(name), &source)
                || !file_or_absent(&source)
                || !(points_to(&entry, &source) || file_or_absent(&entry))
            {
                return Err(UNSAFE.into());
            }
        }
        for name in self.kind.files {
            let entry = target.profile.join(name);
            let source = target.source.join(name);
            let staged = self.directory.join(name);
            if points_to(&entry, &source) {
                continue;
            }
            if !verified(&staged, &source) || !file_or_absent(&source) || !file_or_absent(&entry) {
                return Err(UNSAFE.into());
            }
            if !absent(&entry) {
                linking::adopt(&entry, &source, &backup.join(name))
                    .map_err(|_| format!("Cannot preserve {name} before sharing."))?;
            }
            move_new(&staged, &entry)
                .map_err(|_| format!("Could not share {name}. Check this account and retry."))?;
            if !verified(&entry, &source) {
                return Err(UNSAFE.into());
            }
        }
        Ok(())
    }
}

impl Drop for Prepared {
    fn drop(&mut self) {
        if history::directory(&self.directory) {
            for name in self.kind.files {
                let path = self.directory.join(name);
                if path
                    .symlink_metadata()
                    .is_ok_and(|m| m.file_type().is_symlink())
                {
                    let _ = fs::remove_file(path);
                }
            }
            let _ = fs::remove_dir(&self.directory);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(data: &Path, kind: &'static linking::Shared) -> Target {
        let request = Intent {
            provider: kind.provider.to_owned(),
            connection: Uuid::new_v4().to_string(),
            account: Uuid::new_v4().to_string(),
        };
        let target = Target::new(data, &request).unwrap();
        for dir in [
            data.join("tmp"),
            target.profile.clone(),
            target.source.clone(),
        ] {
            fs::create_dir_all(dir).unwrap();
        }
        for name in [".studio-gpui", ".studio-qa"] {
            File::create_new(data.join(name)).unwrap();
        }
        target
    }

    /// This intentionally uses text stand-ins, never Windows permission.
    /// The real publish validator must reject each stand-in unchanged.
    fn fake(link: &Path, source: &Path) -> bool {
        fs::read_to_string(link).is_ok_and(|s| s == source.to_string_lossy())
    }

    #[test]
    fn preserve_both_settings_and_decline_unverified_or_racing_files() {
        for kind in [&linking::CLAUDE, &linking::CODEX] {
            let temp = tempfile::tempdir().unwrap();
            let data = temp.path();
            let target = paths(data, kind);
            let expected = kind.files;
            let stage = Prepared::new(data, kind).unwrap();
            let original = target.profile.join(expected[0]);
            let existing = target.source.join(expected[0]);
            fs::write(&original, "private").unwrap();
            fs::write(&existing, "shared").unwrap();
            fs::write(target.profile.join(expected[1]), "first").unwrap();
            let mut names = vec![];
            prepare(data, kind, stage.id, true, |target, entry| {
                names.push(target.file_name().unwrap().to_str().unwrap().to_owned());
                fs::write(entry, target.to_string_lossy().as_bytes())
            })
            .unwrap();
            assert_eq!(names, expected);
            assert!(stage.install(&target).is_err());
            assert_eq!(fs::read_to_string(&original).unwrap(), "private");
            assert_eq!(fs::read_to_string(&existing).unwrap(), "shared");
            assert!(stage.dry_run(data).is_err());
            let destination = stage.directory.join(expected[0]);
            assert!(move_new(&destination, &original).is_err());
            assert_eq!(fs::read_to_string(&original).unwrap(), "private");
            stage.install_verified(&target, fake).unwrap();
            assert_eq!(fs::read_to_string(&existing).unwrap(), "shared");
            assert_eq!(
                fs::read_to_string(target.profile.join(linking::SET_ASIDE).join(expected[0]))
                    .unwrap(),
                "private"
            );
            assert_eq!(
                fs::read_to_string(target.source.join(expected[1])).unwrap(),
                "first"
            );
            assert!(fake(&original, &existing));
            assert!(fake(
                &target.profile.join(expected[1]),
                &target.source.join(expected[1])
            ));
        }
    }

    #[test]
    fn a_swapped_staging_junction_cannot_redirect_even_a_synthetic_request() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let kind = &linking::CODEX;
        let target = paths(data, kind);
        linking::link_folders_of(kind, &target.profile, &target.source).unwrap();
        let staged = Prepared::new(data, kind).unwrap();
        let alias = target.profile.join("skills");
        fs::remove_dir(&staged.directory).unwrap();
        fs::rename(alias, &staged.directory).unwrap();
        let point = staged.directory.clone();
        assert!(prepare(data, kind, staged.id, true, |_, _| panic!(
            "redirected write"
        ))
        .is_err());
        drop(staged);
        assert!(point.symlink_metadata().unwrap().file_type().is_symlink());
        fs::remove_dir(point).unwrap();
        assert!(target.source.join("skills").is_dir());
        assert!(fs::read_dir(target.source.join("skills"))
            .unwrap()
            .next()
            .is_none());
    }

    #[test]
    fn reject_hardlink_alias_and_ambiguous_profiles() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path();
        let kind = &linking::CODEX;
        let target = paths(data, kind);
        let stage = Prepared::new(data, kind).unwrap();
        for marker in [
            ".studio-native",
            ".studio-service",
            ".studio-installed-clis",
        ] {
            File::create_new(data.join(marker)).unwrap();
            assert!(stage.dry_run(data).is_err());
            fs::remove_file(data.join(marker)).unwrap();
        }
        let other = data.join("unrelated");
        fs::write(&other, "untouched").unwrap();
        fs::hard_link(&other, target.source.join(kind.files[0])).unwrap();
        assert!(prepare(data, kind, stage.id, false, |_, _| panic!("wrong mode")).is_err());
        assert!(stage.install_verified(&target, |_, _| true).is_err());
        assert_eq!(fs::read_to_string(other).unwrap(), "untouched");
    }
}
