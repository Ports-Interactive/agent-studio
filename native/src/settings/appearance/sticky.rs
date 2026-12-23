//! `position: sticky`: what stands in the first place of a column and follows as the column is scrolled
//! past, as far as the column goes.
use crate::ui::measured;
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Style, Window, point, px, relative,
};

/// Keeps `child` at least `top` below the top of what scrolls it, in a column of its own beside others.
pub(super) fn sticky(top: Pixels, child: impl IntoElement) -> Sticky {
    Sticky {
        top,
        child: measured("sample", child).into_any_element(),
    }
}

pub(super) struct Sticky {
    top: Pixels,
    child: AnyElement,
}

/// How far down a column that begins at `begins` and is `long` its content goes, `tall` as it is, for
/// it to stay below `line`.
fn shifted(begins: Pixels, long: Pixels, tall: Pixels, line: Pixels) -> Pixels {
    (line - begins).min(long - tall).max(px(0.))
}

impl Element for Sticky {
    /// Where its content is laid out.
    type RequestLayoutState = LayoutId;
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
    ) -> (LayoutId, LayoutId) {
        let child = self.child.request_layout(window, cx);
        // Half of a row, or all of it, as high as what stands beside it.
        let mut style = Style {
            flex_grow: 1.,
            flex_shrink: 1.,
            flex_basis: relative(0.).into(),
            ..Style::default()
        };
        style.min_size.width = px(0.).into();
        (window.request_layout(style, [child], cx), child)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        column: Bounds<Pixels>,
        child: &mut LayoutId,
        window: &mut Window,
        cx: &mut App,
    ) {
        let tall = window.layout_bounds(*child).size.height;
        let line = window.content_mask().bounds.top() + self.top;
        let down = shifted(column.top(), column.size.height, tall, line);
        window.with_element_offset(point(px(0.), down), |window| {
            self.child.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut LayoutId,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_follows_within_its_column() {
        let at = |begins: f32| shifted(px(begins), px(500.), px(200.), px(16.));
        assert_eq!(at(120.), px(0.));
        assert_eq!(at(16.), px(0.));
        assert_eq!(at(-84.), px(100.));
        assert_eq!(at(-900.), px(300.), "no further than the column's end");
    }
}
