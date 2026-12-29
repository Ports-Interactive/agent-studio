//! What the chat used along its replies (2B of the ways drawn on 2026-12-28): a track for each, with every
//! moment it was looked up, written or used and how long it stayed in the context, where the replies stand as
//! they do on the picture above.
use super::{
    super::Of,
    graph::{Axis, Pin, inks},
    history::{History, NAMES},
    pages::{Does, hint},
    used::{Files, Groups, Used, icon_of, kind_of, note, pins},
};
use crate::{
    kit::{El, el, icon, tokens},
    look::HasLook,
    work::known::How,
};
use gpui_kit::{
    App, Bounds, Hsla, PathBuilder, Pixels, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, canvas, fill, point, px, size,
};
use std::rc::Rc;

/// How many of the others of the chat show until all are asked for.
const FEW: usize = 7;
/// What they are called among the places all of which shows.
pub const REST: &str = "the rest";
/// How high a track is, and how large a mark on it.
const HIGH: f32 = 12.;
const MARK: f32 = 3.9;

pub struct Tracks<'a> {
    pub of: &'a Of,
    pub groups: &'a Groups<'a>,
    pub files: &'a Files,
    pub history: &'a History,
    pub axis: Rc<Axis>,
    pub lit: usize,
    /// All of the others of the chat show.
    pub all: bool,
}

/// The colors a track is painted in: its own, what is behind it, and that of the seams.
#[derive(Clone, Copy)]
struct Colors {
    own: Hsla,
    bg: Hsla,
    seam: Hsla,
}

/// Paints when something was looked up and how long it stayed, over where the chat was compacted.
fn lane(pins: Vec<Pin>, cuts: Rc<[f32]>, lit: usize, colors: Colors) -> El {
    let Colors { own, bg, seam } = colors;
    let paints = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        let wide = bounds.size.width.as_f32();
        let part = |left: f32, top: f32, wide: f32, tall: f32| {
            let corner = bounds.origin + point(px(left), px(top));
            Bounds::new(corner, size(px(wide.max(0.)), px(tall.max(0.))))
        };
        for cut in cuts.iter() {
            window.paint_quad(fill(part(cut - 0.5, 1., 1., HIGH - 2.), seam));
        }
        let middle = HIGH / 2.;
        for pin in &pins {
            let (thick, shows) = if pin.how.is_some() {
                (3., 0.4)
            } else {
                (2., 0.34)
            };
            let long = (pin.to - pin.from - 1.).max(1.);
            let line = part(pin.from, middle - thick / 2., long, thick);
            window.paint_quad(fill(line, own.opacity(shows)));
        }
        for pin in &pins {
            let Some(how) = pin.how else { continue };
            let is_lit = pin.reply == lit;
            let ink = if is_lit { own } else { own.opacity(0.72) };
            let ink = bg.blend(ink);
            let x = pin.from.clamp(MARK + 1., (wide - MARK - 1.).max(MARK + 1.));
            let round = |radius: f32, color: Hsla| {
                let own = part(x - radius, middle - radius, 2. * radius, 2. * radius);
                fill(own, color).corner_radii(px(radius))
            };
            match how {
                How::Used => {
                    let diamond = |radius: f32| {
                        let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
                        let mut path = PathBuilder::fill();
                        path.move_to(at(x, middle - radius));
                        path.line_to(at(x + radius, middle));
                        path.line_to(at(x, middle + radius));
                        path.line_to(at(x - radius, middle));
                        path.close();
                        path.build()
                    };
                    for (radius, color) in [(6., bg), (4.6, ink)] {
                        if let Ok(path) = diamond(radius) {
                            window.paint_path(path, color);
                        }
                    }
                }
                How::Wrote => {
                    window.paint_quad(round(MARK + 1.2, bg));
                    window.paint_quad(round(MARK, ink));
                }
                How::Read => {
                    let (inside, edge) = match is_lit {
                        true => (bg.blend(own.opacity(0.45)), 2.2),
                        false => (bg, 1.8),
                    };
                    window.paint_quad(round(MARK + 1.7, bg));
                    let ring = round(MARK + 0.9, inside);
                    window.paint_quad(ring.border_widths(px(edge)).border_color(ink));
                }
            }
        }
    };
    el("span.ct-lane").put(canvas(|_, _, _| {}, paints).size_full())
}

/// The tracks under the lit reply's own, what was given and all others of the chat, the first of which ends
/// with `last`.
pub fn draw(own: Tracks, does: &impl Does, last: El, window: &mut Window, cx: &mut App) -> El {
    let inks = inks(window, cx);
    let look = cx.look();
    let (bg, seam) = (look.bg, look.border_hover);
    let cuts = own.history.replies.iter().enumerate();
    let cuts = cuts.flat_map(|(reply, along)| {
        let axis = own.axis.clone();
        along.cuts.iter().map(move |cut| axis.x(reply, cut.at))
    });
    let cuts: Rc<[f32]> = cuts.collect();
    let track = |used: &Used| {
        let thing = used.thing;
        let kind = kind_of(thing);
        let (class, ..) = NAMES[kind];
        let file = own.files.file(own.of, thing, cx);
        let size = file.and_then(|file| file.tokens).or(thing.tokens);
        let colors = Colors {
            own: inks[kind],
            bg,
            seam,
        };
        let (name, id) = (thing.name.clone(), thing.key.clone());
        let large = size.map(|size| format!(", {}", tokens(size as f64)));
        let says = format!("{name}{}, {}", large.unwrap_or_default(), note(used));
        let about = file.and_then(|file| file.about.clone());
        let title = match about {
            Some(about) => format!("{name}\n{about}"),
            None => hint(used, &name, file),
        };
        let (opens, on, off) = (does.clone(), does.clone(), id.clone());
        el("button.ct-track")
            .class(&format!("c-{class}"))
            .class_if(used.how.is_some(), "ct-lit")
            .class_if(used.how.is_none() && !used.has, "gone")
            .key(SharedString::from(format!("context/track/{id}")))
            .title(title)
            .says(says)
            .child(
                el("span.ct-track-name")
                    .child(icon(icon_of(thing), 14.))
                    .child(el("b").child(name))
                    .children((used.how == Some(How::Wrote)).then(|| icon("pencil", 12.)))
                    .children(size.map(|size| el("small").child(tokens(size as f64)))),
            )
            .child(lane(
                pins(thing, own.history, &own.axis, false),
                cuts.clone(),
                own.lit,
                colors,
            ))
            .on_hover(move |over, _, cx| on.points(over.then(|| off.clone()), cx))
            .press(move |_, _, cx| opens.opens(&id, cx))
    };
    let mut last = Some(last);
    let mut all: Vec<El> = Vec::new();
    let groups = own.groups;
    for (name, list) in [
        ("This reply", &groups.mine),
        ("Given", &groups.given),
        ("The rest of this chat", &groups.rest),
    ] {
        if list.is_empty() {
            continue;
        }
        let is_rest = std::ptr::eq(list, &groups.rest);
        let few = is_rest && !own.all && list.len() > FEW + 1;
        let shown = if few { FEW } else { list.len() };
        let last = last.take().map(|last| [el("span.gap"), last]);
        all.push(
            el("h4")
                .child(name)
                .child(el("small").child(list.len().to_string()))
                .children(last.into_iter().flatten()),
        );
        all.extend(list[..shown].iter().map(&track));
        if few {
            let does = does.clone();
            all.push(
                el("button.quiet.ct-more")
                    .key("context/more/rest")
                    .child(format!("Show {} more", list.len() - shown))
                    .press(move |_, _, cx| does.shows_all(REST.into(), cx)),
            );
        }
    }
    let band = own
        .axis
        .places()
        .get(own.lit)
        .map(|(from, wide)| el("i.ct-band").style(format!("left:{from}px;width:{wide}px")));
    el("div.ct-tracks").children(band).children(all)
}
