//! Whether the worktrees a comparison or a chat asks for fit where they go. A worktree is a whole
//! checkout of its commit, the files Git LFS stores included, so a repository of 33 GB takes 33 GB
//! a worktree. It is measured from git before anything is written: a start that cannot fit says so
//! in seconds, rather than after copying until the disk is full (reported 2026-12-07, when three
//! runs of a 33 GB Unreal project filled C: and git named each file it could not write).
use super::{git, Place};
use std::collections::HashMap;

/// What a file takes on disk: whole blocks of this size, as NTFS and ext4 keep them.
const BLOCK: u64 = 4096;
/// The largest blob that can be a Git LFS pointer: git-lfs writes about 130 bytes and reads no
/// pointer larger than this.
const POINTER: u64 = 1024;
const LFS: &[u8] = b"version https://git-lfs.github.com/spec/";
/// A partial clone fetches each object it lacks as it is read, one at a time: measuring one fails
/// instead, and decides nothing.
const LOCAL: [(&str, &str); 1] = [("GIT_NO_LAZY_FETCH", "1")];

/// The disk of a test, at the folder it is given, while that is held.
#[cfg(test)]
pub(super) struct Disk(String);

#[cfg(test)]
static DISKS: std::sync::Mutex<Vec<(String, u64)>> = std::sync::Mutex::new(Vec::new());

#[cfg(test)]
impl Disk {
    pub(super) fn with(free: u64, folder: &str) -> Self {
        DISKS.lock().unwrap().push((folder.into(), free));
        Self(folder.into())
    }
    fn free(folder: &str) -> Option<u64> {
        let disks = DISKS.lock().unwrap();
        let own = disks.iter().find(|(own, _)| folder.starts_with(own));
        own.map(|(_, free)| *free)
    }
}

#[cfg(test)]
impl Drop for Disk {
    fn drop(&mut self) {
        DISKS.lock().unwrap().retain(|(own, _)| *own != self.0);
    }
}

/// What `size` bytes take on disk.
fn on_disk(size: u64) -> u64 {
    size.div_ceil(BLOCK) * BLOCK
}

/// The size of the object a Git LFS pointer names, when `content` is one.
fn pointed(content: &[u8]) -> Option<u64> {
    if !content.starts_with(LFS) {
        return None;
    }
    std::str::from_utf8(content)
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("size "))
        .and_then(|size| size.trim().parse().ok())
}

/// The bytes a checkout of `commit` writes, each file counted at what it takes on disk and each
/// one Git LFS stores at its own size rather than its pointer's.
pub(super) async fn checkout(place: &Place, dir: &str, commit: &str) -> Result<u64, String> {
    let listing = git(
        place,
        dir,
        &["ls-tree", "-r", "-z", "-l", "--full-tree", commit],
        &LOCAL,
        None,
    )
    .await?;
    let mut total = 0u64;
    // Blobs small enough to be pointers, read once each, and the files that hold them.
    let mut small: HashMap<String, (u64, u64)> = HashMap::new();
    for entry in listing.split(|b| *b == 0).filter(|e| !e.is_empty()) {
        let Some(tab) = entry.iter().position(|b| *b == b'\t') else {
            continue;
        };
        let head = String::from_utf8_lossy(&entry[..tab]);
        let fields: Vec<&str> = head.split_whitespace().collect();
        // A submodule's entry is a commit, which a worktree leaves empty.
        let [_, "blob", object, size] = fields[..] else {
            continue;
        };
        let Ok(size) = size.parse::<u64>() else {
            continue;
        };
        if size <= POINTER {
            small.entry(object.to_string()).or_insert((size, 0)).1 += 1;
        } else {
            total += on_disk(size);
        }
    }
    if small.is_empty() {
        return Ok(total);
    }
    let mut objects: Vec<&String> = small.keys().collect();
    objects.sort();
    let input = objects
        .iter()
        .map(|object| format!("{object}\n"))
        .collect::<String>()
        .into_bytes();
    let output = git(place, dir, &["cat-file", "--batch"], &LOCAL, Some(input)).await?;
    let mut sizes: HashMap<&str, u64> = HashMap::new();
    let mut rest = &output[..];
    while let Some(end) = rest.iter().position(|b| *b == b'\n') {
        let header = String::from_utf8_lossy(&rest[..end]).into_owned();
        rest = &rest[end + 1..];
        let fields: Vec<&str> = header.split(' ').collect();
        // `<object> missing`, or `<object> <type> <size>` before that many bytes and a newline.
        let [object, _, size] = fields[..] else {
            continue;
        };
        let Ok(length) = size.parse::<usize>() else {
            break;
        };
        let Some(content) = rest.get(..length) else {
            break;
        };
        if let Some((key, _)) = small.get_key_value(object) {
            let blob = length as u64;
            sizes.insert(key.as_str(), pointed(content).unwrap_or(blob));
        }
        rest = rest.get(length + 1..).unwrap_or_default();
    }
    for (object, (size, files)) in &small {
        let size = sizes.get(object.as_str()).copied().unwrap_or(*size);
        total += on_disk(size) * files;
    }
    Ok(total)
}

/// The bytes free where `folder` is, or would be made: on this computer's own disk, and inside a
/// WSL distribution the less of its own room and its virtual disk's on Windows, which grows into
/// the space Windows has left.
pub(super) async fn free(place: &Place, folder: &str) -> Option<u64> {
    #[cfg(test)]
    if let Some(free) = Disk::free(folder) {
        return Some(free);
    }
    match place {
        Place::Here => {
            let folder = std::path::PathBuf::from(folder);
            crate::panics::spawn_blocking_tokio(move || {
                let existing = folder.ancestors().find(|path| path.is_dir())?;
                available(existing)
            })
            .await
            .ok()
            .flatten()
        }
        Place::Wsl(distribution) => {
            let inside = wsl_free(place, folder).await;
            let host = wsl_host_free(distribution.clone()).await;
            match (inside, host) {
                (Some(inside), Some(host)) => Some(inside.min(host)),
                (one, other) => one.or(other),
            }
        }
    }
}

#[cfg(windows)]
fn available(path: &std::path::Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut free = 0u64;
    // SAFETY: `wide` is a NUL-terminated path that outlives the call, and the counts it does not
    // ask for are null.
    let done = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (done != 0).then_some(free)
}

#[cfg(unix)]
// The block counts are 32 bits on some systems.
#[allow(clippy::unnecessary_cast)]
fn available(path: &std::path::Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: `path` is NUL-terminated and `stat` a plain struct statvfs fills in.
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut stat) } != 0 {
        return None;
    }
    Some((stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64))
}

/// The room inside a distribution, from the folder or the nearest one above it that exists.
async fn wsl_free(place: &Place, folder: &str) -> Option<u64> {
    let mut command = super::command(place, "sh", &[]);
    // The folder is the script's argument, never part of it.
    command
        .args([
            "-c",
            r#"p="$1"; while [ ! -e "$p" ]; do p=$(dirname "$p"); done; df -Pk "$p""#,
            "sh",
            folder,
        ])
        .stdin(std::process::Stdio::null());
    let output = command.output().await.ok()?;
    if !output.status.success() {
        return None;
    }
    df_available(&String::from_utf8_lossy(&output.stdout))
}

/// The available kilobytes `df -Pk` reports for its one filesystem, as bytes.
fn df_available(text: &str) -> Option<u64> {
    let line = text.lines().filter(|line| !line.trim().is_empty()).nth(1)?;
    let kilobytes: u64 = line.split_whitespace().nth(3)?.parse().ok()?;
    Some(kilobytes.saturating_mul(1024))
}

/// The room on the Windows disk that holds a distribution's virtual disk, from the folder Windows
/// registered it in.
#[cfg(windows)]
async fn wsl_host_free(distribution: String) -> Option<u64> {
    crate::panics::spawn_blocking_tokio(move || {
        let lxss = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Lxss")
            .ok()?;
        let folder = lxss.enum_keys().flatten().find_map(|key| {
            let key = lxss.open_subkey(&key).ok()?;
            let name: String = key.get_value("DistributionName").ok()?;
            crate::wsl::same_distribution(&name, &distribution)
                .then(|| key.get_value::<String, _>("BasePath").ok())
                .flatten()
        })?;
        let folder = folder.strip_prefix(r"\\?\").unwrap_or(&folder).to_string();
        available(std::path::Path::new(&folder))
    })
    .await
    .ok()
    .flatten()
}

#[cfg(not(windows))]
async fn wsl_host_free(_distribution: String) -> Option<u64> {
    None
}

/// A size as Explorer and the reservations' reports write it.
fn size(bytes: u64) -> String {
    let gigabytes = bytes as f64 / 1_073_741_824.0;
    if gigabytes >= 1.0 {
        format!("{gigabytes:.1} GB")
    } else {
        format!("{:.0} MB", (bytes as f64 / 1_048_576.0).max(1.0))
    }
}

/// What a reader calls the disk `folder` is on.
fn disk(place: &Place, folder: &str) -> String {
    match place {
        Place::Wsl(distribution) => distribution.clone(),
        Place::Here => match std::path::Path::new(folder).components().next() {
            Some(std::path::Component::Prefix(prefix)) => {
                prefix.as_os_str().to_string_lossy().into_owned()
            }
            _ => "The disk".to_string(),
        },
    }
}

/// Why `count` worktrees of `needed` bytes in all do not fit in `free` bytes on `disk`.
fn refusal(count: u64, needed: u64, free: u64, disk: &str, elsewhere: bool) -> String {
    let what = if count == 1 {
        "This worktree needs".to_string()
    } else {
        format!("{count} worktrees of this folder need")
    };
    let mut text = format!(
        "{what} {}, and {disk} has {} free.",
        size(needed),
        size(free)
    );
    if elsewhere {
        text.push_str(" Settings → Worktrees can keep new ones on another disk.");
    }
    text
}

/// What a worktree takes on its disk, and what of that is `own`, files and folders in it.
pub(super) async fn taken(place: &Place, root: &str, own: Vec<String>) -> Option<(u64, u64)> {
    match place {
        Place::Here => {
            let root = std::path::PathBuf::from(root);
            let work = move || {
                let own = own.iter().map(|own| walked(&root.join(own))).sum();
                (walked(&root), own)
            };
            crate::panics::spawn_blocking_tokio(work).await.ok()
        }
        Place::Wsl(_) => {
            // The second and what comes after it are its own files, which are data to the script.
            const SUMS: &str = r#"cd -- "$1" && shift && du -sB1 -- . | cut -f1 && if [ $# -gt 0 ]; then du -scB1 -- "$@" | tail -n1 | cut -f1; else echo 0; fi"#;
            let mut command = super::command(place, "sh", &[]);
            command
                .args(["-c", SUMS, "sh", root])
                .args(&own)
                .stdin(std::process::Stdio::null());
            let output = command.output().await.ok()?;
            let said = String::from_utf8(output.stdout).ok()?;
            let mut sums = said.lines().map(|line| line.trim().parse::<u64>().ok());
            Some((sums.next()??, sums.next()??))
        }
    }
}

/// What a file takes, or a folder with all that is in it. No link is followed.
fn walked(path: &std::path::Path) -> u64 {
    let Ok(own) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if !own.is_dir() {
        return on_disk(own.len());
    }
    let mut total = 0;
    let mut folders = vec![path.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            match entry.metadata() {
                Ok(own) if own.is_dir() => folders.push(entry.path()),
                Ok(own) => total += on_disk(own.len()),
                Err(_) => {}
            }
        }
    }
    total
}

/// Whether what goes from `one` makes room for `other`: here two folders can be on different disks.
pub(super) async fn is_one_disk(place: &Place, one: &str, other: &str) -> bool {
    match place {
        Place::Wsl(_) => true,
        Place::Here => match disk_of(one).zip(disk_of(other)) {
            Some((one, other)) => one == other,
            None => false,
        },
    }
}

/// What tells the disk a folder is on, or would be made on, from every other one.
#[cfg(windows)]
fn disk_of(folder: &str) -> Option<String> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::Storage::FileSystem::GetVolumePathNameW;
    let existing = std::path::Path::new(folder)
        .ancestors()
        .find(|path| path.is_dir())?;
    let wide: Vec<u16> = existing.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut volume = vec![0u16; wide.len().max(260) + 1];
    // SAFETY: `wide` is a NUL-terminated path that outlives the call, and `volume` as long as is said.
    let done =
        unsafe { GetVolumePathNameW(wide.as_ptr(), volume.as_mut_ptr(), volume.len() as u32) };
    if done == 0 {
        return None;
    }
    volume.truncate(volume.iter().position(|unit| *unit == 0)?);
    let volume = std::ffi::OsString::from_wide(&volume);
    Some(volume.to_string_lossy().to_lowercase())
}

#[cfg(unix)]
fn disk_of(folder: &str) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    let folder = std::path::Path::new(folder);
    let existing = folder.ancestors().find(|path| path.is_dir())?;
    Some(std::fs::metadata(existing).ok()?.dev())
}

/// What a checkout at `root` takes more than now once it is one of `commit`. What cannot be measured is nothing.
pub(super) async fn more(place: &Place, root: &str, commit: &str) -> u64 {
    let (now, then) = tokio::join!(checkout(place, root, "HEAD"), checkout(place, root, commit));
    then.unwrap_or(0).saturating_sub(now.unwrap_or(u64::MAX))
}

/// Refuses `count` worktrees of `commit` when they cannot fit where `folder` is. Measuring that
/// fails decides nothing: git then says what is wrong itself.
pub(super) async fn check(
    place: &Place,
    dir: &str,
    commit: &str,
    count: u64,
    folder: &str,
) -> Result<(), String> {
    let Ok(each) = checkout(place, dir, commit).await else {
        return Ok(());
    };
    let Some(free) = free(place, folder).await else {
        return Ok(());
    };
    let needed = each.saturating_mul(count);
    if needed <= free {
        return Ok(());
    }
    Err(refusal(
        count,
        needed,
        free,
        &disk(place, folder),
        *place == Place::Here,
    ))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{git_available, run};
    use super::*;

    #[test]
    fn pointers_name_their_object_size() {
        let pointer = b"version https://git-lfs.github.com/spec/v1\noid sha256:4d7a214614ab2935c943f9e0ff69d22eadbb8f32b1258daaa5e2ca24d17e2393\nsize 12345\n";
        assert_eq!(pointed(pointer), Some(12345));
        assert_eq!(pointed(b"size 12345\n"), None);
        assert_eq!(on_disk(0), 0);
        assert_eq!(on_disk(1), 4096);
        assert_eq!(on_disk(4097), 8192);
        assert_eq!(
            df_available("Filesystem     1024-blocks      Used Available Capacity Mounted on\n/dev/sdc        1055762868 123 27456000      12% /\n"),
            Some(27_456_000 * 1024)
        );
        assert_eq!(df_available("df: /x: No such file or directory\n"), None);
    }

    #[test]
    fn a_refusal_says_what_is_needed_and_where() {
        assert_eq!(
            refusal(3, 107_800_000_000, 28_100_000_000, "C:", true),
            "3 worktrees of this folder need 100.4 GB, and C: has 26.2 GB free. Settings → Worktrees can keep new ones on another disk."
        );
        assert_eq!(
            refusal(1, 2_000_000, 1_000_000, "Ubuntu", false),
            "This worktree needs 2 MB, and Ubuntu has 1 MB free."
        );
        if cfg!(windows) {
            assert_eq!(disk(&Place::Here, r"E:\worktrees\a"), "E:");
        }
        assert_eq!(disk(&Place::Wsl("Ubuntu".into()), "/home/a"), "Ubuntu");
    }

    /// Run with AGENT_STUDIO_TEST_WSL=<distribution> and `--ignored`.
    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "needs a WSL distribution named by AGENT_STUDIO_TEST_WSL"]
    async fn a_distribution_has_the_room_of_its_own_disk_and_its_windows_drive() {
        let Ok(distribution) = std::env::var("AGENT_STUDIO_TEST_WSL") else {
            return;
        };
        let wsl = Place::Wsl(distribution.clone());
        let inside = wsl_free(&wsl, "/tmp/not/made/yet").await.unwrap();
        // Windows registered the folder its virtual disk is in.
        let host = wsl_host_free(distribution).await.unwrap();
        let free = free(&wsl, "/tmp/not/made/yet").await.unwrap();
        assert!(inside > 0 && host > 0, "{inside} {host}");
        // Read moments apart, as other programs write.
        let less = inside.min(host);
        assert!(free.abs_diff(less) < 1 << 30, "{free} {less}");
    }

    #[tokio::test]
    async fn a_checkout_counts_what_git_lfs_writes() {
        if !git_available() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        run(repo, &["init", "-q"]);
        // A pointer as Git LFS commits it, twice, and a file of its own.
        let pointer = "version https://git-lfs.github.com/spec/v1\noid sha256:4d7a214614ab2935c943f9e0ff69d22eadbb8f32b1258daaa5e2ca24d17e2393\nsize 50000\n";
        std::fs::create_dir_all(repo.join("art")).unwrap();
        std::fs::write(repo.join("art/a.png"), pointer).unwrap();
        std::fs::write(repo.join("art/b.png"), pointer).unwrap();
        std::fs::write(repo.join("main.txt"), "x".repeat(5000)).unwrap();
        std::fs::write(repo.join("small.txt"), "size 9999999\n").unwrap();
        run(repo, &["add", "-A"]);
        run(repo, &["commit", "-q", "-m", "first"]);
        let measured = checkout(&Place::Here, &repo.to_string_lossy(), "HEAD")
            .await
            .unwrap();
        assert_eq!(measured, 2 * 53_248 + 8192 + 4096);
        // A commit that is not there measures nothing.
        assert!(checkout(&Place::Here, &repo.to_string_lossy(), "0123456")
            .await
            .is_err());
        // The disk this folder is on has room for it.
        assert!(free(&Place::Here, &repo.join("not/yet").to_string_lossy())
            .await
            .is_some_and(|free| free > 0));
    }
}
