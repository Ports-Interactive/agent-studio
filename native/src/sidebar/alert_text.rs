//! A reply as the line an alert shows (`markdownText` and `notificationLine` in
//! src/lib/notifications.ts): what its reader sees of its Markdown, without the marks that write
//! it, its code blocks and its comments, on one line.
use regex::{Captures, Regex};
use std::{borrow::Cow, sync::LazyLock};
use unicode_segmentation::UnicodeSegmentation;

/// How long an alert's title and its line may be, in characters: what a banner has room for.
pub const TITLE: usize = 80;
pub const BODY: usize = 180;

/// Where code and escaped characters were taken out, to stay as they are written.
const KEPT: char = '\u{e000}';

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("the pattern is valid")
}

macro_rules! patterns {
    ($($name:ident = $text:expr;)*) => {
        $(static $name: LazyLock<Regex> = LazyLock::new(|| pattern($text));)*
    };
}

patterns! {
    IMAGE = r"!\[([^\]]*)\]\([^)]*\)";
    NOTE = r"\[\^[^\]]*\]";
    LINK = r"\[([^\]]+)\]\((?:[^()]|\([^()]*\))*\)";
    REFERENCE = r"\[([^\]]+)\]\[[^\]]*\]";
    ADDRESS = r"(?i)<((?:https?|mailto):[^\s<>]+)>";
    INLINE_TAG = r"(?i)</?(?:a|abbr|b|code|del|em|i|ins|kbd|mark|s|small|span|strong|sub|sup|u)\b[^<>]*>";
    TAG = r"</?[a-zA-Z][a-zA-Z0-9-]*(?:\s[^<>]*)?/?>";
    STARS = r"\*\*(\S(?:.*?\S)?)\*\*";
    BARS = r"__(\S(?:.*?\S)?)__";
    STRUCK = r"~~(\S(?:.*?\S)?)~~";
    STAR = r"(^|[^0-9A-Za-z_*])\*(\S(?:[^*]*?\S)?)\*($|[^0-9A-Za-z_*])";
    BAR = r"(^|[^0-9A-Za-z_])_(\S(?:[^_]*?\S)?)_($|[^0-9A-Za-z_])";
    ENTITY = r"&(#[0-9]{1,7}|#[xX][0-9a-fA-F]{1,6}|[a-zA-Z]{2,8});";
    DEFINITION = r"^\[\^?[^\]]+\]:\s*\S";
    RULED = r"^\|?\s*:?-+:?\s*(?:\|\s*:?-+:?\s*)*\|?$";
    ITEM = r"^(?:[-*+]|[0-9]{1,9}[.)])\s+(?:\[[ xX]\]\s+)?";
}

/// A character reference as the reader sees it; one nobody knows stays as written.
fn entity(found: &Captures) -> String {
    let name = &found[1];
    if let Some(code) = name.strip_prefix('#') {
        let code = match code.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => code.parse(),
        };
        let shown = code.ok().filter(|code| *code > 0).and_then(char::from_u32);
        return shown.map(String::from).unwrap_or_default();
    }
    let known = match name {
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
        _ => return found[0].to_owned(),
    };
    known.to_owned()
}

/// Where the code span that begins with the backticks at `at` ends, and how many mark it.
fn code_end(line: &str, at: usize) -> (Option<usize>, usize) {
    let run = |at: usize| line[at..].bytes().take_while(|byte| *byte == b'`').count();
    let ticks = run(at);
    let mut close = at + ticks;
    while let Some(next) = line[close..].find('`') {
        close += next;
        let found = run(close);
        if found == ticks {
            return (Some(close + ticks), ticks);
        }
        close += found;
    }
    (None, ticks)
}

/// Takes the marks of `pattern` away until none is left, since two of them can share the
/// character between them.
fn unmarked(mut text: String, pattern: &Regex) -> String {
    loop {
        match pattern.replace_all(&text, "$1$2$3") {
            Cow::Borrowed(_) => return text,
            Cow::Owned(next) => text = next,
        }
    }
}

/// Inline Markdown as a reader sees it: code spans and escaped characters stay as written, while
/// links' and images' addresses, tags and the marks of emphasis go.
fn inline(line: &str) -> String {
    let line = line.replace(KEPT, "");
    let mut kept: Vec<String> = Vec::new();
    let mut text = String::with_capacity(line.len());
    let mut at = 0;
    while let Some(letter) = line[at..].chars().next() {
        let next = line[at + letter.len_utf8()..].chars().next();
        if letter == '`' {
            let (end, ticks) = code_end(&line, at);
            if let Some(end) = end {
                kept.push(line[at + ticks..end - ticks].trim().to_owned());
                text.push(KEPT);
                at = end;
            } else {
                text.push_str(&line[at..at + ticks]);
                at += ticks;
            }
        } else if let Some(escaped) =
            next.filter(|next| letter == '\\' && next.is_ascii_punctuation())
        {
            kept.push(escaped.to_string());
            text.push(KEPT);
            at += 2;
        } else {
            text.push(letter);
            at += letter.len_utf8();
        }
    }
    let text = IMAGE.replace_all(&text, "$1");
    let text = NOTE.replace_all(&text, "");
    let text = LINK.replace_all(&text, "$1");
    let text = REFERENCE.replace_all(&text, "$1");
    let text = ADDRESS.replace_all(&text, "$1");
    let text = INLINE_TAG.replace_all(&text, "");
    let text = TAG.replace_all(&text, " ");
    let text = STARS.replace_all(&text, "$1");
    let text = BARS.replace_all(&text, "$1");
    let text = STRUCK.replace_all(&text, "$1").into_owned();
    let text = unmarked(unmarked(text, &STAR), &BAR);
    let text = ENTITY.replace_all(&text, entity);
    let mut kept = kept.into_iter();
    let mut shown = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            KEPT => shown.push_str(&kept.next().unwrap_or_default()),
            letter => shown.push(letter),
        }
    }
    one_space(&shown)
}

fn one_space(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A line without its comments, and whether one stays open past it. One written inside a code span
/// is text the reader sees.
fn without_comments(line: &str) -> (String, bool) {
    let mut text = String::with_capacity(line.len());
    let mut at = 0;
    while let Some(found) = line[at..].find(['`', '<']) {
        let start = at + found;
        text.push_str(&line[at..start]);
        if line[start..].starts_with('`') {
            let (end, ticks) = code_end(line, start);
            at = end.unwrap_or(start + ticks);
            text.push_str(&line[start..at]);
        } else if line[start..].starts_with("<!--") {
            text.push(' ');
            match line[start..].find("-->") {
                Some(end) => at = start + end + 3,
                None => return (text, true),
            }
        } else {
            text.push('<');
            at = start + 1;
        }
    }
    text.push_str(&line[at..]);
    (text, false)
}

/// The mark of a fence that opens or closes code on this line.
fn fence(line: &str) -> Option<(char, usize)> {
    let line = line.trim_start();
    let mark = line
        .chars()
        .next()
        .filter(|mark| matches!(mark, '`' | '~'))?;
    let length = line.chars().take_while(|letter| *letter == mark).count();
    (length >= 3).then_some((mark, length))
}

/// A line that only divides: a rule, a heading's underline or a table's.
fn divides(line: &str) -> bool {
    let bare: Vec<char> = line
        .chars()
        .filter(|letter| !letter.is_whitespace())
        .collect();
    let rule = bare.len() >= 3
        && matches!(bare[0], '-' | '*' | '_' | '=')
        && bare.iter().all(|letter| *letter == bare[0]);
    rule || RULED.is_match(line)
}

/// A block of what the reader sees.
struct Shown {
    text: String,
    heading: bool,
}

/// Markdown as one line of what a reader sees (`markdownText`). Code blocks, rules and comments go,
/// and blocks are joined with a separator unless they end a sentence. Reading stops once there is
/// `enough` for an alert.
pub fn markdown_text(markdown: &str, enough: usize) -> String {
    let mut blocks: Vec<Shown> = Vec::new();
    let mut code: Option<(char, usize)> = None;
    // The last line was a paragraph's or a list's, which a following one continues.
    let mut open = false;
    // The last block was a list item, whose indented lines continue it rather than start code.
    let mut listed = false;
    let mut comment = false;
    let mut length = 0;
    for raw in markdown.lines() {
        let mut raw = raw;
        if comment {
            let Some(end) = raw.find("-->") else { continue };
            raw = &raw[end + 3..];
            comment = false;
        }
        let mark = fence(raw);
        if let Some((opened, size)) = code {
            let closes = mark.is_some_and(|(mark, length)| {
                let rest = raw.trim().trim_start_matches(mark);
                mark == opened && length >= size && rest.is_empty()
            });
            if closes {
                code = None;
            }
            continue;
        }
        if mark.is_some() {
            code = mark;
            open = false;
            continue;
        }
        // A line this long fills an alert many times over.
        let end = raw.char_indices().nth(2000).map_or(raw.len(), |(at, _)| at);
        let (visible, unclosed) = without_comments(&raw[..end]);
        comment = unclosed;
        // Indented code cannot interrupt a paragraph or a list.
        if !open && !listed && (visible.starts_with("    ") || visible.starts_with('\t')) {
            continue;
        }
        let quoted = |letter: char| letter.is_whitespace() || letter == '>';
        let line = visible.trim_start_matches(quoted).trim_end();
        // Definitions of links and notes show nothing where they stand.
        if DEFINITION.is_match(line) {
            continue;
        }
        if line.is_empty() || divides(line) {
            open = false;
            continue;
        }
        let hashes = line.chars().take_while(|letter| *letter == '#').count();
        let after = &line[hashes..];
        let heading =
            (1..=6).contains(&hashes) && (after.is_empty() || after.starts_with([' ', '\t']));
        let item = !heading && ITEM.is_match(line);
        let row = !heading && line.starts_with('|');
        let line: Cow<str> = if heading {
            let after = after.trim_start();
            let closed = after.trim_end_matches('#');
            let closes = closed.is_empty() || closed.ends_with([' ', '\t']);
            Cow::Borrowed(if closes { closed.trim_end() } else { after })
        } else if item {
            ITEM.replace(line, "")
        } else if row {
            let cells = line.trim_matches('|').split('|').map(str::trim);
            let cells: Vec<&str> = cells.filter(|cell| !cell.is_empty()).collect();
            cells.join(" · ").into()
        } else {
            Cow::Borrowed(line)
        };
        let line = inline(&line);
        if line.is_empty() {
            continue;
        }
        length += line.chars().count() + 1;
        match blocks.last_mut() {
            Some(last) if open && !heading && !item && !row => {
                last.text.push(' ');
                last.text.push_str(&line);
            }
            _ => {
                blocks.push(Shown {
                    text: line,
                    heading,
                });
                listed = item;
            }
        }
        open = !heading && !row;
        if length >= enough {
            break;
        }
    }
    let mut text = String::new();
    let mut under_heading = false;
    for block in blocks {
        if !text.is_empty() {
            let ends = text.ends_with(['.', '!', '?', ':', ';', '…']);
            text.push_str(match (ends, under_heading) {
                (true, _) => " ",
                (false, true) => ": ",
                (false, false) => " · ",
            });
        }
        text.push_str(&block.text);
        under_heading = block.heading;
    }
    text
}

/// Plain text on one line within `limit` characters, cut at a word where one is near and never
/// inside a character a reader sees as one, such as a flag (`notificationLine`). Control characters
/// break a toast, and marks that turn or hide text could disguise what a model wrote.
pub fn line(text: &str, limit: usize) -> String {
    let spaced = text.chars().filter_map(|letter| match letter {
        '\u{200b}'
        | '\u{200e}'
        | '\u{200f}'
        | '\u{202a}'..='\u{202e}'
        | '\u{2060}'
        | '\u{2066}'..='\u{2069}'
        | '\u{feff}' => None,
        '\u{2028}' | '\u{2029}' | '\u{e000}' | '\u{e001}' | '\u{fffe}' | '\u{ffff}' => Some(' '),
        letter if letter.is_control() => Some(' '),
        letter => Some(letter),
    });
    let text = one_space(&spaced.collect::<String>());
    if text.chars().count() <= limit {
        return text;
    }
    let mut cut = String::new();
    let mut used = 0;
    for seen in text.graphemes(true) {
        used += seen.chars().count();
        if used > limit.saturating_sub(1) {
            break;
        }
        cut.push_str(seen);
    }
    if let Some(space) = cut.rfind(' ')
        && space > 0
        && cut[space..].chars().count() <= 20
    {
        cut.truncate(space);
    }
    let ends = |letter: char| letter.is_whitespace() || ",;:.·–—-".contains(letter);
    format!("{}…", cut.trim_end_matches(ends))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(markdown: &str) -> String {
        markdown_text(markdown, BODY * 2)
    }

    #[test]
    fn a_reply_reads_as_one_line_of_what_its_reader_sees() {
        let answer = [
            "<!-- visualize:chart -->",
            "## Summary",
            "Notifications now show the **chat title** and the",
            "start of the [reply](https://example.com/a_(b)).",
            "",
            "- `src/lib/notifications.ts` builds the text",
            "1. Run the tests:",
            "   ```bash",
            "   npm test",
            "   ```",
            "2. Check ![the toast](toast.png) on <https://example.com>",
            "",
            "| File | Change |",
            "| --- | :-: |",
            "| a.ts | *new* |",
            "",
            "---",
            "> Quoted ~~old~~ note with an escaped \\*star\\* and `a*b*c`",
        ];
        assert_eq!(
            shown(&answer.join("\n")),
            "Summary: Notifications now show the chat title and the start of the reply. \
             src/lib/notifications.ts builds the text · Run the tests: \
             Check the toast on https://example.com · File · Change · a.ts · new · \
             Quoted old note with an escaped *star* and a*b*c"
        );
    }

    #[test]
    fn identifiers_code_and_references_stay_readable() {
        for (markdown, text) in [
            (
                "Use snake_case_names, `Vec<String>` & __init__ in C#.",
                "Use snake_case_names, Vec<String> & init in C#.",
            ),
            (
                "Press <kbd>Ctrl</kbd>+<b>N</b>,<br>then &amp; 2 &lt; 3",
                "Press Ctrl+N, then & 2 < 3",
            ),
            (
                "<h2>Title</h2> text <svg><path d=\"M0\"/></svg> <script>x</script>",
                "Title text x",
            ),
            (
                "It&#8217;s done &mdash; really &#x1F600; &bogus; &#xD800;",
                "It’s done — really 😀 &bogus;",
            ),
            (
                "Use `<!--` to open a comment.",
                "Use <!-- to open a comment.",
            ),
            ("Before <!-- hidden\nstill hidden --> after", "Before after"),
            ("Intro:\n\n    const code = 1;\n\nOutro.", "Intro: Outro."),
            ("- First\n\n    more about it", "First · more about it"),
            (
                "See [the docs][1].\n\n[1]: https://example.com\n[^n]: A note",
                "See the docs.",
            ),
            ("*One* *two* and _three_ _four_", "One two and three four"),
            ("```ts\nconst hidden = 1;\n```", ""),
            ("Before\n~~~\nstreaming code", "Before"),
            (
                "A \\`tick\\` and `code` \\*here\\*",
                "A `tick` and code *here*",
            ),
        ] {
            assert_eq!(shown(markdown), text, "{markdown}");
        }
        let long: Vec<String> = (0..100).map(|at| format!("Line {at}.")).collect();
        assert!(markdown_text(&long.join("\n\n"), 40).split(' ').count() < 20);
    }

    #[test]
    fn a_line_is_cut_at_a_word() {
        let text = line(&format!("{} {}", "a".repeat(50), "word ".repeat(40)), 80);
        assert!(
            text.chars().count() <= 80 && text.ends_with(" word…"),
            "{text}"
        );
        assert_eq!(line(&"🙂".repeat(100), 10), format!("{}…", "🙂".repeat(9)));
        // Never inside a character a reader sees as one.
        let family = "👨\u{200d}👩\u{200d}👧";
        assert_eq!(line(&family.repeat(30), 10), format!("{family}…"));
        assert_eq!(line(&"🇧🇷".repeat(10), 5), "🇧🇷🇧🇷…");
        assert_eq!(
            line(
                "a\u{202e}b\u{2066}c\u{2069}d\u{200b}e\u{200f}f\u{feff}g",
                80
            ),
            "abcdefg"
        );
        assert_eq!(line("a\0b\u{1f} c d\u{2028}e\u{ffff}f", 80), "a b c d e f");
    }
}
