//! Where a canvas looks at its graph from: how far it is moved and zoomed, how a graph is fitted into
//! it, and how the view flies from one place to another, as @xyflow/svelte and d3-zoom work them out
//! for 1.x's (`WorkflowFit.svelte`).
use agent_studio_core::workflows::model::Position;

pub const MIN_ZOOM: f64 = 0.15;
/// The room beside a graph shown from its start.
const PAD: f64 = 24.0;
/// The part of the canvas a whole graph takes.
const PADDING: f64 = 0.15;
/// The zoom that still reads, by the interface's text size: a graph too large to fit at it shows its
/// start instead.
const READABLE: f64 = 0.65;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn new(at: Position, width: f64, height: f64) -> Self {
        Self {
            x: at.x,
            y: at.y,
            width,
            height,
        }
    }

    /// The rectangle between two corners, whichever they are.
    pub fn between(a: Position, b: Position) -> Self {
        Self {
            x: a.x.min(b.x),
            y: a.y.min(b.y),
            width: (a.x - b.x).abs(),
            height: (a.y - b.y).abs(),
        }
    }

    pub fn right(&self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }

    pub fn center(&self) -> Position {
        Position {
            x: self.x + self.width / 2.0,
            y: self.y + self.height / 2.0,
        }
    }

    pub fn contains(&self, at: Position) -> bool {
        self.x <= at.x && at.x < self.right() && self.y <= at.y && at.y < self.bottom()
    }

    pub fn holds(&self, other: &Self) -> bool {
        self.x <= other.x
            && self.y <= other.y
            && other.right() <= self.right()
            && other.bottom() <= self.bottom()
    }

    pub fn meets(&self, other: &Self) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    pub fn grown(&self, by: f64) -> Self {
        Self {
            x: self.x - by,
            y: self.y - by,
            width: self.width + 2.0 * by,
            height: self.height + 2.0 * by,
        }
    }

    pub fn with(&self, other: &Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Self {
            x,
            y,
            width: self.right().max(other.right()) - x,
            height: self.bottom().max(other.bottom()) - y,
        }
    }
}

/// The rectangle that holds them all.
pub fn bounds<'a>(rects: impl IntoIterator<Item = &'a Rect>) -> Option<Rect> {
    let mut rects = rects.into_iter().copied();
    let first = rects.next()?;
    Some(rects.fold(first, |all, one| all.with(&one)))
}

/// What a canvas shows: the graph's point `p` lies at `p * zoom + (x, y)` in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

impl Default for View {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            zoom: 1.0,
        }
    }
}

impl View {
    /// The point of the graph at `at` in the canvas.
    pub fn graph(&self, at: Position) -> Position {
        Position {
            x: (at.x - self.x) / self.zoom,
            y: (at.y - self.y) / self.zoom,
        }
    }

    /// Where the graph's point `at` lies in the canvas.
    pub fn screen(&self, at: Position) -> Position {
        Position {
            x: at.x * self.zoom + self.x,
            y: at.y * self.zoom + self.y,
        }
    }

    pub fn moved(&self, dx: f64, dy: f64) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            ..*self
        }
    }

    /// At another zoom, what lies at `about` in the canvas staying there.
    pub fn zoomed(&self, zoom: f64, about: Position) -> Self {
        let kept = self.graph(about);
        Self {
            x: about.x - kept.x * zoom,
            y: about.y - kept.y * zoom,
            zoom,
        }
    }

    /// The part of the graph a canvas of this size shows.
    pub fn shown(&self, width: f64, height: f64) -> Rect {
        let from = self.graph(Position::default());
        Rect::new(from, width / self.zoom, height / self.zoom)
    }
}

/// How far a canvas zooms in: 1.75 of the size its cards have beside the rest of the interface.
pub fn max_zoom(text_scale: f64) -> f64 {
    1.75 * text_scale
}

/// A graph whole and in the middle of a canvas, with `padding` of it around, no larger than `max`
/// (`getViewportForBounds`).
pub fn whole(graph: &Rect, width: f64, height: f64, padding: f64, max: f64) -> View {
    let room = |size: f64| ((size - size / (1.0 + padding)) * 0.5).floor();
    let (across, down) = (room(width), room(height));
    let zoom = ((width - 2.0 * across) / graph.width).min((height - 2.0 * down) / graph.height);
    let zoom = zoom.clamp(MIN_ZOOM, max.max(MIN_ZOOM));
    let center = graph.center();
    let (x, y) = (
        width / 2.0 - center.x * zoom,
        height / 2.0 - center.y * zoom,
    );
    let view = View { x, y, zoom };
    // Where the smallest zoom leaves less room than that, its start keeps it.
    let start = view.screen(Position {
        x: graph.x,
        y: graph.y,
    });
    let end = view.screen(Position {
        x: graph.right(),
        y: graph.bottom(),
    });
    let less = |has: f64, needs: f64| (has.floor() - needs).min(0.0);
    view.moved(
        less(width - end.x, across) - less(start.x, across),
        less(height - end.y, down) - less(start.y, down),
    )
}

/// The view a graph opens in, over a canvas whose tools float over its top as deep as `tools`: whole,
/// or, where that would be too small to read, its start at a readable size, its top centred while it
/// is narrower than the canvas and otherwise on its first row, the trigger or orchestrator it starts
/// from (`WorkflowFit.svelte`).
pub fn fitted(
    cards: &[Rect],
    width: f64,
    height: f64,
    text_scale: f64,
    tools: f64,
) -> Option<View> {
    let graph = bounds(cards)?;
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let readable = READABLE * text_scale;
    let zoom = text_scale
        .min(width * (1.0 - PADDING) / graph.width.max(1.0))
        .min(height * (1.0 - PADDING) / graph.height.max(1.0));
    if zoom >= readable {
        return Some(whole(&graph, width, height, PADDING, text_scale));
    }
    let place = |size: f64, room: f64, from: f64, start: f64| {
        if size * readable < room - start - PAD {
            (room - size * readable) / 2.0 - from * readable
        } else {
            start - from * readable
        }
    };
    // Its first row's middle in the view's, the view staying over the graph.
    let top = graph.y + 1.0;
    let row = bounds(cards.iter().filter(|card| card.y < top)).unwrap_or(graph);
    let x = if graph.width * readable < width - 2.0 * PAD {
        place(graph.width, width, graph.x, PAD)
    } else {
        let middle = width / 2.0 - row.center().x * readable;
        let end = width - PAD - graph.right() * readable;
        middle.max(end).min(PAD - graph.x * readable)
    };
    Some(View {
        x,
        y: place(graph.height, height, graph.y, tools),
        zoom: readable,
    })
}

/// How far along a flight is `t` of its time, starting and ending gently (d3's cubic in and out).
pub fn eased(t: f64) -> f64 {
    let t = t * 2.0;
    if t <= 1.0 {
        t * t * t / 2.0
    } else {
        let t = t - 2.0;
        (t * t * t + 2.0) / 2.0
    }
}

/// A flight from one view to another in a canvas of this size, about the point `about` of it, which
/// zooms out while it goes far, as van Wijk and Nuij's does (d3-interpolate's zoom).
#[derive(Clone, Copy, Debug)]
pub struct Flight {
    from: View,
    to: View,
    about: Position,
    extent: f64,
}

impl Flight {
    pub fn new(from: View, to: View, width: f64, height: f64) -> Self {
        let about = Position {
            x: width / 2.0,
            y: height / 2.0,
        };
        Self::about(from, to, width, height, about)
    }

    pub fn about(from: View, to: View, width: f64, height: f64, about: Position) -> Self {
        Self {
            from,
            to,
            about,
            extent: width.max(height),
        }
    }

    pub fn to(&self) -> View {
        self.to
    }

    /// The view `t` of the way along it, from 0 to 1.
    pub fn at(&self, t: f64) -> View {
        if t >= 1.0 {
            return self.to;
        }
        let rho = std::f64::consts::SQRT_2;
        let (a, b) = (self.from.graph(self.about), self.to.graph(self.about));
        let (w0, w1) = (self.extent / self.from.zoom, self.extent / self.to.zoom);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let d2 = dx * dx + dy * dy;
        let (x, y, w) = if d2 < 1e-12 {
            let s = (w1 / w0).ln() / rho;
            (a.x + t * dx, a.y + t * dy, w0 * (rho * t * s).exp())
        } else {
            let d1 = d2.sqrt();
            let b0 = (w1 * w1 - w0 * w0 + 4.0 * d2) / (2.0 * w0 * 2.0 * d1);
            let b1 = (w1 * w1 - w0 * w0 - 4.0 * d2) / (2.0 * w1 * 2.0 * d1);
            let r0 = ((b0 * b0 + 1.0).sqrt() - b0).ln();
            let r1 = ((b1 * b1 + 1.0).sqrt() - b1).ln();
            let s = t * (r1 - r0) / rho;
            let u = w0 / (2.0 * d1) * (r0.cosh() * (rho * s + r0).tanh() - r0.sinh());
            let w = w0 * r0.cosh() / (rho * s + r0).cosh();
            (a.x + u * dx, a.y + u * dy, w)
        };
        let zoom = self.extent / w;
        View {
            x: self.about.x - x * zoom,
            y: self.about.y - y * zoom,
            zoom,
        }
    }
}

/// How far a canvas moves by itself in a frame of the display while something is dragged near its
/// edge (`calcAutoPan`): 15 pixels at the edge, less further in, none 40 pixels from it.
pub fn drift(at: Position, width: f64, height: f64) -> (f64, f64) {
    const SPEED: f64 = 15.0;
    const NEAR: f64 = 40.0;
    let one = |at: f64, size: f64| {
        if at < NEAR {
            (at - NEAR).abs().clamp(1.0, NEAR) / NEAR * SPEED
        } else if at > size - NEAR {
            -(at - (size - NEAR)).abs().clamp(1.0, NEAR) / NEAR * SPEED
        } else {
            0.0
        }
    };
    (one(at.x, width), one(at.y, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64, y: f64) -> Position {
        Position { x, y }
    }

    fn close(a: View, b: View) -> bool {
        (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6 && (a.zoom - b.zoom).abs() < 1e-9
    }

    #[test]
    fn what_lies_under_the_pointer_stays_there_as_it_zooms() {
        let view = View {
            x: 40.0,
            y: -20.0,
            zoom: 0.8,
        };
        let pointer = at(300.0, 200.0);
        let zoomed = view.zoomed(1.6, pointer);
        let (before, after) = (view.graph(pointer), zoomed.graph(pointer));
        assert!((before.x - after.x).abs() < 1e-9 && (before.y - after.y).abs() < 1e-9);
        assert_eq!(zoomed.screen(after).x, 300.0);
    }

    #[test]
    fn a_graph_that_reads_whole_lies_in_the_middle() {
        let cards = [
            Rect::new(at(0.0, 0.0), 248.0, 96.0),
            Rect::new(at(0.0, 160.0), 248.0, 96.0),
        ];
        let view = fitted(&cards, 800.0, 600.0, 1.0, 56.0).unwrap();
        assert_eq!(view.zoom, 1.0, "no larger than the rest of the interface");
        assert_eq!(view.screen(at(124.0, 128.0)), at(400.0, 300.0));
        assert_eq!(fitted(&[], 800.0, 600.0, 1.0, 56.0), None);
        assert_eq!(fitted(&cards, 0.0, 600.0, 1.0, 56.0), None);
        // The fit button's own fit goes closer.
        let graph = bounds(&cards).unwrap();
        assert_eq!(whole(&graph, 800.0, 600.0, 0.1, 1.75).zoom, 1.75);
    }

    #[test]
    fn a_graph_too_large_to_read_whole_shows_its_start() {
        // A column of twenty steps: its top, centred across.
        let column: Vec<Rect> = (0..20)
            .map(|row| Rect::new(at(0.0, 160.0 * f64::from(row)), 248.0, 96.0))
            .collect();
        let view = fitted(&column, 800.0, 600.0, 1.0, 56.0).unwrap();
        assert_eq!(view.zoom, 0.65);
        assert_eq!(
            view.screen(at(0.0, 0.0)).y,
            56.0,
            "below the tools over the graph"
        );
        assert!((view.screen(at(124.0, 0.0)).x - 400.0).abs() < 1e-9);
        // A row wider than the canvas below one card: that card in the middle.
        let mut wide = vec![Rect::new(at(2000.0, 0.0), 248.0, 96.0)];
        wide.extend((0..20).map(|n| Rect::new(at(280.0 * f64::from(n), 160.0), 248.0, 96.0)));
        let view = fitted(&wide, 800.0, 600.0, 1.0, 56.0).unwrap();
        assert!((view.screen(at(2124.0, 0.0)).x - 400.0).abs() < 1e-9);
        // Its first card at its left end stays within the graph's own edge.
        wide[0].x = 0.0;
        let view = fitted(&wide, 800.0, 600.0, 1.0, 56.0).unwrap();
        assert_eq!(view.screen(at(0.0, 0.0)).x, 24.0);
    }

    #[test]
    fn a_flight_ends_where_it_goes() {
        let from = View {
            x: 10.0,
            y: 20.0,
            zoom: 1.0,
        };
        let to = View {
            x: -4000.0,
            y: -900.0,
            zoom: 0.7,
        };
        let flight = Flight::new(from, to, 800.0, 600.0);
        assert!(close(flight.at(0.0), from));
        assert_eq!(flight.at(1.0), to);
        assert!(close(flight.at(1.0 - 1e-12), to));
        assert!(flight.at(0.5).zoom < 0.7, "it zooms out on its way");
        let still = Flight::new(
            from,
            View {
                zoom: 2.0,
                ..from.zoomed(2.0, at(400.0, 300.0))
            },
            800.0,
            600.0,
        );
        assert!((still.at(0.5).zoom - 2f64.sqrt()).abs() < 1e-9);
        assert_eq!((eased(0.0), eased(0.5), eased(1.0)), (0.0, 0.5, 1.0));
    }

    #[test]
    fn a_canvas_drifts_near_its_edges() {
        assert_eq!(drift(at(400.0, 300.0), 800.0, 600.0), (0.0, 0.0));
        assert_eq!(drift(at(0.0, 590.0), 800.0, 600.0), (15.0, -11.25));
        assert_eq!(drift(at(-500.0, 41.0), 800.0, 600.0), (15.0, 0.0));
    }
}
