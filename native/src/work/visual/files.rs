//! What a file holds, by its name alone: its icon, and the language its content shows in.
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
