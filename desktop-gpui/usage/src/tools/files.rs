use regex::RegexSet;
use std::{collections::HashSet, sync::LazyLock};

fn normalized(path: &str) -> String {
    path.strip_prefix("./")
        .or_else(|| path.strip_prefix(".\\"))
        .unwrap_or(path)
        .replace('\\', "/")
}
fn windows(path: &str) -> bool {
    path.starts_with("//")
        || path
            .get(..3)
            .is_some_and(|drive| drive.as_bytes()[0].is_ascii_alphabetic() && drive.ends_with(":/"))
}
/// Match the project when present. Never assume a lone file establishes its own root.
pub fn file_change_base<S: AsRef<str>>(paths: &[S], folder: Option<&str>) -> Option<String> {
    if let Some(folder) = folder.filter(|p| !p.is_empty()) {
        return Some(normalized(folder).trim_end_matches('/').into());
    }
    let first = normalized(paths.first()?.as_ref());
    let is_windows = windows(&first);
    if !is_windows && !first.starts_with('/') {
        return None;
    }
    let mut unique = HashSet::from([first.clone()]);
    let mut parts = first.split('/').collect::<Vec<_>>();
    parts.pop();
    for p in paths.iter().skip(1) {
        let p = normalized(p.as_ref());
        if windows(&p) != is_windows || (!is_windows && !p.starts_with('/')) {
            return None;
        }
        let other = p.rsplit_once('/').map_or("", |(root, _)| root);
        let shared = parts
            .iter()
            .copied()
            .zip(other.split('/'))
            .take_while(|(a, b)| a == b || (is_windows && a.to_lowercase() == b.to_lowercase()))
            .count();
        parts.truncate(shared);
        unique.insert(p);
    }
    (unique.len() > 1 && parts.len() >= if first.starts_with("//") { 5 } else { 2 })
        .then(|| parts.join("/"))
}

pub fn relative_file_path(path: &str, folder: Option<&str>) -> String {
    let path = normalized(path);
    if let Some(folder) = folder {
        let prefix = format!("{}/", normalized(folder).trim_end_matches('/'));
        if path.starts_with(&prefix) {
            return path[prefix.len()..].into();
        }
        if windows(&path)
            && path.to_lowercase().starts_with(&prefix.to_lowercase())
            && let Some((i, _)) = path.match_indices('/').nth(prefix.matches('/').count() - 1)
        {
            return path[i + 1..].into();
        }
    }
    path
}

fn ext(name: &str) -> &str {
    name.rsplit_once('.').map_or("", |(_, ext)| ext)
}
pub fn file_language(path: &str) -> Option<&'static str> {
    let name = path.rsplit(['\\', '/']).next()?.to_ascii_lowercase();
    match ext(&name) {
        "ts" | "tsx" | "mts" | "cts" => Some("typescript"),
        "js" | "jsx" | "mjs" | "cjs" => Some("javascript"),
        "svelte" | "vue" | "html" | "htm" | "xml" | "svg" => Some("xml"),
        "rs" => Some("rust"),
        "py" => Some("python"),
        "go" => Some("go"),
        "java" => Some("java"),
        "kt" => Some("kotlin"),
        "swift" => Some("swift"),
        "c" | "h" => Some("c"),
        "cc" | "cpp" | "hpp" => Some("cpp"),
        "cs" => Some("csharp"),
        "rb" => Some("ruby"),
        "php" => Some("php"),
        "lua" => Some("lua"),
        "sh" | "bash" | "zsh" => Some("bash"),
        "ps1" | "psm1" => Some("powershell"),
        "sql" => Some("sql"),
        "css" => Some("css"),
        "scss" => Some("scss"),
        "less" => Some("less"),
        "json" | "jsonc" => Some("json"),
        "toml" | "ini" => Some("ini"),
        "yml" | "yaml" => Some("yaml"),
        "md" | "markdown" => Some("markdown"),
        "diff" | "patch" => Some("diff"),
        "graphql" => Some("graphql"),
        "r" => Some("r"),
        "pl" => Some("perl"),
        "mk" => Some("makefile"),
        "" if name == "makefile" => Some("makefile"),
        _ => None,
    }
}
pub fn file_type_icon(path: &str) -> &'static str {
    static SPECIAL: LazyLock<RegexSet> = LazyLock::new(|| {
        RegexSet::new([
        r"[-.]lock(?:b|\.json|\.ya?ml|\.toml)?$",
        r"^(?:docker|container)file|\.(?:docker|container)file$|^(?:docker-)?compose\.ya?ml$|^\.dockerignore$",
        r"^\.git[a-z]*$",
        r"^(?:makefile|gnumakefile|cmakelists\.txt)$|\.(?:mk|make|gradle|bazel|bzl)$",
        r"[._-](?:test|spec)\.[a-z0-9]+$|^test_.+\.py$",
        r"^\.(?:env|editorconfig|[a-z]+rc)(?:\.|$)"
    ]).unwrap()
    });
    let name = path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase();
    if let Some(index) = SPECIAL.matches(&name).iter().next() {
        return ["lock", "container", "git", "build", "test", "config"][index];
    }
    match ext(&name) {
        "svelte" | "vue" | "astro" | "tsx" | "jsx" => "component",
        "html" | "htm" | "xhtml" | "xml" | "xsl" | "hbs" | "handlebars" | "ejs" | "pug" | "njk"
        | "liquid" => "markup",
        "css" | "scss" | "sass" | "less" | "styl" | "pcss" | "postcss" => "style",
        "json" | "jsonc" | "json5" | "ndjson" | "geojson" | "graphql" | "gql" | "proto" => "data",
        "toml" | "ini" | "cfg" | "conf" | "env" | "properties" | "plist" | "yml" | "yaml" => {
            "config"
        }
        "sh" | "bash" | "zsh" | "fish" | "ps1" | "psm1" | "psd1" | "bat" | "cmd" => "shell",
        "sql" | "sqlite" | "db" => "database",
        "csv" | "tsv" | "xlsx" | "xls" | "ods" => "spreadsheet",
        "woff" | "woff2" | "ttf" | "otf" | "eot" => "font",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" | "avif" | "tif"
        | "tiff" | "heic" => "image",
        "mp4" | "webm" | "mov" | "mkv" | "avi" | "mp3" | "wav" | "ogg" | "flac" | "m4a" => "media",
        "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" | "zst" => "archive",
        "exe" | "dll" | "so" | "dylib" | "wasm" | "bin" => "binary",
        "ipynb" => "notebook",
        "ts" | "mts" | "cts" | "js" | "mjs" | "cjs" | "rs" | "py" | "go" | "java" | "kt"
        | "kts" | "swift" | "c" | "h" | "cc" | "cpp" | "hpp" | "cs" | "rb" | "php" | "lua"
        | "dart" | "ex" | "exs" | "erl" | "hs" | "scala" | "groovy" | "zig" | "nim" | "clj"
        | "jl" | "sol" | "r" | "pl" | "pm" | "vb" | "prisma" => "code",
        _ => "file",
    }
}
pub(super) fn read_icon(path: &str) -> &'static str {
    match ext(&path.to_ascii_lowercase()) {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" | "avif" => "image",
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "svelte" | "vue" | "rs" | "py" | "go"
        | "java" | "kt" | "swift" | "c" | "h" | "cc" | "cpp" | "hpp" | "cs" | "rb" | "php"
        | "lua" | "sh" | "ps1" | "sql" | "css" | "scss" | "less" | "html" | "xml" | "json"
        | "toml" | "yml" | "yaml" => "code",
        _ => "file",
    }
}
