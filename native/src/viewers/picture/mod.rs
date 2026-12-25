//! Pictures: read from wherever they are kept, as fine as they show, and drawn at the display's own
//! pixels, however large they are and however closely the reader looks.
mod decode;
mod draw;
mod kept;
mod levels;

pub use draw::{Area, Check, Drawing, paint_check};
pub use kept::{Kept, Need, Showing, Source, kept, known};

use super::corners::cover_corners;
use crate::look::HasLook;
use gpui_kit::{
    App, Bounds, Corners, ElementId, Entity, Hsla, IntoElement, ParentElement, Pixels, Point,
    RenderOnce, Styled, Window, canvas, div,
};

/// How a picture fills its box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    /// All of it, whatever its shape.
    #[default]
    Fill,
    /// Whole, in the middle, `object-fit: contain`.
    Contain,
    /// As much of its middle as fills the box, `object-fit: cover`.
    Cover,
}

/// A picture in the box that holds it, once it was read.
#[derive(IntoElement)]
pub struct Shown {
    id: ElementId,
    kept: Entity<Kept>,
    fit: Fit,
    corners: Corners<Pixels>,
    around: Option<Hsla>,
    checked: bool,
    pixelated: bool,
}

pub fn shown(id: impl Into<ElementId>, kept: &Entity<Kept>) -> Shown {
    Shown {
        id: id.into(),
        kept: kept.clone(),
        fit: Fit::default(),
        corners: Corners::default(),
        around: None,
        checked: true,
        pixelated: false,
    }
}

/// Stands for a picture that could not be read, beneath the words that say so. It draws nothing, but
/// one that nothing shows is let go of after a while, and the next frame would read it again.
pub fn unread(id: impl Into<ElementId>, kept: &Entity<Kept>) -> impl IntoElement {
    div().absolute().inset_0().child(shown(id, kept))
}

impl Shown {
    pub fn fit(mut self, fit: Fit) -> Self {
        self.fit = fit;
        self
    }

    pub fn rounded(mut self, corners: impl Into<Corners<Pixels>>) -> Self {
        self.corners = corners.into();
        self
    }

    /// The color around its corners, which cuts what shows through it there.
    pub fn on(mut self, around: Hsla) -> Self {
        self.around = Some(around);
        self
    }

    /// Only what it lies on shows through it, and beside it.
    pub fn unchecked(mut self) -> Self {
        self.checked = false;
        self
    }

    /// Shows its own pixels as squares where it is enlarged.
    pub fn pixelated(mut self, pixelated: bool) -> Self {
        self.pixelated = pixelated;
        self
    }
}

/// Where a picture of `size` lies in the middle of `within`: whole, or over all of that.
fn fitted(size: (u32, u32), within: Bounds<Pixels>, covers: bool) -> Area {
    let room = Area::from(within);
    let (width, height) = (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
    let (across, down) = (room.width / width, room.height / height);
    let scale = if covers {
        across.max(down)
    } else {
        across.min(down)
    };
    let (width, height) = (width * scale, height * scale);
    Area {
        x: room.x + (room.width - width) / 2.,
        y: room.y + (room.height - height) / 2.,
        width,
        height,
    }
}

impl RenderOnce for Shown {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let kept = self.kept.clone();
        let showing = window.use_keyed_state((self.id, "showing"), cx, |_, cx| {
            Showing::new(kept.clone(), cx)
        });
        showing.update(cx, |showing, cx| showing.change(&kept, cx));
        let state = kept.read(cx);
        let (size, picture) = (state.size(), state.picture().cloned());
        let pieces = self.pixelated.then(|| state.pieces().clone());
        let area = move |bounds: Bounds<Pixels>| match (self.fit, size) {
            (Fit::Contain, Some(size)) => fitted(size, bounds, false),
            (Fit::Cover, Some(size)) => fitted(size, bounds, true),
            _ => bounds.into(),
        };
        let needs = area;
        canvas(
            move |bounds, window, cx| {
                let (area, scale) = (needs(bounds), f64::from(window.scale_factor()));
                let need = Need {
                    width: area.width * scale,
                    height: area.height * scale,
                };
                showing.update(cx, |showing, cx| showing.needs(need, cx));
            },
            move |bounds, _, window, cx| {
                let Some(picture) = &picture else { return };
                // On whole pixels of the display, as a page lays a box out.
                let snapped = |corner: Point<Pixels>| corner.map(|at| window.pixel_snap(at));
                let bounds =
                    Bounds::from_corners(snapped(bounds.origin), snapped(bounds.bottom_right()));
                let area = area(bounds);
                let room = Area::from(bounds);
                let leaves = |whole: f64, part: f64| whole - part > 1.;
                let fills = !leaves(room.width, area.width) && !leaves(room.height, area.height);
                let whole = picture.is_opaque() && fills;
                if self.checked && !whole {
                    paint_check(bounds, Check::Middle, cx.look().hover, window);
                }
                let drawing = Drawing {
                    picture,
                    area,
                    clip: bounds,
                    corners: self.corners,
                    pixelated: pieces.as_ref(),
                };
                drawing.paint(window, cx);
                // The corners are its box's, whatever of it the picture leaves.
                let cut = !whole || self.fit == Fit::Cover;
                if let Some(around) = self.around.filter(|_| cut) {
                    cover_corners(bounds, self.corners.top_left, around, window, cx);
                }
            },
        )
        .size_full()
    }
}
