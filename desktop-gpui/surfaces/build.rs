//! Native binaries bundle the exact same, independently sandboxed pages as
//! the PWA. Only Node's local build dependency resolver is used here.
fn main() {
    println!("cargo:rerun-if-changed=assets.mjs");
    println!("cargo:rerun-if-changed=viewer");
    println!("cargo:rerun-if-changed=../../package-lock.json");
    println!("cargo:rerun-if-changed=../../src-tauri/src/artifacts.rs");
    println!("cargo:rerun-if-changed=../../src/lib/artifact-preview.html");
    println!("cargo:rerun-if-changed=../../src/lib/theme.css");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let status = std::process::Command::new("node")
        .arg("assets.mjs")
        .arg(&output)
        .status()
        .expect("Install Node and the repository's npm dependencies for Windows viewers");
    assert!(
        status.success(),
        "Could not bundle embedded page assets. Run npm ci from the repository root."
    );
    for source in std::fs::read_to_string(output.join("sources.txt"))
        .unwrap()
        .lines()
    {
        println!("cargo:rerun-if-changed={source}");
    }
}
