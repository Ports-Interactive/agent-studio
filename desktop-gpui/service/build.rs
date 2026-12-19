//! Keep the browser-only renderer out of the headless process until a viewer
//! requests model pictures. No installed Node runtime participates at run time.
fn main() {
    println!("cargo:rerun-if-changed=assets.mjs");
    println!("cargo:rerun-if-changed=../surfaces/assets.mjs");
    println!("cargo:rerun-if-changed=../../package-lock.json");
    let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let status = std::process::Command::new("node")
        .arg("assets.mjs")
        .arg(&output)
        .status()
        .expect("Install Node and the repository's local npm dependencies");
    assert!(
        status.success(),
        "Could not bundle the model renderer. Run npm ci at the repository root."
    );
    for source in std::fs::read_to_string(output.join("sources.txt"))
        .unwrap()
        .lines()
    {
        println!("cargo:rerun-if-changed=../surfaces/{source}");
    }
}
