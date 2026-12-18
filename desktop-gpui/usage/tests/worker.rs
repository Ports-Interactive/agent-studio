#![cfg(not(target_family = "wasm"))]
mod scenario;

#[test]
fn native_background_report_session() {
    let result = futures_lite::future::block_on(scenario::run()).unwrap();
    assert_eq!(result, "passed");
}
