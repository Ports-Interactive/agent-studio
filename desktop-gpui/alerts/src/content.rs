//! Plain notification text. Keep code spans and escaped punctuation as written,
//! hide link addresses, fenced code and Agent Studio's HTML delivery markers.
use regex::{Captures, Regex};
use std::{borrow::Cow, sync::LazyLock};
use unicode_segmentation::UnicodeSegmentation;

pub(super) const BODY: usize = 180;
pub(super) const TITLE: usize = 80;

/// A bounded single line for the system banner. Preserve graphemes while matching
/// the service worker and native host's Unicode code-point limit.
pub fn line(value: &str, limit: usize) -> String {
    if limit == 0 {
        return String::new();
    }
    let mut text = String::new();
    let mut space = false;
    let mut n = 0;
    for ch in value.chars() {
        match ch {
            '\u{200b}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'
            | '\u{2066}'..='\u{2069}'
            | '\u{feff}' => continue,
            '\u{e000}' | '\u{e001}' | '\u{fffe}' | '\u{ffff}' => {
                space = !text.is_empty();
                continue;
            }
            _ if ch.is_control() || ch.is_whitespace() => {
                space = !text.is_empty();
                continue;
            }
            _ => {}
        }
        if space {
            text.push(' ');
            n += 1;
            space = false;
        }
        text.push(ch);
        n += 1;
        if n > limit {
            break;
        }
    }
    if n <= limit {
        return text;
    }
    let mut used = 0;
    let mut end = 0;
    for grapheme in text.graphemes(true) {
        used += grapheme.chars().count();
        if used >= limit {
            break;
        }
        end += grapheme.len();
    }
    let mut cut = &text[..end];
    if let Some(at) = cut
        .rfind(' ')
        .filter(|at| *at > 0 && cut[*at..].encode_utf16().count() <= 20)
    {
        cut = &cut[..at];
    }
    let mut result = cut
        .trim_end_matches([' ', ',', ';', ':', '.', '·', '–', '—', '-'])
        .to_string();
    result.push('…');
    result
}

fn reference(name: &str) -> Option<String> {
    if let Some(n) = name.strip_prefix('#') {
        let code = if let Some(hex) = n.strip_prefix(['x', 'X']) {
            u32::from_str_radix(hex, 16)
        } else {
            n.parse()
        }
        .ok()?;
        return Some(
            char::from_u32(code)
                .filter(|ch| *ch != '\0')
                .map(|c| c.to_string())
                .unwrap_or_default(),
        );
    }
    Some(
        match name {
            "nbsp" => " ",
            "amp" => "&",
            "lt" => "<",
            "gt" => ">",
            "quot" => "\"",
            "apos" => "'",
            "mdash" => "—",
            "ndash" => "–",
            "hellip" => "…",
            "lsquo" => "‘",
            "rsquo" => "’",
            "ldquo" => "“",
            "rdquo" => "”",
            "laquo" => "«",
            "raquo" => "»",
            "middot" => "·",
            "bull" => "•",
            "copy" => "©",
            "reg" => "®",
            "trade" => "™",
            "deg" => "°",
            "times" => "×",
            "euro" => "€",
            "pound" => "£",
            _ => return None,
        }
        .to_owned(),
    )
}

// Store only the spans on this one line. Delimiters inside them have no effect
// on link, comment or emphasis recognition.
fn protected<'a>(raw: &'a str, comment: &mut bool) -> (String, Vec<&'a str>) {
    let mut visible = String::new();
    let mut kept = Vec::new();
    let mut remaining = raw;
    while !remaining.is_empty() {
        if *comment {
            if let Some((_, after)) = remaining.split_once("-->") {
                remaining = after;
                *comment = false;
                continue;
            }
            break;
        }
        if remaining.starts_with("<!--") {
            *comment = true;
            remaining = &remaining[4..];
            visible.push(' ');
            continue;
        }
        if remaining.starts_with('`') {
            let width = remaining.bytes().take_while(|c| *c == b'`').count();
            let marks = &remaining[..width];
            let rest = &remaining[width..];
            let mut scan = rest;
            let mut found = false;
            while let Some((_, tail)) = scan.split_once('`') {
                let actual = 1 + tail.bytes().take_while(|c| *c == b'`').count();
                scan = &tail[actual - 1..];
                if actual == width {
                    let code = &rest[..rest.len() - scan.len() - actual];
                    visible.push_str(&format!("\u{e000}{}\u{e001}", kept.len()));
                    kept.push(code.trim());
                    found = true;
                    break;
                }
            }
            if found {
                remaining = scan;
            } else {
                visible.push_str(marks);
                remaining = rest;
            }
            continue;
        }
        if remaining.starts_with('\\')
            && remaining
                .as_bytes()
                .get(1)
                .is_some_and(u8::is_ascii_punctuation)
        {
            visible.push_str(&format!("\u{e000}{}\u{e001}", kept.len()));
            kept.push(&remaining[1..2]);
            remaining = &remaining[2..];
            continue;
        }
        let ch = remaining.chars().next().unwrap();
        if !matches!(ch, '\u{e000}' | '\u{e001}') {
            visible.push(ch);
        }
        remaining = &remaining[ch.len_utf8()..];
    }
    (visible, kept)
}

static INLINE: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    [
    (r"!\[([^\]]*)\]\([^)]*\)", "$1"),
    (r"\[\^[^\]]*\]", ""),
    (r"\[([^\]]+)\]\((?:[^()]|\([^()]*\))*\)", "$1"),
    (r"\[([^\]]+)\]\[[^\]]*\]", "$1"),
    (r"(?i)<((?:https?|mailto):[^\s<>]+)>", "$1"),
    (r"(?i)</?(?:a|abbr|b|code|del|em|i|ins|kbd|mark|s|small|span|strong|sub|sup|u)\b[^<>]*>", ""),
    (r"</?[a-zA-Z][a-zA-Z0-9-]*(?:\s[^<>]*)?/?>", " "),
    (r"\*\*(\S(?:.*?\S)?)\*\*", "$1"),
    (r"__(\S(?:.*?\S)?)__", "$1"),
    (r"~~(\S(?:.*?\S)?)~~", "$1"),
    (r"(^|[^a-zA-Z0-9_*])\*(\S(?:[^*]*?\S)?)\*($|[^a-zA-Z0-9_*])", "$1$2$3"),
    (r"(^|[^a-zA-Z0-9_])_(\S(?:[^_]*?\S)?)_($|[^a-zA-Z0-9_])", "$1$2$3"),
].into_iter().map(|(pattern,to)|(Regex::new(pattern).unwrap(),to)).collect()
});
static ENTITY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"&(#\d{1,7}|#[xX][0-9a-fA-F]{1,6}|[a-zA-Z]{2,8});").unwrap());
static LITERAL: LazyLock<Regex> = LazyLock::new(|| Regex::new("\u{e000}([0-9]+)\u{e001}").unwrap());

fn inline(mut text: String, kept: &[&str]) -> String {
    if text.contains(['!', '[', '<', '*', '_', '~']) {
        for (pattern, to) in INLINE.iter() {
            if let Cow::Owned(next) = pattern.replace_all(&text, *to) {
                text = next;
            }
        }
    }
    if text.contains('&') {
        text = ENTITY
            .replace_all(&text, |m: &Captures<'_>| {
                reference(&m[1]).unwrap_or_else(|| m[0].to_owned())
            })
            .into_owned();
    }
    if !kept.is_empty() {
        text = LITERAL
            .replace_all(&text, |m: &Captures<'_>| {
                m[1].parse::<usize>()
                    .ok()
                    .and_then(|index| kept.get(index))
                    .copied()
                    .unwrap_or("")
            })
            .into_owned();
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

static DEFINITION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[\^?[^\]]+\]:\s*\S").unwrap());
static TABLE_RULE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\|?\s*:?-+:?\s*(?:\|\s*:?-+:?\s*)*\|?$").unwrap());
static ITEM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:[-*+]|\d{1,9}[.)])\s+(?:\[[ xX]\]\s+)?").unwrap());

fn rule(line: &str) -> bool {
    if line.is_empty() || TABLE_RULE.is_match(line) {
        return true;
    }
    let mut chars = line.chars().filter(|c| !c.is_whitespace());
    let Some(ch @ ('-' | '*' | '_' | '=')) = chars.next() else {
        return false;
    };
    chars.next() == Some(ch) && chars.next() == Some(ch) && chars.all(|next| next == ch)
}

pub fn markdown_text(text: &str) -> String {
    markdown_blocks(std::iter::once(text))
}

/// Fold blocks as if joined with two newlines. Stop when the banner has enough
/// prose, without collecting a whole streamed answer or conversation first.
pub(super) fn markdown_blocks<'a>(blocks: impl Iterator<Item = &'a str>) -> String {
    let mut result = String::new();
    let mut comment = false;
    let mut fence: Option<(char, usize)> = None;
    let mut listed = false;
    let mut was_heading = false;
    let mut length = 0;
    for block in blocks {
        let mut open = false;
        for mut raw in block.lines() {
            if comment {
                let Some((_, tail)) = raw.split_once("-->") else {
                    continue;
                };
                comment = false;
                raw = tail;
            }
            let trimmed = raw.trim();
            if let Some(mark @ ('`' | '~')) = trimmed.chars().next() {
                let width = trimmed.chars().take_while(|c| *c == mark).count();
                if width >= 3 {
                    if let Some((prev, count)) = fence {
                        if prev == mark && width >= count && trimmed[width..].trim().is_empty() {
                            fence = None;
                        }
                    } else {
                        fence = Some((mark, width));
                        open = false;
                    }
                    continue;
                }
            }
            if fence.is_some() {
                continue;
            }
            // Match the worker's display-only lookahead. A very long single line
            // (for example a generated URI) must not be copied into an OS alert.
            let end = raw.char_indices().nth(2000).map_or(raw.len(), |(at, _)| at);
            let (visible, kept) = protected(&raw[..end], &mut comment);
            if !open && !listed && (visible.starts_with("    ") || visible.starts_with('\t')) {
                continue;
            }
            let mut line = visible.trim();
            while let Some(next) = line.strip_prefix('>') {
                line = next.trim_start();
            }
            if DEFINITION.is_match(line) {
                continue;
            }
            if rule(line) {
                open = false;
                continue;
            }
            let hashes = line.bytes().take_while(|b| *b == b'#').count();
            let heading = (1..=6).contains(&hashes)
                && line[hashes..]
                    .chars()
                    .next()
                    .is_none_or(char::is_whitespace);
            let item = (!heading).then(|| ITEM.find(line)).flatten();
            let row = !heading && line.starts_with('|');
            let plain = if heading {
                let text = line[hashes..].trim_start();
                let stripped = text.trim_end_matches('#');
                if stripped.ends_with(char::is_whitespace) {
                    stripped.trim_end().into()
                } else {
                    text.to_owned()
                }
            } else if let Some(marker) = item {
                line[marker.end()..].into()
            } else if row {
                line.split('|')
                    .map(str::trim)
                    .filter(|cell| !cell.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ")
            } else {
                line.to_owned()
            };
            let text = inline(plain, &kept);
            if text.is_empty() {
                continue;
            }
            let continuation = open && !heading && item.is_none() && !row;
            if !result.is_empty() {
                result.push_str(
                    if continuation || result.ends_with(['.', '!', '?', ':', ';', '…']) {
                        " "
                    } else if was_heading {
                        ": "
                    } else {
                        " · "
                    },
                );
            }
            if !continuation {
                listed = item.is_some();
                was_heading = heading;
            }
            result.push_str(&text);
            open = !heading && !row;
            length += text.encode_utf16().count() + 1;
            if length >= BODY * 2 {
                return result;
            }
        }
    }
    result
}
