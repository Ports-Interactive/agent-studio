#![cfg(target_family = "wasm")]
use studio_usage::ReportEndpoint;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
#[derive(Default)]
pub struct UsageWorker(ReportEndpoint);

#[wasm_bindgen]
impl UsageWorker {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn exchange(&mut self, input: &str) -> Result<String, JsValue> {
        self.0.exchange(input).map_err(|e| e.into())
    }
}
