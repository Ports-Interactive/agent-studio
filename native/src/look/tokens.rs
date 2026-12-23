//! The look as elements draw with it: every design token of the sheet, typed, with the fonts and
//! sizes of each kind of text. A field is named as its token is, `--surface-1` being `surface_1`.
use super::{
    appearance::Appearance,
    colors::Rgb,
    fonts::{Face, Role},
    sheet::{Look, Mode, Values, color},
};
use gpui_kit::{App, BoxShadow, Corners, Font, FontWeight, Hsla, Pixels, Rgba, px};
use std::time::Duration;

/// `cubic-bezier()`'s control points.
pub type Curve = [f32; 4];

macro_rules! kind {
    (color) => { Hsla };
    (length) => { Pixels };
    (number) => { f32 };
    (duration) => { Duration };
    (curve) => { Curve };
    (corners) => { Corners<Pixels> };
    (shadows) => { Vec<BoxShadow> };
}

macro_rules! read {
    ($look:ident color $name:literal) => {
        $look.color($name)?
    };
    ($look:ident length $name:literal) => {
        px($look.number($name)?)
    };
    ($look:ident number $name:literal) => {
        $look.number($name)?
    };
    ($look:ident duration $name:literal) => {
        $look.duration($name)?
    };
    ($look:ident curve $name:literal) => {
        $look.curve($name)?
    };
    ($look:ident corners $name:literal) => {
        corners(&$look.numbers($name)?)
    };
    ($look:ident shadows $name:literal) => {
        $look.shadows($name)?
    };
}

/// A value on its way from one look to another, `share` of the way there.
macro_rules! mixed {
    (color $from:expr, $to:expr, $share:expr) => {
        mix($from, $to, $share)
    };
    (shadows $from:expr, $to:expr, $share:expr) => {
        mix_shadows(&$from, &$to, $share)
    };
    ($kind:ident $from:expr, $to:expr, $share:expr) => {
        $to.clone()
    };
}

macro_rules! tokens {
    ($($field:ident: $kind:ident = $name:literal,)*) => {
        #[derive(Clone, Debug, PartialEq)]
        pub struct Tokens {
            /// Whether the look is dark or light, by its background.
            pub mode: Mode,
            pub interface: Face,
            pub chat: Face,
            pub code: Face,
            /// The wordmark's, whatever font the interface has.
            pub brand: Face,
            /// Whether emphasis leans (`--font-synthesis`): 1.x has no such letters of the app's own
            /// fonts, and draws them from upright ones once the user chose any font.
            pub leans: bool,
            /// How large the window shows everything.
            pub zoom: f32,
            /// How many of the display's pixels the window shows one of these in, zoom included.
            pub scale: f32,
            $(#[doc = concat!("`", $name, "`")] pub $field: kind!($kind),)*
        }

        /// The sheet's names of the tokens elements can draw with.
        #[cfg(test)]
        pub const NAMES: &[&str] = &[$($name),*];

        impl Tokens {
            fn read(look: Look, faces: [Face; 4], zoom: f32) -> Result<Self, String> {
                let [interface, chat, code, brand] = faces;
                Ok(Self {
                    mode: look.mode,
                    interface,
                    chat,
                    code,
                    brand,
                    leans: false,
                    zoom,
                    scale: 1.0,
                    $($field: read!(look $kind $name),)*
                })
            }

            /// The colors `share` of the way from `from` to these, and everything else as here: the
            /// frames of a theme crossing over, whose pictures laid over one another come to the same.
            pub fn crossing(&self, from: &Self, share: f32) -> Self {
                let mut look = Self {
                    mode: self.mode,
                    interface: self.interface.clone(),
                    chat: self.chat.clone(),
                    code: self.code.clone(),
                    brand: self.brand.clone(),
                    leans: self.leans,
                    zoom: self.zoom,
                    scale: self.scale,
                    $($field: mixed!($kind from.$field, self.$field, share),)*
                };
                // A field one theme sees through and the other does not is mixed with the card
                // beneath it, whose own mix would show through it otherwise.
                if (from.input_bg.a - self.input_bg.a).abs() > 0.5 {
                    let [from, to] = [from, self].map(|look| look.surface_1.blend(look.input_bg));
                    look.input_bg = mix(from, to, share);
                }
                look
            }
        }
    };
}

tokens! {
    text_scale: number = "--text-scale",
    chat_scale: number = "--chat-scale",
    chat_size: length = "--chat-size",
    code_scale: number = "--code-scale",
    code_size: length = "--code-size",
    leading_tight: number = "--leading-tight",
    leading_snug: number = "--leading-snug",
    leading_normal: number = "--leading-normal",
    leading_prose: number = "--leading-prose",
    tracking_tight: number = "--tracking-tight",
    tracking_tighter: number = "--tracking-tighter",
    radius_scale: number = "--radius-scale",
    radius_xs: length = "--radius-xs",
    radius_sm: length = "--radius-sm",
    radius_md: length = "--radius-md",
    radius_lg: length = "--radius-lg",
    radius_xl: length = "--radius-xl",
    radius_2xl: length = "--radius-2xl",
    radius_full: length = "--radius-full",
    ease_out: curve = "--ease-out",
    duration_fast: duration = "--duration-fast",
    duration: duration = "--duration",
    duration_slow: duration = "--duration-slow",
    chat_width: length = "--chat-width",
    page_width: length = "--page-width",
    bg: color = "--bg",
    bg_sidebar: color = "--bg-sidebar",
    surface_1: color = "--surface-1",
    surface_2: color = "--surface-2",
    surface_3: color = "--surface-3",
    surface_overlay: color = "--surface-overlay",
    surface_sunken: color = "--surface-sunken",
    surface_inverse: color = "--surface-inverse",
    hover: color = "--hover",
    active: color = "--active",
    selected: color = "--selected",
    input_bg: color = "--input-bg",
    border: color = "--border",
    border_strong: color = "--border-strong",
    border_hover: color = "--border-hover",
    text: color = "--text",
    text_prose: color = "--text-prose",
    text_secondary: color = "--text-secondary",
    text_muted: color = "--text-muted",
    text_faint: color = "--text-faint",
    text_inverse: color = "--text-inverse",
    bubble_bg: color = "--bubble-bg",
    bubble_text: color = "--bubble-text",
    bubble_border: color = "--bubble-border",
    bubble_radius: corners = "--bubble-radius",
    accent: color = "--accent",
    accent_hover: color = "--accent-hover",
    accent_fg: color = "--accent-fg",
    accent_strong: color = "--accent-strong",
    accent_text: color = "--accent-text",
    accent_soft: color = "--accent-soft",
    accent_soft_hover: color = "--accent-soft-hover",
    accent_border: color = "--accent-border",
    focus_ring: color = "--focus-ring",
    focus_glow: color = "--focus-glow",
    selection: color = "--selection",
    find_match: color = "--find-match",
    find_current: color = "--find-current",
    success: color = "--success",
    success_soft: color = "--success-soft",
    warning: color = "--warning",
    warning_soft: color = "--warning-soft",
    warning_border: color = "--warning-border",
    danger: color = "--danger",
    danger_soft: color = "--danger-soft",
    danger_border: color = "--danger-border",
    danger_solid: color = "--danger-solid",
    danger_solid_hover: color = "--danger-solid-hover",
    on_solid: color = "--on-solid",
    info: color = "--info",
    info_soft: color = "--info-soft",
    notification: color = "--notification",
    pace_good: color = "--pace-good",
    pace_steady: color = "--pace-steady",
    pace_watch: color = "--pace-watch",
    pace_danger: color = "--pace-danger",
    pace_muted: color = "--pace-muted",
    meter_track: color = "--meter-track",
    meter_unmeasured: color = "--meter-unmeasured",
    quota_guide: color = "--quota-guide",
    quota_guide_over: color = "--quota-guide-over",
    quota_excess: color = "--quota-excess",
    quota_share_stripe: color = "--quota-share-stripe",
    time_model: color = "--time-model",
    time_work: color = "--time-work",
    time_hold: color = "--time-hold",
    time_overhead: color = "--time-overhead",
    time_unknown: color = "--time-unknown",
    chart_opus: color = "--chart-opus",
    chart_fable: color = "--chart-fable",
    chart_sonnet: color = "--chart-sonnet",
    chart_haiku: color = "--chart-haiku",
    chart_mythos: color = "--chart-mythos",
    chart_astra: color = "--chart-astra",
    chart_sol: color = "--chart-sol",
    chart_luna: color = "--chart-luna",
    chart_terra: color = "--chart-terra",
    chart_gpt: color = "--chart-gpt",
    chart_gemini: color = "--chart-gemini",
    chart_rest: color = "--chart-rest",
    chart_one: color = "--chart-one",
    chart_less: color = "--chart-less",
    chart_more: color = "--chart-more",
    chart_even: color = "--chart-even",
    code_bg: color = "--code-bg",
    code_inline_bg: color = "--code-inline-bg",
    code_text: color = "--code-text",
    model_surface: color = "--model-surface",
    syntax_comment: color = "--syntax-comment",
    syntax_keyword: color = "--syntax-keyword",
    syntax_string: color = "--syntax-string",
    syntax_number: color = "--syntax-number",
    syntax_title: color = "--syntax-title",
    syntax_type: color = "--syntax-type",
    syntax_deletion: color = "--syntax-deletion",
    diff_add_bg: color = "--diff-add-bg",
    diff_add_text: color = "--diff-add-text",
    diff_remove_bg: color = "--diff-remove-bg",
    diff_remove_text: color = "--diff-remove-text",
    diff_hunk_bg: color = "--diff-hunk-bg",
    diff_hunk_text: color = "--diff-hunk-text",
    shadow_sm: shadows = "--shadow-sm",
    shadow_md: shadows = "--shadow-md",
    shadow_lg: shadows = "--shadow-lg",
    shadow_xl: shadows = "--shadow-xl",
    shine: shadows = "--shine",
    backdrop: color = "--backdrop",
    viewer_scrim: color = "--viewer-scrim",
    viewer_shade: color = "--viewer-shade",
    viewer_text: color = "--viewer-text",
    viewer_text_muted: color = "--viewer-text-muted",
    viewer_control: color = "--viewer-control",
    viewer_control_hover: color = "--viewer-control-hover",
    viewer_border: color = "--viewer-border",
    scrollbar: color = "--scrollbar",
    scrollbar_hover: color = "--scrollbar-hover",
    provider_ink_mix: number = "--provider-ink-mix",
    model_opus: color = "--model-opus",
    model_sonnet: color = "--model-sonnet",
    model_fable: color = "--model-fable",
    model_haiku: color = "--model-haiku",
    model_mythos: color = "--model-mythos",
    model_astra: color = "--model-astra",
    model_sol: color = "--model-sol",
    model_luna: color = "--model-luna",
    model_terra: color = "--model-terra",
    model_flash: color = "--model-flash",
    model_pro: color = "--model-pro",
    model_neon: color = "--model-neon",
    model_carbon: color = "--model-carbon",
    model_hydrogen: color = "--model-hydrogen",
    model_argon: color = "--model-argon",
    account_red: color = "--account-red",
    account_orange: color = "--account-orange",
    account_yellow: color = "--account-yellow",
    account_green: color = "--account-green",
    account_teal: color = "--account-teal",
    account_blue: color = "--account-blue",
    account_violet: color = "--account-violet",
    account_pink: color = "--account-pink",
    account_brown: color = "--account-brown",
    account_gray: color = "--account-gray",
    art_opus_0: color = "--art-opus-0",
    art_opus_1: color = "--art-opus-1",
    art_opus_2: color = "--art-opus-2",
    art_opus_3: color = "--art-opus-3",
    art_opus_4: color = "--art-opus-4",
    art_sonnet_0: color = "--art-sonnet-0",
    art_sonnet_1: color = "--art-sonnet-1",
    art_sonnet_2: color = "--art-sonnet-2",
    art_sonnet_3: color = "--art-sonnet-3",
    art_fable_0: color = "--art-fable-0",
    art_fable_1: color = "--art-fable-1",
    art_fable_2: color = "--art-fable-2",
    art_fable_3: color = "--art-fable-3",
    art_fable_4: color = "--art-fable-4",
    art_haiku_0: color = "--art-haiku-0",
    art_haiku_1: color = "--art-haiku-1",
    art_haiku_2: color = "--art-haiku-2",
    art_haiku_3: color = "--art-haiku-3",
    art_mythos_0: color = "--art-mythos-0",
    art_mythos_1: color = "--art-mythos-1",
    art_mythos_2: color = "--art-mythos-2",
    art_mythos_3: color = "--art-mythos-3",
    art_astra_0: color = "--art-astra-0",
    art_astra_1: color = "--art-astra-1",
    art_astra_2: color = "--art-astra-2",
    art_astra_3: color = "--art-astra-3",
    art_sol_0: color = "--art-sol-0",
    art_sol_1: color = "--art-sol-1",
    art_sol_2: color = "--art-sol-2",
    art_sol_3: color = "--art-sol-3",
    art_luna_0: color = "--art-luna-0",
    art_luna_1: color = "--art-luna-1",
    art_luna_2: color = "--art-luna-2",
    art_luna_3: color = "--art-luna-3",
    art_terra_0: color = "--art-terra-0",
    art_terra_1: color = "--art-terra-1",
    art_terra_2: color = "--art-terra-2",
    art_terra_3: color = "--art-terra-3",
    art_terra_4: color = "--art-terra-4",
    art_gpt_0: color = "--art-gpt-0",
    art_gpt_1: color = "--art-gpt-1",
    art_gpt_2: color = "--art-gpt-2",
    art_gpt_3: color = "--art-gpt-3",
    art_flash_0: color = "--art-flash-0",
    art_flash_1: color = "--art-flash-1",
    art_flash_2: color = "--art-flash-2",
    art_pro_0: color = "--art-pro-0",
    art_pro_1: color = "--art-pro-1",
    art_pro_2: color = "--art-pro-2",
    art_pro_3: color = "--art-pro-3",
    art_pro_4: color = "--art-pro-4",
    art_neon_0: color = "--art-neon-0",
    art_neon_1: color = "--art-neon-1",
    art_neon_2: color = "--art-neon-2",
    art_neon_3: color = "--art-neon-3",
    art_neon_4: color = "--art-neon-4",
    art_carbon_0: color = "--art-carbon-0",
    art_carbon_1: color = "--art-carbon-1",
    art_carbon_2: color = "--art-carbon-2",
    art_carbon_3: color = "--art-carbon-3",
    art_hydrogen_0: color = "--art-hydrogen-0",
    art_hydrogen_1: color = "--art-hydrogen-1",
    art_hydrogen_2: color = "--art-hydrogen-2",
    art_hydrogen_3: color = "--art-hydrogen-3",
    art_argon_0: color = "--art-argon-0",
    art_argon_1: color = "--art-argon-1",
    art_argon_2: color = "--art-argon-2",
    art_argon_3: color = "--art-argon-3",
    art_gemini_0: color = "--art-gemini-0",
    art_gemini_1: color = "--art-gemini-1",
    art_gemini_2: color = "--art-gemini-2",
    art_gemini_3: color = "--art-gemini-3",
    artifact_canvas: color = "--artifact-canvas",
    artifact_ink: color = "--artifact-ink",
    viz_1: color = "--viz-1",
    viz_2: color = "--viz-2",
    viz_3: color = "--viz-3",
    viz_4: color = "--viz-4",
    viz_5: color = "--viz-5",
    viz_6: color = "--viz-6",
    text_2xs: length = "--text-2xs",
    text_xs: length = "--text-xs",
    text_sm: length = "--text-sm",
    text_base: length = "--text-base",
    text_md: length = "--text-md",
    text_lg: length = "--text-lg",
    text_xl: length = "--text-xl",
    text_2xl: length = "--text-2xl",
    text_3xl: length = "--text-3xl",
    control_scale: number = "--control-scale",
    control_sm: length = "--control-sm",
    control_md: length = "--control-md",
    control_lg: length = "--control-lg",
    page_scale: number = "--page-scale",
}

/// The sheet's tokens elements reach another way: its font stacks are `fonts.rs`'s.
#[cfg(test)]
const ELSEWHERE: &[&str] = &[
    "--font-brand",
    "--font-sans",
    "--font-mono",
    "--font-synthesis",
    "--chat-font",
    "--code-ligatures",
];

fn corners(radii: &[f32]) -> Corners<Pixels> {
    let radius = |at: usize| px(radii.get(at).or(radii.first()).copied().unwrap_or(0.0));
    Corners {
        top_left: radius(0),
        top_right: radius(1),
        bottom_right: radius(2),
        bottom_left: radius(3),
    }
}

/// `share` of `to` in `from`, their opacity included, as `color-mix(in srgb, …)` mixes them.
pub fn mix(from: Hsla, to: Hsla, share: f32) -> Hsla {
    if from == to || share <= 0.0 {
        return from;
    }
    if share >= 1.0 {
        return to;
    }
    let (from, to) = (Rgba::from(from), Rgba::from(to));
    let a = from.a + (to.a - from.a) * share;
    if a <= 0.0 {
        return Hsla::transparent_black();
    }
    // Colors are mixed by how much of each shows.
    let channel = |from_channel: f32, to_channel: f32| {
        (from_channel * from.a * (1.0 - share) + to_channel * to.a * share) / a
    };
    Rgba {
        r: channel(from.r, to.r),
        g: channel(from.g, to.g),
        b: channel(from.b, to.b),
        a,
    }
    .into()
}

fn mix_shadows(from: &[BoxShadow], to: &[BoxShadow], share: f32) -> Vec<BoxShadow> {
    if from.len() != to.len() {
        return to.to_vec();
    }
    let pairs = from.iter().zip(to);
    pairs
        .map(|(from, to)| BoxShadow {
            color: mix(from.color, to.color, share),
            ..to.clone()
        })
        .collect()
}

impl Tokens {
    /// The look `settings` give a dark or a light window, with its fonts loaded.
    pub fn new(settings: &Appearance, mode: Mode, cx: &App) -> Self {
        let roles = [Role::Interface, Role::Chat, Role::Code];
        let leans = roles.map(|role| !settings.fonts.get(role).is_empty());
        let [interface, chat, code] = roles.map(|role| {
            // Chat text follows the interface's font until it gets its own.
            let kept = match (role, settings.fonts.chat.as_str()) {
                (Role::Chat, "") => &settings.fonts.interface,
                _ => settings.fonts.get(role),
            };
            Face::new(kept, role, settings.ligatures, cx)
        });
        let faces = [interface, chat, code, Face::brand(cx)];
        let look = settings.look(mode);
        let own = Values::new();
        let read = |over: &Values| {
            Self::read(
                Look {
                    mode: look.base,
                    over,
                },
                faces.clone(),
                settings.zoom as f32,
            )
        };
        let look = read(&look.tokens).unwrap_or_else(|error| {
            // A look that says something unreadable is shown as the app's own.
            eprintln!("The look could not be read: {error}");
            read(&own).expect("the sheet's own look is whole")
        });
        Self {
            leans: leans.contains(&true),
            ..look
        }
    }

    /// A scrollbar's part under the pointer, or held, as Chromium makes it from `scrollbar-color`:
    /// its color without what shows through, told apart from it, and from black, by a contrast.
    pub fn scrollbar_held(&self) -> Hsla {
        Rgb::from(self.scrollbar).told_apart(1.8, 3.).into()
    }

    pub fn is_dark(&self) -> bool {
        self.mode == Mode::Dark
    }

    /// How high a line of interface text of `size` is, where nothing says otherwise.
    pub fn line(&self, size: Pixels) -> Pixels {
        self.interface.line(size, self.scale)
    }

    /// How far beneath the top of such a line its letters stand.
    pub fn baseline(&self, size: Pixels) -> Pixels {
        self.interface.baseline(size, self.scale)
    }

    /// How far beneath the top of a `line` its text of `size` begins, as high as its font asks for:
    /// half of what the line has besides goes above it, in whole pixels of the display.
    pub fn half_leading(&self, line: Pixels, size: Pixels) -> Pixels {
        let besides = (line - self.line(size)).as_f32() * self.scale / 2.;
        px((besides + 1. / 128.).floor() / self.scale)
    }

    /// How wide a box is that holds text so wide in one line: layout cuts a width to a 64th of the
    /// display's pixels, in which its last word would have no room.
    pub fn holding(&self, width: Pixels) -> Pixels {
        let sixty_fourths = self.scale * 64.;
        px((width.as_f32() * sixty_fourths - 1. / 64.).ceil() / sixty_fourths)
    }

    /// A length that holds interface text, written in pixels at its usual size.
    pub fn text_px(&self, pixels: f32) -> Pixels {
        px(pixels * self.text_scale)
    }

    /// A control's height, or an icon's size, at the interface text's usual size.
    pub fn control_px(&self, pixels: f32) -> Pixels {
        px(pixels * self.control_scale)
    }

    /// The width of a page or a dialog, which smaller text leaves alone.
    pub fn page_px(&self, pixels: f32) -> Pixels {
        px(pixels * self.page_scale)
    }

    pub fn chat_px(&self, pixels: f32) -> Pixels {
        px(pixels * self.chat_scale)
    }

    pub fn code_px(&self, pixels: f32) -> Pixels {
        px(pixels * self.code_scale)
    }

    pub fn radius_px(&self, pixels: f32) -> Pixels {
        px(pixels * self.radius_scale)
    }

    pub fn font(&self, weight: f32) -> Font {
        self.interface.font(FontWeight(weight))
    }

    /// The color a provider's or model's glyph is drawn in, legible in light looks too.
    pub fn provider_ink(&self, color: Hsla) -> Hsla {
        // The sheet writes the share as a percentage.
        mix(self.text, color, self.provider_ink_mix / 100.0)
    }
}

/// A color a page keeps as text, such as an account's, or the fallback where it is none.
pub fn parsed(text: &str, otherwise: Hsla) -> Hsla {
    color(text).unwrap_or(otherwise)
}

#[cfg(test)]
mod tests {
    use super::{super::sheet::sheet, *};

    #[test]
    fn elements_can_draw_with_every_token_of_the_sheet() {
        for mode in Mode::BOTH {
            for name in sheet(mode).keys() {
                assert!(
                    NAMES.contains(&name.as_str()) || ELSEWHERE.contains(&name.as_str()),
                    "add {name} to the tokens"
                );
            }
        }
        for name in NAMES.iter().chain(ELSEWHERE) {
            assert!(
                sheet(Mode::Dark).contains_key(*name),
                "the sheet lost {name}"
            );
        }
    }

    #[test]
    fn colors_cross_over_by_how_much_of_each_shows() {
        let color = |text| color(text).unwrap();
        let (black, white) = (color("#000000"), color("#ffffff"));
        assert_eq!(mix(black, white, 0.0), black);
        assert_eq!(mix(black, white, 1.0), white);
        let gray = Rgba::from(mix(black, white, 0.5));
        assert!((gray.r - 0.5).abs() < 1e-3 && gray.a == 1.0);
        // A clear color adds none of its own.
        let red = Rgba::from(mix(Hsla::transparent_black(), color("#ff0000"), 0.25));
        assert!((red.r - 1.0).abs() < 1e-3 && (red.a - 0.25).abs() < 1e-3);
    }
}
