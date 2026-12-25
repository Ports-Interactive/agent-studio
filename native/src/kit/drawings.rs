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

/// A model's print `size` wide and high, framed in its account's color where that is told. One of no
/// known line has its provider's glyph.
pub fn print(of: &ModelMark, size: f32, account: Option<Hsla>) -> El {
    let known = of.line.and_then(|line| {
        let at = prints::PRINTS.binary_search_by(|own| own.0.cmp(line.id()));
        at.ok().map(|at| &prints::PRINTS[at])
    });
    // Drawn in pixels it takes the nearest of the sizes that cover whole pixels.
    let near = |own: &u32| (*own as f32 / 0.75 - size).abs();
    let grid = (known.is_some() && in_pixels()).then(|| {
        let sizes = prints::SIZES.iter().enumerate();
        let nearest = sizes.min_by(|(_, one), (_, other)| near(one).total_cmp(&near(other)));
        nearest.map_or((0, 10), |(at, own)| (at, *own))
    });
    let side = grid.map_or(size, |(_, own)| own as f32 / 0.75);
    let whole = el("span.print").style(format!("width:{side}px;height:{side}px"));
    let whole = match account {
        Some(color) => whole.attr("data-framed", "").own("--of", css(color)),
        None => whole,
    };
    let Some((name, colors, shapes, dots)) = known else {
        return whole.class("glyph").put(Glyph {
            text: provider_glyph(of.provider).into(),
            size: side,
        });
    };
    let text = once(("print", *name, grid), || {
        let colors: Vec<_> = (0..)
            .zip(colors)
            .map(|(at, own)| format!("--k{at}:{own}"))
            .collect();
        let (wide, inside, crisp) = match grid {
            Some((at, own)) => (own, dots[at], r#" shape-rendering="crispEdges""#),
            None => (64, *shapes, ""),
        };
        format!(
            r#"<svg viewBox="0 0 {wide} {wide}" style="{}"{crisp}><rect class="k0" width="{wide}" height="{wide}"/>{inside}</svg>"#,
            colors.join(";")
        )
    });
    whole.child(svg(&text))
}

/// A provider's glyph, in the middle of a print's place.
#[derive(gpui_kit::IntoElement)]
struct Glyph {
    text: SharedString,
    size: f32,
}

impl gpui_kit::RenderOnce for Glyph {
    fn render(self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> impl gpui_kit::IntoElement {
        use gpui_kit::{ParentElement as _, Styled as _, px, relative};
        gpui_kit::div()
            .flex()
            .size_full()
            .items_center()
            .justify_center()
            .font(glyph_font())
            .text_size(px(self.size * 0.62))
            .line_height(relative(1.))
            .child(self.text)
    }
}
