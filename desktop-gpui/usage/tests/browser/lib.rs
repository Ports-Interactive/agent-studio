#![cfg(target_family = "wasm")]
#[path = "../scenario/mod.rs"]
mod scenario;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub async fn run_scenario() -> Result<String, JsValue> {
    scenario::run().await.map_err(|e| e.into())
}
