//! Project only the window-independent parts of the existing desktop. Both versions
//! keep the same taskbar drawing, minidump safety checks and diagnostic file format.
use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
};
use syn::{spanned::Spanned, Item};

fn select(directory: &Path, name: &str, mut keep: impl FnMut(&Item) -> bool) -> String {
    let path = directory.join(format!("{name}.rs"));
    println!("cargo:rerun-if-changed={}", path.display());
    let source = fs::read_to_string(path).unwrap();
    let file = syn::parse_file(&source).unwrap();
    let mut code = String::new();
    let mut previous = 0;
    for item in file.items.iter().filter(|item| keep(item)) {
        let span = item.span().byte_range();
        // Preserve source line numbers, including blank lines. Turning a token
        // stream into one long string also loses intentional statement breaks.
        code.extend(source[previous..span.start].matches('\n').map(|_| '\n'));
        code.push_str(&source[span.clone()]);
        previous = span.end;
    }
    code
}

fn main() {
    let source =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../../src-tauri/src");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let health = select(&source, "window_health", |_| true);
    fs::write(out.join("window_health.rs"), health).unwrap();
    // The native overlay runs on its own COM worker. Drop the old command wrapper.
    let mut removed = BTreeSet::new();
    let badges = select(&source, "badges", |item| match item {
        Item::Use(u) if matches!(&u.tree,syn::UseTree::Path(p) if p.ident=="tauri") => {
            removed.insert("import");
            false
        }
        Item::Fn(f) if f.sig.ident == "set_pending_chat_badge" => {
            removed.insert("command");
            false
        }
        _ => true,
    });
    assert_eq!(
        removed,
        BTreeSet::from(["import", "command"]),
        "Review the desktop badge API"
    );
    fs::write(out.join("badges.rs"), badges).unwrap();

    let mut needed = BTreeSet::from([
        "STALL",
        "SILENCE",
        "DUMP_TIME",
        "SLICE",
        "ASLEEP",
        "FAILED_POSTS",
        "KEEP_REPORTS",
        "KEEP_DUMPS",
        "FOLDER",
        "write_record",
        "awake",
        "millis",
        "now_ms",
        "rfc3339",
        "stamp",
        "is_report",
        "prune",
        "save",
        "valid_name",
        "dump_main",
        "write_dump",
    ]);
    let items = select(&source, "watchdog", |item| {
        let name = match item {
            Item::Const(c) => &c.ident,
            Item::Fn(f) => &f.sig.ident,
            _ => return false,
        };
        if std::env::var_os("CARGO_CFG_WINDOWS").is_none()
            && matches!(
                name.to_string().as_str(),
                "DUMP_TIME" | "KEEP_DUMPS" | "valid_name"
            )
        {
            needed.remove(name.to_string().as_str());
            return false;
        }
        needed.remove(name.to_string().as_str())
    });
    assert!(needed.is_empty(), "Missing desktop diagnostics: {needed:?}");
    fs::write(out.join("diagnostics.rs"), items).unwrap();
}
