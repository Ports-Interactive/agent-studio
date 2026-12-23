//! `<details>`: a heading that opens what lies beneath it, which fades in as it does in 1.x. What a
//! closed one holds is not made at all.
use super::{
    Held, Icon, TextStyles, Touchable, faded, icon, in_line, model_mark::on_pixels, part, ringed,
};
use crate::{
    look::{HasLook, Tokens},
    motion::{entering, moving},
};
use gpui_kit::{
    AnyElement, App, Div, ElementId, Hsla, IntoElement, ParentElement, Pixels, RenderOnce,
    SharedString, Styled, TransformationMatrix, Window, base, canvas, div, prelude::*, px,
};
use std::rc::Rc;

/// What a heading may show of itself.
pub struct Heading {
    pub open: bool,
    pub hovered: bool,
    /// How far its arrow has turned, from closed to open.
    turned: f32,
}

impl Heading {
    /// The mark a browser puts before a heading's words, for a line of words `size` large, which
    /// it stands on as they do.
    pub fn triangle(&self, size: Pixels, color: Hsla, look: &Tokens) -> impl IntoElement + use<> {
        let name = if self.open { "open" } else { "closed" };
        let side = size * 0.66;
        let path = SharedString::from(format!("marks/disclosure-{name}.svg"));
        // It fills the pixels its box is rounded to, where an icon is as large as it is laid out.
        let mark = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                let bounds = on_pixels(bounds, window);
                // One that cannot be drawn leaves its place empty.
                let still = TransformationMatrix::unit();
                let _ = window.paint_svg(bounds, path, None, still, color, cx);
            },
        );
        let mark = mark.size(side).mt(look.baseline(size) - side);
        // The space after it is of the display's pixels, whatever its scale.
        div()
            .flex_none()
            .h(look.line(size))
            .mr(size * 0.4 / look.scale)
            .child(mark)
    }

    /// 1.x's own mark, an arrow that turns to point down at what it opened.
    pub fn chevron(&self, size: f32, color: Hsla) -> Icon {
        icon("chevron-right", size)
            .color(color)
            .turned(self.turned / 4.)
    }
}

type Draws = Box<dyn FnOnce(&Heading, &App) -> Div>;
type Content = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>;
type OnChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Disclosure {
    id: ElementId,
    label: SharedString,
    open: bool,
    draws: Option<Draws>,
    fits: bool,
    inline: Option<Pixels>,
    ring: Pixels,
    apart: Pixels,
    content: Option<Content>,
    on_change: Option<OnChange>,
}

/// A heading that says `label`, with what it holds shown beneath it while `open`.
pub fn disclosure(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    open: bool,
) -> Disclosure {
    Disclosure {
        id: id.into(),
        label: label.into(),
        open,
        draws: None,
        fits: false,
        inline: None,
        ring: px(2.),
        apart: px(0.),
        content: None,
        on_change: None,
    }
}

impl Disclosure {
    /// Draws the heading, in place of a triangle and its label.
    pub fn heading(mut self, draws: impl FnOnce(&Heading, &App) -> Div + 'static) -> Self {
        self.draws = Some(Box::new(draws));
        self
    }

    /// Has the heading take a press on its words alone, and not on the rest of its line.
    pub fn fits(mut self) -> Self {
        self.fits = true;
        self
    }

    /// As `fits`, for a heading that stands in a line of the text around it, as an `inline-flex` one
    /// does, its baseline `below` above its bottom edge.
    pub fn inline(mut self, below: Pixels) -> Self {
        self.inline = Some(below);
        self
    }

    /// Keeps `room` below the heading, open or closed.
    pub fn apart(mut self, room: Pixels) -> Self {
        self.apart = room;
        self
    }

    /// Keeps the focus ring inside the heading, where what is around it would cut it off.
    pub fn ring_inside(mut self) -> Self {
        self.ring = px(-4.);
        self
    }

    /// What the heading opens, made only while it is open.
    pub fn content<E: IntoElement>(
        mut self,
        content: impl FnOnce(&mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.content = Some(Box::new(|window, cx| {
            content(window, cx).into_any_element()
        }));
        self
    }

    pub fn on_change(mut self, on_change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(on_change));
        self
    }
}

impl RenderOnce for Disclosure {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held::new(self.id, None, true, window, cx);
        let (open, duration) = (self.open, look.duration_fast);
        let turned = if open { 1. } else { 0. };
        let heading = Heading {
            open,
            hovered: held.hovered(),
            turned: moving(
                &held.id,
                "arrow",
                turned,
                duration,
                look.ease_out,
                window,
                cx,
            ),
        };
        let drawn = match self.draws {
            Some(draws) => draws(&heading, cx),
            None => div()
                .flex()
                .items_center()
                .sized(look.text_base, &look)
                .weight(500.)
                .child(heading.triangle(look.text_base, look.text, &look))
                .child(self.label.clone()),
        };
        // A `summary` is as wide as what it is in, its words at its start.
        let drawn = match self.fits || self.inline.is_some() {
            true => drawn,
            false => drawn.flex_grow(1.),
        };
        let on_change = self.on_change;
        let button = base::Button::new(held.id.clone())
            .track_focus(&held.focus)
            .touches(&held.touch)
            .accessibility_label(self.label)
            .aria_expanded(open)
            .cursor_pointer()
            .text_color(look.text)
            .child(drawn)
            .when_some(on_change, |button, on_change| {
                button.on_click(move |_, window, cx| on_change(!open, window, cx))
            });
        let inside = part(&held.id, "content");
        let content = self.content.filter(|_| open).map(|content| {
            let shown = entering(&inside, duration, window, cx);
            faded(content(window, cx), shown)
        });
        let heading = ringed(button, &held, look.radius_sm).offset(self.ring);
        let heading = match self.inline {
            Some(below) => in_line(heading, below, cx),
            None if self.fits => div().flex().child(heading),
            None => div().child(heading),
        };
        div().child(heading.mb(self.apart)).children(content)
    }
}
