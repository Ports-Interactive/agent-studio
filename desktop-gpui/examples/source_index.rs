//! Standalone Web Worker entry. Link only the shared, framework-free grammar.
#[cfg(any(test, target_family = "wasm"))]
#[path = "../src/prose/syntax/raw.rs"]
mod raw;

#[cfg(any(test, target_family = "wasm"))]
#[path = "../src/prose/syntax/encode.rs"]
mod encode;

#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn index_source(source: &[u8], language: &str) -> Option<Vec<u32>> {
    Some(encode::packet(std::str::from_utf8(source).ok()?, language))
}

fn main() {}
