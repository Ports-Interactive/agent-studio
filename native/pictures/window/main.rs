//! What a user does in a real window, sent as the system sends it, and what comes of it:
//! `native-checks <folder> <scale> [check …]` runs what is named, or everything, and writes to
//! `window.log` in the folder. scripts/native-web-smoke.mjs runs it on a desktop that is never shown. A
//! program of its own rather than an example, which would draw at every change as GPUI's tests do, and
//! not as the app does.
#[cfg(windows)]
mod carried;
#[cfg(windows)]
mod checks;
#[cfg(windows)]
mod files;
#[cfg(windows)]
mod made;
#[cfg(windows)]
mod opens;
#[cfg(windows)]
mod pace;
#[cfg(windows)]
mod photo;
#[cfg(windows)]
mod plays;
#[cfg(windows)]
mod returns;
#[cfg(windows)]
#[path = "../native/scenes/mod.rs"]
mod scenes;
#[cfg(windows)]
#[path = "../native/shot.rs"]
#[allow(dead_code, reason = "some is for pictures alone")]
mod shot;
#[cfg(all(windows, feature = "speed"))]
mod speed;
#[cfg(all(windows, feature = "speed"))]
#[global_allocator]
static HEAP: speed::heap::Sampled = speed::heap::Sampled;
#[cfg(windows)]
mod whole;
#[cfg(windows)]
mod window;

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    use anyhow::Context as _;
    let mut args = std::env::args().skip(1);
    let folder = std::path::PathBuf::from(args.next().context("into which folder?")?);
    let scale: f32 = args.next().context("at which scale?")?.parse()?;
    std::fs::create_dir_all(&folder)?;
    let checks: Vec<String> = args.collect();
    match checks.split_first() {
        #[cfg(feature = "speed")]
        Some((first, does)) if first == "speed" => speed::run(does, folder, scale),
        _ => window::run(checks, folder, scale),
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This system's windows are not checked yet.");
}
