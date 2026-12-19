#![cfg(not(target_family = "wasm"))]
mod legacy;

#[test]
fn compare_window_reducers_to_the_existing_application() {
    let trace = std::process::Command::new("node")
        .args(["--experimental-strip-types", "tests/legacy/traces.mjs"])
        .env("TZ", "UTC")
        .output()
        .expect("Node is required to run the 1.x notification reference");
    assert!(
        trace.status.success(),
        "{}",
        String::from_utf8_lossy(&trace.stderr)
    );
    let count = legacy::compare(&trace.stdout).unwrap();
    assert!(
        count >= 168,
        "Unexpectedly few reference transitions: {count}"
    );
}
