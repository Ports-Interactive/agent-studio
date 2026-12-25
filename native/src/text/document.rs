//! A text read once and kept: its blocks, each with what it was last laid out as. One that grows, as
//! an answer does with every word, reads and lays out only its end again.
use super::{
    code::Colors,
    layout::{Laid, Notes, Shapes, lay},
    marked::{self, Kind, Links, Token},
    said::Said,
    shaper::Shaper,
    style::Sheet,
    tree::{Artifacts, Block, Builder, Code, holds_html},
    unit::Unit,
};
use gpui_kit::{App, AppContext as _, Global, SharedString, Task};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    ops::Range,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

/// What a reply places between its blocks by a marker that stands alone there.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum MarkerKind {
    Visual,
    Artifact,
    Files,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Marker {
    pub kind: MarkerKind,
    pub id: SharedString,
}

impl Marker {
    /// The marker some HTML is, `<!-- visualize:id -->` and its like and nothing else.
    fn read(html: &str) -> Option<Self> {
        let within = html.trim().strip_prefix("<!-- ")?.strip_suffix(" -->")?;
        let (kind, id) = within.split_once(':')?;
        let kind = match kind {
            "visualize" => MarkerKind::Visual,
            "artifact" => MarkerKind::Artifact,
            "files" => MarkerKind::Files,
            _ => return None,
        };
        let is_id = |b: u8| b.is_ascii_alphanumeric() || b"_-".contains(&b);
        let is_whole = !id.is_empty() && id.bytes().all(is_id);
        is_whole.then(|| Self {
            kind,
            id: id.to_owned().into(),
        })
    }

    fn of(token: &Token) -> Option<Self> {
        match &token.kind {
            Kind::Html(html) => Self::read(html),
            _ => None,
        }
    }
}

/// The markers that stand alone between the blocks of `source`, in their order: those a [`Document`] of
/// it has, without the rest of it.
pub fn markers_in(source: &str) -> Vec<Marker> {
    if !source.contains("<!-- ") {
        return Vec::new();
    }
    let tokens = marked::lex_on(&marked::normal(source), &mut Links::new());
    tokens.iter().filter_map(Marker::of).collect()
}

/// A place between two blocks from which a text can be read again: where it stands in the text,
/// and what was read before it.
#[derive(Clone, Copy, Debug)]
struct Cut {
    at: usize,
    blocks: usize,
    markers: usize,
    fences: usize,
}

/// What was read of a text, wherever that was done.
pub struct Read {
    blocks: Vec<Block>,
    /// Each marker, by the number of the block it stands before.
    markers: Vec<(usize, Marker)>,
    cuts: Vec<Cut>,
    defines: bool,
}

impl Read {
    pub fn new(text: &str, artifacts: Artifacts) -> Self {
        Self::on(&marked::normal(text), artifacts, 0)
    }

    /// Reads a text that goes on from one with so many html and svg fences.
    fn on(text: &str, artifacts: Artifacts, fences: usize) -> Self {
        let mut links = Links::new();
        let tokens = marked::lex_on(text, &mut links);
        let mut builder = Builder::new(artifacts);
        builder.count = fences;
        let mut read = Self {
            blocks: Vec::new(),
            markers: Vec::new(),
            cuts: Vec::new(),
            defines: !links.is_empty(),
        };
        // Where each token begins, as long as they are the text as it is written.
        let mut at = Some(0);
        let starts: Vec<Option<usize>> = tokens
            .iter()
            .map(|token| {
                let own = at.filter(|at| text[*at..].starts_with(&token.raw));
                at = own.map(|own| own + token.raw.len());
                own
            })
            .collect();
        let mut from = 0;
        for end in 0..=tokens.len() {
            let placed = match tokens.get(end) {
                Some(token) => match Marker::of(token) {
                    Some(marker) => Some(marker),
                    None => continue,
                },
                None => None,
            };
            read.section(&tokens, from..end, &starts, &mut builder);
            if let Some(marker) = placed {
                read.cut(starts[end], builder.count);
                read.markers.push((read.blocks.len(), marker));
            }
            from = end + 1;
        }
        read
    }

    fn cut(&mut self, at: Option<usize>, fences: usize) {
        if let Some(at) = at {
            self.cuts.push(Cut {
                at,
                blocks: self.blocks.len(),
                markers: self.markers.len(),
                fences,
            });
        }
    }

    /// Reads the tokens between two markers.
    fn section(
        &mut self,
        tokens: &[Token],
        within: Range<usize>,
        starts: &[Option<usize>],
        builder: &mut Builder,
    ) {
        let own = &tokens[within.clone()];
        if holds_html(own) {
            // An element may hold every block after the one it begins in.
            self.cut(starts[within.start], builder.count);
            self.blocks.extend(builder.blocks(own));
            return;
        }
        let mut from = within.start;
        while from < within.end {
            // Lines with no block of their own are one with those that follow them.
            let run = tokens[from..within.end].iter();
            let run =
                run.take_while(|token| matches!(token.kind, Kind::Text(_) | Kind::Checkbox(_)));
            let end = from + run.count().max(1);
            if !matches!(tokens[from].kind, Kind::Space) {
                self.cut(starts[from], builder.count);
                self.blocks.extend(builder.blocks(&tokens[from..end]));
            }
            from = end;
        }
    }
}

/// A text as it is shown.
pub struct Document {
    pub source: SharedString,
    artifacts: Artifacts,
    pub parts: Vec<Rc<Part>>,
    pub markers: Vec<(usize, Marker)>,
    cuts: Vec<Cut>,
    defines: bool,
}

/// One of its blocks, with the last ways it was laid out.
pub struct Part {
    /// No other part has it, so that what changed has another.
    pub number: u64,
    pub block: Block,
    laid: RefCell<Vec<LaidFor>>,
}

struct LaidFor {
    sheet: Rc<Sheet>,
    shapes: Shapes,
    /// By how wide it may be, the last asked for first.
    widths: Vec<(Unit, Rc<Laid>)>,
}

/// How many sheets, and how many widths for each, a block stays laid out for: where it shows, where
/// else it does, and what its size was found by.
const SHEETS: usize = 2;
const WIDTHS: usize = 3;

impl Part {
    pub fn new(block: Block) -> Rc<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Rc::new(Self {
            number: NEXT.fetch_add(1, Ordering::Relaxed),
            block,
            laid: RefCell::default(),
        })
    }

    /// The block laid out from its own corner in `width`.
    pub fn laid(
        &self,
        sheet: &Rc<Sheet>,
        width: Unit,
        shaper: &dyn Shaper,
        notes: &Notes,
    ) -> Rc<Laid> {
        let own = |shapes: &mut Shapes, notes: &Notes| {
            let set = sheet.plain();
            Rc::new(lay(&self.block, &set, width, sheet, shapes, shaper, notes))
        };
        let is_told = |code: &Arc<Code>| notes.contains_key(&Arc::as_ptr(code));
        if !notes.is_empty() && codes(&self.block).into_iter().any(is_told) {
            return own(&mut Shapes::default(), notes);
        }
        self.kept(sheet, width, own)
    }

    fn kept(
        &self,
        sheet: &Rc<Sheet>,
        width: Unit,
        lay: impl FnOnce(&mut Shapes, &Notes) -> Rc<Laid>,
    ) -> Rc<Laid> {
        let mut kept = self.laid.borrow_mut();
        let own = |kept: &LaidFor| Rc::ptr_eq(&kept.sheet, sheet) || kept.sheet == *sheet;
        let number = kept.iter().position(own).unwrap_or_else(|| {
            kept.truncate(SHEETS - 1);
            kept.insert(
                0,
                LaidFor {
                    sheet: sheet.clone(),
                    shapes: Shapes::default(),
                    widths: Vec::new(),
                },
            );
            0
        });
        let LaidFor { shapes, widths, .. } = &mut kept[number];
        if let Some(at) = widths.iter().position(|(own, _)| *own == width) {
            widths[..=at].rotate_right(1);
            return widths[0].1.clone();
        }
        let laid = lay(shapes, &Notes::new());
        widths.truncate(WIDTHS - 1);
        widths.insert(0, (width, laid.clone()));
        laid
    }
}

/// Every block of code in a block, in order.
fn codes(block: &Block) -> Vec<&Arc<Code>> {
    let mut found = Vec::new();
    collect(block, &mut found);
    found
}

fn collect<'a>(block: &'a Block, found: &mut Vec<&'a Arc<Code>>) {
    match block {
        Block::Code(code) => found.push(code),
        Block::Quote(blocks) => blocks.iter().for_each(|block| collect(block, found)),
        Block::List(list) => {
            let blocks = list.items.iter().flatten();
            blocks.for_each(|block| collect(block, found));
        }
        _ => {}
    }
}

/// Gives the code in `block` the colors that the same code had in `before`, which it goes on from.
fn keep_colors(block: &mut Block, before: &Block) {
    let mut kept = codes(before).into_iter();
    recolor(block, &mut kept);
}

fn recolor<'a>(block: &mut Block, before: &mut impl Iterator<Item = &'a Arc<Code>>) {
    match block {
        Block::Code(code) => {
            let before = before
                .next()
                .filter(|before| before.language == code.language);
            if let (Some(before), Some(own)) = (before, Arc::get_mut(code)) {
                own.colors = Colors::after(before.colors.now());
            }
        }
        Block::Quote(blocks) => blocks.iter_mut().for_each(|block| recolor(block, before)),
        Block::List(list) => {
            let blocks = list.items.iter_mut().flatten();
            blocks.for_each(|block| recolor(block, before));
        }
        _ => {}
    }
}

impl Document {
    pub fn new(source: SharedString, artifacts: Artifacts, read: Read) -> Rc<Self> {
        Rc::new(Self {
            source,
            artifacts,
            parts: read.blocks.into_iter().map(Part::new).collect(),
            markers: read.markers,
            cuts: read.cuts,
            defines: read.defines,
        })
    }

    /// This text gone on to `source`, or none where that is another text or its beginning may read
    /// otherwise now.
    fn grown(&self, source: &SharedString) -> Option<Rc<Self>> {
        if self.defines || !source.starts_with(&*self.source) || source.contains('\r') {
            return None;
        }
        // The last block goes on, and what follows it may still become one with the one before.
        let kept = self.cuts.len().checked_sub(2)?;
        let cut = self.cuts[kept];
        let read = Read::on(&source[cut.at..], self.artifacts, cut.fences);
        if read.defines {
            return None;
        }
        let mut parts = self.parts[..cut.blocks].to_vec();
        for mut block in read.blocks {
            let part = match self.parts.get(parts.len()) {
                Some(before) if before.block == block => before.clone(),
                Some(before) => {
                    keep_colors(&mut block, &before.block);
                    Part::new(block)
                }
                None => Part::new(block),
            };
            parts.push(part);
        }
        let mut markers = self.markers[..cut.markers].to_vec();
        let more = read.markers.into_iter();
        markers.extend(more.map(|(at, marker)| (at + cut.blocks, marker)));
        let mut cuts = self.cuts[..kept].to_vec();
        cuts.extend(read.cuts.into_iter().map(|own| Cut {
            at: own.at + cut.at,
            blocks: own.blocks + cut.blocks,
            markers: own.markers + cut.markers,
            fences: own.fences,
        }));
        Some(Rc::new(Self {
            source: source.clone(),
            artifacts: self.artifacts,
            parts,
            markers,
            cuts,
            defines: false,
        }))
    }

    pub fn is(&self, source: &SharedString, artifacts: Artifacts) -> bool {
        let is_one = (self.source.as_ptr(), self.source.len()) == (source.as_ptr(), source.len());
        self.artifacts == artifacts && (is_one || self.source == *source)
    }

    /// How much of `source` is left to read where it goes on from this text.
    fn left(&self, source: &str) -> usize {
        let kept = self
            .cuts
            .len()
            .checked_sub(2)
            .map(|kept| self.cuts[kept].at);
        source.len() - kept.unwrap_or(0).min(source.len())
    }

    /// `source` read, whatever that takes.
    pub fn of(source: &SharedString, artifacts: Artifacts, cx: &mut App) -> Rc<Self> {
        let documents = cx.default_global::<Documents>();
        documents
            .read(source, artifacts, usize::MAX)
            .unwrap_or_else(|| {
                let read = Read::new(source, artifacts);
                let document = Self::new(source.clone(), artifacts, read);
                documents.keep(&document);
                document
            })
    }

    /// `source` read, unless that takes longer than a frame has: then `Self::soon` reads it.
    pub fn now(source: &SharedString, artifacts: Artifacts, cx: &mut App) -> Option<Rc<Self>> {
        let documents = cx.default_global::<Documents>();
        let kept = documents.read(source, artifacts, AT_ONCE);
        kept.or_else(|| (source.len() <= AT_ONCE).then(|| Self::of(source, artifacts, cx)))
    }

    /// Reads `source` off the window's thread, with the colors of its code.
    pub fn soon(source: SharedString, artifacts: Artifacts, cx: &mut App) -> Task<Rc<Self>> {
        let text = source.clone();
        let read = cx.background_spawn(async move {
            let read = Read::new(&text, artifacts);
            for code in read.blocks.iter().flat_map(codes) {
                code.colors.find(code.language, &code.text);
            }
            read
        });
        cx.spawn(async move |cx| {
            let document = Self::new(source, artifacts, read.await);
            cx.update(|cx| cx.default_global::<Documents>().keep(&document));
            document
        })
    }
}

/// How much text is read at once: a few milliseconds' worth.
const AT_ONCE: usize = 48 * 1024;

/// A text as it is gone through: what each of its blocks says, and each marker by the number of the block
/// it stands before.
#[derive(Clone)]
pub struct Passed {
    pub said: Arc<[Said]>,
    pub markers: Arc<[(usize, Marker)]>,
}

/// Long texts for whoever goes through many of them once and draws none, read off the window's thread.
#[derive(Default)]
pub struct Passing(HashMap<(SharedString, Artifacts), Passed>);

impl Passing {
    /// Reads `sources`, wherever this is called.
    pub fn new(sources: Vec<(SharedString, Artifacts)>) -> Self {
        let read = |(source, artifacts): (SharedString, Artifacts)| {
            let read = Read::new(&source, artifacts);
            let passed = Passed {
                said: read.blocks.iter().map(Said::block).collect(),
                markers: read.markers.into(),
            };
            ((source, artifacts), passed)
        };
        Self(sources.into_iter().map(read).collect())
    }

    /// Does `make`, for which `segments` answers these texts as they are gone through. What it reads
    /// itself is not kept: what the window shows would have to give way for it.
    pub fn during<R>(self, cx: &mut App, make: impl FnOnce(&mut App) -> R) -> (R, Self) {
        cx.default_global::<Documents>().passing = Some(self);
        let made = make(cx);
        let passing = cx.default_global::<Documents>().passing.take();
        (made, passing.unwrap_or_default())
    }
}

/// The texts read last, so that one that shows again is not read again.
#[derive(Default)]
pub struct Documents {
    kept: HashMap<(SharedString, Artifacts), (u64, Rc<Document>)>,
    /// How many were asked for, by which the one asked for longest ago is known.
    asked: u64,
    size: usize,
    last: VecDeque<Rc<Document>>,
    /// While texts are only gone through.
    passing: Option<Passing>,
}

impl Global for Documents {}

/// Lets go of how the texts are laid out that nothing shows any more: their letters take many times
/// the room of the text, and are placed again in a moment.
pub fn let_go(cx: &mut App) {
    let documents = cx.default_global::<Documents>();
    let last = &documents.last;
    for (_, document) in documents.kept.values() {
        let own = 1 + last.iter().any(|last| Rc::ptr_eq(last, document)) as usize;
        if Rc::strong_count(document) > own {
            continue;
        }
        for part in &document.parts {
            // A text that went on from this one shares those that did not change.
            if Rc::strong_count(part) == 1 {
                part.laid.take();
            }
        }
    }
}

/// How much text stays read. Text that grows leaves versions nothing asks for again.
const KEPT: usize = 4_000_000;
/// How many of the texts read last another may go on from: those of the replies that run.
const GROWING: usize = 12;

impl Documents {
    /// `source` as it is gone through, if it is now.
    pub fn passed(&self, source: &SharedString, artifacts: Artifacts) -> Option<Passed> {
        let passing = self.passing.as_ref()?;
        passing.0.get(&(source.clone(), artifacts)).cloned()
    }

    fn get(&mut self, source: &SharedString, artifacts: Artifacts) -> Option<Rc<Document>> {
        self.asked += 1;
        let (asked, document) = self.kept.get_mut(&(source.clone(), artifacts))?;
        *asked = self.asked;
        Some(document.clone())
    }

    /// A text as it is kept, or as one it goes on from is with no more than `most` of it left to
    /// read.
    fn read(
        &mut self,
        source: &SharedString,
        artifacts: Artifacts,
        most: usize,
    ) -> Option<Rc<Document>> {
        if let Some(kept) = self.get(source, artifacts) {
            return Some(kept);
        }
        let before = self
            .last
            .iter()
            .filter(|before| before.artifacts == artifacts && source.starts_with(&*before.source));
        let before = before.max_by_key(|before| before.source.len())?;
        if before.left(source) > most {
            return None;
        }
        let grown = before.grown(source)?;
        self.keep(&grown);
        Some(grown)
    }

    fn keep(&mut self, document: &Rc<Document>) {
        if self.passing.is_some() {
            return;
        }
        // A version that went on leaves its place to the one it became.
        let is_other = |before: &Rc<Document>| !document.source.starts_with(&*before.source);
        self.last.retain(is_other);
        self.last.push_front(document.clone());
        self.last.truncate(GROWING);
        let key = (document.source.clone(), document.artifacts);
        self.size += document.source.len();
        if let Some((_, before)) = self.kept.insert(key, (self.asked, document.clone())) {
            self.size -= before.source.len();
        }
        while self.size > KEPT && self.kept.len() > 1 {
            let oldest = self.kept.iter().min_by_key(|(_, (asked, _))| *asked);
            let Some(key) = oldest.map(|(key, _)| key.clone()) else {
                break;
            };
            self.kept.remove(&key);
            self.size -= key.0.len();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Rc<Document> {
        let artifacts = Artifacts::Writing;
        Document::new(
            text.to_owned().into(),
            artifacts,
            Read::new(text, artifacts),
        )
    }

    /// What two versions of a text have to share: all they show.
    fn assert_same(one: &Document, other: &Document, text: &str) {
        for (one, other) in one.parts.iter().zip(&other.parts) {
            assert_eq!(one.block, other.block, "{text:?}");
        }
        assert_eq!(one.parts.len(), other.parts.len(), "{text:?}");
        assert_eq!(one.markers, other.markers, "{text:?}");
    }

    #[test]
    fn markers_stand_between_the_blocks_of_a_text() {
        let source = "Before.\n\n<!-- visualize:chart_1 -->\n\nBetween.\n\n<!-- artifact:page -->\n\n\
             <!-- files:a-b -->\n\nAfter.\n\n    <!-- files:code -->\n\n> <!-- files:quoted -->\n\n\
             <!-- other:x -->\n\n<!-- files:not one -->";
        let document = read(source);
        // Asked for alone, they are the same.
        let own = document.markers.iter().map(|(_, marker)| marker.clone());
        assert_eq!(markers_in(source), own.collect::<Vec<_>>());
        let long = format!("One.\r\n\r\n<!-- files:{} -->\r\n", "a".repeat(120));
        assert_eq!(markers_in(&long)[0].id.len(), 120);
        assert_eq!(markers_in("Nothing <!-- here -->."), []);
        let markers: Vec<_> = document
            .markers
            .iter()
            .map(|(at, marker)| (*at, marker.kind, marker.id.to_string()))
            .collect();
        assert_eq!(
            markers,
            [
                (1, MarkerKind::Visual, "chart_1".to_owned()),
                (2, MarkerKind::Artifact, "page".to_owned()),
                (2, MarkerKind::Files, "a-b".to_owned()),
            ]
        );
    }

    #[test]
    fn a_text_that_grows_reads_as_it_would_from_the_start() {
        let text = "# Plan\n\nFirst **words** of it\nover lines.\n\n- one\n- two\n\n  more\n\
                    - three\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```js\nlet x = 1;\n```\n\n\
                    Heading\n===\n\n```html Page\n<!doctype html><html></html>\n```\n\n\
                    <!-- files:a -->\n\nLine <br>broken\n\n> quoted\nlazy\n\n1. a\n\n   b\n2. c\n\n\
                    <div>\n\nwithin\n\n</div>\n\nlast  \nline";
        let mut grown = read("");
        for end in (0..=text.len()).filter(|end| text.is_char_boundary(*end)) {
            let source = SharedString::from(text[..end].to_owned());
            let whole = read(&source);
            grown = grown.grown(&source).unwrap_or_else(|| read(&source));
            assert_same(&grown, &whole, &source);
        }
        // What did not change keeps what was laid out of it.
        let more: SharedString = format!("{text} goes on").into();
        let next = grown.grown(&more).unwrap();
        assert!(Rc::ptr_eq(&grown.parts[0], &next.parts[0]));
        assert!(Rc::ptr_eq(&grown.parts[2], &next.parts[2]));
    }

    #[test]
    fn a_text_whose_links_come_later_is_read_whole() {
        let text = "See [it] now.\n\nMore.\n\nAnd more.\n\n[it]: https://example.com/";
        let before = read(&text[..text.len() - 1]);
        assert!(before.grown(&text.to_owned().into()).is_none());
        let before = read("See [it] now.\n\nMore.\n\nAnd more.");
        assert!(before.grown(&text.to_owned().into()).is_none());
    }

    /// Set NATIVE_TEXT_CASES to the random texts src/lib/native-text.test.ts writes.
    #[test]
    #[ignore = "reads the texts NATIVE_TEXT_CASES names"]
    fn random_texts_grow_as_they_read() {
        let file = std::env::var("NATIVE_TEXT_CASES").expect("the cases to read");
        let cases = std::fs::read_to_string(file).expect("the cases");
        for (number, line) in cases.lines().enumerate().take(20_000) {
            let case: serde_json::Value = serde_json::from_str(line).expect("a case");
            let Some(text) = case
                .get(0)
                .or(case.get("text"))
                .and_then(|text| text.as_str())
            else {
                panic!("case {number} has no text");
            };
            let text = text.replace('\r', "");
            let mut grown = read("");
            let step = (text.len() / 12).max(1);
            for end in (0..=text.len()).step_by(step).chain([text.len()]) {
                if !text.is_char_boundary(end) {
                    continue;
                }
                let source = SharedString::from(text[..end].to_owned());
                let whole = read(&source);
                grown = grown.grown(&source).unwrap_or_else(|| read(&source));
                assert_same(&grown, &whole, &source);
            }
        }
    }
}
