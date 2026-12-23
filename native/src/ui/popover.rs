//! What opens at a control and over everything else: anchorPopover.ts places it as wide as its
//! trigger or wider, below it or above where there is more room, within the window.
use super::{Pass, faded, layered, measure, name_of};
use crate::{look::HasLook, motion::entering};
use gpui_kit::base::{POPUP_PRIORITY, layer_priority};
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, MouseButton, Pixels, Point, Stateful, Style, Styled,
    Window, div, point, prelude::*, px, size,
};

/// How far a popover stays from the window's edges, and from its trigger.
const MARGIN: Pixels = px(8.);
const GAP: Pixels = px(6.);
/// Room enough above a trigger for one that would rather open there, however long it is.
const AMPLE: Pixels = px(400.);

/// The room a popover has: how wide it is and how high it may get.
#[derive(Clone, Copy, Debug)]
pub struct Room {
    pub width: Pixels,
    pub height: Pixels,
    /// Where the control is that opened it.
    pub trigger: Bounds<Pixels>,
}

/// Where a popover `tall` high goes, given its trigger and the window: its corner, and whether it
/// opens above.
fn placed(
    trigger: Bounds<Pixels>,
    panel: gpui_kit::Size<Pixels>,
    window: gpui_kit::Size<Pixels>,
    from_end: bool,
    prefers_above: bool,
) -> (Point<Pixels>, bool) {
    let below = (window.height - MARGIN - trigger.bottom() - GAP).max(px(0.));
    let above = (trigger.top() - GAP - MARGIN).max(px(0.));
    let opens_above = (prefers_above && above >= panel.height.min(AMPLE))
        || (below < panel.height && above > below);
    let start = match from_end {
        true => trigger.right() - panel.width,
        false => trigger.left(),
    };
    let left = start.min(window.width - panel.width - MARGIN).max(MARGIN);
    let top = match opens_above {
        true => trigger.top() - GAP - panel.height,
        false => trigger.bottom() + GAP,
    };
    (point(left, top), opens_above)
}

type Content = Box<dyn FnOnce(Room, &mut Window, &mut App) -> AnyElement>;

/// Lies over its trigger, in a box placed relatively, and opens `content` beside it.
pub struct Popover {
    id: ElementId,
    least: Pixels,
    from_end: bool,
    prefers_above: bool,
    content: Option<Content>,
}

pub fn popover(
    id: impl Into<ElementId>,
    least: Pixels,
    content: impl FnOnce(Room, &mut Window, &mut App) -> AnyElement + 'static,
) -> Popover {
    Popover {
        id: id.into(),
        least,
        from_end: false,
        prefers_above: false,
        content: Some(Box::new(content)),
    }
}

impl Popover {
    /// Ends where its trigger ends, for a trigger at the end of its row.
    pub fn from_end(mut self, from_end: bool) -> Self {
        self.from_end = from_end;
        self
    }

    /// Opens above its trigger while there is room, as over a field whose buttons stand below.
    pub fn prefers_above(mut self) -> Self {
        self.prefers_above = true;
        self
    }
}

impl Element for Popover {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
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
        let style = Style {
            position: gpui_kit::Position::Absolute,
            inset: gpui_kit::Edges {
                top: px(0.).into(),
                right: px(0.).into(),
                bottom: px(0.).into(),
                left: px(0.).into(),
            },
            ..Default::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        trigger: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(content) = self.content.take() else {
            return;
        };
        let viewport = window.viewport_size();
        let below = viewport.height - MARGIN - trigger.bottom() - GAP;
        let above = trigger.top() - GAP - MARGIN;
        let room = Room {
            width: trigger
                .size
                .width
                .max(self.least)
                .min(viewport.width - MARGIN * 2.),
            height: match self.prefers_above && above >= AMPLE {
                true => above,
                false => below.max(above).max(px(0.)),
            },
            trigger,
        };
        let shown = entering(&self.id, cx.look().duration_fast, window, cx);
        let content = content(room, window, cx);
        let mut panel = faded(layered(content), shown)
            .reaching(px(120.))
            .into_any_element();
        let space = size(
            AvailableSpace::Definite(room.width),
            AvailableSpace::Definite(room.height),
        );
        let laid_out = panel.layout_as_root(space, window, cx);
        let (origin, _) = placed(
            trigger,
            laid_out,
            viewport,
            self.from_end,
            self.prefers_above,
        );
        measure(|| name_of(&self.id), Bounds::new(origin, laid_out), cx);
        window.defer_draw(panel, origin, layer_priority(POPUP_PRIORITY), None);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}

/// A popover's own surface: `.picker-popover`.
pub fn popover_surface(id: impl Into<ElementId>, room: Room, cx: &App) -> Stateful<gpui_kit::Div> {
    let look = cx.look();
    div()
        .id(id)
        .occlude()
        // A press between its controls leaves the keyboard with the one that has it.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .flex()
        .flex_col()
        .w(room.width)
        .max_h(room.height)
        .overflow_hidden()
        .p(px(6.))
        .border_1()
        .border_color(look.border_strong)
        .rounded(look.radius_xl)
        .bg(look.surface_overlay)
        .shadow(look.shadow_lg.clone())
        .text_color(look.text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_popover_opens_where_there_is_room_for_it() {
        let window = size(px(1000.), px(600.));
        let trigger = |x: f32, y: f32| Bounds::new(point(px(x), px(y)), size(px(120.), px(32.)));
        let panel = size(px(288.), px(300.));
        let at = |x: f32, y: f32, from_end| placed(trigger(x, y), panel, window, from_end, false);
        assert_eq!(at(50., 40., false), (point(px(50.), px(78.)), false));
        // Ends with its trigger, but stays in the window.
        assert_eq!(at(500., 40., true).0.x, px(332.));
        assert_eq!(at(950., 40., false).0.x, px(704.));
        assert_eq!(at(20., 40., true).0.x, px(8.));
        // Above, once there is more room there.
        assert_eq!(at(50., 500., false), (point(px(50.), px(194.)), true));
        // Below all the same where above has less.
        assert!(!at(50., 260., false).1);
        // One that would rather open above does while it fits there.
        let prefers = |y: f32| placed(trigger(50., y), panel, window, false, true).1;
        assert!(prefers(320.) && !prefers(260.));
    }
}
