//! ModelMark.svelte, ModelIcon.svelte and ChatUses.svelte: a model line's small print, flat shapes
//! composed like a mid-century art print, beside the model's version or in the color of the account
//! that uses it. A model of no known line shows its provider's glyph on its tint instead.
use super::{TextStyles, glyph_font, provider_color, provider_glyph};
use crate::{
    assets::Assets,
    look::{HasLook, Tokens},
    model::Provider,
};
use gpui_kit::{
    AnyElement, App, AssetSource as _, BorderStyle, Bounds, BoxShadow, Corners, DevicePixels,
    Edges, Global, Hsla, IntoElement, PaintQuad, ParentElement, Pixels, Point, RenderImage,
    RenderOnce, SharedString, Styled, SvgSize, Window, canvas, div, fill, outline, point,
    prelude::*, px, size,
};
use std::{collections::HashMap, sync::Arc};

/// A model line with a print of its own (`assets/prints/<line>.svg`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModelLine {
    Haiku,
    Sonnet,
    Opus,
    Fable,
    Mythos,
    Astra,
    Sol,
    Luna,
    Terra,
    Gpt,
    Flash,
    Pro,
    Neon,
    Carbon,
    Hydrogen,
    Argon,
    Gemini,
}

use ModelLine::*;

const CLAUDE: [ModelLine; 5] = [Opus, Sonnet, Fable, Haiku, Mythos];
const CODEX: [ModelLine; 4] = [Astra, Sol, Luna, Terra];
const GEMINI: [ModelLine; 6] = [Flash, Pro, Neon, Carbon, Hydrogen, Argon];

impl ModelLine {
    pub fn id(self) -> &'static str {
        match self {
            Haiku => "haiku",
            Sonnet => "sonnet",
            Opus => "opus",
            Fable => "fable",
            Mythos => "mythos",
            Astra => "astra",
            Sol => "sol",
            Luna => "luna",
            Terra => "terra",
            Gpt => "gpt",
            Flash => "flash",
            Pro => "pro",
            Neon => "neon",
            Carbon => "carbon",
            Hydrogen => "hydrogen",
            Argon => "argon",
            Gemini => "gemini",
        }
    }

    /// The color its mark is tinted with, `--model-<line>`, or its provider's where it has none.
    fn tint(self, look: &Tokens) -> Hsla {
        match self {
            Haiku => look.model_haiku,
            Sonnet => look.model_sonnet,
            Opus => look.model_opus,
            Fable => look.model_fable,
            Mythos => look.model_mythos,
            Astra => look.model_astra,
            Sol => look.model_sol,
            Luna => look.model_luna,
            Terra => look.model_terra,
            Flash => look.model_flash,
            Pro => look.model_pro,
            Neon => look.model_neon,
            Carbon => look.model_carbon,
            Hydrogen => look.model_hydrogen,
            Argon => look.model_argon,
            Gpt => provider_color(Provider::Codex),
            Gemini => provider_color(Provider::Gemini),
        }
    }
}

/// A model's mark (`modelMark` in src/lib/model-marks.ts): its line and the version that runs. CLI
/// default, and an alias its CLI has not resolved, have no version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelMark {
    pub provider: Provider,
    pub line: Option<ModelLine>,
    pub version: Option<SharedString>,
}

/// The first number of `name`, with its decimals: 5.6 of GPT-5.6-Sol.
fn first_number(name: &str) -> Option<&str> {
    let from = name.find(|letter: char| letter.is_ascii_digit())?;
    let rest = &name[from..];
    let whole = rest.find(|letter: char| !letter.is_ascii_digit());
    let whole = whole.unwrap_or(rest.len());
    let decimals = rest[whole..].strip_prefix('.').map_or(0, |rest| {
        let digits = rest.find(|letter: char| !letter.is_ascii_digit());
        digits.unwrap_or(rest.len())
    });
    Some(match decimals {
        0 => &rest[..whole],
        decimals => &rest[..whole + 1 + decimals],
    })
}

/// The line among `lines` that `name` has as a word of its own.
fn named(name: &str, lines: &[ModelLine]) -> Option<ModelLine> {
    let name = name.to_ascii_lowercase();
    let mut words = name.split(|letter: char| !letter.is_ascii_lowercase());
    words.find_map(|word| lines.iter().copied().find(|line| line.id() == word))
}

impl ModelMark {
    /// The mark of the model that `provider` calls `name`.
    pub fn of(provider: Provider, name: &str) -> Self {
        let mark = |line, version: Option<&str>| Self {
            provider,
            line,
            version: version.map(|version| version.to_owned().into()),
        };
        if provider == Provider::Claude {
            // Its names read Family, or Family 5.5.
            let (family, version) = match name.split_once(' ') {
                Some((family, version)) => (family, Some(version)),
                None => (name, None),
            };
            let is_family = family.len() > 1
                && family.starts_with(|letter: char| letter.is_ascii_uppercase())
                && family[1..]
                    .chars()
                    .all(|letter| letter.is_ascii_lowercase());
            let is_version = |version: &str| {
                version.split('.').all(|part| {
                    (1..=2).contains(&part.len())
                        && part.chars().all(|letter| letter.is_ascii_digit())
                })
            };
            if !is_family || !version.is_none_or(is_version) {
                return mark(None, None);
            }
            return mark(named(family, &CLAUDE), version);
        }
        let version = first_number(name).filter(|version| version.len() <= 4);
        let (lines, other, called) = match provider {
            Provider::Codex => (&CODEX[..], Gpt, "gpt"),
            _ => (&GEMINI[..], Gemini, "gemini"),
        };
        let is_other = name.to_ascii_lowercase().contains(called);
        mark(named(name, lines).or(is_other.then_some(other)), version)
    }

    /// The color it is tinted with.
    pub fn tint(&self, look: &Tokens) -> Hsla {
        match self.line {
            Some(line) => line.tint(look),
            None => provider_color(self.provider),
        }
    }
}

/// How a mark is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkShape {
    /// The print alone, where the name beside it shows the version.
    Chip,
    /// Before a choice's name, one width for the usual versions.
    Pill,
    /// As high as the control it stands in.
    Badge,
    /// A reply's avatar, the version beneath the print.
    Tile,
}

#[derive(IntoElement)]
pub struct ModelMarkView {
    mark: ModelMark,
    shape: MarkShape,
    side: Option<Pixels>,
}

pub fn model_mark(mark: ModelMark, shape: MarkShape) -> ModelMarkView {
    ModelMarkView {
        mark,
        shape,
        side: None,
    }
}

impl ModelMarkView {
    /// How wide a tile is, where that is not a reply's avatar.
    pub fn side(mut self, side: Pixels) -> Self {
        self.side = Some(side);
        self
    }
}

/// The prints as the display's pixels, each drawn once for every size it shows at.
#[derive(Default)]
struct Prints(HashMap<(ModelLine, i32, i32), Option<Arc<RenderImage>>>);

impl Global for Prints {}

impl ModelLine {
    /// Its print in a box `side` of the display's pixels wide and high, laid out `wide` 64ths of one:
    /// as a browser draws it, as large as that from the box's corner on, whatever is left or cut off
    /// at the other end.
    fn print(self, side: i32, wide: i32, cx: &mut App) -> Option<Arc<RenderImage>> {
        let key = (self, side, wide);
        if let Some(known) = cx.default_global::<Prints>().0.get(&key) {
            return known.clone();
        }
        let file = Assets.load(&format!("prints/{}.svg", self.id()));
        let renderer = cx.svg_renderer();
        let drawn = file.ok().flatten().and_then(|file| {
            // The box as the print's own units have it, 64 of which are as wide as it is laid out.
            let whole = 64. * 64. * side as f32 / wide as f32;
            let file = std::str::from_utf8(&file).ok()?;
            let file = file.replacen("0 0 64 64", &format!("0 0 {whole} {whole}"), 1);
            let parsed = renderer.parse_svg(file.as_bytes()).ok()?;
            let exact = size(DevicePixels(side), DevicePixels(side));
            let drawn = renderer.render_parsed(&parsed, SvgSize::ExactSize(exact));
            drawn.ok()
        });
        let prints = &mut cx.default_global::<Prints>().0;
        prints.insert(key, drawn.clone());
        drawn
    }

    /// Paints its print over what is laid out at `bounds`, on whole pixels of the display, rounded at
    /// the corners.
    fn paint(
        self,
        bounds: Bounds<Pixels>,
        corners: Corners<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let scale = window.scale_factor();
        let wide = (bounds.size.width.as_f32() * scale * 64.).round() as i32;
        let bounds = on_pixels(bounds, window);
        let side = (bounds.size.width.as_f32() * scale).round() as i32;
        if let Some(print) = self.print(side.max(1), wide.max(1), cx) {
            // One that cannot be drawn leaves its place as it is.
            let _ = window.paint_image(bounds, bounds, corners, print, 0, false);
        }
    }
}

/// `bounds` with each edge at the pixel of the display nearest to it, where a box's own are drawn.
pub(super) fn on_pixels(bounds: Bounds<Pixels>, window: &Window) -> Bounds<Pixels> {
    let on = |corner: Point<Pixels>| window.pixel_snap_point(corner);
    Bounds::from_corners(on(bounds.origin), on(bounds.bottom_right()))
}

/// The print of `line`, `side` wide and high, its corners rounded by `radius`: those at its start,
/// and at its end or beneath only where nothing of its mark goes on there.
fn print(line: ModelLine, side: Pixels, radius: Pixels, [end, under]: [bool; 2]) -> AnyElement {
    let within = |round: bool| if round { radius } else { px(0.) };
    let corners = Corners {
        top_left: radius,
        top_right: within(end),
        bottom_right: within(end && under),
        bottom_left: within(under),
    };
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| line.paint(bounds, corners, window, cx),
    )
    .flex_none()
    .size(side)
    .into_any_element()
}

/// The edge that lies over a print, in its line's tint, so that a pale one keeps its shape on a light
/// surface.
fn edge(tint: Hsla) -> BoxShadow {
    BoxShadow {
        color: tint.opacity(0.24),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(1.),
        inset: true,
    }
}

/// ChatUses.svelte: what a chat uses at a glance, its model's print framed in its account's color,
/// `side` wide and high. A line of the sidebar's own surface lies between them, so that a frame keeps
/// its color beside a print of the same hue. One whose account is gone keeps the print in the same
/// place, without a frame.
pub fn chat_uses(
    mark: &ModelMark,
    account: Option<Hsla>,
    side: Pixels,
    cx: &App,
) -> impl IntoElement + use<> {
    let look = cx.look();
    let (line, tint) = (mark.line, mark.tint(&look));
    let corner = side * 0.3 * look.radius_scale;
    // The frame, two whole pixels where the display scales by 150%, and the line within it.
    let gap = px(4. / 3. + 1.);
    let inner = (corner - gap).max(px(0.));
    let ground = look.bg_sidebar;
    let drawn = canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let laid = bounds.inset(gap);
            let art = on_pixels(laid, window);
            if let Some(account) = account {
                window.paint_quad(fill(bounds, account).corner_radii(corner));
                let thick = px(window.scale_factor().floor().max(1.) / window.scale_factor());
                let between = outline(art.dilate(thick), ground, BorderStyle::Solid);
                window.paint_quad(PaintQuad {
                    corner_radii: Corners::all(inner + thick),
                    border_widths: Edges::all(thick),
                    ..between
                });
            }
            match line {
                Some(line) => line.paint(laid, Corners::all(inner), window, cx),
                None => window.paint_quad(fill(art, tint.opacity(0.12)).corner_radii(inner)),
            }
            window.paint_inset_shadows(art, Corners::all(inner), &[edge(tint)]);
        },
    );
    let glyph = line.is_none().then(|| {
        div()
            .relative()
            .font(glyph_font())
            .text_size(px(10.))
            .leading(1.)
            .text_color(look.provider_ink(tint))
            .child(provider_glyph(mark.provider))
    });
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(side)
        .child(drawn.absolute().inset_0())
        .children(glyph)
}

impl RenderOnce for ModelMarkView {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let Self { mark, shape, side } = self;
        let color = mark.tint(&look);
        let version = mark.version.clone().filter(|_| shape != MarkShape::Chip);
        let (side, radius) = match shape {
            MarkShape::Chip => (px(20.), look.radius_sm),
            MarkShape::Pill => (px(26.), look.radius_md),
            MarkShape::Badge => (look.control_md, look.radius_md),
            MarkShape::Tile => (side.unwrap_or(px(28.)), look.radius_md),
        };
        let tile = shape == MarkShape::Tile;
        // Where the version follows the print, the corners there are the mark's own.
        let ends = match shape {
            MarkShape::Tile => [true, version.is_none()],
            MarkShape::Pill => [false, true],
            _ => [version.is_none(), true],
        };
        let art = match mark.line {
            Some(line) => print(line, side, radius, ends),
            None => {
                let size = match shape {
                    MarkShape::Chip => 13.,
                    MarkShape::Pill => 15.,
                    MarkShape::Badge => 14.,
                    MarkShape::Tile => 16.,
                };
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(side)
                    .font(look.brand.font(gpui_kit::FontWeight(400.)))
                    .text_size(px(size))
                    .leading(1.)
                    .child(provider_glyph(mark.provider))
                    .into_any_element()
            }
        };
        let text = if tile { look.text_xs } else { look.text_sm };
        let version = version.map(|version| {
            let version = div()
                .flex_none()
                .font(look.interface.font(gpui_kit::FontWeight(600.)))
                .font_features(look.interface.spaced(-0.01))
                .text_size(text)
                .leading(1.)
                .whitespace_nowrap()
                .child(version);
            match shape {
                MarkShape::Pill => version.flex_1().px(px(6.)).text_center(),
                MarkShape::Badge => version.pl(px(5.)).pr(px(6.)),
                _ => version.pt(px(3.)).pb(px(4.)),
            }
        });
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .rounded(radius)
            .bg(color.opacity(0.12))
            .text_color(look.provider_ink(color))
            .map(|this| match shape {
                MarkShape::Tile => this.flex_col().w(side),
                MarkShape::Pill => this
                    .h(side)
                    .min_w(px(38. + 20. * look.text_scale))
                    .when(mark.line.is_none() && version.is_none(), |this| {
                        this.justify_center()
                    }),
                _ => this.h(side),
            })
            .child(art)
            .children(version)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(radius)
                    .shadow(vec![edge(color)]),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;

    fn mark(provider: Provider, name: &str) -> (Option<ModelLine>, Option<String>) {
        let mark = ModelMark::of(provider, name);
        (mark.line, mark.version.map(|version| version.to_string()))
    }

    #[test]
    fn claude_lines_are_marked_beside_their_version() {
        let of = |name| mark(Provider::Claude, name);
        for (name, line, version) in [
            ("Opus 5.5", Opus, "5.5"),
            ("Opus 5", Opus, "5"),
            ("Haiku 4.5", Haiku, "4.5"),
            ("Mythos 5", Mythos, "5"),
        ] {
            assert_eq!(of(name), (Some(line), Some(version.into())), "{name}");
        }
        // An alias its CLI did not resolve, and names of no line.
        assert_eq!(of("Opus"), (Some(Opus), None));
        for name in [
            "CLI default",
            "claude-3-5-sonnet-20241022",
            "Claude-3-5-Sonnet",
        ] {
            assert_eq!(of(name), (None, None), "{name}");
        }
        assert_eq!(of("Poet 5"), (None, Some("5".into())));
    }

    #[test]
    fn named_gpt_and_gemini_lines_have_their_own_prints() {
        let codex = |name| mark(Provider::Codex, name);
        assert_eq!(codex("GPT-5.6 Sol"), (Some(Sol), Some("5.6".into())));
        assert_eq!(codex("GPT-6-Astra"), (Some(Astra), Some("6".into())));
        assert_eq!(codex("gpt-6-luna-mini"), (Some(Luna), Some("6".into())));
        // Words that merely hold a line's name.
        assert_eq!(codex("gpt-5.5-console").0, Some(Gpt));
        assert_eq!(codex("CLI default"), (None, None));
        assert_eq!(codex("build-20260927"), (None, None));
        let gemini = |name| mark(Provider::Gemini, name);
        assert_eq!(
            gemini("Gemini 3.8 Flash"),
            (Some(Flash), Some("3.8".into()))
        );
        assert_eq!(
            gemini("gemini-4-hydrogen"),
            (Some(Hydrogen), Some("4".into()))
        );
        assert_eq!(gemini("Gemini Experimental"), (Some(Gemini), None));
    }

    #[gpui_kit::test]
    fn every_line_has_a_print_drawn_once_for_each_size(cx: &mut TestAppContext) {
        let all = CLAUDE.iter().chain(&CODEX).chain(&GEMINI);
        for line in all.chain(&[Gpt, Gemini]) {
            let print = cx.update(|cx| line.print(30, 30 * 64, cx));
            let print = print.unwrap_or_else(|| panic!("{} has no print", line.id()));
            assert_eq!(print.size(0), size(DevicePixels(30), DevicePixels(30)));
            let again = cx.update(|cx| line.print(30, 30 * 64, cx)).unwrap();
            assert!(Arc::ptr_eq(&print, &again));
        }
    }

    #[gpui_kit::test]
    fn a_print_is_as_large_as_it_is_laid_out(cx: &mut TestAppContext) {
        // Thirteen and a third of the display's pixels, in a box of fourteen.
        let print = cx.update(|cx| Gpt.print(14, 854, cx)).unwrap();
        let bytes = print.as_bytes(0).unwrap();
        let there = |x: usize, y: usize| bytes[(y * 14 + x) * 4 + 3];
        assert_eq!((there(0, 0), there(12, 12)), (255, 255));
        for (x, y) in [(13, 5), (5, 13)] {
            let share = f32::from(there(x, y)) / 255.;
            assert!((0.2..0.5).contains(&share), "{share} at {x} {y}");
        }
    }
}
