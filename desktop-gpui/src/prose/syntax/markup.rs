//! Markup is treated solely as source. A script or style tag may color its
//! contents as code. Neither parser has a path to the browser or host.
use super::{
    DICTIONARY, Ranges, Tint,
    lexer::{quoted, scan, through},
};

pub(super) fn xml(code: &str, out: &mut Ranges) {
    let bytes = code.as_bytes();
    let mut i = 0;
    while let Some(skip) = code[i..].find('<') {
        i += skip;
        if code[i..].starts_with("<!--") {
            let end = i + through(&code[i..], 4, "-->");
            out.push((i..end, Tint::Comment));
            i = end;
            continue;
        }
        if code[i..].starts_with("<![CDATA[") {
            let end = i + through(&code[i..], 9, "]]>");
            out.push((i..end, Tint::String));
            i = end;
            continue;
        }
        i += 1;
        let closing = bytes.get(i) == Some(&b'/');
        if closing || matches!(bytes.get(i), Some(b'!' | b'?')) {
            i += 1;
        }
        let start = i;
        while bytes
            .get(i)
            .is_some_and(|b| b.is_ascii_alphanumeric() || !b.is_ascii() || b"-_:.".contains(b))
        {
            i += 1;
        }
        if i == start {
            continue;
        }
        let name = &code[start..i];
        let doctype = bytes[start - 1] == b'!' && name.eq_ignore_ascii_case("doctype");
        out.push(((if doctype { start - 2 } else { start })..i, Tint::Type));
        while i < bytes.len() && !matches!(bytes[i], b'>' | b'<') {
            let b = bytes[i];
            if b.is_ascii_whitespace() || b"=?/".contains(&b) {
                i += 1;
                continue;
            }
            if matches!(b, b'\'' | b'"') {
                let width = quoted(&code[i..], b, true, 0);
                out.push((i..i + width, Tint::String));
                i += width;
            } else {
                let start = i;
                while bytes
                    .get(i)
                    .is_some_and(|b| !b.is_ascii_whitespace() && !b"=<>/?\"'".contains(b))
                {
                    i += 1;
                }
                out.push((start..i, if doctype { Tint::Keyword } else { Tint::Number }));
            }
        }
        if bytes.get(i) != Some(&b'>') {
            continue;
        }
        if doctype {
            out.push((i..i + 1, Tint::Type));
        }
        i += 1;
        if !closing
            && bytes.get(i - 2) != Some(&b'/')
            && (name.eq_ignore_ascii_case("script") || name.eq_ignore_ascii_case("style"))
        {
            let (label, close) = if name.eq_ignore_ascii_case("script") {
                ("js", "</script")
            } else {
                ("css", "</style")
            };
            let count = bytes[i..]
                .windows(close.len())
                .position(|s| s.eq_ignore_ascii_case(close.as_bytes()))
                .unwrap_or(bytes.len() - i);
            if let Some(syntax) = DICTIONARY.language(label) {
                scan(&code[i..i + count], syntax, out, i);
            }
            i += count;
        }
    }
}

pub(super) fn lines(code: &str, mode: &str, out: &mut Ranges) {
    let mut start = 0;
    let mut fence = None;
    for row in code.split_inclusive('\n') {
        let line = row.trim_end_matches(['\r', '\n']);
        let content = line.trim_start();
        let at = start + (line.len() - content.len());
        let end = start + line.len();
        start += row.len();
        if line.is_empty() {
            continue;
        }
        if mode == "diff" {
            let tint = if ["+++ ", "--- ", "diff ", "index ", "@@ "]
                .iter()
                .any(|s| line.starts_with(*s))
            {
                Tint::Title
            } else if line.starts_with('+') {
                Tint::String
            } else if line.starts_with('-') {
                Tint::Deletion
            } else {
                continue;
            };
            out.push((end - line.len()..end, tint));
            continue;
        }
        if content.is_empty() {
            continue;
        }
        if content.starts_with("```") || content.starts_with("~~~") {
            let marker = content.as_bytes()[0];
            let width = content
                .as_bytes()
                .iter()
                .take_while(|b| **b == marker)
                .count();
            if let Some((original, len)) = fence {
                if original == marker && width >= len && content[width..].trim().is_empty() {
                    fence = None;
                }
            } else {
                fence = Some((marker, width));
            }
            out.push((at..end, Tint::String));
        } else if fence.is_some() {
            out.push((at..end, Tint::String));
        } else if content.starts_with('#') {
            out.push((at..end, Tint::Title));
        } else if content.starts_with('>') {
            out.push((at..end, Tint::Comment));
        } else {
            let mut i = at;
            while i < end {
                let b = code.as_bytes()[i];
                match b {
                    b'`' => {
                        let next = i + quoted(&code[i..end], b, false, b'\\');
                        out.push((i..next, Tint::String));
                        i = next;
                    }
                    b'[' => {
                        let Some(close) = code[i + 1..end].find(']') else {
                            break;
                        };
                        let next = i + 2 + close;
                        out.push((i..next, Tint::Number));
                        i = next;
                        if i < end && code.as_bytes()[i] == b'(' {
                            let next = i + through(&code[i..end], 1, ")");
                            out.push((i..next, Tint::String));
                            i = next;
                        }
                    }
                    b'-' | b'*' | b'+' if i == at && code.as_bytes().get(i + 1) == Some(&b' ') => {
                        out.push((i..i + 1, Tint::Number));
                        i += 1;
                    }
                    _ => i += 1,
                }
            }
        }
    }
}
