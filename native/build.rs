//! What the binary holds beside its code: the drawings in assets, who the app is to the system and
//! to its updates (tauri.conf.json), and on Windows its icon and version.
use serde_json::Value;
use std::{env, fs, path::Path};

/// The folders of assets whose drawings an element names, as `icons/plus.svg`.
const FOLDERS: [&str; 3] = ["icons", "marks", "prints"];
/// The app's icon, shared with 1.x (scripts/brand-icons.mjs).
const ICON: &str = "../src-tauri/icons/icon.ico";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let root = env::var("CARGO_MANIFEST_DIR").unwrap();
    let root = Path::new(&root);
    let out = env::var("OUT_DIR").unwrap();
    let out = Path::new(&out);
    drawings(root, out);
    web(root, out);
    let (name, version) = identity(root);
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        resources(root, out, &name, &version);
    }
}

fn drawings(root: &Path, out: &Path) {
    let mut files = Vec::new();
    for folder in FOLDERS {
        println!("cargo:rerun-if-changed=assets/{folder}");
        let place = root.join("assets").join(folder);
        for entry in fs::read_dir(&place).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            if name.ends_with(".svg") {
                files.push((format!("{folder}/{name}"), place.join(&name)));
            }
        }
    }
    files.sort();
    fs::write(out.join("drawings.rs"), embedded(&files)).unwrap();
}

/// The page the web views hold, which `node scripts/native-web.mjs` builds (src/web/files.rs). A
/// build without it shows no web content.
fn web(root: &Path, out: &Path) {
    const DIST: &str = "web/dist";
    println!("cargo:rerun-if-changed={DIST}");
    let mut files = Vec::new();
    let mut folders = vec![(String::new(), root.join(DIST))];
    while let Some((within, folder)) = folders.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten() {
            let entry = entry.unwrap();
            let name = format!("{within}{}", entry.file_name().to_string_lossy());
            if entry.file_type().unwrap().is_dir() {
                folders.push((format!("{name}/"), entry.path()));
            } else {
                files.push((name, entry.path()));
            }
        }
    }
    if files.is_empty() {
        println!("cargo:warning=no web content: run node scripts/native-web.mjs");
    }
    files.sort();
    fs::write(out.join("web.rs"), embedded(&files)).unwrap();
}

/// Rust that holds each file by its name.
fn embedded(files: &[(String, std::path::PathBuf)]) -> String {
    let mut list = String::from("&[\n");
    for (name, path) in files {
        list.push_str(&format!("    ({name:?}, include_bytes!({path:?})),\n"));
    }
    list.push(']');
    list
}

/// Hands the app its identifier, its name and its updates as the bundler reads them, from the same
/// file: `TAURI_CONFIG` changes them for a build of its own, as Tauri's own builds have it. Returns
/// the app's name and version, which is this crate's unless the file says another.
fn identity(root: &Path) -> (String, String) {
    println!("cargo:rerun-if-changed=tauri.conf.json");
    println!("cargo:rerun-if-env-changed=TAURI_CONFIG");
    let text = fs::read_to_string(root.join("tauri.conf.json")).unwrap();
    let mut config: Value = serde_json::from_str(&text).unwrap();
    if let Ok(change) = env::var("TAURI_CONFIG") {
        merge(&mut config, serde_json::from_str(&change).unwrap());
    }
    let text = |at: &str| {
        let value = config.pointer(at).and_then(Value::as_str);
        value
            .unwrap_or_else(|| panic!("tauri.conf.json has no {at}"))
            .to_owned()
    };
    let version = config.pointer("/version").and_then(Value::as_str);
    let version = version.map_or_else(|| env::var("CARGO_PKG_VERSION").unwrap(), str::to_owned);
    let updater = "/plugins/updater";
    let endpoints = config.pointer(&format!("{updater}/endpoints"));
    let endpoints = endpoints
        .and_then(Value::as_array)
        .expect("tauri.conf.json has no endpoints");
    let endpoints: Vec<_> = endpoints.iter().filter_map(Value::as_str).collect();
    for (name, value) in [
        ("AGENT_STUDIO_IDENTIFIER", text("/identifier")),
        ("AGENT_STUDIO_PRODUCT_NAME", text("/productName")),
        ("AGENT_STUDIO_VERSION", version.clone()),
        (
            "AGENT_STUDIO_UPDATER_KEY",
            text(&format!("{updater}/pubkey")),
        ),
        ("AGENT_STUDIO_UPDATER_ENDPOINTS", endpoints.join(" ")),
    ] {
        println!("cargo:rustc-env={name}={value}");
    }
    (text("/productName"), version)
}

/// Changes `value` as a JSON merge patch does (RFC 7396).
fn merge(value: &mut Value, change: Value) {
    let Value::Object(change) = change else {
        *value = change;
        return;
    };
    if !value.is_object() {
        *value = Value::Object(Default::default());
    }
    let object = value.as_object_mut().unwrap();
    for (name, change) in change {
        if change.is_null() {
            object.remove(&name);
        } else {
            merge(object.entry(name).or_insert(Value::Null), change);
        }
    }
}

/// The executable's icon and what Windows shows of it: Task Manager, the taskbar and a file's
/// properties. GPUI gives its windows the icon numbered 1 and brings the manifest.
fn resources(root: &Path, out: &Path, name: &str, version: &str) {
    println!("cargo:rerun-if-changed={ICON}");
    let numbers = version.split(['-', '+']).next().unwrap().replace('.', ",");
    let icon = root.join(ICON).to_string_lossy().replace('\\', "/");
    let script = format!(
        r#"#pragma code_page(65001)
1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS 0x40004
FILETYPE 0x1
{{
  BLOCK "StringFileInfo"
  {{
    BLOCK "000004b0"
    {{
      VALUE "FileDescription", "{name}"
      VALUE "FileVersion", "{version}"
      VALUE "ProductName", "{name}"
      VALUE "ProductVersion", "{version}"
    }}
  }}
  BLOCK "VarFileInfo"
  {{
    VALUE "Translation", 0x0, 0x04b0
  }}
}}
"#
    );
    let file = out.join("agent-studio.rc");
    fs::write(&file, script).unwrap();
    embed_resource::compile_for(file, ["agent-studio"], embed_resource::NONE)
        .manifest_required()
        .unwrap();
}
