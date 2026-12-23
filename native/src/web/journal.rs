//! What the claude.ai pages did, a line each in `diagnostics/claude-pages.log` of the app's data
//! (`journal` in 1.x's src-tauri/src/claude_pages.rs). A page that stays empty, or lies where it
//! should not, leaves nothing else behind that tells why.
use super::page::Site;
use agent_studio_core::diagnostics::{now_ms, rfc3339};
use std::{
    fmt::Display,
    io::Write as _,
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        mpsc::{Sender, channel},
    },
};

const NAME: &str = "claude-pages.log";
const BEFORE: &str = "claude-pages.old.log";
/// How large the file may grow before it starts again, keeping the one before as `BEFORE`.
const KEEP: u64 = 1 << 20;

static FOLDER: OnceLock<PathBuf> = OnceLock::new();
static LINES: OnceLock<Sender<String>> = OnceLock::new();

/// Has the journal kept in `folder` from now on. Until then nothing is written, as in a test.
pub fn open(folder: PathBuf) {
    let _ = FOLDER.set(folder);
}

/// Notes what the page of a site did now.
pub fn note(site: &Site, what: impl Display) {
    write_down(|| format!("{} {}: {what}", short(site.account()), site.name()));
}

/// Notes what the browser behind the pages of an account did now.
#[cfg(windows)]
pub fn note_account(account: &str, what: impl Display) {
    write_down(|| format!("{}: {what}", short(account)));
}

fn write_down(line: impl FnOnce() -> String) {
    let Some(folder) = FOLDER.get() else { return };
    let lines = LINES.get_or_init(|| {
        let (lines, written) = channel::<String>();
        // Nobody waits for the disk.
        let _ = std::thread::Builder::new()
            .name("claude-pages-journal".into())
            .spawn(move || written.into_iter().for_each(|line| write(folder, &line)));
        lines
    });
    let _ = lines.send(format!("{} {}\n", rfc3339(now_ms()), line()));
}

/// The first characters of an account's id, enough to tell accounts apart.
fn short(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}

fn write(folder: &Path, line: &str) {
    let path = folder.join(NAME);
    if std::fs::metadata(&path).is_ok_and(|file| file.len() > KEEP) {
        let _ = std::fs::rename(&path, folder.join(BEFORE));
    }
    let _ = std::fs::create_dir_all(folder);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path);
    if let Ok(mut file) = file {
        let _ = file.write_all(line.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_starts_again_past_a_megabyte_and_keeps_the_one_before() {
        let folder = tempfile::tempdir().unwrap();
        let line = format!("{}\n", "a".repeat(1023));
        for _ in 0..1025 {
            write(folder.path(), &line);
        }
        write(folder.path(), "the next\n");
        let read = |name: &str| std::fs::read_to_string(folder.path().join(name)).unwrap();
        assert_eq!(read(BEFORE).len(), 1025 * 1024);
        assert_eq!(read(NAME), "the next\n");
    }

    #[test]
    fn a_line_tells_the_account_and_the_page() {
        let site = Site {
            url: "https://claude.ai/code/artifact/5b2f".into(),
            profile: PathBuf::from("claude-ai").join("0f3c9a71-6a1e-4e0b"),
        };
        assert_eq!((short(site.account()), site.name()), ("0f3c9a71", "5b2f"));
    }
}
