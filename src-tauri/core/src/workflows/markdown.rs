//! Markdown as one line of what a reader sees, for a question an agent asks in a workflow's chat:
//! `markdownText` of src/lib/notifications.ts, whose patterns these are as JavaScript writes them.
use super::js;
use regress::Regex;
use std::{cell::RefCell, sync::OnceLock};

/// How much text a notification's line takes at most, twice over (`noticeBodyLimit * 2`).
const ENOUGH: usize = 360;

fn pattern(cell: &'static OnceLock<Regex>, source: &str, flags: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::with_flags(source, flags).expect("the pattern is valid"))
}
macro_rules! re {
    ($source:expr) => {
        re!($source, "")
    };
    ($source:expr, $flags:expr) => {{
        static CELL: OnceLock<Regex> = OnceLock::new();
        pattern(&CELL, $source, $flags)
    }};
}

const ENTITIES: [(&str, &str); 24] = [
    ("nbsp", " "),
    ("amp", "&"),
    ("lt", "<"),
    ("gt", ">"),
    ("quot", "\""),
    ("apos", "'"),
    ("mdash", "—"),
    ("ndash", "–"),
    ("hellip", "…"),
    ("lsquo", "‘"),
    ("rsquo", "’"),
    ("ldquo", "“"),
    ("rdquo", "”"),
    ("laquo", "«"),
    ("raquo", "»"),
    ("middot", "·"),
    ("bull", "•"),
    ("copy", "©"),
    ("reg", "®"),
    ("trade", "™"),
    ("deg", "°"),
    ("times", "×"),
    ("euro", "€"),
    ("pound", "£"),
];

/// A character reference as the reader sees it; one it does not know stays as written.
fn entity(written: &str, name: &str) -> String {
    let Some(code) = name.strip_prefix('#') else {
        let known = ENTITIES.iter().find(|(known, _)| *known == name);
        return known.map_or(written, |(_, text)| text).to_owned();
    };
    let code = match code.strip_prefix(['x', 'X']) {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => code.parse(),
    };
    code.ok()
        .filter(|code| *code > 0)
        .and_then(char::from_u32)
        .map(String::from)
        .unwrap_or_default()
}

/// Inline Markdown as a reader sees it: code spans and escaped characters stay literal, while link
/// targets, images' addresses, HTML tags and emphasis markers are dropped.
fn inline(text: &str) -> String {
    let kept: RefCell<Vec<String>> = RefCell::new(Vec::new());
    let keep = |value: &str| {
        let mut kept = kept.borrow_mut();
        kept.push(value.to_owned());
        format!("\u{e000}{}\u{e001}", kept.len() - 1)
    };
    let group = |text: &str, found: &regress::Match, index: usize| {
        found.group(index).map_or("", |at| &text[at]).to_owned()
    };
    let text = text.replace(['\u{e000}', '\u{e001}'], "");
    let text = re!(r"(`+)([^`]|[^`][\s\S]*?[^`])\1(?!`)")
        .replace_all_with(&text, |m| keep(js::trim(&group(&text, m, 2))));
    let text = re!(r"\\([!-\/:-@[-`{-~])").replace_all_with(&text, |m| keep(&group(&text, m, 1)));
    let only = |text: String, pattern: &Regex, index: usize| {
        pattern.replace_all_with(&text, |m| group(&text, m, index))
    };
    let text = only(text, re!(r"!\[([^\]]*)\]\([^)]*\)"), 1);
    let text = re!(r"\[\^[^\]]*\]").replace_all_with(&text, |_| String::new());
    let text = only(text, re!(r"\[([^\]]+)\]\((?:[^()]|\([^()]*\))*\)"), 1);
    let text = only(text, re!(r"\[([^\]]+)\]\[[^\]]*\]"), 1);
    let text = only(text, re!(r"<((?:https?|mailto):[^\s<>]+)>", "i"), 1);
    let text = re!(
        r"<\/?(?:a|abbr|b|code|del|em|i|ins|kbd|mark|s|small|span|strong|sub|sup|u)\b[^<>]*>",
        "i"
    )
    .replace_all_with(&text, |_| String::new());
    // Any other tag, as the chat renders none of them as text.
    let text =
        re!(r"<\/?[a-zA-Z][a-zA-Z0-9-]*(?:\s[^<>]*)?\/?>").replace_all_with(&text, |_| " ".into());
    let text = only(text, re!(r"(\*\*|__)(\S(?:.*?\S)?)\1"), 2);
    let text = only(text, re!(r"~~(\S(?:.*?\S)?)~~"), 1);
    let both = |text: String, pattern: &Regex| {
        pattern.replace_all_with(&text, |m| group(&text, m, 1) + &group(&text, m, 2))
    };
    let text = both(text, re!(r"(^|[^\w*])\*(\S(?:[^*]*?\S)?)\*(?![\w*])"));
    let text = both(text, re!(r"(^|[^\w_])_(\S(?:[^_]*?\S)?)_(?![\w_])"));
    let text = re!(r"&(#\d{1,7}|#[xX][0-9a-fA-F]{1,6}|[a-zA-Z]{2,8});")
        .replace_all_with(&text, |m| entity(&text[m.range()], &group(&text, m, 1)));
    let text = re!(r"\uE000(\d+)\uE001").replace_all_with(&text, |m| {
        let index = group(&text, m, 1).parse::<usize>().ok();
        let kept = kept.borrow();
        index
            .and_then(|index| kept.get(index))
            .cloned()
            .unwrap_or_default()
    });
    let words = text.split(js::space).filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join(" ")
}

/// A line without its HTML comments, and whether one stays open past it. A comment written inside a
/// code span is text the reader sees, so code spans are kept whole.
fn without_comments(line: &str) -> (String, bool) {
    let open = RefCell::new(false);
    let text = re!(r"(`+)(?:[^`]|[^`][\s\S]*?[^`])\1(?!`)|<!--[\s\S]*?(?:-->|$)").replace_all_with(
        line,
        |m| {
            let found = &line[m.range()];
            if found.starts_with('`') {
                return found.to_owned();
            }
            if !found.ends_with("-->") {
                *open.borrow_mut() = true;
            }
            " ".into()
        },
    );
    let open = *open.borrow();
    (text, open)
}

/// Markdown as one line of what a reader sees. Code blocks, rules and comments are dropped, and
/// blocks are joined with a separator unless they end a sentence (`markdownText`).
pub fn text(markdown: &str) -> String {
    let mut blocks: Vec<(String, bool)> = Vec::new();
    let mut fence = String::new();
    // The last line was paragraph or list text that a following line continues.
    let mut open = false;
    // The last block was a list item, whose indented lines continue it rather than start code.
    let mut listed = false;
    // An HTML comment hides the lines until it closes.
    let mut comment = false;
    let mut length = 0;
    for mut raw in js::lines(markdown) {
        if comment {
            let Some(end) = raw.find("-->") else {
                continue;
            };
            raw = &raw[end + 3..];
            comment = false;
        }
        // Fences inside list items are indented further than CommonMark's three spaces.
        let marker = re!(r"^\s*(`{3,}|~{3,})")
            .find(raw)
            .and_then(|found| found.group(1))
            .map(|at| &raw[at]);
        if !fence.is_empty() {
            let rest = js::trim(raw);
            let rest = js::trim(rest.get(marker.map_or(0, str::len)..).unwrap_or_default());
            let closes = marker.is_some_and(|marker| {
                marker.chars().next() == fence.chars().next() && marker.len() >= fence.len()
            });
            if closes && rest.is_empty() {
                fence.clear();
            }
            continue;
        }
        if let Some(marker) = marker {
            fence = marker.to_owned();
            open = false;
            continue;
        }
        let (visible, unclosed) = without_comments(js::head(raw, 2000));
        comment = unclosed;
        // An indented code block, which cannot interrupt a paragraph or a list.
        if !open && !listed && (visible.starts_with("    ") || visible.starts_with('\t')) {
            continue;
        }
        let quoted = re!(r"^\s*(?:>\s*)*").replace_with(&visible, |_| String::new());
        let mut line = js::trim(&quoted).to_owned();
        // Link and footnote definitions show nothing where they stand.
        if re!(r"^\[\^?[^\]]+\]:\s*\S").find(&line).is_some() {
            continue;
        }
        if line.is_empty()
            || re!(r"^([-*_=])(?:\s*\1){2,}$").find(&line).is_some()
            || re!(r"^\|?\s*:?-+:?\s*(?:\|\s*:?-+:?\s*)*\|?$")
                .find(&line)
                .is_some()
        {
            open = false;
            continue;
        }
        let heading = re!(r"^#{1,6}(?:\s|$)").find(&line).is_some();
        let item = !heading && re!(r"^(?:[-*+]|\d{1,9}[.)])\s").find(&line).is_some();
        let row = !heading && line.starts_with('|');
        if heading {
            line = re!(r"^#+\s*").replace_with(&line, |_| String::new());
            line = re!(r"\s+#+$").replace_with(&line, |_| String::new());
        } else if item {
            line = re!(r"^(?:[-*+]|\d{1,9}[.)])\s+(?:\[[ xX]\]\s+)?")
                .replace_with(&line, |_| String::new());
        } else if row {
            line = re!(r"^\||\|$").replace_all_with(&line, |_| String::new());
            line = line
                .split('|')
                .map(js::trim)
                .filter(|cell| !cell.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
        }
        line = inline(&line);
        if line.is_empty() {
            continue;
        }
        length += js::length(&line) + 1;
        match blocks.last_mut() {
            Some((text, _)) if open && !heading && !item && !row => {
                text.push(' ');
                text.push_str(&line);
            }
            _ => {
                blocks.push((line, heading));
                listed = item;
            }
        }
        open = !heading && !row;
        if length >= ENOUGH {
            break;
        }
    }
    let mut text = String::new();
    for (index, (block, _)) in blocks.iter().enumerate() {
        if index > 0 {
            text.push_str(if text.ends_with(['.', '!', '?', ':', ';', '…']) {
                " "
            } else if blocks[index - 1].1 {
                ": "
            } else {
                " · "
            });
        }
        text.push_str(block);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::text;

    #[test]
    fn a_question_reads_as_one_line() {
        for (markdown, line) in [
            (
                "Which **branch** should I use?",
                "Which branch should I use?",
            ),
            (
                "# Plan\nUse `a  b` or \\*c\\*\n\n- one\n- two",
                "Plan: Use a b or *c* · one · two",
            ),
            (
                "See [the docs](https://a.b/c_(d)) &amp; ![x](y)",
                "See the docs & x",
            ),
            ("```sh\nrm\n```\nDone<!-- note\nstill --> now", "Done now"),
            ("| a | b |\n|---|---|\n| 1 | 2 |", "a · b · 1 · 2"),
            (
                "<b>Bold</b> and <custom x=\"1\">tag</custom> _it_ ~~no~~",
                "Bold and tag it no",
            ),
            ("", ""),
        ] {
            assert_eq!(text(markdown), line, "{markdown}");
        }
    }
}
