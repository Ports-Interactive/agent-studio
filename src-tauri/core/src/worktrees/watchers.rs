//! Git's own watchers. In a project that has it do so (`core.fsmonitor`), git starts a program that watches the files of a
//! checkout as it is first asked about them, and that stays for as long as the checkout is there. It has the folder open, and
//! Windows moves no folder in which one is open. It is no program at work: whoever moves a worktree ends those in it first,
//! and git starts one anew as it is asked the next time. Elsewhere none is in the way.
use super::{git, marks, Place};
use std::path::Path;

/// Where Windows lists the pipes at which programs answer.
const PIPES: &str = r"\\.\pipe\";
/// How the name of a watcher's ends. It begins with the folder git keeps of the checkout.
const ENDS: &str = r"\fsmonitor--daemon.ipc";

/// Ends those of the checkout at `root` and of any other in it, such as a submodule.
pub(super) async fn end(root: &str) {
    for kept in within(Path::new(root)) {
        let asked = ["fsmonitor--daemon", "stop"];
        let _ = git(&Place::Here, &kept, &asked, &[("GIT_DIR", &kept)], None).await;
    }
}

/// The folders git keeps of the checkouts they watch there.
fn within(root: &Path) -> Vec<String> {
    // That of a worktree is elsewhere, and has those of its submodules in it.
    let kept = marks::kept(root);
    let folders = [Some(root), kept.as_deref()].into_iter().flatten();
    let folders = folders.filter_map(|own| own.canonicalize().ok());
    let folders: Vec<String> = folders
        .map(|own| own.to_string_lossy().into_owned())
        .collect();
    let pipes = std::fs::read_dir(PIPES).into_iter().flatten().flatten();
    let watched = pipes.filter_map(|pipe| {
        let name = pipe.file_name().into_string().ok()?;
        // An underscore stands for the colon after the letter of the drive.
        let (drive, path) = name.strip_suffix(ENDS)?.split_once('_')?;
        Some(format!("{drive}:{path}"))
    });
    let is_in = |kept: &String| folders.iter().any(|own| Place::Here.inside(kept, own));
    watched.filter(is_in).collect()
}
