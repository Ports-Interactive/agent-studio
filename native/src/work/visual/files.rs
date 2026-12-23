//! What a file holds, by its name alone: its icon, and the language its content shows in.
use super::Mark;

/// A path's extension in small letters, or nothing.
fn extension(path: &str) -> String {
    let end = path.rsplit_once('.').map_or("", |(_, end)| end);
    if end.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        end.to_ascii_lowercase()
    } else {
        String::new()
    }
}

pub(super) fn is_image(path: &str) -> bool {
    matches!(
        extension(path).as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" | "avif"
    )
}

pub(super) fn is_code(path: &str) -> bool {
    matches!(
        extension(path).as_str(),
        "ts" | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "svelte"
            | "vue"
            | "rs"
            | "py"
            | "go"
            | "java"
            | "kt"
            | "swift"
            | "c"
            | "h"
            | "cc"
            | "cpp"
            | "hpp"
            | "cs"
            | "rb"
            | "php"
            | "lua"
            | "sh"
            | "ps1"
            | "sql"
            | "css"
            | "scss"
            | "less"
            | "html"
            | "xml"
            | "json"
            | "toml"
            | "yml"
            | "yaml"
    )
}

/// The language a file is written in, as highlight.js names those code is colored in
/// (`fileLanguage`).
pub fn file_language(path: &str) -> Option<&'static str> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    Some(match extension(name).as_str() {
        "ts" | "tsx" | "mts" | "cts" => "typescript",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "svelte" | "vue" | "html" | "htm" | "xml" | "svg" => "xml",
        "rs" => "rust",
        "py" => "python",
        "go" => "go",
        "java" => "java",
        "kt" => "kotlin",
        "swift" => "swift",
        "c" | "h" => "c",
        "cc" | "cpp" | "hpp" => "cpp",
        "cs" => "csharp",
        "rb" => "ruby",
        "php" => "php",
        "lua" => "lua",
        "sh" | "bash" | "zsh" => "bash",
        "ps1" | "psm1" => "powershell",
        "sql" => "sql",
        "css" => "css",
        "scss" => "scss",
        "less" => "less",
        "json" | "jsonc" => "json",
        "toml" | "ini" => "ini",
        "yml" | "yaml" => "yaml",
        "md" | "markdown" => "markdown",
        "diff" | "patch" => "diff",
        "graphql" => "graphql",
        "r" => "r",
        "pl" => "perl",
        "mk" => "makefile",
        _ if name.eq_ignore_ascii_case("makefile") => "makefile",
        _ => return None,
    })
}

/// The icon of a file's type, for the rows of Files edited (`fileTypeIcon`): its name decides first,
/// so that a lock file, a Dockerfile, a Git file, a build file and a test keep their own.
pub fn file_mark(path: &str) -> Mark {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let name = name.to_lowercase();
    let ends = |ends: &[&str]| ends.iter().any(|end| name.ends_with(end));
    let locks = [
        "lock",
        "lockb",
        "lock.json",
        "lock.yaml",
        "lock.yml",
        "lock.toml",
    ];
    let locked = |end: &&str| {
        let before = name.strip_suffix(*end);
        before.is_some_and(|before| before.ends_with(['-', '.']))
    };
    if locks.iter().any(locked) {
        return Mark::Lock;
    }
    if name.starts_with("dockerfile")
        || name.starts_with("containerfile")
        || ends(&[".dockerfile", ".containerfile"])
        || matches!(
            name.as_str(),
            "compose.yaml"
                | "compose.yml"
                | "docker-compose.yaml"
                | "docker-compose.yml"
                | ".dockerignore"
        )
    {
        return Mark::Container;
    }
    let letters = |text: &str| text.bytes().all(|byte| byte.is_ascii_lowercase());
    if name.strip_prefix(".git").is_some_and(letters) {
        return Mark::Git;
    }
    if matches!(name.as_str(), "makefile" | "gnumakefile" | "cmakelists.txt")
        || ends(&[".mk", ".make", ".gradle", ".bazel", ".bzl"])
    {
        return Mark::Build;
    }
    if is_test(&name) {
        return Mark::Test;
    }
    if is_settings(&name) {
        return Mark::Config;
    }
    of_extension(&extension(&name))
}

/// `menu.test.ts`, `runner_test.go`, `test_menu.py`.
fn is_test(name: &str) -> bool {
    let stem = name.rsplit_once('.').map(|(stem, _)| stem);
    let ends = stem.is_some_and(|stem| {
        ["test", "spec"].iter().any(|end| {
            let before = stem.strip_suffix(end);
            before.is_some_and(|before| before.ends_with(['.', '-', '_']))
        })
    });
    let python = name
        .strip_prefix("test_")
        .and_then(|rest| rest.strip_suffix(".py"));
    ends && !extension(name).is_empty() || python.is_some_and(|name| !name.is_empty())
}

/// `.env.production`, `.editorconfig`, `.prettierrc`.
fn is_settings(name: &str) -> bool {
    let Some(name) = name.strip_prefix('.') else {
        return false;
    };
    let first = name.split('.').next().unwrap_or_default();
    let tool = first.strip_suffix("rc");
    matches!(first, "env" | "editorconfig")
        || tool.is_some_and(|tool| {
            !tool.is_empty() && tool.bytes().all(|byte| byte.is_ascii_lowercase())
        })
}

fn of_extension(extension: &str) -> Mark {
    match extension {
        "svelte" | "vue" | "astro" | "tsx" | "jsx" => Mark::Component,
        "html" | "htm" | "xhtml" | "xml" | "xsl" | "hbs" | "handlebars" | "ejs" | "pug" | "njk"
        | "liquid" => Mark::Markup,
        "css" | "scss" | "sass" | "less" | "styl" | "pcss" | "postcss" => Mark::Style,
        "json" | "jsonc" | "json5" | "ndjson" | "geojson" | "graphql" | "gql" | "proto" => {
            Mark::Data
        }
        "toml" | "ini" | "cfg" | "conf" | "env" | "properties" | "plist" | "yml" | "yaml" => {
            Mark::Config
        }
        "sh" | "bash" | "zsh" | "fish" | "ps1" | "psm1" | "psd1" | "bat" | "cmd" => Mark::Shell,
        "sql" | "sqlite" | "db" => Mark::Database,
        "csv" | "tsv" | "xlsx" | "xls" | "ods" => Mark::Spreadsheet,
        "woff" | "woff2" | "ttf" | "otf" | "eot" => Mark::Font,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" | "avif" | "tif"
        | "tiff" | "heic" => Mark::Image,
        "mp4" | "webm" | "mov" | "mkv" | "avi" | "mp3" | "wav" | "ogg" | "flac" | "m4a" => {
            Mark::Media
        }
        "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" | "zst" => Mark::Archive,
        "exe" | "dll" | "so" | "dylib" | "wasm" | "bin" => Mark::Binary,
        "ipynb" => Mark::Notebook,
        "ts" | "mts" | "cts" | "js" | "mjs" | "cjs" | "rs" | "py" | "go" | "java" | "kt"
        | "kts" | "swift" | "c" | "h" | "cc" | "cpp" | "hpp" | "cs" | "rb" | "php" | "lua"
        | "dart" | "ex" | "exs" | "erl" | "hs" | "scala" | "groovy" | "zig" | "nim" | "clj"
        | "jl" | "sol" | "r" | "pl" | "pm" | "vb" | "prisma" => Mark::Code,
        _ => Mark::File,
    }
}
