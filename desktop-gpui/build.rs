use std::{env, fs, path::PathBuf};
fn main() {
    println!("cargo:rerun-if-changed=assets");
    let mut data = String::from("fn embedded(name:&str)->Option<&'static [u8]>{match name {\n");
    let mut icons = fs::read_dir("assets/icons")
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "svg"))
        .collect::<Vec<_>>();
    icons.sort();
    for path in icons {
        let stem = path.file_stem().unwrap().to_str().unwrap();
        let asset = format!("/assets/icons/{stem}.svg");
        data.push_str(&format!(
            "{stem:?} => Some(include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), {asset:?}))),\n"
        ));
    }
    data.push_str("_=>None}}");
    fs::write(
        PathBuf::from(env::var("OUT_DIR").unwrap()).join("icons.rs"),
        data,
    )
    .unwrap();
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/studio.ico")
            .set("FileDescription", "Agent Studio 2.0 · GPUI Preview")
            .compile()
            .unwrap();
    }
}
