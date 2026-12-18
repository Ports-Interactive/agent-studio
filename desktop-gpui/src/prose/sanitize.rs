//! Only inert presentation survives HTML in a message. Disabling HTML parsing
//! entirely would let GFM turn a URL inside an <img> or a script into a link,
//! which would in turn ask the host for that origin's favicon.
use super::links;
use gpui_kit::base::markdown_ast::{self as ast, Node};
use html5ever::tokenizer::{
    BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer,
};

/// Runs on GPUI's Markdown parser, before definitions and link marks resolve.
pub(super) fn filter(root: &mut Node, source: &str) -> bool {
    // GPUI normally re-parses only the last block when a stream grows.
    // Raw HTML blocks have no source span, a dropped element may still be
    // open, and reference definitions can affect earlier or later blocks.
    let html_tail = matches!(root.children().and_then(|c| c.last()), Some(Node::Html(_)));
    let mut hidden = Hidden::default();
    visit(root, source, &mut hidden, &mut Partial::default());
    html_tail || hidden.scope.is_some() || hidden.has_definitions || hidden.open_markup
}

fn visit(node: &mut Node, source: &str, hidden: &mut Hidden, partial: &mut Partial) -> bool {
    if let Node::Html(raw) = node {
        raw.value = html(&raw.value, hidden);
        return !raw.value.is_empty();
    }
    if hidden.scope.is_some() && node.children().is_none() {
        return false;
    }
    match node {
        Node::Image(_) | Node::ImageReference(_) => return false,
        Node::Definition(_) => hidden.has_definitions = true,
        Node::Text(text) => {
            let written = text
                .position
                .as_ref()
                .and_then(|pos| source.get(pos.start.offset..pos.end.offset))
                .unwrap_or(&text.value);
            partial.scan(written);
            return true;
        }
        Node::Code(code) => {
            // Don't let entity expansion turn an unrecognized language label
            // into a shell or another highlighted language.
            if let Some(lang) = &code.lang {
                let written = code
                    .position
                    .as_ref()
                    .and_then(|pos| source.get(pos.start.offset..pos.end.offset))
                    .and_then(|raw| raw.lines().next())
                    .and_then(|line| {
                        line.trim_start_matches([' ', '\x60', '~'])
                            .split_whitespace()
                            .next()
                    });
                if written != Some(lang.as_str()) {
                    code.lang = None;
                }
            }
            return true;
        }
        Node::Link(_) | Node::LinkReference(_) if partial.in_markup() => {
            // A streaming image or a malformed tag can be split into plain
            // text + an autolink. Leave the label readable, without a mark.
            *node = Node::Text(ast::Text {
                value: node.to_string(),
                position: node.position().cloned(),
            });
            return true;
        }
        _ => {}
    }
    let local = matches!(
        node,
        Node::Paragraph(_) | Node::Heading(_) | Node::TableCell(_)
    );
    if let Some(children) = node.children_mut() {
        let mut inner = Partial::default();
        let partial = if local { &mut inner } else { partial };
        children.retain_mut(|child| visit(child, source, hidden, partial));
        if local {
            hidden.open_markup = partial.in_markup();
        }
        // Do not decorate links whose only label was a removed image.
        return !children.is_empty() || matches!(node, Node::TableCell(_));
    }
    true
}

/// Watch the preceding plain text of this paragraph for an incomplete tag
/// or image. Full tags, images, inline code and fences have their own nodes.
#[derive(Default)]
struct Partial {
    tag: bool,
    quote: Option<u8>,
    alt: usize,
    destination: usize,
}
impl Partial {
    fn in_markup(&self) -> bool {
        self.tag || self.alt > 0 || self.destination > 0
    }
    fn scan(&mut self, text: &str) {
        let mut chars = text.bytes().peekable();
        while let Some(byte) = chars.next() {
            if self.tag {
                if self.quote == Some(byte) {
                    self.quote = None;
                } else if self.quote.is_none() {
                    match byte {
                        b'\'' | b'"' => self.quote = Some(byte),
                        b'>' => self.tag = false,
                        _ => {}
                    }
                }
                continue;
            }
            match byte {
                b'\\' => {
                    chars.next();
                }
                b'<' if chars
                    .peek()
                    .is_some_and(|next| next.is_ascii_alphabetic() || *next == b'!') =>
                {
                    self.tag = true
                }
                b'!' if chars.peek() == Some(&b'[') => {
                    chars.next();
                    self.alt += 1;
                }
                b'[' if self.alt > 0 => self.alt += 1,
                b']' => {
                    // A streamed link can wrap a removed image, leaving just
                    // its closing bracket and partial destination in text.
                    self.alt = self.alt.saturating_sub(1);
                    if self.alt == 0 && chars.peek() == Some(&b'(') {
                        chars.next();
                        self.destination = 1;
                    }
                }
                b'(' if self.destination > 0 => self.destination += 1,
                b')' if self.destination > 0 => self.destination -= 1,
                _ => {}
            }
        }
    }
}

#[derive(Default)]
struct Hidden {
    // Inline HTML is split into separate Markdown nodes. Keep the suppression
    // state until the matching close, even across formatting or a blank line.
    scope: Option<(String, usize)>,
    has_definitions: bool,
    open_markup: bool,
}

fn html(raw: &str, hidden: &mut Hidden) -> String {
    let mut input = BufferQueue::default();
    input.push_back(raw.into());
    let mut tokenizer = Tokenizer::new(
        Presentation {
            out: String::with_capacity(raw.len()),
            hidden,
        },
        Default::default(),
    );
    let _ = tokenizer.feed(&mut input);
    tokenizer.end();
    tokenizer.sink.out
}

struct Presentation<'a> {
    out: String,
    hidden: &'a mut Hidden,
}

impl TokenSink for Presentation<'_> {
    type Handle = ();
    fn process_token(&mut self, token: Token, _: u64) -> TokenSinkResult<()> {
        match token {
            Token::TagToken(tag) => self.tag(tag),
            Token::CharacterTokens(text) if self.hidden.scope.is_none() => {
                self.escape(&text);
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

impl Presentation<'_> {
    fn escape(&mut self, text: &str) {
        for ch in text.chars() {
            match ch {
                '&' => self.out.push_str("&amp;"),
                '<' => self.out.push_str("&lt;"),
                '>' => self.out.push_str("&gt;"),
                '"' => self.out.push_str("&quot;"),
                _ => self.out.push(ch),
            }
        }
    }

    fn tag(&mut self, tag: Tag) {
        let name = tag.name.as_ref();
        let end = tag.kind == TagKind::EndTag;
        if let Some((scope, depth)) = &mut self.hidden.scope {
            if name == scope {
                if end && *depth == 1 {
                    self.hidden.scope = None;
                } else if end {
                    *depth -= 1;
                } else if !tag.self_closing {
                    *depth += 1;
                }
            }
            return;
        }
        if matches!(
            name,
            "script"
                | "style"
                | "template"
                | "iframe"
                | "noscript"
                | "object"
                | "svg"
                | "math"
                | "textarea"
                | "title"
                | "head"
                | "xmp"
                | "noembed"
        ) {
            if !end && !(tag.self_closing && matches!(name, "svg" | "math")) {
                self.hidden.scope = Some((name.to_owned(), 1));
            }
            return;
        }
        if !matches!(
            name,
            "p" | "br"
                | "strong"
                | "em"
                | "del"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "ul"
                | "ol"
                | "li"
                | "blockquote"
                | "pre"
                | "code"
                | "span"
                | "table"
                | "thead"
                | "tbody"
                | "tr"
                | "th"
                | "td"
                | "a"
                | "hr"
                | "input"
        ) {
            return;
        }
        if name == "input"
            && (end
                || !tag.attrs.iter().any(|a| {
                    a.name.local.as_ref() == "type" && a.value.eq_ignore_ascii_case("checkbox")
                }))
        {
            return;
        }
        self.out.push('<');
        if end {
            self.out.push('/');
        }
        self.out.push_str(name);
        if !end {
            if name == "input" {
                self.out.push_str(" type=\"checkbox\" disabled");
            }
            for attr in tag.attrs {
                let key = attr.name.local.as_ref();
                let text = attr.value.as_ref();
                let value = match (name, key) {
                    ("a", "href") => links::address(text),
                    ("a", "title") => Some(text.to_owned()),
                    ("ol", "start") if text.parse::<i64>().is_ok() => Some(text.to_owned()),
                    ("td" | "th", "align") if matches!(text, "left" | "right" | "center") => {
                        Some(text.to_owned())
                    }
                    ("input", "checked") => Some("checked".into()),
                    _ => None,
                };
                if let Some(value) = value {
                    self.out.push(' ');
                    self.out.push_str(key);
                    self.out.push_str("=\"");
                    self.escape(&value);
                    self.out.push('"');
                }
            }
        }
        self.out.push('>');
    }
}

#[cfg(test)]
mod tests {
    use super::{Hidden, Node, filter, html};

    fn parsed(text: &str) -> Node {
        let mut tree = markdown::to_mdast(text, &markdown::ParseOptions::gfm()).unwrap();
        filter(&mut tree, text);
        tree
    }

    fn links(node: &Node) -> usize {
        usize::from(matches!(node, Node::Link(_) | Node::LinkReference(_)))
            + node
                .children()
                .into_iter()
                .flatten()
                .map(links)
                .sum::<usize>()
    }

    #[test]
    fn only_inert_html_and_web_links_survive() {
        let raw = r#"<p style="position:absolute" onclick="oops()">Hello <strong>world</strong> &lt;img&gt;.<img src="https://leak.invalid/"><a href="javascript&#58;alert(1)">a</a><a href="https://example.org/?a=x&amp;b=y">b</a><a href="data:text/html,abc" class="code-run">c</a><input type=text><input type=checkbox checked oninput="oops()"><svg onload="oops()"><text>hidden</text></svg><script>alert(1)</script><style>bad</style><iframe>bad</iframe></p>"#;
        assert_eq!(
            html(raw, &mut Hidden::default()),
            r#"<p>Hello <strong>world</strong> &lt;img&gt;.<a>a</a><a href="https://example.org/?a=x&amp;b=y">b</a><a>c</a><input type="checkbox" disabled checked="checked"></p>"#
        );
    }

    #[test]
    fn neither_images_nor_partial_tags_can_request_icons() {
        for input in [
            "Before ![secret](https://leak.invalid/file.png) after.",
            "[![alt](https://leak.invalid/a)](https://leak.invalid/nowhere)",
            "![photo][pic]\n\n[pic]: https://leak.invalid/a",
            "<img src=\"https://leak.invalid/second\" onerror=\"evil()\">",
            "text <script>https://leak.invalid/second</script> more",
            "text <iFrame>look [here](https://leak.invalid/)</iframe> more",
            "<picture><source srcset='https://leak.invalid/third 2x'></picture>",
            "<button class=\"code-run\" data-shell=\"cmd\">Fake command</button>",
        ] {
            for (end, _) in input.char_indices().chain([(input.len(), ' ')]) {
                let text = &input[..end];
                assert_eq!(links(&parsed(text)), 0, "{text}");
            }
        }
        let prose = parsed(
            "Visit <https://travel.example> and https://alerts.example or [here][guide].\n\n[guide]: https://travel.example/notes",
        );
        assert_eq!(links(&prose), 3);
    }

    #[test]
    fn only_cross_block_filters_and_reference_definitions_need_stream_context() {
        for (text, expected) in [
            ("Updated answer\n\n~~~powershell\nWrite-Output", false),
            ("Visit [our guide](https://fixture.example)", false),
            ("Before <script>\n\ncontent", true),
            ("Before <script>hidden</script> after", false),
            ("<img src=\"https://leak.invalid", true),
            ("Use [this][ref].\n\n[ref]: https://fixture.example/", true),
        ] {
            let mut tree = markdown::to_mdast(text, &markdown::ParseOptions::gfm()).unwrap();
            assert_eq!(filter(&mut tree, text), expected, "{text}");
        }
    }

    #[test]
    fn raw_code_stays_literal_and_entity_labels_have_no_language() {
        let body = "<img src=\"https://leak.invalid/second\" onerror=\"evil()\">";
        let tree = parsed(&format!("~~~b&#97;sh\n{body}\n~~~"));
        let Node::Code(code) = &tree.children().unwrap()[0] else {
            panic!()
        };
        assert_eq!(code.value, body);
        assert!(code.lang.is_none());
        let ordinary = parsed("  ~~~pwsh details\necho hello\n  ~~~");
        let Node::Code(code) = &ordinary.children().unwrap()[0] else {
            panic!()
        };
        assert_eq!(code.lang.as_deref(), Some("pwsh"));
    }
}
