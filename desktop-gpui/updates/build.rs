fn main() {
    // This crate's own version does not describe the application being replaced.
    println!("cargo:rerun-if-changed=../Cargo.toml");
    println!("cargo:rerun-if-env-changed=STUDIO_GPUI_BUNDLE");
    let manifest: toml::Table = std::fs::read_to_string("../Cargo.toml")
        .expect("read GPUI manifest")
        .parse()
        .expect("parse GPUI manifest");
    let version = manifest["package"]["version"]
        .as_str()
        .expect("application version");
    semver_shape(version);
    println!("cargo:rustc-env=STUDIO_GPUI_VERSION={version}");
}

fn semver_shape(version: &str) {
    assert!(
        !version.is_empty()
            && version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".+-".contains(&b))
    );
}
