//! Icons and the models' prints, in lines or, in a window drawn in pixels, in those.
use super::{El, el, icons::ICONS, in_pixels, marks::css, prints, svg};
use crate::{
    assets::Assets,
    ui::{ModelMark, glyph_font, provider_glyph},
};
use gpui_kit::{AssetSource as _, Hsla, SharedString};
use rustc_hash::{FxHashMap, FxHasher};
use std::{
    cell::RefCell,
    hash::{Hash, Hasher},
};

thread_local!(static KNOWN: RefCell<FxHashMap<u64, SharedString>> = RefCell::default());

/// The text `write` writes for `of`, written once.
fn once(of: impl Hash, write: impl FnOnce() -> String) -> SharedString {
    let mut hash = FxHasher::default();
    of.hash(&mut hash);
    let key = hash.finish();
    if let Some(known) = KNOWN.with_borrow(|known| known.get(&key).cloned()) {
        return known;
    }
    let written: SharedString = write().into();
    KNOWN.with_borrow_mut(|known| known.insert(key, written.clone()));
    written
}

/// The lines of an icon the design's page has not, from the app's own.
fn own_lines(name: &str) -> String {
    let file = Assets.load(&format!("icons/{name}.svg")).ok().flatten();
    let text = file.map(|file| String::from_utf8_lossy(&file).into_owned());
    let text = text.unwrap_or_default();
    let inside = text.find("<svg").and_then(|at| {
        let from = at + text[at..].find('>')? + 1;
        Some(text[from..text.rfind("</svg>")?].trim().to_owned())
    });
    debug_assert!(inside.is_some(), "there is no icon {name}");
    inside.unwrap_or_default()
}

/// Whether there is an icon `name`, for one whose name comes from elsewhere.
pub fn has_icon(name: &str) -> bool {
    ICONS.binary_search_by(|(own, ..)| (*own).cmp(name)).is_ok() || crate::assets::has_icon(name)
}

/// The icon `name`, `size` wide and high.
pub fn icon(name: &str, size: f32) -> El {
    let pixels = in_pixels();
    let text = once(("icon", name, size.to_bits(), pixels), || {
        let known = ICONS.binary_search_by(|(own, ..)| (*own).cmp(name));
        let (lines, squares) = match known {
            Ok(at) => (ICONS[at].1.to_owned(), ICONS[at].2),
            Err(_) => (own_lines(name), ""),
        };
        let head = format!(r#"<svg class="ic" width="{size}" height="{size}" viewBox="0 0 24 24""#);
        match pixels && !squares.is_empty() {
            true => format!(
                r#"{head} fill="currentColor" shape-rendering="crispEdges"><path d="{squares}"/></svg>"#
            ),
            false => format!(
                r#"{head} fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">{lines}</svg>"#
            ),
        }
    });
    svg(&text)
}

/// The icon a model chose for a folder, or the folder's mark for one this release does not know.
pub fn folder_icon(chosen: Option<&SharedString>, size: f32) -> El {
    let known = |name: &&SharedString| {
        ICONS.binary_search_by(|(own, ..)| (*own).cmp(name)).is_ok()
            || crate::assets::has_icon(name)
    };
    icon(chosen.filter(known).map_or("folder", |name| name), size)
}

/// The lines of a print by its name, with its colors and its shapes: those of 64 units a side, and those of
/// each grid.
type Print = (
    &'static str,
    [&'static str; 5],
    &'static str,
    [&'static str; 4],
);

/// The print of `of` where its line is known, and how it is drawn `size` wide: in which grid, in a window
/// drawn in pixels, which takes the nearest of the sizes that cover whole ones, and how wide that is.
fn drawn(of: &ModelMark, size: f32) -> (Option<&'static Print>, Option<(usize, u32)>, f32) {
    let known = of.line.and_then(|line| {
        let at = prints::PRINTS.binary_search_by(|own| own.0.cmp(line.id()));
        at.ok().map(|at| &prints::PRINTS[at])
    });
    let near = |own: &u32| (*own as f32 / 0.75 - size).abs();
    let grid = (known.is_some() && in_pixels()).then(|| {
        let sizes = prints::SIZES.iter().enumerate();
        let nearest = sizes.min_by(|(_, one), (_, other)| near(one).total_cmp(&near(other)));
        nearest.map_or((0, 10), |(at, own)| (at, *own))
    });
    let side = grid.map_or(size, |(_, own)| own as f32 / 0.75);
    (known, grid, side)
}

/// The colors of a print as its SVG has them.
fn colors(own: &[&str]) -> String {
    let named = own.iter().enumerate();
    let named: Vec<_> = named.map(|(at, own)| format!("--k{at}:{own}")).collect();
    named.join(";")
}

/// A model's print `size` wide and high, framed in its account's color where that is told. One of no
/// known line has its provider's glyph.
pub fn print(of: &ModelMark, size: f32, account: Option<Hsla>) -> El {
    let (known, grid, side) = drawn(of, size);
    let whole = el("span.print").style(format!("width:{side}px;height:{side}px"));
    let whole = match account {
        Some(color) => whole.attr("data-framed", "").own("--of", css(color)),
        None => whole,
    };
    let Some((name, own, shapes, dots)) = known else {
        return whole.class("glyph").put(Glyph {
            text: provider_glyph(of.provider).into(),
            size: side,
            aside: false,
        });
    };
    let text = once(("print", *name, grid), || {
        let (wide, inside, crisp) = match grid {
            Some((at, own)) => (own, dots[at], r#" shape-rendering="crispEdges""#),
            None => (64, *shapes, ""),
        };
        format!(
            r#"<svg viewBox="0 0 {wide} {wide}" style="{}"{crisp}><rect class="k0" width="{wide}" height="{wide}"/>{inside}</svg>"#,
            colors(own)
        )
    });
    whole.child(svg(&text))
}

/// What a small sign in the corner of a print says of it: that it is a sub-agent's, or that of a chat an
/// agent started.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sign {
    Agent,
    Chat,
}

impl Sign {
    pub fn icon(self) -> &'static str {
        match self {
            Self::Agent => "bot",
            Self::Chat => "message-circle",
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Chat => "chat",
        }
    }
}

/// How wide the frame of a print is, how round that and the print in it are by their own width, and the line
/// between the two, as the sheet has them (`.print`).
const FRAME: f32 = 2.4;
const ROUND: [f32; 2] = [0.26, 0.2];
const LINE: f32 = 1.;
/// How wide a sign is, and how far in from the corner of the print its middle stands (`.signed > i`), with the
/// room it has there: half as wide as that is.
const SIGN: f32 = 10.;
const INSIDE: f32 = 1.;
const ROOM: f32 = 6.6;

/// A box whose corners are `round`, as the outline of a path.
fn outline([left, top, wide]: [f32; 3], round: f32) -> String {
    let (right, foot) = (left + wide, top + wide);
    let turn = |x: f32, y: f32| format!("A{round} {round} 0 0 1 {x} {y}");
    format!(
        "M{} {top}H{}{}V{}{}H{}{}V{}{}Z",
        left + round,
        right - round,
        turn(right, top + round),
        foot - round,
        turn(right - round, foot),
        left + round,
        turn(left, foot - round),
        top + round,
        turn(left + round, top),
    )
}

/// That print with `sign` in its lower corner, which has its room cut out of it, so that the two stand on any
/// ground (the user's pick on 2026-12-28, of six ways to tell the rows of sub-agents and sub-chats apart). A
/// browser would do that with a mask over the print: here all of it is one drawing.
pub fn signed(of: &ModelMark, size: f32, account: Option<Hsla>, sign: Sign) -> El {
    let (known, grid, side) = drawn(of, size);
    let whole = el("span.signed").attr("data-sign", sign.word());
    let mark = el("i").child(icon(sign.icon(), SIGN));
    let Some((name, own, shapes, dots)) = known else {
        let glyph = Glyph {
            text: provider_glyph(of.provider).into(),
            size: side,
            aside: true,
        };
        let print = el("span.print").style(format!("width:{side}px;height:{side}px"));
        return whole.child(print.put(glyph)).child(mark);
    };
    let framed = account.is_some();
    let text = once(("signed", *name, grid, size.to_bits(), framed), || {
        let (wide, inside) = match grid {
            Some((at, own)) => (own as f32, dots[at]),
            None => (64., *shapes),
        };
        let frame = if framed { FRAME } else { 0. };
        // So many units are a pixel, which the frame and the sign go by.
        let unit = wide / (side - frame * 2.);
        let (from, all) = (-frame * unit, side * unit);
        let square = grid.is_some();
        let round = |share: f32| if square { 0. } else { share };
        let (outer, inner) = (round(ROUND[0]) * all, round(ROUND[1]) * wide);
        let own_round = if framed { inner } else { outer };
        let box_of = |class: &str, by: f32, wide: f32, round: f32, lays: &str| {
            format!(
                r#"<path class="{class}"{lays} d="{}"/>"#,
                outline([by, by, wide], round)
            )
        };
        let under = r#" data-lays="under""#;
        let line = LINE * unit;
        let frames = match framed {
            true => {
                let between = box_of(
                    "sg-line",
                    -line,
                    wide + line * 2.,
                    if square { 0. } else { inner + line },
                    under,
                );
                between + &box_of("sg-frame", from, all, outer, under)
            }
            false => String::new(),
        };
        let veil = box_of("sg-veil", from, all, outer, "");
        let (middle, room) = (from + all - INSIDE * unit, ROOM * unit);
        let cut = match square {
            true => format!(
                r#"<rect data-lays="cuts" x="{0}" y="{0}" width="{1}" height="{1}"/>"#,
                middle - room,
                room * 2.
            ),
            false => {
                format!(r#"<circle data-lays="cuts" cx="{middle}" cy="{middle}" r="{room}"/>"#)
            }
        };
        format!(
            r#"<svg width="{side}" height="{side}" viewBox="{from} {from} {all} {all}" style="{}"><rect class="k0" width="{wide}" height="{wide}"/>{inside}<path data-lays="cuts" fill-rule="evenodd" d="M{1} {1}H{2}V{2}H{1}Z{3}"/>{frames}{veil}{cut}</svg>"#,
            colors(own),
            -wide,
            wide * 2.,
            outline([0., 0., wide], own_round),
        )
    });
    let whole = match account {
        Some(color) => whole.own("--of", css(color)),
        None => whole,
    };
    whole.child(svg(&text)).child(mark)
}

/// A provider's glyph, in the middle of a print's place, or `aside` in its upper corner, where a sign has the
/// other one.
#[derive(gpui_kit::IntoElement)]
struct Glyph {
    text: SharedString,
    size: f32,
    aside: bool,
}

impl gpui_kit::RenderOnce for Glyph {
    fn render(self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> impl gpui_kit::IntoElement {
        use gpui_kit::{ParentElement as _, Styled as _, px, relative};
        let place = gpui_kit::div().flex().size_full();
        let (place, share) = match self.aside {
            true => (place.items_start().justify_start(), 0.5),
            false => (place.items_center().justify_center(), 0.62),
        };
        place
            .font(glyph_font())
            .text_size(px(self.size * share))
            .line_height(relative(1.))
            .child(self.text)
    }
}
