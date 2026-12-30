//! What an element comes to look like: the rules that match it, the heaviest last, over what it takes
//! from what it is in. Worked out once for each way an element can stand (page.rs), and drawn from.
use crate::{
    css::{Declaration, Property, What},
    names::Name,
    split::{split, words},
    value::{self, Length, Own, Sum, Units, filled},
};
use gpui_kit::{
    AbsoluteLength, AlignContent, AlignItems, BoxShadow, Calc, CalcLengths, CalcSum, CursorStyle,
    DefiniteLength, Font, FontFallbacks, FontFeatures, FontStyle, FontWeight, GridFlow, GridLayout,
    GridLocation, GridPlacement, GridTracks, Hsla, Overflow, Pixels, SharedString,
    StrikethroughStyle, StyleRefinement, TextAlign, TextStyleRefinement, Track, TrackBound,
    TrackRepeat, UnderlineStyle, WhiteSpace, point, px, relative,
};
use std::{rc::Rc, sync::Arc};

/// How a family of letters is set: its font, those that lend it what it lacks, and how far it
/// reaches above and below the line letters stand on, for a size of 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub family: SharedString,
    pub fallbacks: FontFallbacks,
    pub features: FontFeatures,
    pub ascent: f32,
    pub descent: f32,
}

impl Face {
    /// How high a line of text of `size` is that asks for nothing else, in whole pixels of a display
    /// that shows `scale` of its own for each: as browsers take a font's ascent and descent.
    pub fn line(&self, size: f32, scale: f32) -> f32 {
        ((size * self.ascent * scale).round() + (size * self.descent * scale).round()) / scale
    }
}

/// How a box's children are laid out, and how it stands among those it is with.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Kind {
    None,
    /// Text that flows with what it stands in.
    #[default]
    Inline,
    /// A box that stands in a line of text.
    InlineBox,
    Block,
    Flex,
    Grid,
    /// A box that is not there: what is in it stands in its place.
    Contents,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum White {
    #[default]
    Normal,
    Nowrap,
    Pre,
    PreWrap,
    PreLine,
}

/// How high a line is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Line {
    #[default]
    Normal,
    /// So many times its letters.
    Times(f32),
    Px(f32),
}

/// What is in an element takes on from it.
#[derive(Clone, Debug, PartialEq)]
pub struct Letters {
    pub color: Hsla,
    pub face: Rc<Face>,
    pub size: f32,
    pub weight: f32,
    pub italic: bool,
    pub line: Line,
    pub spacing: f32,
    pub figures: bool,
    pub ligatures: bool,
    pub white: White,
    pub align: TextAlign,
    pub anywhere: bool,
    pub cursor: Option<CursorStyle>,
    pub touchable: bool,
    pub visible: bool,
    pub backwards: bool,
    pub fill: Ink,
    pub stroke: Ink,
    pub stroke_width: f32,
    pub dash: Rc<[f32]>,
    pub dash_from: f32,
    /// A drawing's lines are as wide as they say however large it is.
    pub fixed_stroke: bool,
    pub round_cap: bool,
    pub round_join: bool,
    /// How many times as large they are drawn as they were set in their lines, as by a transform
    /// (`--magnified`): what is rounded there goes by the size before that.
    pub drawn: f32,
}

/// What a part of a drawing is painted with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ink {
    None,
    Plain(Hsla),
    /// What the drawing itself has by that name.
    Of(Name),
}

impl Letters {
    /// How high a line of them is.
    pub fn line_px(&self, scale: f32) -> f32 {
        match self.line {
            Line::Normal => self.face.line(self.size, scale),
            Line::Times(times) => self.size * times,
            Line::Px(px) => px,
        }
    }

    pub fn features(&self) -> FontFeatures {
        let mut more = Vec::new();
        if self.figures {
            more.push(("tnum", 1));
        }
        if self.spacing != 0. {
            // No two letters are drawn as one then, as in a browser.
            more.extend([("liga", 0), ("clig", 0)]);
        }
        if !self.ligatures {
            more.extend([("liga", 0), ("calt", 0)]);
        }
        let own = self.face.features.0.iter().cloned();
        let more = more.into_iter().map(|(name, on)| (name.to_owned(), on));
        let features = FontFeatures(Arc::new(own.chain(more).collect()));
        features.with_letter_spacing(self.spacing / self.size.max(f32::EPSILON))
    }

    pub fn font(&self) -> Font {
        Font {
            family: self.face.family.clone(),
            features: self.features(),
            fallbacks: Some(self.face.fallbacks.clone()),
            weight: FontWeight(self.weight),
            style: match self.italic {
                true => FontStyle::Italic,
                false => FontStyle::Normal,
            },
        }
    }

    pub fn refinement(&self, scale: f32) -> TextStyleRefinement {
        let font = self.font();
        TextStyleRefinement {
            color: Some(self.color),
            font_family: Some(font.family),
            font_features: Some(font.features),
            font_fallbacks: font.fallbacks,
            font_size: Some(px(self.size).into()),
            line_height: Some(px(self.line_px(scale)).into()),
            font_weight: Some(font.weight),
            font_style: Some(font.style),
            white_space: Some(match self.white {
                White::Nowrap | White::Pre => WhiteSpace::Nowrap,
                _ => WhiteSpace::Normal,
            }),
            text_align: Some(self.align),
            ..TextStyleRefinement::default()
        }
    }
}

/// What fills a box, one layer of it.
#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    Plain(Hsla),
    /// Along `angle` degrees, by where each color stands.
    Linear {
        angle: f32,
        stops: Vec<(Hsla, Option<Length>)>,
        repeats: bool,
    },
    Conic {
        stops: Vec<(Hsla, Option<Length>)>,
    },
    Radial {
        stops: Vec<(Hsla, Option<Length>)>,
        at: (Length, Length),
        reach: Reach,
    },
}

/// How far a gradient goes out from its middle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Reach {
    /// To the corner that is furthest from there.
    #[default]
    Corner,
    /// To the nearest side, across and down each by itself.
    Side,
    /// So far across and so far down.
    Of(Length, Length),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub paint: Paint,
    /// How large a piece of it is, where it stands and whether it goes on, if not all of the box.
    pub size: Option<(Length, Length)>,
    pub at: (Length, Length),
    pub repeats: bool,
    /// Inside the padding alone.
    pub within_padding: bool,
}

/// An outline other than a rounded box: its corners, one after another.
pub type Outline = Rc<[(Sum, Sum)]>;

#[derive(Clone, Debug, PartialEq)]
pub struct Transition {
    /// None for all.
    pub of: Option<Property>,
    pub takes: f32,
    pub curve: [f32; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    pub name: Name,
    pub takes: f32,
    pub after: f32,
    pub curve: Curve,
    /// How often it runs, none for as long as it shows.
    pub times: Option<f32>,
    pub stays: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    Along([f32; 4]),
    Steps(u32),
}

const EASE: [f32; 4] = [0.25, 0.1, 0.25, 1.];

/// An element, worked out.
#[derive(Clone, Debug)]
pub struct Computed {
    pub kind: Kind,
    /// Laid out by the page's edge, not among its siblings.
    pub absolute: bool,
    /// What stands in it by its edges goes by this.
    pub positioned: bool,
    pub sticks: Option<f32>,
    pub order: i32,
    pub above: i32,
    /// How it is laid out, and what of its look GPUI has the same.
    pub style: StyleRefinement,
    pub letters: Rc<Letters>,
    pub own: Rc<Own>,
    pub ellipsis: bool,
    pub lines: Option<usize>,
    pub underline: Option<Option<Hsla>>,
    pub strikes: bool,
    pub scrolls: [bool; 2],
    pub layers: Vec<Layer>,
    /// They color the letters in it (`background-clip: text`) and no box.
    pub on_letters: bool,
    pub shadows: Vec<BoxShadow>,
    pub radii: [Length; 4],
    pub border: Option<Hsla>,
    pub outline: Option<(f32, Hsla, f32)>,
    pub opacity: f32,
    pub brightness: f32,
    pub shape: Option<Outline>,
    pub clip: Option<Outline>,
    /// Of its background the round in its middle alone shows.
    pub round: Option<Round>,
    /// Its corners are cut out square rather than round.
    pub notched: bool,
    /// Shown in cells.
    pub cells: Option<Cells>,
    /// How much of what goes around in it is left clear in its middle, as a share of its radius.
    pub hollow: f32,
    /// Shown but for so much at its top, right, foot and left, while it moves so.
    pub cut: Option<[Sum; 4]>,
    pub moved: (Length, Length),
    pub scale: f32,
    /// Where it grows from and shrinks to, as shares of its box.
    pub origin: (f32, f32),
    pub turned: f32,
    pub transitions: Vec<Transition>,
    pub animations: Vec<Animation>,
    pub content: Option<SharedString>,
    /// How it stands in a line of text.
    pub stands: Aligned,
    /// Rules of what is in it go by how wide it is.
    pub contains: bool,
    pub cover: Option<SharedString>,
    /// How much larger everything in it is than it says, with all it is in.
    pub zoom: f32,
}

/// The round in the middle of a box that alone shows of it. Its radius is a share of the box's side: the one
/// it had, the one it comes to, and how far it is from that to this.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Round {
    from: f32,
    to: f32,
    along: f32,
}

impl Round {
    pub fn of(share: f32) -> Self {
        Self {
            from: share,
            to: share,
            along: 1.,
        }
    }

    /// On its way from what shows of `from` to `to`.
    pub fn between(from: Self, to: Self, along: f32) -> Self {
        Self {
            from: from.from + (from.to - from.from) * from.along,
            to: to.to,
            along,
        }
    }

    /// How many pixels of the display it is wide in a box of `side`. At rest it leaves whole ones free around
    /// it, as many at either side: so its edge is as sharp as a box's, and it stands in the very middle of
    /// what is around it, whatever size it has. On its way it goes from the one such size to the other.
    pub fn across(self, side: f32) -> f32 {
        let room = ((side * 64.).round() / 64.).ceil();
        let at_rest = |share: f32| {
            let free = room / 2. - side * share;
            // Between two it is the smaller one, though a float may have it a hair before the middle.
            room - 2. * (free + 0.5 + 1. / 256.).floor()
        };
        let (from, to) = (at_rest(self.from), at_rest(self.to));
        from + (to - from) * self.along
    }
}

/// Shown in cells side by side and one above another: how long each is and how much of it shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cells {
    pub across: Option<(f32, f32)>,
    pub down: Option<(f32, f32)>,
}

/// `vertical-align`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Aligned {
    /// On the line, so much above it.
    Raised(f32),
    Top,
    Middle,
    Bottom,
}

impl Aligned {
    pub fn raised(self) -> f32 {
        match self {
            Self::Raised(raised) => raised,
            _ => 0.,
        }
    }
}

const NOTHING: Length = Length::Of(Sum { px: 0., share: 0. });

/// What a page is worked out with beside its sheet.
pub struct Setting<'a> {
    /// A button in a block is no wider than what is in it, as no other box of its kind.
    pub shrinks: bool,
    /// How many pixels of the display one of the window's is.
    pub scale: f32,
    pub face: &'a dyn Fn(&str) -> Rc<Face>,
    /// How wide a zero is in some letters.
    pub zero: &'a dyn Fn(&Font, f32) -> f32,
}

impl Setting<'_> {
    /// The letters everything begins with.
    pub fn first_letters(&self) -> Letters {
        Letters {
            color: gpui_kit::black(),
            face: (self.face)("sans-serif"),
            size: 16.,
            weight: 400.,
            italic: false,
            line: Line::Normal,
            spacing: 0.,
            figures: false,
            ligatures: true,
            white: White::Normal,
            align: TextAlign::Left,
            anywhere: false,
            cursor: None,
            touchable: true,
            visible: true,
            backwards: false,
            fill: Ink::Plain(gpui_kit::black()),
            stroke: Ink::None,
            stroke_width: 1.,
            dash: Rc::new([]),
            dash_from: 0.,
            fixed_stroke: false,
            round_cap: false,
            round_join: false,
            drawn: 1.,
        }
    }
}

/// What `said`, in the order of its weight, comes to for an element in `around`.
pub fn compute(said: &[&Declaration], around: Option<&Computed>, setting: &Setting) -> Computed {
    // The last of each property stands.
    let mut last: Vec<Option<&Declaration>> = vec![None; Property::COUNT];
    let mut own = Vec::new();
    for declaration in said {
        match declaration.what {
            What::Property(property) => last[property as usize] = Some(declaration),
            What::Own(name) => own.push((name, declaration.value.clone())),
        }
    }
    let magnified = own
        .iter()
        .any(|(name, _): &(Name, _)| name.text() == "--magnified");
    let own = match (own.is_empty(), around) {
        (true, Some(around)) => around.own.clone(),
        (_, around) => {
            let around = around.map(|around| around.own.clone());
            // A value that names another is what that is here, not where it is used.
            let within = around.clone().unwrap_or_default();
            let own = own.into_iter().map(|(name, value)| {
                let value: Rc<str> = match value.contains(&*format!("var({}", name.text())) {
                    true => filled(&value, &within).into(),
                    false => value,
                };
                (name, value)
            });
            Rc::new(Own::new(own, around))
        }
    };
    let values = own.clone();
    let of_own = |property: Property| {
        let declaration = last[property as usize]?;
        let value = filled(&declaration.value, &values);
        (value.trim() != "initial" && value.trim() != "unset").then_some(value)
    };
    let of = of_own;
    let nearer = of(Property::Zoom)
        .and_then(|zoom| value::number(&zoom))
        .unwrap_or(1.);
    let zoom = around.map_or(1., |around| around.zoom) * nearer;
    let mut letters = letters(&of, around, setting, [nearer, zoom]);
    if magnified {
        letters.drawn = zoom;
    }
    let zero = letters.size * 0.6;
    let mut units = Units {
        em: letters.size,
        ch: zero,
        zoom,
    };
    if said.iter().any(|one| one.value.contains("ch")) {
        units.ch = (setting.zero)(&letters.font(), letters.size);
    }
    let mut computed = Computed {
        kind: Kind::Inline,
        absolute: false,
        positioned: false,
        sticks: None,
        order: 0,
        above: 0,
        style: StyleRefinement::default(),
        letters: match around {
            Some(around) if *around.letters == letters => around.letters.clone(),
            _ => Rc::new(letters),
        },
        own,
        ellipsis: false,
        lines: None,
        underline: None,
        strikes: false,
        scrolls: [false; 2],
        layers: Vec::new(),
        on_letters: false,
        shadows: Vec::new(),
        radii: [NOTHING; 4],
        border: None,
        outline: None,
        opacity: 1.,
        brightness: 1.,
        shape: None,
        clip: None,
        round: None,
        notched: false,
        cells: None,
        hollow: 0.,
        cut: None,
        moved: (NOTHING, NOTHING),
        scale: 1.,
        origin: (0.5, 0.5),
        turned: 0.,
        transitions: Vec::new(),
        animations: Vec::new(),
        content: None,
        stands: Aligned::Raised(0.),
        contains: false,
        cover: None,
        zoom,
    };
    computed.lay_out(&of, units, setting, around);
    computed.look(&of, units, around);
    computed.move_(&of, units);
    computed
}

type Said<'a, 'b> = &'a dyn Fn(Property) -> Option<std::borrow::Cow<'b, str>>;

fn letters(
    of: Said,
    around: Option<&Computed>,
    setting: &Setting,
    [nearer, zoom]: [f32; 2],
) -> Letters {
    use Property::*;
    let mut letters = match around {
        Some(around) => (*around.letters).clone(),
        None => setting.first_letters(),
    };
    if nearer != 1. {
        letters.size *= nearer;
        letters.spacing *= nearer;
        if let Line::Px(px) = letters.line {
            letters.line = Line::Px(px * nearer);
        }
    }
    let taken = |property: Property| of(property).filter(|value| value.trim() != "inherit");
    if let Some(family) = taken(FontFamily) {
        letters.face = (setting.face)(&family);
    }
    if let Some(size) = taken(FontSize) {
        // By the letters around it, a share as well.
        let units = Units {
            em: letters.size,
            ch: letters.size * 0.6,
            zoom,
        };
        letters.size = match size.as_ref() {
            "smaller" => letters.size / 1.2,
            size => match value::length(size, units) {
                Some(Length::Of(sum)) => sum.px + sum.share * letters.size,
                _ => letters.size,
            },
        };
    }
    if let Some(weight) = taken(FontWeight) {
        letters.weight = match weight.as_ref() {
            "normal" => 400.,
            "bold" => 700.,
            weight => value::number(weight).unwrap_or(400.),
        };
    }
    if let Some(style) = taken(FontStyle) {
        letters.italic = style == "italic";
    }
    let units = Units {
        em: letters.size,
        ch: letters.size * 0.6,
        zoom,
    };
    // Those of a drawing are its own, whose box is what is zoomed.
    let plain = Units { zoom: 1., ..units };
    if let Some(line) = taken(LineHeight) {
        letters.line = match line.as_ref() {
            "normal" => Line::Normal,
            line => match value::length(line, units) {
                Some(Length::Of(sum)) if sum.px != 0. || sum.share != 0. => {
                    Line::Px(sum.px + sum.share * letters.size)
                }
                _ => value::number(line).map_or(Line::Normal, Line::Times),
            },
        };
    }
    if let Some(spacing) = taken(LetterSpacing) {
        letters.spacing = value::px(&spacing, units).unwrap_or(0.);
    }
    if let Some(color) = taken(Color) {
        letters.color = value::color(&color, letters.color).unwrap_or(letters.color);
    }
    if let Some(figures) = taken(FontVariantNumeric) {
        letters.figures = figures.contains("tabular-nums");
    }
    if let Some(ligatures) = taken(FontVariantLigatures) {
        letters.ligatures = ligatures != "none";
    }
    if let Some(white) = taken(Property::WhiteSpace) {
        letters.white = match white.as_ref() {
            "nowrap" => White::Nowrap,
            "pre" => White::Pre,
            "pre-wrap" => White::PreWrap,
            "pre-line" => White::PreLine,
            _ => White::Normal,
        };
    }
    if let Some(align) = taken(Property::TextAlign) {
        letters.align = match align.as_ref() {
            "center" => gpui_kit::TextAlign::Center,
            "right" | "end" => gpui_kit::TextAlign::Right,
            _ => gpui_kit::TextAlign::Left,
        };
    }
    if let Some(wrap) = taken(OverflowWrap) {
        letters.anywhere = wrap != "normal";
    }
    if let Some(cursor) = taken(Cursor) {
        letters.cursor = match cursor.as_ref() {
            "pointer" => Some(CursorStyle::PointingHand),
            "text" => Some(CursorStyle::IBeam),
            "grab" => Some(CursorStyle::OpenHand),
            "grabbing" => Some(CursorStyle::ClosedHand),
            "crosshair" => Some(CursorStyle::Crosshair),
            "col-resize" => Some(CursorStyle::ResizeLeftRight),
            "row-resize" => Some(CursorStyle::ResizeUpDown),
            "default" => Some(CursorStyle::Arrow),
            _ => None,
        };
    }
    if let Some(events) = taken(PointerEvents) {
        letters.touchable = events != "none";
    }
    if let Some(visible) = taken(Property::Visibility) {
        letters.visible = visible != "hidden";
    }
    if let Some(direction) = taken(Direction) {
        letters.backwards = direction == "rtl";
    }
    let shade = |value: &str| {
        let value = value.trim();
        let named = value
            .strip_prefix("url(#")
            .and_then(|name| name.strip_suffix(')'));
        match (named, value) {
            (Some(name), _) => Ink::Of(Name::of(name)),
            (None, "none") => Ink::None,
            (None, value) => value::color(value, letters.color).map_or(Ink::None, Ink::Plain),
        }
    };
    if let Some(fill) = taken(Property::Fill) {
        letters.fill = shade(&fill);
    }
    if let Some(stroke) = taken(Stroke) {
        letters.stroke = shade(&stroke);
    }
    if let Some(width) = taken(StrokeWidth) {
        letters.stroke_width = value::px(&width, plain)
            .filter(|px| *px != 0.)
            .or_else(|| value::number(&width))
            .unwrap_or(1.);
    }
    if let Some(dash) = taken(StrokeDash) {
        let spaced = dash.replace(',', " ");
        letters.dash = words(&spaced)
            .into_iter()
            .filter_map(value::number)
            .collect();
    }
    if let Some(from) = taken(StrokeDashFrom) {
        letters.dash_from = value::px(&from, plain)
            .filter(|px| *px != 0.)
            .or_else(|| value::number(&from))
            .unwrap_or(0.);
    }
    if let Some(effect) = taken(VectorEffect) {
        letters.fixed_stroke = effect == "non-scaling-stroke";
    }
    if let Some(cap) = taken(StrokeCap) {
        letters.round_cap = cap == "round";
    }
    if let Some(join) = taken(StrokeJoin) {
        letters.round_join = join == "round";
    }
    letters
}

/// A length of a share and pixels, which is worked out as it is laid out.
fn mixed(length: Option<Length>) -> Option<Calc> {
    let of = |sum: Sum| CalcSum {
        share: sum.share,
        pixels: sum.px,
    };
    match length? {
        Length::Of(sum) if sum.px != 0. && sum.share != 0. => Some(Calc::Sum(of(sum))),
        Length::Least(one, other) => Some(Calc::Least(of(one), of(other))),
        Length::Most(one, other) => Some(Calc::Most(of(one), of(other))),
        Length::MinContent => Some(Calc::MinContent),
        Length::MaxContent => Some(Calc::MaxContent),
        Length::FitContent => Some(Calc::FitContent),
        _ => None,
    }
}

/// A length as GPUI lays it out, but for what adds a share and pixels.
fn laid(length: Length) -> gpui_kit::Length {
    match length {
        Length::Of(Sum {
            px: length,
            share: 0.,
        }) => px(length).into(),
        Length::Of(Sum { share, .. }) => relative(share).into(),
        _ => gpui_kit::Length::Auto,
    }
}

fn definite(sum: Sum) -> DefiniteLength {
    match sum.share == 0. {
        true => px(sum.px).into(),
        false => relative(sum.share),
    }
}

fn aligned(text: &str) -> Option<AlignItems> {
    Some(match text {
        "center" => AlignItems::Center,
        "start" | "left" | "self-start" => AlignItems::Start,
        "end" | "right" | "self-end" => AlignItems::End,
        "flex-start" => AlignItems::FlexStart,
        "flex-end" => AlignItems::FlexEnd,
        "baseline" => AlignItems::Baseline,
        "stretch" => AlignItems::Stretch,
        _ => return None,
    })
}

fn shared_out(text: &str) -> Option<AlignContent> {
    Some(match text {
        "center" => AlignContent::Center,
        "start" | "left" => AlignContent::Start,
        "end" | "right" => AlignContent::End,
        "flex-start" => AlignContent::FlexStart,
        "flex-end" => AlignContent::FlexEnd,
        "space-between" => AlignContent::SpaceBetween,
        "space-around" => AlignContent::SpaceAround,
        "space-evenly" => AlignContent::SpaceEvenly,
        "stretch" => AlignContent::Stretch,
        _ => return None,
    })
}

fn placement(text: &str) -> GridPlacement {
    let text = text.trim();
    if let Some(span) = text.strip_prefix("span") {
        return GridPlacement::Span(value::number(span).unwrap_or(1.) as u16);
    }
    match value::number(text) {
        Some(line) => GridPlacement::Line(line as i16),
        None => GridPlacement::Auto,
    }
}

fn bound(text: &str, units: Units) -> TrackBound {
    if let Some(share) = text.trim().strip_suffix("fr") {
        return TrackBound::Fraction(share.parse().unwrap_or(1.));
    }
    match value::length(text, units) {
        Some(Length::MinContent) => TrackBound::MinContent,
        Some(Length::MaxContent) => TrackBound::MaxContent,
        Some(Length::Of(sum)) => TrackBound::Length(definite(sum)),
        // No track is wider than the grid and none asks for more than the pixels.
        Some(Length::Least(one, two)) => {
            TrackBound::Length(definite(if one.share == 0. { one } else { two }))
        }
        _ => TrackBound::Auto,
    }
}

fn track(text: &str, units: Units) -> Track {
    let text = text.trim();
    if let Some(inside) = text.strip_prefix("minmax(")
        && let [min, max] = split(inside.strip_suffix(')').unwrap_or(inside), ',').as_slice()
    {
        return Track {
            min: bound(min, units),
            max: bound(max, units),
        };
    }
    match bound(text, units) {
        TrackBound::Fraction(share) => Track {
            min: TrackBound::Auto,
            max: TrackBound::Fraction(share),
        },
        bound => Track {
            min: bound,
            max: bound,
        },
    }
}

/// Tracks as `grid-template-columns` lists them. `calc()` within a flexible share is worked out here.
fn tracks(text: &str, units: Units) -> Vec<GridTracks> {
    if text.trim() == "none" {
        return Vec::new();
    }
    let part = |part: &str| {
        let Some(inside) = part.strip_prefix("repeat(") else {
            return GridTracks::One(track(part, units));
        };
        let inside = inside.strip_suffix(')').unwrap_or(inside);
        let (times, tracks) = inside.split_once(',').unwrap_or(("1", inside));
        let times = match times.trim() {
            "auto-fill" => TrackRepeat::Fill,
            "auto-fit" => TrackRepeat::Fit,
            times => TrackRepeat::Times(value::number(times).unwrap_or(1.) as u16),
        };
        let tracks = words(tracks).into_iter().map(|one| track(one, units));
        GridTracks::Repeat(times, tracks.collect())
    };
    // None at all is no grid of its own: `repeat(0, …)`.
    let parts = words(text).into_iter().map(part);
    parts
        .filter(|part| !matches!(part, GridTracks::Repeat(TrackRepeat::Times(0), _)))
        .collect()
}

impl Computed {
    /// Whether it ends lines that do not fit with an ellipsis, which no box within it does by that.
    pub fn cuts_text(&self) -> bool {
        self.ellipsis || self.lines.is_some()
    }

    /// Whether it is a grid of one column whose rows are as high as what is in them.
    fn has_rows_of_their_own(&self) -> bool {
        let Some(grid) = &self.style.grid_layout else {
            return false;
        };
        let one = matches!(&grid.columns[..], [] | [GridTracks::One(_)]);
        one && grid.rows.is_empty() && grid.auto_rows.is_empty() && grid.flow == GridFlow::Row
    }

    fn lay_out(&mut self, of: Said, units: Units, setting: &Setting, around: Option<&Computed>) {
        use Property::*;
        let length = |property: Property| of(property).and_then(|text| value::length(&text, units));
        let style = &mut self.style;
        let kind = match of(Property::Display).as_deref() {
            Some("none") => Kind::None,
            Some("block" | "-webkit-box" | "list-item" | "flow-root" | "table") => Kind::Block,
            Some("flex") => Kind::Flex,
            Some("grid") => Kind::Grid,
            Some("inline-block" | "inline-flex" | "inline-grid") => Kind::InlineBox,
            Some("contents") => Kind::Contents,
            _ => Kind::Inline,
        };
        self.kind = kind;
        style.display = Some(match of(Property::Display).as_deref() {
            Some("none") => gpui_kit::Display::None,
            Some("flex" | "inline-flex") => gpui_kit::Display::Flex,
            Some("grid" | "inline-grid") => gpui_kit::Display::Grid,
            _ => gpui_kit::Display::Block,
        });
        match of(Property::Position).as_deref() {
            Some("absolute" | "fixed") => {
                self.absolute = true;
                self.positioned = true;
                style.position = Some(gpui_kit::Position::Absolute);
            }
            Some("sticky") => {
                self.positioned = true;
                self.sticks = length(Top).and_then(Length::px);
            }
            Some("relative") => self.positioned = true,
            _ => {}
        }
        if let Some(order) = of(Order) {
            self.order = value::number(&order).unwrap_or(0.) as i32;
        }
        if let Some(above) = of(ZIndex) {
            self.above = value::number(&above).unwrap_or(0.) as i32;
        }
        let mut calcs = CalcLengths::default();
        let four = |sides: [Option<Length>; 4]| sides.map(mixed);
        let margins = [MarginTop, MarginRight, MarginBottom, MarginLeft].map(&length);
        let sides = [Top, Right, Bottom, Left].map(&length);
        calcs.margin = four(margins);
        if self.positioned && self.sticks.is_none() {
            calcs.inset = four(sides);
            let [top, right, bottom, left] = sides.map(|side| side.map(laid));
            style.inset.top = top;
            style.inset.right = right;
            style.inset.bottom = bottom;
            style.inset.left = left;
        }
        let [top, right, bottom, left] = margins.map(|side| side.map(laid));
        style.margin.top = top;
        style.margin.right = right;
        style.margin.bottom = bottom;
        style.margin.left = left;
        let padding = |property: Property| match length(property) {
            Some(Length::Of(sum)) => Some(definite(sum)),
            _ => None,
        };
        let paddings = [PaddingTop, PaddingRight, PaddingBottom, PaddingLeft];
        calcs.padding = four(paddings.map(&length));
        style.padding.top = padding(PaddingTop);
        style.padding.right = padding(PaddingRight);
        style.padding.bottom = padding(PaddingBottom);
        style.padding.left = padding(PaddingLeft);
        let border = |property: Property| -> Option<AbsoluteLength> {
            length(property)
                .and_then(Length::px)
                .map(|width| px(width).into())
        };
        style.border_widths.top = border(BorderTop);
        style.border_widths.right = border(BorderRight);
        style.border_widths.bottom = border(BorderBottom);
        style.border_widths.left = border(BorderLeft);
        for (size, least, most, wide) in [
            (Width, MinWidth, MaxWidth, true),
            (Height, MinHeight, MaxHeight, false),
        ] {
            let (size, least, most) = (length(size), length(least), length(most));
            let (mut own, own_least, own_most) = (mixed(size), mixed(least), mixed(most));
            let auto = matches!(size, None | Some(Length::Auto));
            if wide && auto && setting.shrinks && !self.absolute {
                own = Some(Calc::FitContent);
            }
            // A row of a grid is as high as what is in it, though that would be cut were it lower. GPUI
            // has such a one take no room, as if the grid had to be as low as it can be.
            if !wide && auto && least.is_none() && !self.absolute {
                let cut = of(OverflowY).is_some_and(|text| matches!(&*text, "hidden" | "clip"));
                if cut && around.is_some_and(Computed::has_rows_of_their_own) {
                    own = Some(Calc::MaxContent);
                }
            }
            // What a least or a most may not be by what is in it.
            let of_length = |calc: Option<Calc>| {
                calc.filter(|calc| {
                    !matches!(calc, Calc::MinContent | Calc::MaxContent | Calc::FitContent)
                })
            };
            let (own_least, own_most) = (of_length(own_least), of_length(own_most));
            let most = match most {
                Some(Length::None | Length::Auto) | None => None,
                Some(most) => Some(laid(most)),
            };
            let (own, least) = {
                let at = usize::from(!wide);
                calcs.size[at] = own;
                calcs.min_size[at] = own_least;
                calcs.max_size[at] = own_most;
                (size.map(laid), least.map(laid))
            };
            if wide {
                style.size.width = own;
                style.min_size.width = least;
                style.max_size.width = most;
            } else {
                style.size.height = own;
                style.min_size.height = least;
                style.max_size.height = most;
            }
        }
        if let Some(ratio) = of(AspectRatio) {
            let parts = split(&ratio, '/');
            let part = |at: usize| parts.get(at).and_then(|part| value::number(part));
            if let Some(wide) = part(0) {
                style.aspect_ratio = Some(wide / part(1).unwrap_or(1.));
            }
        }
        // Flex.
        style.flex_direction = of(Property::FlexDirection).map(|way| match way.as_ref() {
            "column" => gpui_kit::FlexDirection::Column,
            "row-reverse" => gpui_kit::FlexDirection::RowReverse,
            "column-reverse" => gpui_kit::FlexDirection::ColumnReverse,
            _ => gpui_kit::FlexDirection::Row,
        });
        style.flex_wrap = of(Property::FlexWrap).map(|wrap| match wrap.as_ref() {
            "wrap" => gpui_kit::FlexWrap::Wrap,
            "wrap-reverse" => gpui_kit::FlexWrap::WrapReverse,
            _ => gpui_kit::FlexWrap::NoWrap,
        });
        style.flex_grow = of(FlexGrow).and_then(|grow| value::number(&grow));
        style.flex_shrink = of(FlexShrink).and_then(|shrink| value::number(&shrink));
        // A share is one even where it is none: without anything it is of, it is as large as what
        // is in the box.
        style.flex_basis = of(FlexBasis).and_then(|text| {
            let share = text.trim().strip_suffix('%');
            match share.and_then(|share| share.parse::<f32>().ok()) {
                Some(share) => Some(relative(share / 100.).into()),
                None => value::length(&text, units).map(laid),
            }
        });
        calcs.flex_basis = mixed(length(FlexBasis));
        if calcs != CalcLengths::default() {
            style.calcs = Some(Arc::new(calcs));
        }
        style.align_items = of(Property::AlignItems).and_then(|text| aligned(text.trim()));
        style.align_self = of(AlignSelf).and_then(|text| aligned(text.trim()));
        style.align_content = of(Property::AlignContent).and_then(|text| shared_out(text.trim()));
        style.justify_content = of(JustifyContent).and_then(|text| shared_out(text.trim()));
        style.justify_items = of(JustifyItems).and_then(|text| aligned(text.trim()));
        style.justify_self = of(JustifySelf).and_then(|text| aligned(text.trim()));
        let gap = |property: Property| match length(property) {
            Some(Length::Of(sum)) => Some(definite(sum)),
            _ => None,
        };
        style.gap.height = gap(RowGap);
        style.gap.width = gap(ColumnGap);
        // Grid.
        if style.display == Some(gpui_kit::Display::Grid) {
            let list = |property: Property| of(property).map(|text| tracks(&text, units));
            let one = |property: Property| {
                let text = of(property);
                text.map(|text| {
                    words(&text)
                        .into_iter()
                        .map(|one| track(one, units))
                        .collect()
                })
            };
            style.grid_layout = Some(Arc::new(GridLayout {
                columns: list(GridColumns).unwrap_or_default(),
                rows: list(GridRows).unwrap_or_default(),
                auto_columns: one(GridAutoColumns).unwrap_or_default(),
                auto_rows: one(GridAutoRows).unwrap_or_default(),
                flow: match of(GridAutoFlow).as_deref() {
                    Some("column") => GridFlow::Column,
                    _ => GridFlow::Row,
                },
            }));
        }
        let place = [GridRowStart, GridRowEnd, GridColumnStart, GridColumnEnd].map(|end| {
            let text = of(end);
            text.map_or(GridPlacement::Auto, |text| placement(&text))
        });
        if place != [GridPlacement::Auto; 4] {
            style.grid_location = Some(GridLocation {
                row: place[0]..place[1],
                column: place[2]..place[3],
            });
        }
        // What does not fit.
        let over = |property: Property| match of(property).as_deref() {
            Some("auto" | "scroll") => (gpui_kit::Overflow::Hidden, true),
            Some("hidden" | "clip") => (gpui_kit::Overflow::Hidden, false),
            _ => (gpui_kit::Overflow::Visible, false),
        };
        let (x, y) = (over(OverflowX), over(OverflowY));
        style.overflow = point(Some(x.0), Some(y.0)).into_refinement();
        self.scrolls = [x.1, y.1];
        self.contains = of(Container).is_some_and(|text| text.contains("size"));
        // Text in lines.
        self.ellipsis = of(Property::TextOverflow).is_some_and(|text| text == "ellipsis");
        self.lines = of(LineClamp)
            .and_then(|text| value::number(&text))
            .map(|lines| lines as usize);
        self.stands = match of(VerticalAlign).as_deref() {
            Some("top") => Aligned::Top,
            Some("middle") => Aligned::Middle,
            Some("bottom") => Aligned::Bottom,
            _ => Aligned::Raised(length(VerticalAlign).and_then(Length::px).unwrap_or(0.)),
        };
        style.text = self.letters.refinement(setting.scale);
        if self.ellipsis || self.lines.is_some() {
            style.text.text_overflow = Some(gpui_kit::TextOverflow::Truncate("…".into()));
        }
        style.text.line_clamp = self.lines;
        let line = of(TextDecoration);
        let shade =
            of(TextDecorationColor).and_then(|text| value::color(&text, self.letters.color));
        match line.as_deref() {
            Some("underline") => {
                self.underline = Some(shade);
                style.text.underline = Some(UnderlineStyle {
                    thickness: px((self.letters.size / 10.).max(1. / setting.scale)),
                    color: shade,
                    wavy: false,
                });
            }
            Some("line-through") => {
                self.strikes = true;
                style.text.strikethrough = Some(StrikethroughStyle {
                    thickness: px(1.),
                    color: shade,
                });
            }
            _ => {}
        }
        style.mouse_cursor = self.letters.cursor.filter(|_| self.letters.touchable);
        if let Some(fit) = of(ObjectFit) {
            self.cover = Some(fit.into_owned().into());
        }
        if let Some(content) = of(Content) {
            let content = content.trim();
            if content != "none" && content != "normal" {
                let text = content.trim_matches(['"', '\'']);
                self.content = Some(text.to_owned().into());
            }
        }
    }

    fn look(&mut self, of: Said, units: Units, around: Option<&Computed>) {
        use Property::*;
        let current = self.letters.color;
        let shade = |text: &str| value::color(text, current);
        let takes = |text: &str| around.filter(|_| text.trim() == "inherit");
        if let Some(text) = of(Background) {
            self.layers = match takes(&text) {
                Some(around) => around.layers.clone(),
                None => layers(&text, current, units),
            };
            let two = |property: Property| -> Option<(Length, Length)> {
                let text = of(property)?;
                let parts = words(&text);
                let one = value::length(parts.first()?, units)?;
                let other = parts.get(1).and_then(|part| value::length(part, units));
                Some((one, other.unwrap_or(Length::Auto)))
            };
            let (size, at) = (two(BackgroundSize), two(BackgroundPosition));
            for layer in &mut self.layers {
                layer.size = size.or(layer.size);
                layer.at = at.unwrap_or(layer.at);
            }
        }
        self.on_letters = of(BackgroundClip).is_some_and(|text| text == "text");
        if let Some(text) = of(Property::BoxShadow) {
            self.shadows = shadows(&text, current, units);
        }
        let corners = [
            RadiusTopLeft,
            RadiusTopRight,
            RadiusBottomRight,
            RadiusBottomLeft,
        ];
        let mut at = 0..4;
        self.radii = corners.map(|corner| {
            let at = at.next().unwrap_or(0);
            let text = of(corner);
            if let Some(around) = text.as_deref().and_then(takes) {
                return around.radii[at];
            }
            text.and_then(|text| value::length(&text, units))
                .unwrap_or(NOTHING)
        });
        self.border = of(BorderColor).and_then(|text| shade(&text));
        let wide = of(OutlineWidth)
            .and_then(|text| value::px(&text, units))
            .unwrap_or(0.);
        if wide > 0. {
            let color = of(OutlineColor)
                .and_then(|text| shade(&text))
                .unwrap_or(current);
            let offset = of(OutlineOffset)
                .and_then(|text| value::px(&text, units))
                .unwrap_or(0.);
            self.outline = Some((wide, color, offset));
        }
        if let Some(opacity) = of(Opacity) {
            self.opacity = value::number(&opacity).unwrap_or(1.).clamp(0., 1.);
        }
        if let Some(filter) = of(Filter) {
            let inside = filter.trim().strip_prefix("brightness(");
            let inside = inside.and_then(|inside| inside.strip_suffix(')'));
            self.brightness = inside.and_then(value::number).unwrap_or(1.);
        }
        let outline = |property: Property| {
            let text = of(property)?;
            let inside = text
                .trim()
                .strip_prefix("polygon(")?
                .strip_suffix(')')?
                .to_owned();
            let corners = split(&inside, ',').into_iter().filter_map(|corner| {
                let [x, y] = words(corner).as_slice().try_into().ok()?;
                match (value::length(x, units)?, value::length(y, units)?) {
                    (Length::Of(x), Length::Of(y)) => Some((x, y)),
                    _ => None,
                }
            });
            Some(corners.collect::<Vec<_>>().into())
        };
        self.shape = outline(Shape);
        self.clip = outline(ClipPath);
        self.round = of(ClipPath).and_then(|text| {
            let inside = text.trim().strip_prefix("circle(")?.strip_suffix(')')?;
            let share: f32 = inside.trim().strip_suffix('%')?.parse().ok()?;
            Some(Round::of(share / 100.))
        });
        self.notched = of(CornerShape).is_some_and(|text| text.trim() == "notch");
        if let Some(mask) = of(Mask) {
            let mut cells = Cells::default();
            for layer in split(&mask, ',') {
                // `#000 0 4px, transparent 0 5.33px`: so much of each stretch shows.
                let Some(inside) = layer.strip_prefix("repeating-linear-gradient(") else {
                    continue;
                };
                let across = inside.starts_with("90deg");
                let ends = split(inside, ',').into_iter().filter_map(|stop| {
                    let last = *words(stop.trim_end_matches(')')).last()?;
                    value::px(last, units)
                });
                let ends: Vec<f32> = ends.collect();
                if let [.., shows, all] = ends.as_slice() {
                    let own = Some((*all, *shows));
                    match across {
                        true => cells.across = own,
                        false => cells.down = own,
                    }
                }
            }
            self.cells = (cells != Cells::default()).then_some(cells);
            // `farthest-side, transparent 62%, #000 65%`: a ring of what goes around.
            if let Some(inside) = mask.strip_prefix("radial-gradient(farthest-side,") {
                let ends = split(inside, ',').into_iter().filter_map(|stop| {
                    let last = *words(stop.trim_end_matches(')')).last()?;
                    last.strip_suffix('%')?.parse::<f32>().ok()
                });
                let ends: Vec<f32> = ends.collect();
                if let [clear, shows] = ends[..] {
                    self.hollow = (clear + shows) / 200.;
                }
            }
        }
    }

    fn move_(&mut self, of: Said, units: Units) {
        use Property::*;
        let length = |text: &str| value::length(text, units).unwrap_or(NOTHING);
        if let Some(text) = of(Translate)
            && text != "none"
        {
            let parts = words(&text);
            let at = |at: usize| parts.get(at).map_or(NOTHING, |part| length(part));
            self.moved = (at(0), at(1));
        }
        if let Some(text) = of(Scale) {
            self.scale = value::number(&text).unwrap_or(1.);
        }
        if let Some(text) = of(TransformOrigin) {
            for word in words(&text) {
                match word {
                    "left" => self.origin.0 = 0.,
                    "right" => self.origin.0 = 1.,
                    "top" => self.origin.1 = 0.,
                    "bottom" => self.origin.1 = 1.,
                    _ => {}
                }
            }
        }
        if let Some(text) = of(Rotate) {
            self.turned = value::number(&text).unwrap_or(0.);
        }
        if let Some(text) = of(Transform) {
            for part in words(&text) {
                let Some((name, inside)) = part.split_once('(') else {
                    continue;
                };
                let inside = split(inside.strip_suffix(')').unwrap_or(inside), ',');
                let first = inside.first().copied().unwrap_or("0");
                match name {
                    "translateX" => self.moved.0 = length(first),
                    "translateY" => self.moved.1 = length(first),
                    "translate" => {
                        self.moved = (length(first), length(inside.get(1).copied().unwrap_or("0")));
                    }
                    "scale" => self.scale = value::number(first).unwrap_or(1.),
                    "rotate" => self.turned = value::number(first).unwrap_or(0.),
                    _ => {}
                }
            }
        }
        if let Some(text) = of(Property::Transition)
            && text != "none"
        {
            self.transitions = split(&text, ',').into_iter().map(transition).collect();
        }
        if let Some(text) = of(Property::Animation)
            && text != "none"
        {
            self.animations = split(&text, ',')
                .into_iter()
                .filter_map(animation)
                .collect();
            if let Some(name) = of(AnimationName) {
                for own in &mut self.animations {
                    own.name = Name::of(name.trim());
                }
            }
            if let Some(after) = of(AnimationDelay).and_then(|after| value::time(&after)) {
                for own in &mut self.animations {
                    own.after = after;
                }
            }
            if let Some(curve) = of(AnimationTiming).and_then(|text| curve(&text)) {
                for own in &mut self.animations {
                    own.curve = curve;
                }
            }
        }
    }
}

trait IntoRefinement {
    type Refined;
    fn into_refinement(self) -> Self::Refined;
}

impl IntoRefinement for gpui_kit::Point<Option<Overflow>> {
    type Refined = gpui_kit::PointRefinement<Overflow>;

    fn into_refinement(self) -> Self::Refined {
        gpui_kit::PointRefinement {
            x: self.x,
            y: self.y,
        }
    }
}

fn transition(text: &str) -> Transition {
    let mut own = Transition {
        of: None,
        takes: 0.,
        curve: EASE,
    };
    for word in words(text) {
        if let Some(Curve::Along(curve)) = curve(word) {
            own.curve = curve;
        } else if word.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
            own.takes = value::time(word).unwrap_or(0.);
        } else if word != "all" {
            own.of = Property::of_transition(word);
        }
    }
    own
}

impl Property {
    fn of_transition(name: &str) -> Option<Self> {
        Some(match name {
            "background-color" | "background" => Self::Background,
            "color" => Self::Color,
            "opacity" => Self::Opacity,
            "translate" | "transform" => Self::Translate,
            "scale" => Self::Scale,
            "rotate" => Self::Rotate,
            "box-shadow" => Self::BoxShadow,
            "clip-path" => Self::ClipPath,
            "inset" => Self::Top,
            "width" => Self::Width,
            "height" => Self::Height,
            "flex" => Self::FlexGrow,
            "stroke" => Self::Stroke,
            "stroke-dasharray" => Self::StrokeDash,
            // Of a drawing's own parts.
            _ => Self::Content,
        })
    }
}

fn curve(text: &str) -> Option<Curve> {
    Some(match text.trim() {
        "ease" => Curve::Along(EASE),
        "linear" => Curve::Along([0., 0., 1., 1.]),
        "ease-in" => Curve::Along([0.42, 0., 1., 1.]),
        "ease-out" => Curve::Along([0., 0., 0.58, 1.]),
        "ease-in-out" => Curve::Along([0.42, 0., 0.58, 1.]),
        text => {
            if let Some(steps) = text.strip_prefix("steps(") {
                let steps = steps.trim_end_matches(')').split(',').next()?;
                return Some(Curve::Steps(steps.trim().parse().ok()?));
            }
            let inside = text.strip_prefix("cubic-bezier(")?.strip_suffix(')')?;
            let numbers = split(inside, ',').into_iter().map(value::number);
            let numbers: Option<Vec<f32>> = numbers.collect();
            Curve::Along(numbers?.try_into().ok()?)
        }
    })
}

fn animation(text: &str) -> Option<Animation> {
    let (mut name, mut times, mut stays) = (None, Some(1.), false);
    let mut lasts = Vec::new();
    let mut along = Curve::Along(EASE);
    for word in words(text) {
        if let Some(curve) = curve(word) {
            along = curve;
        } else if let Ok(count) = word.parse() {
            times = Some(count);
        } else if word.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
            lasts.push(value::time(word)?);
        } else {
            match word {
                "infinite" => times = None,
                "both" | "forwards" => stays = true,
                "backwards" | "normal" | "alternate" | "running" => {}
                word => name = Some(Name::of(word)),
            }
        }
    }
    Some(Animation {
        name: name?,
        takes: lasts.first().copied()?,
        after: lasts.get(1).copied().unwrap_or(0.),
        curve: along,
        times,
        stays,
    })
}

/// Shadows, the one nearest the viewer last, where CSS writes it first, a blur by its standard
/// deviation, half of what CSS writes.
fn shadows(text: &str, current: Hsla, units: Units) -> Vec<BoxShadow> {
    if text.trim() == "none" {
        return Vec::new();
    }
    let one = |text: &str| {
        let (mut inset, mut color, mut lengths) = (false, None, Vec::new());
        for word in words(text) {
            if word == "inset" {
                inset = true;
            } else if let Some(length) = value::px(word, units) {
                lengths.push(length);
            } else {
                color = value::color(word, current);
            }
        }
        let at = |at: usize| px(lengths.get(at).copied().unwrap_or(0.));
        (lengths.len() >= 2).then(|| BoxShadow {
            color: color.unwrap_or(current),
            offset: point(at(0), at(1)),
            blur_radius: at(2) / 2.,
            spread_radius: at(3),
            inset,
        })
    };
    split(text, ',').into_iter().rev().filter_map(one).collect()
}

/// The layers of a background, the lowest first.
fn layers(text: &str, current: Hsla, units: Units) -> Vec<Layer> {
    let one = |text: &str| {
        let length = |text: &str| match text {
            "left" | "top" => Some(NOTHING),
            "center" => Some(Length::Of(Sum { px: 0., share: 0.5 })),
            "right" | "bottom" => Some(Length::Of(Sum { px: 0., share: 1. })),
            text => value::length(text, units),
        };
        let (mut paint, mut places, mut size) = (None, Vec::new(), None);
        let (mut repeats, mut within_padding) = (true, false);
        // The size stands after a slash.
        let parts = split(text, '/');
        for word in words(parts.first().copied().unwrap_or_default())
            .into_iter()
            .chain(parts.get(1).into_iter().flat_map(|rest| {
                let mut rest = words(rest);
                let wide = rest.first().and_then(|wide| length(wide));
                let high = rest.get(1).and_then(|high| length(high));
                if let Some(wide) = wide {
                    size = Some((wide, high.unwrap_or(Length::Auto)));
                    rest.drain(..if high.is_some() { 2 } else { 1 });
                }
                rest
            }))
        {
            match word {
                "no-repeat" => repeats = false,
                "repeat" | "repeat-x" | "repeat-y" => {}
                "content-box" => within_padding = true,
                "none" => {}
                _ if word.contains("gradient(") => paint = gradient(word, current, units),
                _ => match length(word) {
                    Some(place) => places.push(place),
                    None => paint = value::color(word, current).map(Paint::Plain),
                },
            }
        }
        let at = |at: usize| places.get(at).copied().unwrap_or(NOTHING);
        Some(Layer {
            paint: paint?,
            size,
            at: match places.as_slice() {
                [both] if *both == Length::Of(Sum { px: 0., share: 0.5 }) => (*both, *both),
                _ => (at(0), at(1)),
            },
            repeats,
            within_padding,
        })
    };
    split(text, ',').into_iter().rev().filter_map(one).collect()
}

fn gradient(text: &str, current: Hsla, units: Units) -> Option<Paint> {
    let (name, inside) = text.split_once('(')?;
    let mut parts = split(inside.strip_suffix(')')?, ',');
    let first = parts.first().copied().unwrap_or_default();
    let mut angle = 180.;
    let mut at = (
        Length::Of(Sum { px: 0., share: 0.5 }),
        Length::Of(Sum { px: 0., share: 0.5 }),
    );
    let mut reach = Reach::default();
    if first.ends_with("deg") || first.starts_with("to ") {
        angle = match first {
            "to top" => 0.,
            "to right" => 90.,
            "to left" => 270.,
            first => value::number(first).unwrap_or(180.),
        };
        parts.remove(0);
    } else if name == "radial-gradient" && says_shape(first, units) {
        let (shape, place) = first.split_once("at ").unwrap_or((first, ""));
        let place = words(place);
        let of = |at: usize| place.get(at).and_then(|text| value::length(text, units));
        at = (of(0).unwrap_or(at.0), of(1).unwrap_or(at.1));
        let shape = words(shape);
        let lengths = shape.iter().filter_map(|text| value::length(text, units));
        reach = match lengths.collect::<Vec<_>>().as_slice() {
            [across, down] => Reach::Of(*across, *down),
            _ if shape.contains(&"closest-side") => Reach::Side,
            _ => Reach::Corner,
        };
        parts.remove(0);
    }
    let mut stops: Vec<(Hsla, Option<Length>)> = Vec::new();
    for part in parts {
        let mut words = words(part);
        let color = words
            .iter()
            .position(|word| value::length(word, units).is_none())
            .map(|at| words.remove(at));
        let color = value::color(color?, current)?;
        if words.is_empty() {
            stops.push((color, None));
        }
        for place in words {
            stops.push((color, value::length(place, units)));
        }
    }
    Some(match name {
        "conic-gradient" => Paint::Conic { stops },
        "radial-gradient" => Paint::Radial { stops, at, reach },
        name => Paint::Linear {
            angle,
            stops,
            repeats: name.starts_with("repeating"),
        },
    })
}

/// Whether `text`, the first part of a gradient that goes out, says how far and from where, and is no color.
fn says_shape(text: &str, units: Units) -> bool {
    let said = words(text);
    said.contains(&"at")
        || said.contains(&"closest-side")
        || said.len() == 2 && said.iter().all(|one| value::length(one, units).is_some())
}

/// How long a stretch of a gradient is, and what a place on it comes to as a share of it.
pub fn places(stops: &[(Hsla, Option<Length>)], long: f32) -> Vec<(Hsla, f32)> {
    let mut placed: Vec<(Hsla, Option<f32>)> = Vec::with_capacity(stops.len());
    let mut furthest = 0.;
    for (at, (color, place)) in stops.iter().enumerate() {
        let place = match place {
            Some(Length::Of(sum)) => Some(sum.px / long.max(f32::EPSILON) + sum.share),
            _ if at == 0 => Some(0.),
            _ if at + 1 == stops.len() => Some(1.),
            _ => None,
        };
        let place = place.map(|place: f32| {
            furthest = place.max(furthest);
            furthest
        });
        placed.push((*color, place));
    }
    // Those without a place of their own share out what is between.
    let mut at = 0;
    while at < placed.len() {
        if placed[at].1.is_none() {
            let from = at - 1;
            let to = (at..placed.len())
                .find(|to| placed[*to].1.is_some())
                .unwrap_or(at);
            let (first, last) = (placed[from].1.unwrap_or(0.), placed[to].1.unwrap_or(1.));
            for (own, stop) in placed.iter_mut().enumerate().take(to).skip(at) {
                let share = (own - from) as f32 / (to - from) as f32;
                stop.1 = Some(first + (last - first) * share);
            }
            at = to;
        }
        at += 1;
    }
    placed
        .into_iter()
        .map(|(color, place)| (color, place.unwrap_or(0.)))
        .collect()
}

/// A length once it is known what a share is of.
pub fn within(length: Length, whole: Pixels) -> Pixels {
    let of = |sum: Sum| px(sum.px) + whole * sum.share;
    match length {
        Length::Of(sum) => of(sum),
        Length::Least(one, two) => of(one).min(of(two)),
        Length::Most(one, two) => of(one).max(of(two)),
        _ => px(0.),
    }
}
