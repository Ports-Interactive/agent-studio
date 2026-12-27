//! A link in a text, over the letters that name it: it answers the pointer and the keyboard, shows a
//! line beneath its text while the pointer is over it, and opens its page in the browser.
use super::{
    choosing,
    element::Manner,
    lines::{Line, Paragraph},
    links,
    paint::{UNDER, stroke},
    style::{Sheet, reach},
    tree::Object,
    unit::Unit,
};
use crate::{
    look::HasLook,
    model::{HasModel, Model},
    motion::fading,
    ui::{Held, Hinted, Touchable, part, ringed, touch},
};
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, ClickEvent, ElementId, Hsla, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Pixels, Point, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, canvas, div, fill, point, prelude::*, px,
    transparent_black,
};
use std::ops::Range;

/// How far a pointer goes at most for a press to be a click, as a browser tells one from a drag.
const STILL: f32 = 4.;

/// A link where it is on the display.
pub struct LinkSpot {
    link: usize,
    lines: Vec<LinkLine>,
}

/// What one line shows of a link, in the display's pixels.
struct LinkLine {
    number: usize,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    /// Its text, without the mark before it, as from where to where it goes.
    text: Vec<(f32, f32)>,
    /// Where the line beneath it lies, and how thick it is.
    under: (f32, f32),
}

impl LinkSpot {
    /// The links in the lines of `lines` that are in `sight`, whose corner is `corner`.
    pub fn all(
        lines: &Paragraph,
        corner: Point<f32>,
        sheet: &Sheet,
        sight: &Range<f32>,
    ) -> Vec<Self> {
        let mut spots: Vec<Self> = Vec::new();
        if lines.shaped.text.links.is_empty() {
            return spots;
        }
        let size = lines.shaped.size * sheet.scale;
        let (above, below) = reach(&sheet.chat, size);
        let thick = stroke(size);
        let from = Unit::new(sight.start - corner.y);
        let shown = lines.lines_between(from, Unit::new(sight.end - corner.y));
        for number in shown {
            let line = &lines.lines[number];
            let baseline = corner.y + line.baseline.pixels();
            for (link, left, right, is_text) in pieces(lines, line, corner.x) {
                if spots.last().is_none_or(|spot| spot.link != link) {
                    let lines = Vec::new();
                    spots.push(Self { link, lines });
                }
                let own = &mut spots.last_mut().expect("it was just added").lines;
                if own.last().is_none_or(|line| line.number != number) {
                    own.push(LinkLine {
                        number,
                        left,
                        right,
                        top: baseline - above as f32,
                        bottom: baseline + below as f32,
                        text: Vec::new(),
                        under: (baseline + UNDER * sheet.scale, thick),
                    });
                }
                let line = own.last_mut().expect("it was just added");
                line.right = right;
                if is_text {
                    line.text.push((left, right));
                }
            }
        }
        spots
    }

    /// Adds the link to what lies over the text of `id`: a part for each of its lines, which show the
    /// pointer over any of them, the first of them holding the keyboard's focus.
    pub fn show(
        self,
        id: &ElementId,
        lines: &Paragraph,
        manner: &Manner,
        over: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let link = &lines.shaped.text.links[self.link];
        let leads = link.within.clone().zip(manner.leads.clone());
        let look = cx.look();
        let scale = manner.sheet.scale;
        let whole = part(id, format!("link {}", self.link));
        let held = Held::new(whole.clone(), None, true, window, cx);
        let ids: Vec<ElementId> = (0..self.lines.len())
            .map(|line| match line {
                0 => whole.clone(),
                line => part(&whole, format!("line {line}")),
            })
            .collect();
        let touches: Vec<_> = ids.iter().map(|id| touch(id, window, cx)).collect();
        let hovered = touches.iter().any(|touch| touch.read(cx).hovered);
        let shown = match hovered {
            true => look.accent_text,
            false => transparent_black(),
        };
        let color = fading(&whole, "underline", shown, window, cx);
        let name = self.name(lines);
        let places: Vec<_> = self.lines.iter().map(|line| line.bounds(scale)).collect();
        let parts = self.lines.into_iter().zip(ids).zip(touches).enumerate();
        for (number, ((line, id), touched)) in parts {
            let is_first = number == 0;
            let own = div()
                .id(id)
                .size_full()
                .relative()
                .touches(&touched)
                .when(color.a > 0., |this| {
                    this.child(line.underline(color, scale))
                });
            let own = match &link.title {
                Some(title) => own.hint(title.clone()),
                None => own,
            };
            let own = match (link.address.clone(), leads.clone()) {
                (Some(address), _) => {
                    let fails = manner.fails.clone();
                    let (copied, pressed) = (address.clone(), (address.clone(), fails.clone()));
                    own.cursor_pointer()
                        .when(is_first, |this| {
                            this.track_focus(&held.focus.clone().tab_stop(true))
                                .role(Role::Link)
                                .aria_label(name.clone())
                                .aria_description(address.clone())
                        })
                        .on_click(move |event, window, cx| {
                            if is_click(event) {
                                open(&address, fails.clone(), window, cx);
                            }
                        })
                        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                            choosing::ask(event.position, Some(copied.clone()), window, cx);
                            cx.stop_propagation();
                        })
                        // The middle button opens it as well, and scrolls nothing from here.
                        .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
                        .on_aux_click(move |event, window, cx| {
                            if event.is_middle_click() {
                                open(&pressed.0, pressed.1.clone(), window, cx);
                            }
                        })
                        .into_any_element()
                }
                (None, Some((name_of, leads))) => own
                    .cursor_pointer()
                    .when(is_first, |this| {
                        this.track_focus(&held.focus.clone().tab_stop(true))
                            .role(Role::Link)
                            .aria_label(name.clone())
                    })
                    .on_click(move |event, window, cx| {
                        if is_click(event) {
                            leads(name_of.clone(), window, cx);
                        }
                    })
                    .into_any_element(),
                (None, None) => own.into_any_element(),
            };
            let mut element = match is_first {
                true => {
                    let ring = ringed(own, &held, px(0.)).lines(places.clone());
                    ring.into_any_element()
                }
                false => own,
            };
            let place = places[number];
            let room = place.size.map(AvailableSpace::Definite);
            element.prepaint_as_root(place.origin, room, window, cx);
            over.push(element);
        }
    }

    /// What assistive technology calls it: its text.
    fn name(&self, lines: &Paragraph) -> String {
        let text = &lines.shaped.text.text;
        let own = lines.shaped.parts.iter();
        let own =
            own.filter(|part| part.object.is_none() && part.style.link == Some(self.link as u32));
        own.map(|part| &text[part.text.clone()]).collect()
    }
}

impl LinkLine {
    fn bounds(&self, scale: f32) -> Bounds<Pixels> {
        let place = |x: f32, y: f32| point(px(x / scale), px(y / scale));
        Bounds::from_corners(place(self.left, self.top), place(self.right, self.bottom))
    }

    /// The line beneath its text, on the display's own pixels.
    fn underline(&self, color: Hsla, scale: f32) -> impl IntoElement + use<> {
        let (text, (under, thick)) = (self.text.clone(), self.under);
        let drawn = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let round = |at: f32| px((at + 0.5).floor() / scale);
                for (left, right) in &text {
                    let from = point(round(*left), round(under));
                    let to = point(round(*right), round(under) + px(thick / scale));
                    window.paint_quad(fill(Bounds::from_corners(from, to), color));
                }
            },
        );
        drawn.absolute().size_full()
    }
}

/// The pieces of a line that belong to links: which, from where to where, and whether each is text.
fn pieces(lines: &Paragraph, line: &Line, left: f32) -> Vec<(usize, f32, f32, bool)> {
    let pieces = lines.pieces[line.pieces.clone()].iter();
    let own = pieces.filter_map(|piece| {
        let part = lines.part(piece);
        let link = part.style.link? as usize;
        let from = left + piece.x.pixels();
        let is_text = part.object != Some(Object::Mark);
        Some((link, from, from + piece.width.pixels(), is_text))
    });
    own.collect()
}

/// Whether the pointer stayed where it was pressed: text chosen from a link on opens nothing.
fn is_click(event: &ClickEvent) -> bool {
    let ClickEvent::Mouse(event) = event else {
        return true;
    };
    let went = event.up.position - event.down.position;
    went.x.abs().max(went.y.abs()) <= px(STILL)
}

/// Opens a page, and tells where it could not.
pub fn open(
    address: &SharedString,
    fails: Option<super::element::Fails>,
    window: &mut Window,
    cx: &mut App,
) {
    let opened = links::open(address, cx);
    window
        .spawn(cx, async move |cx| {
            if opened.await.is_ok() {
                return;
            }
            let _ = cx.update(|window, cx| {
                let told = SharedString::from("Could not open this link.");
                match fails {
                    Some(fails) => fails(told, window, cx),
                    None if cx.has_global::<Model>() => {
                        let nav = cx.model().nav.clone();
                        nav.update(cx, |nav, cx| nav.tell(told, cx));
                    }
                    None => {}
                }
            });
        })
        .detach();
}
