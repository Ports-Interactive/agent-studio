//! Text set in runs of its own, such as a command after its prompt or a link among other words: it is
//! selected and copied as a page's text is, and underlined as one of its links is.
use super::Pass;
use crate::{
    look::HasLook,
    text::choice::{self, Joint, Marks, Place, Runs, Told},
};
use gpui_kit::{
    App, Bounds, Element, ElementId, GlobalElementId, Hitbox, HitboxBehavior, Hsla,
    InspectorElementId, LayoutId, Pixels, Point, SharedString, Size, StyledText, TextLayout,
    Window, fill, point, px, size,
};
use std::{ops::Range, rc::Rc};

/// How far beneath its letters a link's line lies (`text-underline-offset`).
const BENEATH: f32 = 3.;

pub struct Words {
    id: ElementId,
    text: SharedString,
    styled: StyledText,
    /// Where what is written begins: what stands before it, as a prompt does, is never copied.
    from: usize,
    line: Option<Hsla>,
    selects: bool,
}

/// `text`, set as `styled` has it.
pub fn words(id: impl Into<ElementId>, text: impl Into<SharedString>, styled: StyledText) -> Words {
    Words {
        id: id.into(),
        text: text.into(),
        styled,
        from: 0,
        line: None,
        selects: true,
    }
}

impl Words {
    /// What stands before the byte `from` is not part of what is copied.
    pub fn from(mut self, from: usize) -> Self {
        self.from = from;
        self
    }

    /// Lies over a line of `color`, as a link does, and is pressed rather than selected.
    pub fn underlined(mut self, color: Hsla) -> Self {
        self.line = Some(color);
        self.selects = false;
        self
    }
}

/// Where each row of a text begins and ends along its line.
fn rows(layout: &TextLayout) -> Vec<Range<Pixels>> {
    let mut rows = Vec::new();
    for line in layout.line_layouts() {
        let runs = line.runs();
        let breaks = line.wrap_boundaries().iter();
        let breaks = breaks.map(|at| runs[at.run_ix].glyphs[at.glyph_ix].position.x);
        let mut from = px(0.);
        for to in breaks.chain([line.unwrapped_layout.width]) {
            rows.push(from..to);
            from = to;
        }
    }
    rows
}

/// What lies behind some of the text that `layout` has within `bounds`, a box for each of its rows.
fn behind(
    layout: &TextLayout,
    bounds: Bounds<Pixels>,
    within: Range<usize>,
) -> Vec<Bounds<Pixels>> {
    let place = |at: usize| layout.position_for_index(at);
    let (Some(from), Some(to)) = (place(within.start), place(within.end)) else {
        return Vec::new();
    };
    let high = layout.line_height();
    let last = ((to.y - from.y) / high).round() as usize;
    let row = |row: usize| {
        let left = if row == 0 { from.x } else { bounds.left() };
        let right = if row == last { to.x } else { bounds.right() };
        let top = from.y + high * row as f32;
        Bounds::new(point(left, top), size(right - left, high))
    };
    (0..=last).map(row).collect()
}

/// The text as it is chosen: what is written, which begins at the byte `from` of what is drawn.
struct Read {
    written: SharedString,
    layout: TextLayout,
    from: usize,
    bounds: Bounds<Pixels>,
    scale: f32,
}

impl Runs for Read {
    fn count(&self) -> usize {
        1
    }

    fn text(&self, _: usize) -> SharedString {
        self.written.clone()
    }

    fn place(&self, _: usize) -> Place {
        Place::default()
    }

    fn joint(&self, _: usize) -> Joint {
        Joint::default()
    }

    fn nearest(&self, at: Point<f32>) -> Option<(usize, (f32, f32))> {
        let past = |at: f32, length: Pixels| {
            let length = length.as_f32() * self.scale;
            (-at).max(at - length).max(0.)
        };
        let size = self.bounds.size;
        Some((0, (past(at.y, size.height), past(at.x, size.width))))
    }

    fn index_at(&self, _: usize, at: Point<f32>, _: &Window) -> usize {
        let at = self.bounds.origin + at.map(|place| px(place / self.scale));
        let (Ok(at) | Err(at)) = self.layout.index_for_position(at);
        at.saturating_sub(self.from)
    }

    fn bounds(&self, _: usize, within: Range<usize>, _: &Window) -> Bounds<f32> {
        let corner = self.bounds.origin;
        let within = within.start + self.from..within.end + self.from;
        let first = behind(&self.layout, self.bounds, within).into_iter().next();
        let own = first.unwrap_or(Bounds::new(corner, Size::default()));
        let place = |at: Pixels| at.as_f32() * self.scale;
        Bounds::new((own.origin - corner).map(place), own.size.map(place))
    }
}

impl Element for Words {
    type RequestLayoutState = ();
    type PrepaintState = (Hitbox, Option<Rc<Told>>);

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Pass {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        self.styled.request_layout(None, None, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.styled
            .prepaint(None, None, bounds, &mut (), window, cx);
        let told = id.filter(|_| self.selects).map(|id| {
            let scale = cx.look().scale;
            let read = Read {
                written: match self.from {
                    0 => self.text.clone(),
                    from => self.text[from..].to_owned().into(),
                },
                layout: self.styled.layout().clone(),
                from: self.from,
                bounds,
                scale,
            };
            let corner = bounds.origin.map(|place| place.as_f32() * scale);
            choice::tell(id, Rc::new(read), corner, scale, window, cx)
        });
        (window.insert_hitbox(bounds, HitboxBehavior::Normal), told)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        (hitbox, told): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let layout = self.styled.layout().clone();
        let high = layout.line_height();
        if let Some(told) = told {
            choice::listen(told, hitbox, window);
            let look = cx.look();
            let written = &self.text[self.from..];
            let drawn = |within: Range<usize>| within.start + self.from..within.end + self.from;
            let marks = Marks::of(told);
            let marked = marks.map(|marks| marks.within(Place::default(), written, 0));
            let marked = marked.unwrap_or_default();
            // Many may be marked in a long text, of which those in sight are filled.
            let sight = window.content_mask().bounds;
            let top = |at: usize| {
                let place = layout.position_for_index(at + self.from);
                place.map_or(bounds.top(), |place| place.y)
            };
            let first = marked.partition_point(|own| top(own.within.end) + high <= sight.top());
            for own in &marked[first..] {
                if top(own.within.start) >= sight.bottom() {
                    break;
                }
                let color = match own.is_at {
                    true => look.find_current,
                    false => look.find_match,
                };
                for row in behind(&layout, bounds, drawn(own.within.clone())) {
                    window.paint_quad(fill(row, color));
                }
            }
            let len = written.len();
            let chosen = choice::chosen(told, window, cx);
            let chosen = chosen.and_then(|chosen| chosen.within(told, Place::default(), len));
            if let Some(chosen) = chosen {
                let within = chosen.start.min(len)..chosen.end.min(len);
                for row in behind(&layout, bounds, drawn(within)) {
                    window.paint_quad(fill(row, look.selection));
                }
            }
        }
        self.styled
            .paint(None, None, bounds, &mut (), &mut (), window, cx);
        if let Some(color) = self.line {
            let scale = window.scale_factor();
            let thin = px(1. / scale);
            // A line has its font in whole pixels of the display, and half of what is left above it,
            // in whole ones too.
            let letters = layout.line_layouts().first().map(|line| {
                let [above, below] =
                    [line.ascent(), line.descent()].map(|side| window.pixel_snap(side));
                let over = (high - above - below).as_f32() * scale / 2.;
                px((over + 1. / 128.).floor() / scale) + above
            });
            let letters = letters.unwrap_or(high);
            // From where the letters are drawn, which is at a whole pixel of the display's.
            let beneath = px((BENEATH * scale).round() / scale);
            for (at, row) in rows(&layout).into_iter().enumerate() {
                let letters = window.pixel_snap(bounds.top() + high * at as f32 + letters);
                let line = Bounds::new(
                    point(bounds.left(), letters + beneath),
                    size(row.end - row.start, thin),
                );
                window.paint_quad(fill(line, color));
            }
        }
    }
}
