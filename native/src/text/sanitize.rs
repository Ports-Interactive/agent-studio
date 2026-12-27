//! A text that holds HTML of its own, read as 1.x reads it: marked writes the page, a browser's parser
//! makes its elements, and DOMPurify leaves those a reply may have (`sanitizeMarkdown` in markdown.ts).
//! What it takes away leaves its text, but for scripts, styles and the like.
use super::{
    links,
    marked::{self, Token, html::Writer},
    tree::{
        Block, Builder, Cell, Code, Inline, LineKind, Lines, Link, List, Object, Style, Table,
        flush,
    },
};
use html5ever::{
    Attribute, ExpandedName, QualName, parse_document,
    tendril::{StrTendril, TendrilSink},
    tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink},
};
use std::{borrow::Cow, sync::Arc};

/// The elements a reply may have.
const ALLOWED: &str = "p br strong em del h1 h2 h3 h4 h5 h6 ul ol li blockquote pre code span table \
                       thead tbody tr th td a hr input";
/// Those that go with all that is in them.
const FORBIDDEN: &str = "annotation-xml audio colgroup desc foreignobject head iframe math mi mn mo \
                         ms mtext noembed noframes noscript plaintext script selectedcontent style \
                         svg template title video xmp";

pub fn blocks(tokens: &[Token], builder: &mut Builder) -> Vec<Block> {
    // A mark no text can hold stands for each block of code until the page is read.
    let mut writer = Marking {
        mark: format!("studio-code-{}-", uuid::Uuid::new_v4().simple()),
        builder,
        code: Vec::new(),
    };
    let page = marked::html::html(tokens, &mut writer);
    let nodes = parse_document(Nodes::new(), Default::default()).one(page);
    let mut reading = Reading {
        nodes: &nodes,
        mark: &writer.mark,
        code: writer.code,
        lines: Lines::new(),
        blocks: Vec::new(),
        links: Vec::new(),
        chips: 0,
        shown: Shown::default(),
    };
    reading.children(0, Style::default());
    reading.flush();
    reading.blocks
}

struct Marking<'a> {
    mark: String,
    builder: &'a mut Builder,
    code: Vec<Option<Block>>,
}

impl Writer for Marking<'_> {
    fn code(&mut self, info: Option<&str>, text: &str, closed: bool) -> Option<String> {
        let block = self.builder.code(info, text, closed);
        self.code.push(Some(block));
        Some(format!("{}{};\n", self.mark, self.code.len() - 1))
    }

    fn site(&mut self, href: &str) -> Option<String> {
        links::site(href).map(|site| site.address.to_string())
    }
}

/// Reads the elements that stay as blocks and lines.
struct Reading<'a> {
    nodes: &'a Nodes,
    mark: &'a str,
    code: Vec<Option<Block>>,
    lines: Lines,
    blocks: Vec<Block>,
    /// Every link so far, which a style names by its number.
    links: Vec<Link>,
    /// How many chips there are so far, which a style names by their numbers too.
    chips: u32,
    shown: Shown,
}

/// The numbers the links and chips of the page have in the lines being read.
#[derive(Default)]
struct Shown {
    links: Vec<(u32, u32)>,
    chips: Vec<(u32, u32)>,
}

/// The number `number` goes by in `known`, which is `new` where it stands there for the first time.
fn known_as(known: &mut Vec<(u32, u32)>, number: u32, new: impl FnOnce() -> u32) -> u32 {
    if let Some((_, own)) = known.iter().find(|(known, _)| *known == number) {
        return *own;
    }
    let own = new();
    known.push((number, own));
    own
}

impl<'a> Reading<'a> {
    fn children(&mut self, node: usize, style: Style) {
        let nodes: &'a Nodes = self.nodes;
        for child in &nodes.0[node].children {
            self.node(*child, style);
        }
    }

    /// Ends the lines so far, which leaves the links and chips around them open for the next.
    fn flush(&mut self) {
        flush(&mut self.lines, &mut self.blocks);
        self.shown = Shown::default();
    }

    /// The blocks within `node`, apart from those around it.
    fn within(&mut self, node: usize, style: Style) -> Vec<Block> {
        self.flush();
        let before = std::mem::take(&mut self.blocks);
        self.children(node, style);
        self.flush();
        std::mem::replace(&mut self.blocks, before)
    }

    /// `style` as the lines have it, whose links and chips have numbers of their own.
    fn own(&mut self, style: Style) -> Style {
        let Self {
            lines,
            shown,
            links,
            ..
        } = self;
        let link = style.link.map(|link| {
            let new = || lines.add_link(links[link as usize].clone());
            known_as(&mut shown.links, link, new)
        });
        let code = style.code.map(|chip| {
            let new = || lines.add_chip();
            known_as(&mut shown.chips, chip, new)
        });
        Style {
            link,
            code,
            ..style
        }
    }

    fn node(&mut self, number: usize, style: Style) {
        let nodes: &'a Nodes = self.nodes;
        let (name, attributes) = match &nodes.0[number].data {
            Data::Text(text) => return self.text(text, style),
            Data::Element(name, attributes) => (&*name.local, attributes),
            Data::Other => return self.children(number, style),
        };
        let has = |list: &str| list.split(' ').any(|own| own == name);
        if has(FORBIDDEN) {
            return;
        }
        if !has(ALLOWED) {
            return self.children(number, style);
        }
        let attribute = |name: &str| {
            let own = attributes.iter().find(|own| &*own.name.local == name);
            own.map(|own| own.value.to_string())
        };
        match name {
            "br" => {
                let style = self.own(style);
                self.lines.line_break(style);
            }
            "strong" => self.children(number, style.strong()),
            "em" => self.children(number, style.emphasis()),
            "del" => self.children(number, style.deleted()),
            "code" => {
                self.chips += 1;
                let style = style.code(self.chips);
                let before = (self.blocks.len(), self.lines.size());
                self.children(number, style);
                if before == (self.blocks.len(), self.lines.size()) {
                    let style = self.own(style);
                    self.lines.empty_chip(style);
                }
            }
            "a" => {
                let href = attribute("href").unwrap_or_default();
                let marked = self.is_mark(nodes.0[number].children.first());
                let site = links::site(&href);
                let link = Link {
                    address: site.as_ref().map(|site| site.address.clone()),
                    title: attribute("title")
                        .filter(|title| !title.is_empty())
                        .map(Into::into),
                    site: site.filter(|_| marked).map(|site| site.origin),
                    within: links::memory(&href),
                };
                self.links.push(link);
                let style = style.link(self.links.len() as u32 - 1);
                if marked {
                    let style = self.own(style);
                    self.lines.object(Object::Mark, style);
                }
                self.children(number, style);
            }
            "input" => {
                if attribute("type").is_some_and(|kind| kind.eq_ignore_ascii_case("checkbox")) {
                    let checked = attribute("checked").is_some();
                    let style = self.own(style);
                    self.lines.object(Object::Checkbox(checked), style);
                }
            }
            "hr" => self.block(Block::Rule),
            "pre" => {
                let text = nodes.text(number);
                if text.contains(self.mark) {
                    return self.children(number, style);
                }
                // The line's end right after the tag is no part of it, nor is the last one.
                let text = text.strip_suffix('\n').unwrap_or(&text).to_owned();
                self.block(Block::Code(Arc::new(Code {
                    label: Default::default(),
                    language: None,
                    text: text.into(),
                    controls: false,
                    shell: None,
                    colors: Default::default(),
                })));
            }
            "blockquote" => {
                let within = self.within(number, style);
                self.blocks.push(Block::Quote(within));
            }
            "ul" | "ol" => {
                let list = self.list(number, name == "ol", attribute("start"), style);
                self.blocks.push(Block::List(list));
            }
            "li" => {
                // One that stands in no list has a mark of its own all the same.
                let item = self.within(number, style);
                self.blocks.push(Block::List(List {
                    ordered: false,
                    start: 1,
                    items: vec![item],
                }));
            }
            "table" => {
                self.flush();
                let mut table = Table::default();
                self.rows(number, style, &mut table);
                self.blocks.push(Block::Table(table));
            }
            "p" => self.lined(number, LineKind::Paragraph, style),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let depth = name.as_bytes()[1] - b'0';
                self.lined(number, LineKind::Heading(depth), style);
            }
            _ => self.children(number, style),
        }
    }

    fn is_mark(&self, node: Option<&usize>) -> bool {
        let data = node.map(|node| &self.nodes.0[*node].data);
        matches!(data, Some(Data::Element(name, attributes)) if &*name.local == "span"
            && attributes.iter().any(|own| &*own.value == "link-mark"))
    }

    fn block(&mut self, block: Block) {
        self.flush();
        self.blocks.push(block);
    }

    /// Text, with the blocks of code whose marks stand in it.
    fn text(&mut self, text: &str, style: Style) {
        let mut rest = text;
        while let Some((before, after)) = rest.split_once(self.mark) {
            let own = self.own(style);
            self.lines.text(before, own);
            let (number, after) = after.split_once(';').unwrap_or((after, ""));
            let code = number.parse::<usize>().ok();
            let code = code.and_then(|number| self.code.get_mut(number)?.take());
            if let Some(block) = code {
                self.block(block);
            }
            rest = after;
        }
        if !rest.is_empty() {
            let own = self.own(style);
            self.lines.text(rest, own);
        }
    }

    /// A paragraph or a heading. HTML may put blocks into one, between which its lines go on.
    fn lined(&mut self, node: usize, kind: LineKind, style: Style) {
        let within = self.within(node, style);
        if within.is_empty() {
            return self
                .blocks
                .push(Block::Lines(kind, Arc::new(Inline::default())));
        }
        for block in within {
            self.blocks.push(match block {
                Block::Lines(LineKind::Bare, text) => Block::Lines(kind, text),
                block => block,
            });
        }
    }

    fn list(&mut self, node: usize, ordered: bool, start: Option<String>, style: Style) -> List {
        let mut items = Vec::new();
        let nodes: &'a Nodes = self.nodes;
        for child in &nodes.0[node].children {
            let is_item = matches!(&nodes.0[*child].data,
                Data::Element(name, _) if &*name.local == "li");
            let item = match is_item {
                true => self.within(*child, style),
                false => {
                    self.flush();
                    let before = std::mem::take(&mut self.blocks);
                    self.node(*child, style);
                    self.flush();
                    let own = std::mem::replace(&mut self.blocks, before);
                    if own.is_empty() {
                        continue;
                    }
                    own
                }
            };
            items.push(item);
        }
        List {
            ordered,
            start: start
                .and_then(|start| start.trim().parse().ok())
                .unwrap_or(1),
            items,
        }
    }

    fn rows(&mut self, node: usize, style: Style, table: &mut Table) {
        let nodes: &'a Nodes = self.nodes;
        for child in &nodes.0[node].children {
            let Data::Element(name, _) = &nodes.0[*child].data else {
                continue;
            };
            match &*name.local {
                "tr" => {
                    table.rows.push(Vec::new());
                    self.rows(*child, style, table);
                }
                "th" | "td" => {
                    let heads = &*name.local == "th";
                    let blocks = self.within(*child, style);
                    if let Some(row) = table.rows.last_mut() {
                        row.push(Cell { heads, blocks });
                    }
                }
                name if FORBIDDEN.split(' ').any(|own| own == name) => {}
                _ => self.rows(*child, style, table),
            }
        }
    }
}

/// The page's nodes by number, the page itself first.
struct Nodes(Vec<Node>);

struct Node {
    data: Data,
    parent: Option<usize>,
    children: Vec<usize>,
}

enum Data {
    Element(QualName, Vec<Attribute>),
    Text(String),
    /// The page, and what shows nothing.
    Other,
}

impl Nodes {
    fn new() -> Self {
        let mut nodes = Self(Vec::new());
        nodes.add(Data::Other);
        nodes
    }

    fn add(&mut self, data: Data) -> usize {
        self.0.push(Node {
            data,
            parent: None,
            children: Vec::new(),
        });
        self.0.len() - 1
    }

    /// All the text within a node.
    fn text(&self, node: usize) -> String {
        match &self.0[node].data {
            Data::Text(text) => text.clone(),
            _ => {
                let children = self.0[node].children.iter();
                children.map(|child| self.text(*child)).collect()
            }
        }
    }

    fn detach(&mut self, node: usize) {
        if let Some(parent) = self.0[node].parent.take() {
            self.0[parent].children.retain(|child| *child != node);
        }
    }

    /// Puts something at a place among the children of `parent`. Text goes on with the text before.
    fn insert(&mut self, parent: usize, at: usize, child: NodeOrText<usize>) {
        let node = match child {
            NodeOrText::AppendNode(node) => node,
            NodeOrText::AppendText(text) => {
                let before = at.checked_sub(1).map(|at| self.0[parent].children[at]);
                if let Some(before) = before
                    && let Data::Text(own) = &mut self.0[before].data
                {
                    return own.push_str(&text);
                }
                self.add(Data::Text(text.into()))
            }
        };
        self.detach(node);
        self.0[node].parent = Some(parent);
        let at = at.min(self.0[parent].children.len());
        self.0[parent].children.insert(at, node);
    }
}

impl TreeSink for Nodes {
    type Handle = usize;
    type Output = Self;

    fn finish(self) -> Self {
        self
    }

    fn parse_error(&mut self, _: Cow<'static, str>) {}

    fn get_document(&mut self) -> usize {
        0
    }

    fn elem_name<'a>(&'a self, node: &'a usize) -> ExpandedName<'a> {
        match &self.0[*node].data {
            Data::Element(name, _) => name.expanded(),
            _ => unreachable!("only elements are asked for a name"),
        }
    }

    fn create_element(&mut self, name: QualName, own: Vec<Attribute>, _: ElementFlags) -> usize {
        self.add(Data::Element(name, own))
    }

    fn create_comment(&mut self, _: StrTendril) -> usize {
        self.add(Data::Other)
    }

    fn create_pi(&mut self, _: StrTendril, _: StrTendril) -> usize {
        self.add(Data::Other)
    }

    fn append(&mut self, parent: &usize, child: NodeOrText<usize>) {
        let end = self.0[*parent].children.len();
        self.insert(*parent, end, child);
    }

    fn append_based_on_parent_node(
        &mut self,
        element: &usize,
        previous: &usize,
        child: NodeOrText<usize>,
    ) {
        if self.0[*element].parent.is_some() {
            self.append_before_sibling(element, child);
        } else {
            self.append(previous, child);
        }
    }

    fn append_doctype_to_document(&mut self, _: StrTendril, _: StrTendril, _: StrTendril) {}

    fn get_template_contents(&mut self, target: &usize) -> usize {
        *target
    }

    fn same_node(&self, one: &usize, other: &usize) -> bool {
        one == other
    }

    fn set_quirks_mode(&mut self, _: QuirksMode) {}

    fn append_before_sibling(&mut self, sibling: &usize, child: NodeOrText<usize>) {
        let Some(parent) = self.0[*sibling].parent else {
            return;
        };
        let at = self.0[parent]
            .children
            .iter()
            .position(|own| own == sibling);
        self.insert(parent, at.unwrap_or_default(), child);
    }

    fn add_attrs_if_missing(&mut self, target: &usize, attributes: Vec<Attribute>) {
        if let Data::Element(_, own) = &mut self.0[*target].data {
            for attribute in attributes {
                if own.iter().all(|own| own.name != attribute.name) {
                    own.push(attribute);
                }
            }
        }
    }

    fn remove_from_parent(&mut self, target: &usize) {
        self.detach(*target);
    }

    fn reparent_children(&mut self, node: &usize, parent: &usize) {
        for child in std::mem::take(&mut self.0[*node].children) {
            self.0[child].parent = Some(*parent);
            self.0[*parent].children.push(child);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::tree::{Artifacts, holds_html},
        *,
    };
    use serde_json::Value;

    /// What a text shows, in a few letters: `p(…)` for a paragraph, `b(…)` for strong text within it.
    fn told(blocks: &[Block]) -> String {
        let told = blocks.iter().map(|block| match block {
            Block::Lines(kind, text) => {
                let name = match kind {
                    LineKind::Paragraph => "p".to_owned(),
                    LineKind::Heading(depth) => format!("h{depth}"),
                    LineKind::Bare => "t".to_owned(),
                };
                format!("{name}({})", lines(text))
            }
            Block::Rule => "rule".to_owned(),
            Block::Quote(within) => format!("quote({})", told(within)),
            Block::List(list) => {
                let items: Vec<_> = list.items.iter().map(|item| told(item)).collect();
                let name = if list.ordered { "numbers" } else { "list" };
                format!("{name}({})", items.join(", "))
            }
            Block::Table(table) => {
                let cell = |cell: &Cell| told(&cell.blocks);
                let row = |row: &Vec<Cell>| row.iter().map(cell).collect::<Vec<_>>().join("|");
                let rows: Vec<_> = table.rows.iter().map(row).collect();
                format!("table({})", rows.join("/"))
            }
            Block::Code(code) => format!("code({})", code.text),
            Block::Card(card) => format!("card({})", card.title),
        });
        told.collect::<Vec<_>>().join(" ")
    }

    fn lines(text: &Inline) -> String {
        let mut from = 0;
        let spans = text.spans.iter().map(|span| {
            let own = &text.text[std::mem::replace(&mut from, span.end)..span.end];
            let mut own = own.replace('\u{fffc}', "*");
            for (is_so, name) in [
                (span.style.weight == Some(600), "b"),
                (span.style.emphasis, "i"),
                (span.style.deleted.is_some(), "s"),
                (span.style.code.is_some(), "c"),
                (span.style.link.is_some(), "a"),
            ] {
                if is_so {
                    own = format!("{name}({own})");
                }
            }
            own
        });
        spans.collect()
    }

    fn read(text: &str) -> String {
        told(&Builder::new(Artifacts::Code).blocks(&marked::lex(text)))
    }

    #[test]
    fn a_text_reads_the_same_with_a_page_between_and_without() {
        let cases: Vec<Value> = serde_json::from_str(include_str!("marked/cases.json")).unwrap();
        let mut count = 0;
        for case in &cases {
            let text = case["text"].as_str().unwrap();
            let tokens = marked::lex(text);
            if holds_html(&tokens) {
                continue;
            }
            let quick = Builder::new(Artifacts::Cards).blocks(&tokens);
            let whole = blocks(&tokens, &mut Builder::new(Artifacts::Cards));
            assert_eq!(told(&quick), told(&whole), "{text:?}");
            assert_eq!(quick, whole, "{text:?}");
            count += 1;
        }
        assert!(count > 100, "{count}");
    }

    #[test]
    fn html_shows_as_far_as_a_reply_may_hold_it() {
        for (text, shown) in [
            // What a reply may not have leaves its words, but for what is no words at all.
            (
                "Press <kbd>Ctrl</kbd>, H<sub>2</sub>O",
                "p(Press Ctrl, H2O)",
            ),
            ("a <script>alert(1)</script>b", "p(a b)"),
            ("<style>p { color: red }</style>\n\nb", "p(b)"),
            ("<img src=x onerror=alert(1)> b", "p(b)"),
            (
                "<details><summary>More</summary>\n\ntext\n\n</details>",
                "t(More) p(text)",
            ),
            // What it may have stays.
            ("a <strong>b <em>c</em></strong> d", "p(a b(b )i(b(c)) d)"),
            ("a <strong>b", "p(a b(b))"),
            ("one<br>two<br/>three", "p(one\ntwo\nthree)"),
            ("<h2>Head <code>x</code></h2>", "h2(Head c(x))"),
            ("<ul><li>one</li><li>two</li></ul>", "list(t(one), t(two))"),
            ("<ol start=\"3\"><li>one</li></ol>", "numbers(t(one))"),
            (
                "<table><tr><th>a</th><td>b</td></tr></table>",
                "table(t(a)|t(b))",
            ),
            ("<pre>a\n  b</pre>", "code(a\n  b)"),
            ("<blockquote>\n\n**a**\n\n</blockquote>", "quote(p(b(a)))"),
            // A link that opens no page is its words alone, whatever it says it is.
            ("<a href=\"javascript:alert(1)\">a</a>", "p(a(a))"),
            ("<a href=\"https://example.com\">a</a>", "p(a(a))"),
            // One the text itself holds in HTML has no mark; Markdown's own has.
            ("[a](https://example.com) <b>b</b>", "p(a(*)a(a) b)"),
            ("<div>\n\n```js\nx\n```\n\n</div>", "code(x)"),
        ] {
            assert_eq!(read(text), shown, "{text:?}");
        }
    }

    #[test]
    fn a_link_around_blocks_goes_on_in_each() {
        let text = "<div><a href=\"https://example.com/x\">one\n\n<p>two</p></a></div>";
        let blocks = Builder::new(Artifacts::Code).blocks(&marked::lex(text));
        let links = blocks.iter().filter_map(|block| match block {
            Block::Lines(_, text) => text.links.first(),
            _ => None,
        });
        let addresses: Vec<_> = links.map(|link| link.address.as_deref()).collect();
        assert_eq!(addresses, [Some("https://example.com/x"); 2]);
    }
}
