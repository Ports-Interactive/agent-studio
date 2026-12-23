//! Boxes whose height follows from how wide they are, by more than one shape can say: a stage
//! between its least and its most height, and panes in as many columns as there is room for.
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, Hsla,
    InspectorElementId, IntoElement, LayoutId, Length, Pixels, Size, Style, Window, fill, point,
    px, relative, size,
};
use std::rc::Rc;

type Height = Rc<dyn Fn(Pixels) -> Pixels>;

/// `child` over the whole width there is, as high as `height` says of it.
pub fn shaped(height: impl Fn(Pixels) -> Pixels + 'static, child: impl IntoElement) -> Shaped {
    Shaped {
        height: Rc::new(height),
        child: child.into_any_element(),
    }
}

pub struct Shaped {
    height: Height,
    child: AnyElement,
}

/// Asks for a box as wide as there is room, whose height follows.
fn measured(height: Height, window: &mut Window) -> LayoutId {
    let style = Style {
        size: Size {
            width: relative(1.).into(),
            height: Length::Auto,
        },
        flex_shrink: 0.,
        ..Style::default()
    };
    window.request_measured_layout(style, move |known, available, _, _| {
        let width = known.width.unwrap_or(match available.width {
            AvailableSpace::Definite(width) => width,
            _ => px(0.),
        });
        size(width, height(width))
    })
}

impl Element for Shaped {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, ()) {
        (measured(self.height.clone(), window), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let room = bounds.size.map(AvailableSpace::Definite);
        self.child.prepaint_as_root(bounds.origin, room, window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

/// How panes stand beside one another.
#[derive(Clone)]
enum Stand {
    /// In as many columns as fit a width, each as high as it says of a pane's own.
    Wide(Rc<dyn Fn(Pixels) -> usize>, Height),
    /// Over all of their room, in as many columns as fit its size, with this between them.
    Filling(Rc<dyn Fn(Size<Pixels>) -> usize>, Hsla),
}

/// Panes of one size beside one another and in rows.
pub struct Panes {
    panes: Vec<AnyElement>,
    stand: Stand,
    gap: Pixels,
}

/// Panes in `columns` of the width there is, `height` of a pane's own width high.
pub fn panes(
    panes: Vec<AnyElement>,
    gap: Pixels,
    columns: impl Fn(Pixels) -> usize + 'static,
    height: impl Fn(Pixels) -> Pixels + 'static,
) -> Panes {
    Panes {
        panes,
        stand: Stand::Wide(Rc::new(columns), Rc::new(height)),
        gap,
    }
}

/// Panes that share all of their room, in `columns` of it, with a line of `between` between them.
pub fn filling(
    panes: Vec<AnyElement>,
    between: Hsla,
    columns: impl Fn(Size<Pixels>) -> usize + 'static,
) -> Panes {
    Panes {
        panes,
        stand: Stand::Filling(Rc::new(columns), between),
        gap: px(1.),
    }
}

/// How long each of `count` parts of `whole` is, with `gap` between them.
fn share(whole: Pixels, count: usize, gap: Pixels) -> Pixels {
    (whole - gap * (count - 1) as f32) / count as f32
}

impl Element for Panes {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let (count, gap) = (self.panes.len().max(1), self.gap);
        let layout = match self.stand.clone() {
            Stand::Wide(columns, height) => {
                let height = move |width: Pixels| {
                    let columns = columns(width).max(1);
                    let rows = count.div_ceil(columns);
                    height(share(width, columns, gap)) * rows as f32 + gap * (rows - 1) as f32
                };
                measured(Rc::new(height), window)
            }
            Stand::Filling(..) => {
                let style = Style {
                    size: size(relative(1.).into(), relative(1.).into()),
                    ..Style::default()
                };
                window.request_layout(style, [], cx)
            }
        };
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let columns = match &self.stand {
            Stand::Wide(columns, _) => columns(bounds.size.width),
            Stand::Filling(columns, _) => columns(bounds.size),
        };
        let columns = columns.max(1);
        let rows = self.panes.len().max(1).div_ceil(columns);
        let pane = size(
            share(bounds.size.width, columns, self.gap),
            share(bounds.size.height, rows, self.gap),
        );
        for (at, child) in self.panes.iter_mut().enumerate() {
            let (column, row) = ((at % columns) as f32, (at / columns) as f32);
            let corner = point(
                (pane.width + self.gap) * column,
                (pane.height + self.gap) * row,
            );
            let room = pane.map(AvailableSpace::Definite);
            child.prepaint_as_root(bounds.origin + corner, room, window, cx);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Stand::Filling(_, between) = self.stand {
            window.paint_quad(fill(bounds, between));
        }
        for child in &mut self.panes {
            child.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panes_share_what_the_gaps_between_them_leave() {
        assert_eq!(share(px(308.), 3, px(4.)), px(100.));
        assert_eq!(share(px(308.), 1, px(4.)), px(308.));
    }
}
