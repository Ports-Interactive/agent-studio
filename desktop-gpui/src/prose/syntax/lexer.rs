//! One forward scan. Unknown tokens keep the ordinary code color. Strings,
//! comments and raw delimiters consume their own contents before keyword
//! matching, including when the last token has not finished streaming.
use super::{Language, Ranges, Tint};

pub(super) fn line_end(text: &str) -> usize {
    text.find(['\n', '\r']).unwrap_or(text.len())
}
pub(super) fn through(text: &str, start: usize, close: &str) -> usize {
    text[start..]
        .find(close)
        .map_or(text.len(), |i| start + i + close.len())
}
pub(super) fn quoted(text: &str, delim: u8, multiline: bool, escape: u8) -> usize {
    let bytes = text.as_bytes();
    let mut i = 1;
    while let Some(&b) = bytes.get(i) {
        if b == delim {
            return i + 1;
        }
        if b == escape && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if !multiline && matches!(b, b'\r' | b'\n') {
            return i;
        }
        i += 1;
    }
    text.len()
}
fn word_char(b: u8) -> bool {
    !b.is_ascii() || b == b'_' || b.is_ascii_alphanumeric()
}
fn number(text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut i = 1;
    let hex = text.starts_with("0x") || text.starts_with("0X");
    while let Some(&b) = bytes.get(i) {
        let next = bytes.get(i + 1);
        if b.is_ascii_alphanumeric()
            || b == b'_'
            || b == b'.' && next.is_some_and(u8::is_ascii_digit)
            || matches!(b, b'+' | b'-') && !hex && matches!(bytes[i - 1], b'E' | b'e')
        {
            i += 1;
        } else {
            break;
        }
    }
    i
}

fn block_comment(text: &str, nested: bool) -> usize {
    if !nested {
        return through(text, 2, "*/");
    }
    let bytes = text.as_bytes();
    let mut depth = 1;
    let mut i = 2;
    while i + 1 < bytes.len() {
        if bytes[i..].starts_with(b"/*") {
            depth += 1;
            i += 2;
        } else if bytes[i..].starts_with(b"*/") {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return i;
            }
        } else {
            i += 1;
        }
    }
    text.len()
}

fn regex_literal(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut brackets = false;
    let mut i = 1;
    while let Some(&b) = bytes.get(i) {
        match b {
            b'\n' | b'\r' => return None,
            b'\\' => i += 1,
            b'[' => brackets = true,
            b']' => brackets = false,
            b'/' if !brackets => {
                i += 1;
                while bytes.get(i).is_some_and(u8::is_ascii_alphabetic) {
                    i += 1;
                }
                return Some(i);
            }
            _ => {}
        }
        i += 1;
    }
    None
}

// The Rust grammar gives a variable color to the binding after let
// (including let mut) and for … in. Keep punctuation, comments and
// destructuring outside the match, even at an unfinished stream boundary.
fn rust_binding(word: &str, suffix: &str) -> Option<std::ops::Range<usize>> {
    if !matches!(word, "let" | "for") {
        return None;
    }
    let space = |s: &str| s.starts_with(char::is_whitespace);
    if !space(suffix) {
        return None;
    }
    let mut rest = suffix.trim_start();
    if word == "let"
        && let Some(after) = rest.strip_prefix("mut").filter(|s| space(s))
        && !after.trim_start().is_empty()
    {
        rest = after.trim_start();
    }
    let ident = rest.strip_prefix("r#").unwrap_or(rest);
    if !ident.starts_with(|c: char| c == '_' || c.is_alphabetic()) {
        return None;
    }
    let end = ident
        .find(|c: char| c != '_' && !c.is_alphanumeric())
        .unwrap_or(ident.len());
    let after = &ident[end..];
    if word == "for"
        && !(space(after)
            && after
                .trim_start()
                .strip_prefix("in")
                .is_some_and(|tail| !tail.starts_with(|c: char| c == '_' || c.is_alphanumeric())))
    {
        return None;
    }
    Some(suffix.len() - rest.len()..suffix.len() - after.len())
}

fn raw_literal(text: &str) -> Option<usize> {
    let count = text[1..].bytes().take_while(|b| *b == b'#').count();
    if text.as_bytes().get(1 + count) != Some(&b'"') {
        return None;
    }
    let close = format!("\"{}", &text[1..1 + count]);
    Some(through(text, 2 + count, &close))
}

pub(super) fn scan(code: &str, lang: &Language, out: &mut Ranges, base: usize) {
    use Tint::*;
    let mode = lang.name;
    let script = matches!(mode, "javascript" | "typescript");
    let css = matches!(mode, "css" | "scss" | "less");
    let shell = matches!(
        mode,
        "bash" | "powershell" | "perl" | "php" | "php-template" | "makefile"
    );
    let dollar = shell || matches!(mode, "graphql" | "ruby" | "scss" | "sql");
    let hash_comment = matches!(
        mode,
        "bash"
            | "powershell"
            | "python"
            | "perl"
            | "r"
            | "yaml"
            | "ini"
            | "ruby"
            | "makefile"
            | "graphql"
            | "php"
            | "php-template"
    );
    let has_c = matches!(
        mode,
        "c" | "cpp"
            | "csharp"
            | "java"
            | "javascript"
            | "typescript"
            | "go"
            | "rust"
            | "swift"
            | "kotlin"
            | "objectivec"
            | "php"
            | "php-template"
            | "json"
            | "scss"
            | "less"
    );
    let mut i = 0;
    let mut first = true;
    let mut declaration = false;
    let mut prev = None;
    let mut in_tag = false;
    let mut css_value = false;
    let mut binding: Option<std::ops::Range<usize>> = None;
    while i < code.len() {
        let from = i;
        let text = &code[i..];
        let bytes = text.as_bytes();
        let b = bytes[0];
        if b.is_ascii_whitespace() {
            i += 1;
            if b == b'\n' || b == b'\r' {
                first = true;
                declaration = false;
                prev = None;
            }
            continue;
        }
        let mut tag = None;
        let mut head = false;
        let len = if let Some(range) = &binding
            && range.start == i
        {
            tag = Some(Number);
            let len = range.len();
            binding = None;
            len
        } else if (has_c && text.starts_with("//"))
            || (hash_comment
                && b == b'#'
                && (mode != "bash"
                    || first
                    || i > 0 && code.as_bytes()[i - 1].is_ascii_whitespace()))
            || (matches!(mode, "lua" | "sql") && text.starts_with("--"))
            || (mode == "ini" && b == b';')
            || (mode == "wasm" && text.starts_with(";;"))
            || (mode == "vbnet" && b == b'\'')
        {
            tag = Some(Comment);
            if mode == "lua" && text.starts_with("--[[") {
                through(text, 4, "]]")
            } else {
                line_end(text)
            }
        } else if (has_c || mode == "sql" || css) && text.starts_with("/*") {
            tag = Some(Comment);
            block_comment(text, matches!(mode, "rust" | "swift" | "kotlin"))
        } else if mode == "powershell" && text.starts_with("<#") {
            tag = Some(Comment);
            through(text, 2, "#>")
        } else if mode == "wasm" && text.starts_with("(;") {
            tag = Some(Comment);
            through(text, 2, ";)")
        } else if mode == "lua" && text.starts_with("[[") {
            tag = Some(String);
            through(text, 2, "]]")
        } else if mode == "rust"
            && b == b'r'
            && let Some(end) = raw_literal(text)
        {
            tag = Some(String);
            end
        } else if mode == "rust"
            && b == b'\''
            && bytes.get(1).is_some_and(|b| b.is_ascii_alphabetic())
            && bytes.get(2) != Some(&b'\'')
        {
            tag = Some(Number);
            1 + bytes[1..].iter().take_while(|b| word_char(**b)).count()
        } else if mode == "powershell" && (text.starts_with("@\"") || text.starts_with("@'")) {
            tag = Some(String);
            through(text, 2, if bytes[1] == b'"' { "\"@" } else { "'@" })
        } else if matches!(
            mode,
            "python" | "kotlin" | "java" | "swift" | "graphql" | "ini"
        ) && (text.starts_with("\"\"\"") || text.starts_with("'''"))
        {
            tag = Some(String);
            through(text, 3, &text[..3])
        } else if matches!(b, b'"' | b'\'') || b == b'`' && mode != "powershell" {
            let end = quoted(
                text,
                b,
                b == b'`' || matches!(mode, "bash" | "sql" | "ruby" | "php" | "powershell"),
                if mode == "powershell" { b'`' } else { b'\\' },
            );
            tag = Some(
                if matches!(mode, "json" | "yaml" | "graphql")
                    && text[end..].trim_start().starts_with(':')
                {
                    Number
                } else {
                    String
                },
            );
            end
        } else if script
            && b == b'/'
            && (prev.is_none() || prev.is_some_and(|b| b"=(,:;[{!&|?".contains(&b)))
            && let Some(end) = regex_literal(text)
        {
            tag = Some(String);
            end
        } else if mode == "ini" && b == b'[' && first {
            tag = Some(Title);
            line_end(text)
        } else if matches!(mode, "c" | "cpp" | "objectivec" | "csharp") && b == b'#' && first {
            tag = Some(Type);
            1 + bytes[1..].iter().take_while(|b| word_char(**b)).count()
        } else if mode == "rust" && (text.starts_with("#[") || text.starts_with("#![")) {
            tag = Some(Type);
            through(text, 2, "]")
        } else if dollar && b == b'$' {
            tag = Some(Number);
            if text.starts_with("${") {
                through(text, 2, "}")
            } else if text.starts_with("$(") && mode == "makefile" {
                through(text, 2, ")")
            } else {
                1 + bytes[1..]
                    .iter()
                    .take_while(|b| word_char(**b) || **b == b':')
                    .count()
            }
        } else if css && matches!(b, b'#' | b'.' | b'@') {
            let end = 1 + bytes[1..]
                .iter()
                .take_while(|b| word_char(**b) || **b == b'-')
                .count();
            tag = Some(
                if b == b'#' && text[1..end].bytes().all(|b| b.is_ascii_hexdigit()) {
                    Number
                } else {
                    Title
                },
            );
            end
        } else if first && mode == "yaml" && b == b'-' {
            tag = Some(Number);
            1
        } else if b.is_ascii_digit() {
            tag = Some(Number);
            let len = number(text);
            len + usize::from(css && bytes.get(len) == Some(&b'%'))
        } else if word_char(b) {
            let dash = css || matches!(mode, "powershell" | "yaml" | "ini");
            let end = bytes
                .iter()
                .take_while(|b| word_char(**b) || dash && **b == b'-')
                .count();
            let word = &text[..end];
            let after = text[end..].trim_start();
            let next = after.as_bytes().first().copied();
            // The script grammar marks an adjacent colon. A spaced
            // ternary branch like `ok ? result : fallback` is not a key.
            let suffix = &text[end..];
            let attribute = script
                && (suffix.starts_with(':') || mode == "typescript" && suffix.starts_with("?:"));
            let property = attribute
                || (next == Some(b':')
                    && (css || matches!(mode, "yaml" | "json" | "graphql" | "makefile")))
                || (next == Some(b'=') && matches!(mode, "ini" | "makefile" | "bash"));
            if mode == "rust"
                && let Some(range) = rust_binding(word, suffix)
            {
                binding = Some(i + end + range.start..i + end + range.end);
            }
            let mut kind = lang.word(word);
            if declaration {
                kind = Some(Title);
            } else if property {
                css_value = css;
                kind = Some(Number);
            } else if mode == "powershell" && word.contains('-')
                || mode == "rust" && next == Some(b'!') && !after.starts_with("!=")
            {
                kind = Some(Type);
            } else if mode == "yaml" && matches!(word, "true" | "false" | "yes" | "no" | "null")
                || mode == "ini" && matches!(word, "true" | "false" | "on" | "off")
            {
                kind = Some(Keyword);
            } else if script
                && b.is_ascii_uppercase()
                && !in_tag
                && kind.is_none()
                && prev != Some(b'.')
                && word.bytes().skip(1).any(|c| c.is_ascii_lowercase())
            {
                kind = Some(Title);
            } else if script && in_tag {
                kind = Some(if next == Some(b'=') { Number } else { Type });
            } else if kind.is_none() {
                if next == Some(b'(') || mode == "makefile" && first {
                    kind = Some(Title);
                } else if b.is_ascii_uppercase() && has_c {
                    kind = Some(Type);
                } else if css && !css_value {
                    kind = Some(Keyword);
                }
            }
            head = kind == Some(Keyword)
                && matches!(
                    word,
                    "class"
                        | "interface"
                        | "enum"
                        | "def"
                        | "function"
                        | "struct"
                        | "fn"
                        | "module"
                        | "impl"
                        | "type"
                        | "trait"
                        | "namespace"
                        | "fun"
                        | "func"
                        | "protocol"
                        | "sub"
                );
            tag = kind;
            end
        } else {
            if css && matches!(b, b';' | b'{' | b'}') {
                css_value = false;
            }
            if script {
                if b == b'<'
                    && bytes
                        .get(1)
                        .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'/')
                {
                    in_tag = true;
                }
                if b == b'>' {
                    in_tag = false;
                }
            }
            1
        };
        i += len;
        if let Some(tag) = tag {
            out.push((base + from..base + i, tag));
        }
        declaration = head;
        first = false;
        prev = Some(code.as_bytes()[i - 1]);
    }
}
