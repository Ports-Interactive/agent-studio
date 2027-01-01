//! What a user does in a real window, sent as the system sends it, and what comes of it:
//! `native-checks <folder> <scale> [check …]` runs what is named, or everything, and writes to
//! `window.log` in the folder. scripts/native-web-smoke.mjs runs it on a desktop that is never shown. A
//! program of its own rather than an example, which would draw at every change as GPUI's tests do, and
//! not as the app does.
#[cfg(any(windows, target_os = "macos"))]
mod carried;
#[cfg(any(windows, target_os = "macos"))]
mod checks;
#[cfg(any(windows, target_os = "macos"))]
mod files;
#[cfg(target_os = "macos")]
mod hands;
#[cfg(any(windows, target_os = "macos"))]
mod made;
#[cfg(any(windows, target_os = "macos"))]
mod opens;
#[cfg(any(windows, target_os = "macos"))]
mod pace;
#[cfg(any(windows, target_os = "macos"))]
mod photo;
#[cfg(any(windows, target_os = "macos"))]
mod plays;
#[cfg(windows)]
mod returns;
#[cfg(any(windows, target_os = "macos"))]
#[path = "../native/scenes/mod.rs"]
mod scenes;
#[cfg(any(windows, target_os = "macos"))]
#[path = "../native/shot.rs"]
#[allow(dead_code, reason = "some is for pictures alone")]
mod shot;
#[cfg(any(windows, target_os = "macos"))]
mod shown;
#[cfg(all(windows, feature = "speed"))]
mod speed;
#[cfg(all(windows, feature = "speed"))]
#[global_allocator]
static HEAP: speed::heap::Sampled = speed::heap::Sampled;
#[cfg(windows)]
mod whole;
#[cfg(any(windows, target_os = "macos"))]
mod window;

#[cfg(any(windows, target_os = "macos"))]
fn main() -> anyhow::Result<()> {
    use anyhow::Context as _;
    let mut args = std::env::args().skip(1);
    let folder = std::path::PathBuf::from(args.next().context("into which folder?")?);
    let scale: f32 = args.next().context("at which scale?")?.parse()?;
    std::fs::create_dir_all(&folder)?;
    let checks: Vec<String> = args.collect();
    match checks.split_first() {
        #[cfg(all(windows, feature = "speed"))]
        Some((first, does)) if first == "speed" => speed::run(does, folder, scale),
        _ => window::run(checks, folder, scale),
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn main() {
    eprintln!("This system's windows are not checked yet.");
}
