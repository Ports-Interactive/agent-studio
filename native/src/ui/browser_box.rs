//! The checkbox a browser draws by itself, which 1.x keeps for the tasks of a text and the days of a
//! week.
use gpui_kit::{Hsla, PathBuilder, Pixels, Point, Window, point, px};

/// What one is drawn with: its fill, the line around it, and the mark of one that is set.
pub struct BrowserBox {
    pub fill: Hsla,
    pub edge: Option<Hsla>,
    pub mark: Option<Hsla>,
}

/// A gray of the browser's own controls, `level` of 255 white.
pub fn browser_gray(level: u8) -> Hsla {
    Hsla {
        h: 0.,
        s: 0.,
        l: f32::from(level) / 255.,
        a: 1.,
    }
}

impl BrowserBox {
    /// Draws it `side` wide from the display's pixel nearest to `corner`. It ends anywhere on one,
    /// unlike other boxes, so it is drawn as a shape.
    pub fn paint(&self, corner: Point<Pixels>, side: Pixels, window: &mut Window) {
        let corner = window.pixel_snap_point(corner);
        let at = |x: Pixels, y: Pixels| corner + point(x, y);
        let shape = |inset: Pixels, color: Hsla, window: &mut Window| {
            let (from, to) = (inset, side - inset);
            let radius = px(2.) - inset;
            let mut path = PathBuilder::fill();
            path.move_to(at(from + radius, from));
            for (line, corner) in [
                ((to - radius, from), (to, from + radius)),
                ((to, to - radius), (to - radius, to)),
                ((from + radius, to), (from, to - radius)),
                ((from, from + radius), (from + radius, from)),
            ] {
                path.line_to(at(line.0, line.1));
                let radii = point(radius, radius);
                path.arc_to(radii, px(0.), false, true, at(corner.0, corner.1));
            }
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        };
        match self.edge {
            Some(edge) => {
                shape(px(0.), edge, window);
                shape(px(1.), self.fill, window);
            }
            None => shape(px(0.), self.fill, window),
        }
        let Some(mark) = self.mark else { return };
        let within = side * 0.2;
        let mut path = PathBuilder::stroke(side * 0.16);
        path.move_to(at(within, side / 2.));
        path.line_to(at(within * 2., side / 2. + within));
        path.line_to(at(side - within, within));
        if let Ok(path) = path.build() {
            window.paint_path(path, mark);
        }
    }
}
