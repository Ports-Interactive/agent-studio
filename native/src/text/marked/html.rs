//! The HTML marked writes of its tokens, which a text that holds HTML of its own is read through: its
//! tags may begin in one block and end in another.
use super::{Align, Cell, Kind, List, Span, Table, Token, Words, classes::run};
use std::fmt::Write as _;

/// What is written another way than marked does by itself (the `renderer` in markdown.ts).
pub trait Writer {
    /// A block of code, as HTML of its own.
    fn code(&mut self, _info: Option<&str>, _text: &str, _closed: bool) -> Option<String> {
        None
    }

    /// The address of a link to a site, which carries the site's mark.
    fn site(&mut self, _href: &str) -> Option<String> {
        None
    }
}

pub fn html(tokens: &[Token], writer: &mut impl Writer) -> String {
    let mut out = String::new();
    blocks(tokens, writer, &mut out);
    out
}

fn blocks(tokens: &[Token], writer: &mut impl Writer, out: &mut String) {
    for token in tokens {
        match &token.kind {
            Kind::Space | Kind::Definition => {}
            Kind::Code { info, text, closed } => {
                match writer.code(info.as_deref(), text, *closed) {
                    Some(html) => out.push_str(&html),
                    None => code(info.as_deref(), text, out),
                }
            }
            Kind::Heading { depth, words } => {
                let _ = write!(out, "<h{depth}>");
                spans(words, writer, out);
                let _ = writeln!(out, "</h{depth}>");
            }
            Kind::Rule => out.push_str("<hr>\n"),
            Kind::Quote(tokens) => {
                out.push_str("<blockquote>\n");
                blocks(tokens, writer, out);
                out.push_str("</blockquote>\n");
            }
            Kind::List(own) => list(own, writer, out),
            Kind::Html(text) => out.push_str(text),
            Kind::Table(own) => table(own, writer, out),
            Kind::Paragraph(words) => {
                out.push_str("<p>");
                spans(words, writer, out);
                out.push_str("</p>\n");
            }
            Kind::Text(words) => spans(words, writer, out),
            Kind::Checkbox(checked) => checkbox(*checked, out),
        }
    }
}

fn checkbox(checked: bool, out: &mut String) {
    let checked = if checked { "checked=\"\" " } else { "" };
    let _ = write!(out, "<input {checked}disabled=\"\" type=\"checkbox\"> ");
}

fn code(info: Option<&str>, text: &str, out: &mut String) {
    let language = info.and_then(|info| info.split(super::is_space).next());
    match language.filter(|language| !language.is_empty()) {
        Some(language) => {
            out.push_str("<pre><code class=\"language-");
            escape(language, out);
            out.push_str("\">");
        }
        None => out.push_str("<pre><code>"),
    }
    escape_all(text.strip_suffix('\n').unwrap_or(text), out);
    out.push_str("\n</code></pre>\n");
}

fn list(list: &List, writer: &mut impl Writer, out: &mut String) {
    let tag = if list.ordered { "ol" } else { "ul" };
    if list.ordered && list.start != 1 {
        let _ = writeln!(out, "<{tag} start=\"{}\">", list.start);
    } else {
        let _ = writeln!(out, "<{tag}>");
    }
    for item in &list.items {
        out.push_str("<li>");
        blocks(&item.tokens, writer, out);
        out.push_str("</li>\n");
    }
    let _ = writeln!(out, "</{tag}>");
}

fn table(table: &Table, writer: &mut impl Writer, out: &mut String) {
    let mut row = |tag: &str, cells: &[Cell], out: &mut String| {
        out.push_str("<tr>\n");
        for (cell, align) in cells.iter().zip(&table.align) {
            let _ = match align {
                Align::None => write!(out, "<{tag}>"),
                Align::Left => write!(out, "<{tag} align=\"left\">"),
                Align::Center => write!(out, "<{tag} align=\"center\">"),
                Align::Right => write!(out, "<{tag} align=\"right\">"),
            };
            spans(cell, writer, out);
            let _ = writeln!(out, "</{tag}>");
        }
        out.push_str("</tr>\n");
    };
    out.push_str("<table>\n<thead>\n");
    row("th", &table.head, out);
    out.push_str("</thead>\n");
    if !table.rows.is_empty() {
        out.push_str("<tbody>");
        for cells in &table.rows {
            row("td", cells, out);
        }
        out.push_str("</tbody>");
    }
    out.push_str("</table>\n");
}

fn spans(words: &Words, writer: &mut impl Writer, out: &mut String) {
    if let Some(checked) = words.checkbox {
        checkbox(checked, out);
    }
    inline(&words.spans, writer, out);
}

fn within(tag: &str, spans: &[Span], writer: &mut impl Writer, out: &mut String) {
    let _ = write!(out, "<{tag}>");
    inline(spans, writer, out);
    let _ = write!(out, "</{tag}>");
}

fn inline(spans: &[Span], writer: &mut impl Writer, out: &mut String) {
    for span in spans {
        match span {
            Span::Text { text, raw: true } | Span::Html(text) => out.push_str(text),
            Span::Text { text, .. } => escape(text, out),
            Span::Escape(c) => escape(c.encode_utf8(&mut [0; 4]), out),
            Span::Strong(spans) => within("strong", spans, writer, out),
            Span::Emphasis(spans) => within("em", spans, writer, out),
            Span::Deleted(spans) => within("del", spans, writer, out),
            Span::Code(text) => {
                out.push_str("<code>");
                escape_all(text, out);
                out.push_str("</code>");
            }
            Span::Break => out.push_str("<br>"),
            Span::Image => out.push_str("<img>"),
            Span::Link { href, title, spans } => {
                let site = writer.site(href);
                out.push_str("<a href=\"");
                match &site {
                    Some(address) => escape_all(address, out),
                    None => address(href, out),
                }
                if let Some(title) = title {
                    out.push_str("\" title=\"");
                    match site {
                        Some(_) => escape_all(title, out),
                        None => escape(title, out),
                    }
                }
                out.push_str("\">");
                if site.is_some() {
                    out.push_str("<span class=\"link-mark\"></span>");
                }
                inline(spans, writer, out);
                out.push_str("</a>");
            }
        }
    }
}

/// `cleanUrl`: the address with what none may hold written in its place, `%` left alone.
fn address(href: &str, out: &mut String) {
    for c in href.chars() {
        if c.is_ascii_alphanumeric() || ";,/?:@&=+$-_.!~*'()#%".contains(c) {
            out.push(c);
            continue;
        }
        for b in c.encode_utf8(&mut [0; 4]).bytes() {
            let _ = write!(out, "%{b:02X}");
        }
    }
}

fn escaped(c: char, out: &mut String) -> bool {
    out.push_str(match c {
        '<' => "&lt;",
        '>' => "&gt;",
        '"' => "&quot;",
        '\'' => "&#39;",
        _ => return false,
    });
    true
}

fn escape_all(text: &str, out: &mut String) {
    for c in text.chars() {
        if c == '&' {
            out.push_str("&amp;");
        } else if !escaped(c, out) {
            out.push(c);
        }
    }
}

/// `escapeHtmlEntities`, which leaves the entities a text holds.
fn escape(text: &str, out: &mut String) {
    for (at, c) in text.char_indices() {
        if c == '&' && entity(&text[at..]).is_none() {
            out.push_str("&amp;");
        } else if !escaped(c, out) {
            out.push(c);
        }
    }
}

/// `&(#\d{1,7}|#[Xx][a-fA-F0-9]{1,6}|\w+);` at the start of `text`, without its ends.
pub fn entity(text: &str) -> Option<&str> {
    let bytes = text.as_bytes();
    let (from, end) = match (bytes.get(1), bytes.get(2)) {
        (Some(b'#'), Some(b'x' | b'X')) => (3, run(bytes, 3, |b| b.is_ascii_hexdigit()).min(9)),
        (Some(b'#'), _) => (2, run(bytes, 2, |b| b.is_ascii_digit()).min(9)),
        _ => {
            let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
            (1, run(bytes, 1, word))
        }
    };
    (end > from && bytes.get(end) == Some(&b';')).then(|| &text[1..end])
}
