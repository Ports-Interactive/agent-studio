//! Scenes in windows of their own, where no renderer reads back what shows, as web pages show
//! beneath one: `native-checks <shots.json> <folder> <scale>` pictures each shot, and with no shots
//! does what a user does and checks what comes of it, all of it or what is named after the scale.
//! ../compare.mjs and scripts/native-web-smoke.mjs run it on a desktop that is never shown. A
//! program of its own rather than an example, which would draw at every change as GPUI's tests do,
//! and not as the app does.
#[cfg(windows)]
mod carried;
#[cfg(windows)]
mod checks;
#[cfg(windows)]
mod files;
#[cfg(windows)]
mod made;
#[cfg(windows)]
mod pace;
#[cfg(windows)]
mod photo;
#[cfg(windows)]
mod plays;
#[cfg(windows)]
#[path = "../native/scenes/mod.rs"]
mod scenes;
#[cfg(windows)]
#[path = "../native/shot.rs"]
mod shot;
#[cfg(all(windows, feature = "speed"))]
mod speed;
#[cfg(all(windows, feature = "speed"))]
#[global_allocator]
static HEAP: speed::heap::Sampled = speed::heap::Sampled;
#[cfg(windows)]
mod window;

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    use anyhow::Context as _;
    let mut args = std::env::args().skip(1);
    let shots = args.next().context("which shots?")?;
    let folder = std::path::PathBuf::from(args.next().context("into which folder?")?);
    let scale: f32 = args.next().context("at which scale?")?.parse()?;
    std::fs::create_dir_all(&folder)?;
    let shots = serde_json::from_slice(&std::fs::read(shots)?)?;
    let checks: Vec<String> = args.collect();
    match checks.split_first() {
        #[cfg(feature = "speed")]
        Some((first, does)) if first == "speed" => speed::run(does, folder, scale),
        _ => window::run(shots, checks, folder, scale),
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This system's windows are not checked yet.");
}
