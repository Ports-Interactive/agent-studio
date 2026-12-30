//! A stylesheet as it is written, taken apart: rules with what they say, shorthands as what they
//! stand for, in the order they came. The sheets are the app's own (native/look), so what cannot be
//! read is a mistake in them, told by `Sheet::unread` and held to nothing by the tests.
use crate::{
    names::Name,
    select::{Combinator, Compound, Holding, Key, Reader, Selector, Sign, Test},
    split::{split, words},
};
use rustc_hash::FxHashMap;
use smallvec::SmallVec;
use std::rc::Rc;

macro_rules! properties {
    ($($name:ident = $css:literal,)*) => {
        /// What a declaration is of, no shorthand among them.
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        #[repr(u8)]
        pub enum Property { $($name,)* }

        impl Property {
            pub const COUNT: usize = [$($css),*].len();

            fn by_name(name: &str) -> Option<Self> {
                Some(match name { $($css => Self::$name,)* _ => return None })
            }

            pub fn name(self) -> &'static str {
                match self { $(Self::$name => $css,)* }
            }
        }
    };
}

properties! {
    // What comes first is worked out first: lengths go by the size of letters, colors by the color.
    Color = "color", FontFamily = "font-family", FontSize = "font-size", FontWeight = "font-weight",
    FontStyle = "font-style", LineHeight = "line-height", LetterSpacing = "letter-spacing",
    FontVariantNumeric = "font-variant-numeric", FontVariantLigatures = "font-variant-ligatures",
    WhiteSpace = "white-space", TextAlign = "text-align", TextOverflow = "text-overflow",
    LineClamp = "-webkit-line-clamp", OverflowWrap = "overflow-wrap", Direction = "direction",
    TextDecoration = "text-decoration-line", TextDecorationColor = "text-decoration-color",
    TextUnderlineOffset = "text-underline-offset", VerticalAlign = "vertical-align",
    Cursor = "cursor", PointerEvents = "pointer-events", UserSelect = "user-select",
    Visibility = "visibility",
    Fill = "fill", Stroke = "stroke", StrokeWidth = "stroke-width", StrokeDash = "stroke-dasharray",
    StrokeCap = "stroke-linecap", StrokeJoin = "stroke-linejoin",
    StrokeDashFrom = "stroke-dashoffset", VectorEffect = "vector-effect",
    Display = "display", Position = "position", Float = "float", ZIndex = "z-index",
    Top = "top", Right = "right", Bottom = "bottom", Left = "left",
    Width = "width", Height = "height", MinWidth = "min-width", MinHeight = "min-height",
    MaxWidth = "max-width", MaxHeight = "max-height", AspectRatio = "aspect-ratio",
    MarginTop = "margin-top", MarginRight = "margin-right", MarginBottom = "margin-bottom",
    MarginLeft = "margin-left", PaddingTop = "padding-top", PaddingRight = "padding-right",
    PaddingBottom = "padding-bottom", PaddingLeft = "padding-left",
    BorderTop = "border-top-width", BorderRight = "border-right-width",
    BorderBottom = "border-bottom-width", BorderLeft = "border-left-width",
    BorderColor = "border-color",
    FlexDirection = "flex-direction", FlexWrap = "flex-wrap", FlexGrow = "flex-grow",
    FlexShrink = "flex-shrink", FlexBasis = "flex-basis", Order = "order",
    AlignItems = "align-items", AlignSelf = "align-self", AlignContent = "align-content",
    JustifyContent = "justify-content", JustifyItems = "justify-items", JustifySelf = "justify-self",
    RowGap = "row-gap", ColumnGap = "column-gap",
    GridColumns = "grid-template-columns", GridRows = "grid-template-rows",
    GridAutoFlow = "grid-auto-flow", GridAutoRows = "grid-auto-rows",
    GridAutoColumns = "grid-auto-columns",
    GridRowStart = "grid-row-start", GridRowEnd = "grid-row-end",
    GridColumnStart = "grid-column-start", GridColumnEnd = "grid-column-end",
    OverflowX = "overflow-x", OverflowY = "overflow-y",
    Background = "background", BackgroundSize = "background-size",
    BackgroundPosition = "background-position", BackgroundLeft = "background-position-x",
    BackgroundClip = "background-clip", BoxShadow = "box-shadow", Opacity = "opacity", Filter = "filter",
    RadiusTopLeft = "border-top-left-radius", RadiusTopRight = "border-top-right-radius",
    RadiusBottomRight = "border-bottom-right-radius", RadiusBottomLeft = "border-bottom-left-radius",
    CornerShape = "corner-shape", Shape = "border-shape", ClipPath = "clip-path", Mask = "mask",
    OutlineWidth = "outline-width", OutlineColor = "outline-color", OutlineOffset = "outline-offset",
    Translate = "translate", Scale = "scale", Rotate = "rotate", Transform = "transform",
    TransformOrigin = "transform-origin",
    Transition = "transition", Animation = "animation", AnimationDelay = "animation-delay",
    AnimationName = "animation-name", AnimationTiming = "animation-timing-function",
    Content = "content", Container = "container-type", ScrollbarWidth = "scrollbar-width",
    ScrollbarColor = "scrollbar-color", ObjectFit = "object-fit", Zoom = "zoom",
}

/// What a declaration sets: a property, or a value of the sheet's own under a name (`--name`).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum What {
    Property(Property),
    Own(Name),
}

#[derive(Clone, Debug)]
pub struct Declaration {
    pub what: What,
    pub value: Rc<str>,
    pub important: bool,
}

pub type Block = Vec<Declaration>;

#[derive(Debug)]
pub struct Rule {
    pub selector: Selector,
    pub block: Rc<Block>,
    /// How wide what it is in is at least and at most (`@container`), if it asks.
    pub within: Option<Width>,
    pub order: u32,
}

/// The widths a rule holds for, in pixels or in the size of the container's letters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Width {
    pub least: Option<Bound>,
    pub most: Option<Bound>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bound {
    Px(f32),
    Em(f32),
}

impl Bound {
    pub fn px(self, em: f32) -> f32 {
        match self {
            Self::Px(px) => px,
            Self::Em(times) => times * em,
        }
    }
}

/// A moment of an animation, by its share of the time.
#[derive(Clone, Debug)]
pub struct Frame {
    pub at: f32,
    pub block: Block,
}

#[derive(Default)]
pub struct Sheet {
    pub rules: Vec<Rule>,
    pub frames: FxHashMap<Name, Vec<Frame>>,
    /// What its `:has()` ask for, by the bits they are told by.
    pub holdings: Vec<Holding>,
    by_key: FxHashMap<Key, Vec<u32>>,
    by_none: Vec<u32>,
    /// What could not be read, with where it stands.
    pub unread: Vec<String>,
}

/// What an element can be told apart by beside its sign, as far as the sheet asks.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Asks {
    pub states: u16,
    pub among: bool,
    pub before: bool,
    pub holds: u128,
    pub empty: bool,
}

impl Sheet {
    /// Reads sheets one after another, as pages link them.
    pub fn new(sources: &[&str]) -> Self {
        let mut sheet = Self::default();
        let mut reader = Reader::default();
        for source in sources {
            let text = without_comments(source);
            sheet.read(&text, None, &mut reader);
        }
        sheet.holdings = reader.holdings;
        for (at, rule) in sheet.rules.iter().enumerate() {
            match rule.selector.last.keys() {
                Some(keys) => {
                    for key in keys {
                        sheet.by_key.entry(key).or_default().push(at as u32);
                    }
                }
                None => sheet.by_none.push(at as u32),
            }
        }
        sheet
    }

    fn read(&mut self, text: &str, within: Option<Width>, reader: &mut Reader) {
        for (head, body) in blocks(text) {
            let head = head.trim();
            if let Some(name) = head.strip_prefix("@keyframes") {
                let frames = blocks(body).into_iter().flat_map(|(when, body)| {
                    let block = self.block(body, when);
                    let moments = split(when, ',').into_iter().map(|when| match when {
                        "from" => 0.,
                        "to" => 1.,
                        share => share.trim_end_matches('%').parse().unwrap_or(0.) / 100.,
                    });
                    let moments = moments.map(|at| Frame {
                        at,
                        block: block.clone(),
                    });
                    moments.collect::<Vec<_>>()
                });
                let mut frames: Vec<Frame> = frames.collect();
                frames.sort_by(|a, b| a.at.total_cmp(&b.at));
                self.frames.insert(Name::of(name.trim()), frames);
            } else if let Some(asked) = head.strip_prefix("@container") {
                self.read(body, Some(widths(asked)), reader);
            } else if let Some(asked) = head.strip_prefix("@supports") {
                // Everything asked for is drawn here (shape.rs), so whatever is for lack of it is not.
                if !asked.trim_start().starts_with("not") {
                    self.read(body, within, reader);
                }
            } else if head.starts_with('@') {
                // A page's own: the size of its window, the wishes of its reader.
                continue;
            } else {
                let block = Rc::new(self.block(body, head));
                for selector in reader.list(head) {
                    self.rules.push(Rule {
                        selector,
                        block: block.clone(),
                        within,
                        order: self.rules.len() as u32,
                    });
                }
            }
        }
    }

    fn block(&mut self, text: &str, of: &str) -> Block {
        let mut block = Block::new();
        for declaration in split(text, ';') {
            let Some((name, value)) = declaration.split_once(':') else {
                self.unread.push(format!("{of} {{ {declaration} }}"));
                continue;
            };
            let (name, value) = (name.trim(), value.trim());
            let (value, important) = match value.strip_suffix("!important") {
                Some(value) => (value.trim(), true),
                None => (value, false),
            };
            let before = block.len();
            let mut put = |what: What, value: &str| {
                block.push(Declaration {
                    what,
                    value: value.into(),
                    important,
                })
            };
            if name.starts_with("--") {
                put(What::Own(Name::of(name)), value);
            } else if !long(name, value, &mut |property, value| {
                put(What::Property(property), value)
            }) && !of_a_page(name)
            {
                self.unread.push(format!("{of} {{ {name}: {value} }}"));
            }
            debug_assert!(block.len() >= before);
        }
        block
    }

    /// The rules that may be of an element of `sign`, by their numbers.
    pub fn candidates(&self, sign: &Sign) -> SmallVec<[u32; 32]> {
        let mut found: SmallVec<[u32; 32]> = SmallVec::from_slice(&self.by_none);
        let mut take = |key: Key| {
            if let Some(rules) = self.by_key.get(&key) {
                found.extend_from_slice(rules);
            }
        };
        if let Some(tag) = sign.tag {
            take(Key::Tag(tag));
        }
        for class in &sign.classes {
            take(Key::Class(*class));
        }
        for (name, _) in &sign.attributes {
            take(Key::Attribute(*name));
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    /// What the sheet tells elements of `sign` by beside it, in any part of a selector.
    pub fn asks(&self, sign: &Sign) -> Asked {
        let mut asked = Asked::default();
        let always = &mut asked.always;
        let mut some: Vec<Around> = Vec::new();
        for rule in &self.rules {
            let before = &rule.selector.before;
            let own = std::iter::once(&rule.selector.last).chain(before.iter().map(|one| &one.1));
            for (at, compound) in own.enumerate() {
                let mut asks = Asks::default();
                of_compound(compound, sign, &mut asks);
                if asks == Asks::default() {
                    continue;
                }
                match before.get(at) {
                    Some((how @ (Combinator::Within | Combinator::Child), of)) if !of.is_page() => {
                        let known = some.iter_mut().find(|one| one.how == *how && one.of == *of);
                        match known {
                            Some(known) => known.asks.add(asks),
                            None => some.push(Around {
                                asks,
                                how: *how,
                                of: of.clone(),
                            }),
                        }
                    }
                    _ => always.add(asks),
                }
            }
            for (at, (combinator, _)) in before.iter().enumerate() {
                let next = match at {
                    0 => &rule.selector.last,
                    at => &before[at - 1].1,
                };
                if matches!(combinator, Combinator::Next | Combinator::After) && may_be(next, sign)
                {
                    always.before = true;
                }
            }
            // A number it has by its place.
            let counts = |one: &Declaration| {
                one.what == What::Property(Property::Content) && one.value.contains("counter(")
            };
            if rule.block.iter().any(counts) && may_be(&rule.selector.last, sign) {
                always.among = true;
            }
        }
        some.retain(|one| !asked.always.has(one.asks));
        asked.some = some;
        asked
    }
}

/// What the sheet asks of the elements of a sign, whatever they stand in, and of those that stand in something:
/// a rule for the columns of a chart has nobody but them follow the pointer, though they are any `div`.
#[derive(Clone, Debug, Default)]
pub struct Asked {
    always: Asks,
    some: Vec<Around>,
}

#[derive(Clone, Debug)]
struct Around {
    asks: Asks,
    how: Combinator,
    of: Compound,
}

impl Asked {
    /// What is asked of one that stands in elements of the signs `around`, the nearest first.
    pub fn within<'a, I: Iterator<Item = &'a Sign>>(&self, around: impl Fn() -> I) -> Asks {
        let mut all = self.always;
        for one in &self.some {
            if all.has(one.asks) {
                continue;
            }
            let reach = if one.how == Combinator::Child {
                1
            } else {
                usize::MAX
            };
            if around().take(reach).any(|sign| may_be(&one.of, sign)) {
                all.add(one.asks);
            }
        }
        all
    }
}

impl Asks {
    fn add(&mut self, more: Self) {
        self.states |= more.states;
        self.holds |= more.holds;
        self.among |= more.among;
        self.empty |= more.empty;
        self.before |= more.before;
    }

    /// Whether it asks all that `other` does.
    fn has(self, other: Self) -> bool {
        let mut both = self;
        both.add(other);
        both == self
    }
}

impl Compound {
    /// Whether it is the page itself, which everything stands in.
    fn is_page(&self) -> bool {
        self.tag.is_none() && self.classes.len() == 1 && self.classes[0].text() == "as"
    }
}

/// Whether `compound` says nothing against `sign`, whatever else it asks.
fn may_be(compound: &Compound, sign: &Sign) -> bool {
    let tag = compound.tag.is_none() || compound.tag == sign.tag;
    tag && compound
        .classes
        .iter()
        .all(|class| sign.classes.contains(class))
        && compound.tests.iter().all(|test| match test {
            Test::Is(list) => list.iter().any(|one| may_be(&one.last, sign)),
            _ => true,
        })
}

fn of_compound(compound: &Compound, sign: &Sign, asks: &mut Asks) {
    if !may_be(compound, sign) {
        return;
    }
    compound.each_test(&mut |test| match test {
        Test::State(state) => asks.states |= state.0,
        Test::Has(at) => asks.holds |= 1 << at,
        Test::Nth { .. } | Test::Only => asks.among = true,
        Test::Empty => asks.empty = true,
        _ => {}
    });
}

fn without_comments(text: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(from) = rest.find("/*") {
        out.push_str(&rest[..from]);
        out.push(' ');
        let after = &rest[from + 2..];
        rest = after.find("*/").map_or("", |to| &after[to + 2..]);
    }
    out.push_str(rest);
    out
}

/// What stands before each `{` of `text`, and what up to its `}`.
fn blocks(text: &str) -> Vec<(&str, &str)> {
    let (mut found, mut from, mut depth, mut open) = (Vec::new(), 0, 0, 0);
    let mut quote = None;
    for (at, letter) in text.char_indices() {
        match (quote, letter) {
            (Some(begun), _) if letter == begun => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(letter),
            (None, '{') => {
                if depth == 0 {
                    open = at;
                }
                depth += 1;
            }
            (None, '}') => {
                depth -= 1;
                if depth == 0 {
                    found.push((&text[from..open], &text[open + 1..at]));
                    from = at + 1;
                }
            }
            // A statement without a block of its own.
            (None, ';') if depth == 0 => from = at + 1,
            _ => {}
        }
    }
    found
}

/// `(min-width: 300px) and (max-width: 500px)`, whatever the container is called.
fn widths(asked: &str) -> Width {
    let mut widths = Width {
        least: None,
        most: None,
    };
    for part in asked.split(['(', ')']) {
        let Some((name, value)) = part.split_once(':') else {
            continue;
        };
        let value = value.trim();
        let number = |unit: &str| value.strip_suffix(unit)?.parse::<f32>().ok();
        let value = number("px").map(Bound::Px).or(number("em").map(Bound::Em));
        match name.trim() {
            "min-width" => widths.least = value,
            "max-width" => widths.most = value,
            _ => {}
        }
    }
    widths
}

/// What only a page has use for.
fn of_a_page(name: &str) -> bool {
    matches!(
        name,
        "appearance"
            | "-webkit-appearance"
            | "-webkit-box-orient"
            | "-webkit-text-fill-color"
            | "-webkit-user-select"
            | "-webkit-box-decoration-break"
            | "box-decoration-break"
            | "box-sizing"
            | "caret-color"
            | "color-scheme"
            | "counter-increment"
            | "counter-reset"
            | "clear"
            | "list-style"
            | "mask-composite"
            | "offset-rotate"
            | "overflow-anchor"
            | "paint-order"
            | "resize"
            | "scroll-snap-align"
            | "scroll-snap-type"
            | "shape-rendering"
            | "touch-action"
            | "transition-delay"
            | "border-collapse"
    )
}

type Put<'a> = &'a mut dyn FnMut(Property, &str);

/// Puts what `name: value` stands for, and answers whether that is known.
fn long(name: &str, value: &str, put: Put) -> bool {
    use Property::*;
    if !matches!(name, "background" | "content" | "mask")
        && let Some(property) = Property::by_name(name)
    {
        // A color for each side is one here, the one that was written last.
        put(property, value);
        return true;
    }
    match name {
        "background" | "background-color" | "background-image" => put(Background, value),
        "mask" | "-webkit-mask" => put(Mask, value),
        "content" => put(Content, value),
        "margin" => sides(
            [MarginTop, MarginRight, MarginBottom, MarginLeft],
            value,
            put,
        ),
        "margin-block" => pair([MarginTop, MarginBottom], value, put),
        "margin-inline" => pair([MarginLeft, MarginRight], value, put),
        "padding" => sides(
            [PaddingTop, PaddingRight, PaddingBottom, PaddingLeft],
            value,
            put,
        ),
        "padding-block" => pair([PaddingTop, PaddingBottom], value, put),
        "padding-inline" => pair([PaddingLeft, PaddingRight], value, put),
        "inset" => sides([Top, Right, Bottom, Left], value, put),
        "inset-block" => pair([Top, Bottom], value, put),
        "inset-inline" => pair([Left, Right], value, put),
        "gap" => pair([RowGap, ColumnGap], value, put),
        "overflow" => pair([OverflowX, OverflowY], value, put),
        "border-width" => sides(
            [BorderTop, BorderRight, BorderBottom, BorderLeft],
            value,
            put,
        ),
        "border-radius" => {
            // Radii that differ by axis are written nowhere.
            let value = value.split('/').next().unwrap_or_default();
            let corners = [
                RadiusTopLeft,
                RadiusTopRight,
                RadiusBottomRight,
                RadiusBottomLeft,
            ];
            sides(corners, value, put);
        }
        "border" => {
            let (width, color) = line(value);
            for side in [BorderTop, BorderRight, BorderBottom, BorderLeft] {
                put(side, width);
            }
            color.into_iter().for_each(|color| put(BorderColor, color));
        }
        "border-top" | "border-right" | "border-bottom" | "border-left" => {
            let (width, color) = line(value);
            let side = Property::by_name(&format!("{name}-width"));
            side.into_iter().for_each(|side| put(side, width));
            color.into_iter().for_each(|color| put(BorderColor, color));
        }
        "outline" => {
            let (width, color) = line(value);
            put(OutlineWidth, width);
            color.into_iter().for_each(|color| put(OutlineColor, color));
        }
        "flex" => flex(value, put),
        "place-items" => pair([AlignItems, JustifyItems], value, put),
        "place-content" => pair([AlignContent, JustifyContent], value, put),
        "place-self" => pair([AlignSelf, JustifySelf], value, put),
        "grid-row" => ends([GridRowStart, GridRowEnd], value, put),
        "grid-column" => ends([GridColumnStart, GridColumnEnd], value, put),
        "grid-area" => {
            let parts = split(value, '/');
            let to = [GridRowStart, GridColumnStart, GridRowEnd, GridColumnEnd];
            for (at, property) in to.into_iter().enumerate() {
                put(property, parts.get(at).copied().unwrap_or("auto"));
            }
        }
        "grid-template" => {
            let parts = split(value, '/');
            put(GridRows, parts.first().copied().unwrap_or("none"));
            put(GridColumns, parts.get(1).copied().unwrap_or("none"));
        }
        "text-decoration" => {
            for word in words(value) {
                match word {
                    "underline" | "line-through" | "none" => put(TextDecoration, word),
                    "solid" | "dotted" | "dashed" | "wavy" => {}
                    color => put(TextDecorationColor, color),
                }
            }
        }
        // Its name, and what of it is asked: `side / inline-size`.
        "container" => put(
            Container,
            split(value, '/').last().copied().unwrap_or("none"),
        ),
        "font" => return font(value, put),
        _ => return false,
    }
    true
}

/// One to four values for the four sides, as CSS deals them out.
fn sides(to: [Property; 4], value: &str, put: Put) {
    let parts = words(value);
    let at = |index: usize| parts.get(index).copied();
    let top = at(0).unwrap_or("0");
    let right = at(1).unwrap_or(top);
    let values = [top, right, at(2).unwrap_or(top), at(3).unwrap_or(right)];
    for (property, value) in to.into_iter().zip(values) {
        put(property, value);
    }
}

fn pair(to: [Property; 2], value: &str, put: Put) {
    let parts = words(value);
    let first = parts.first().copied().unwrap_or(value);
    put(to[0], first);
    put(to[1], parts.get(1).copied().unwrap_or(first));
}

fn ends(to: [Property; 2], value: &str, put: Put) {
    let parts = split(value, '/');
    put(to[0], parts.first().copied().unwrap_or("auto"));
    put(to[1], parts.get(1).copied().unwrap_or("auto"));
}

/// The width and the color of a border or an outline, whose style is always a plain line.
fn line(value: &str) -> (&str, Option<&str>) {
    let (mut width, mut color) = ("0", None);
    for word in words(value) {
        match word {
            "none" => {}
            "solid" | "dashed" | "dotted" => {}
            _ if word.starts_with(|c: char| c.is_ascii_digit() || c == '.')
                || word.starts_with("calc")
                || word == "var(--p)" =>
            {
                width = word
            }
            _ => color = Some(word),
        }
    }
    (width, color)
}

fn flex(value: &str, put: Put) {
    use Property::*;
    let mut all = |grow: &str, shrink: &str, basis: &str| {
        put(FlexGrow, grow);
        put(FlexShrink, shrink);
        put(FlexBasis, basis);
    };
    let is_number = |word: &str| word.parse::<f32>().is_ok() || word.starts_with("var(");
    match words(value).as_slice() {
        ["none"] => all("0", "0", "auto"),
        ["auto"] => all("1", "1", "auto"),
        ["initial"] => all("0", "1", "auto"),
        [grow] if is_number(grow) => all(grow, "1", "0%"),
        [basis] => all("1", "1", basis),
        [grow, shrink] if is_number(shrink) => all(grow, shrink, "0%"),
        [grow, basis] => all(grow, "1", basis),
        [grow, shrink, basis, ..] => all(grow, shrink, basis),
        [] => {}
    }
}

/// `font: [style] [weight] size[/line] family`, or `inherit`.
fn font(value: &str, put: Put) -> bool {
    use Property::*;
    if value == "inherit" {
        for property in [FontStyle, FontWeight, FontSize, LineHeight, FontFamily] {
            put(property, value);
        }
        return true;
    }
    let (mut weight, mut style) = ("400", "normal");
    let mut rest = value.trim();
    loop {
        let word = words(rest).first().copied().unwrap_or_default();
        match word {
            "italic" | "normal" => style = word,
            "bold" => weight = "700",
            _ if word.len() == 3 && word.parse::<u32>().is_ok() => weight = word,
            _ => break,
        }
        rest = rest[word.len()..].trim_start();
    }
    let (size, after) = match split_once_outside(rest, '/') {
        Some((size, after)) => (size.trim(), Some(after.trim())),
        None => (words(rest).first().copied().unwrap_or_default(), None),
    };
    let (line, family) = match after {
        Some(after) => {
            let line = words(after).first().copied().unwrap_or("normal");
            (line, after[line.len()..].trim())
        }
        None => ("normal", rest[size.len().min(rest.len())..].trim()),
    };
    put(FontStyle, style);
    put(FontWeight, weight);
    put(FontSize, size);
    put(LineHeight, line);
    put(FontFamily, family);
    !size.is_empty() && !family.is_empty()
}

fn split_once_outside(text: &str, by: char) -> Option<(&str, &str)> {
    let first = split(text, by).first()?.len();
    let start = text.len() - text.trim_start().len();
    let at = text[start + first..].find(by)? + start + first;
    Some((&text[..at], &text[at + by.len_utf8()..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> Vec<(String, String)> {
        let sheet = Sheet::new(&[&format!("a {{ {text} }}")]);
        assert_eq!(sheet.unread, Vec::<String>::new());
        let block = sheet.rules[0].block.iter();
        block
            .map(|one| {
                let name = match one.what {
                    What::Property(property) => property.name(),
                    What::Own(name) => name.text(),
                };
                (name.to_owned(), one.value.to_string())
            })
            .collect()
    }

    #[test]
    fn shorthands_are_what_they_stand_for() {
        let of = |text| {
            let said = said(text).into_iter();
            said.map(|(name, value)| format!("{name}:{value}"))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            of("margin: 1px auto 2px"),
            [
                "margin-top:1px",
                "margin-right:auto",
                "margin-bottom:2px",
                "margin-left:auto"
            ]
        );
        assert_eq!(
            of("font: 500 calc(var(--fs) + 1px) / 1.4 var(--ui)"),
            [
                "font-style:normal",
                "font-weight:500",
                "font-size:calc(var(--fs) + 1px)",
                "line-height:1.4",
                "font-family:var(--ui)"
            ]
        );
        assert_eq!(
            of("flex: 1"),
            ["flex-grow:1", "flex-shrink:1", "flex-basis:0%"]
        );
        assert_eq!(
            of("flex: 1 1 90px"),
            ["flex-grow:1", "flex-shrink:1", "flex-basis:90px"]
        );
        assert_eq!(
            of("grid-area: 1 / 3 / 3 / 4"),
            [
                "grid-row-start:1",
                "grid-column-start:3",
                "grid-row-end:3",
                "grid-column-end:4"
            ]
        );
        assert_eq!(
            of("border-bottom: 1px solid var(--border); --n: 4"),
            [
                "border-bottom-width:1px",
                "border-color:var(--border)",
                "--n:4"
            ]
        );
    }

    #[test]
    fn a_rule_asks_nothing_of_what_stands_elsewhere() {
        let sheet = Sheet::new(&[".as .chart > div:hover span { opacity: 1 }
             .as .list button:hover { opacity: 1 } .as .row:hover { opacity: 1 }"]);
        let sign = |tag: &str, class: &str| Sign {
            tag: Some(Name::of(tag)),
            classes: class.split_whitespace().map(Name::of).collect(),
            attributes: SmallVec::new(),
        };
        let hovers = |own: &Sign, around: &[Sign]| {
            let asks = sheet.asks(own).within(|| around.iter());
            asks.states != 0
        };
        let (page, box_, list) = (sign("div", "as"), sign("div", ""), sign("div", "list"));
        let chart = sign("div", "chart");
        assert!(!hovers(&box_, &[list.clone(), page.clone()]));
        assert!(hovers(&box_, &[chart.clone(), page.clone()]));
        assert!(
            !hovers(&box_, &[box_.clone(), chart, page.clone()]),
            "it stands right in it"
        );
        let button = sign("button", "");
        assert!(hovers(&button, &[box_.clone(), list, page.clone()]));
        assert!(!hovers(&button, &[box_, page.clone()]));
        assert!(hovers(&sign("div", "row"), &[page]));
    }

    #[test]
    fn rules_come_with_their_order_and_what_they_are_within() {
        let sheet = Sheet::new(&[
            "/* one { } */ a, b { color: red } @container (max-width: 300px) { c { color: blue } }",
            "@media (max-width: 640px) { d { color: red } } @supports not (border-shape: x) { e { color: red } }
             @keyframes fade { from { opacity: 0 } 50%, to { opacity: 1 } }",
        ]);
        let orders: Vec<_> = sheet.rules.iter().map(|rule| rule.order).collect();
        assert_eq!(orders, [0, 1, 2]);
        assert_eq!(sheet.rules[2].within.unwrap().most, Some(Bound::Px(300.)));
        let moments: Vec<_> = sheet.frames[&Name::of("fade")]
            .iter()
            .map(|frame| frame.at)
            .collect();
        assert_eq!(moments, [0., 0.5, 1.]);
    }
}
