//! Device-local rendering state. Studio owns the settings. Primitives read
//! this small immutable snapshot while GPUI builds a view or paints a hover.
//! All windows of a device use one appearance, like GPUI's component theme.
use super::settings::{Role, Settings};
use super::themes::{Look, Mode};
use super::*;
use std::cell::RefCell;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    pub bg: u32,
    pub nav: u32,
    pub sheet: u32,
    pub layer: u32,
    pub fill: u32,
    pub overlay: u32,
    pub sunken: u32,
    pub line: u32,
    pub strong: u32,
    pub txt: u32,
    pub prose: u32,
    pub sub: u32,
    pub muted: u32,
    pub dim: u32,
    pub accent: u32,
    pub accent_text: u32,
    pub accent_strong: u32,
    pub accent_fg: u32,
    pub green: u32,
    pub orange: u32,
    pub blue: u32,
    pub alert: u32,
    pub hover: u32,
    pub active: u32,
}

impl Palette {
    pub(super) fn new(look: &Look) -> Self {
        Self {
            dark: look.base == Mode::Dark,
            bg: look.color("bg"),
            nav: look.color("bg-sidebar"),
            sheet: look.color("surface-1"),
            layer: look.color("surface-2"),
            fill: look.color("surface-3"),
            overlay: look.color("surface-overlay"),
            sunken: look.color("surface-sunken"),
            line: look.over_bg("border"),
            strong: look.over_bg("border-strong"),
            txt: look.color("text"),
            prose: look.color("text-prose"),
            sub: look.color("text-secondary"),
            muted: look.color("text-muted"),
            dim: look.color("text-faint"),
            accent: look.color("accent"),
            accent_text: look.color("accent-text"),
            accent_strong: look.color("accent-strong"),
            accent_fg: look.color("accent-fg"),
            green: look.color("success"),
            orange: look.color("warning"),
            blue: look.color("info"),
            alert: look.color("notification"),
            hover: look.tokens["hover"],
            active: look.tokens["active"],
        }
    }
}

struct Metrics {
    zoom: f32,
    ui: f32,
    control: f32,
    chat: f32,
    leading: f32,
    code: f32,
    width: f32,
    corners: f32,
}

impl Metrics {
    fn new(s: &Settings, desktop: bool) -> Self {
        let zoom = if desktop { s.zoom as f32 } else { 1. };
        let [ui, chat, code] = s.sizes.map(|n| n as f32);
        let ui = ui / 13.;
        Self {
            zoom,
            ui: ui * zoom,
            control: (0.4 + 0.6 * ui) * zoom,
            chat: chat * zoom / 14.,
            code: code * zoom / 12.5,
            leading: s.leading as f32,
            width: s.chat_width as f32 * zoom,
            corners: s.corners as f32 * zoom,
        }
    }
}

struct Sheet {
    transition: Option<ThemeTransition>,
    look: Look,
    palette: Palette,
    touch: bool,
    metrics: Metrics,
    fonts: [SharedString; 3],
    features: FontFeatures,
}

impl Sheet {
    fn new(look: Look, s: &Settings, fonts: [SharedString; 3]) -> Self {
        Self {
            transition: None,
            palette: Palette::new(&look),
            touch: device::touch_controls(),
            look,
            metrics: Metrics::new(s, cfg!(not(target_family = "wasm"))),
            fonts,
            features: if s.ligatures {
                FontFeatures::default()
            } else {
                FontFeatures(std::sync::Arc::new(
                    ["calt", "liga", "clig"]
                        .map(|name| (name.to_owned(), 0))
                        .into(),
                ))
            },
        }
    }
}

thread_local! {
    static DEVICE: RefCell<Sheet> = {
        let s = Settings::default();
        RefCell::new(Sheet::new(Look::new(s.theme(Mode::Dark)), &s, [SANS.into(), SANS.into(), MONO.into()]))
    };
}

// View transitions change only the rendered theme. CSS sent to an isolated
// document, persisted device settings and platform chrome always describe
// the selected theme. Never remeasure text or persist intermediate colors.
struct ThemeTransition {
    from: Look,
    visible: Look,
    palette: Palette,
    start: Option<Instant>,
    progress: f32,
}

impl ThemeTransition {
    fn new(from: Look, to: &Look) -> Self {
        let mut palette = Palette::new(&from);
        palette.dark = to.base == Mode::Dark;
        Self {
            from,
            visible: to.clone(),
            palette,
            start: None,
            progress: 0.,
        }
    }

    fn advance(&mut self, target: &Look, now: Instant) -> bool {
        let t = now
            .duration_since(*self.start.get_or_insert(now))
            .as_secs_f32()
            / 0.26;
        if t >= 1. {
            return false;
        }
        self.progress = css_ease(t);
        // Mutate already allocated color slots. Theme changes do not require
        // a fresh copy of the style sheet or settings on each frame.
        for (name, color) in &mut self.visible.tokens {
            let end = target.tokens[name];
            let start = self.from.tokens.get(name).copied().unwrap_or(end);
            if start != end {
                *color = mix_rgba(start, end, self.progress);
            }
        }
        self.palette = Palette::new(&self.visible);
        true
    }
}

// Interpolate in premultiplied sRGB. A transparent border fades out without
// darkening and a translucent accent keeps the correct hue.
fn mix_rgba(from: u32, to: u32, t: f32) -> u32 {
    let a = (from & 0xff) as f32 * (1. - t);
    let b = (to & 0xff) as f32 * t;
    let total = a + b;
    if total == 0. {
        return 0;
    }
    let channel = |shift: u32| {
        let x = ((from >> shift) & 0xff) as f32;
        let y = ((to >> shift) & 0xff) as f32;
        (((x * a + y * b) / total).round() as u32) << shift
    };
    channel(24) | channel(16) | channel(8) | total.round() as u32
}

impl Sheet {
    fn rendered(&self) -> &Look {
        self.transition.as_ref().map_or(&self.look, |s| &s.visible)
    }
}

pub(super) fn current_theme() -> Look {
    DEVICE.with_borrow(|s| s.rendered().clone())
}

pub(super) fn crossfade(from: Look) {
    DEVICE.with_borrow_mut(|s| {
        if from.tokens != s.look.tokens {
            s.transition = Some(ThemeTransition::new(from, &s.look));
        }
    });
}

pub(super) fn theme_progress() -> f32 {
    DEVICE.with_borrow(|s| s.transition.as_ref().map_or(1., |a| a.progress))
}

pub(crate) fn advance_theme(w: &Window) {
    DEVICE.with_borrow_mut(|s| {
        if let Some(animation) = &mut s.transition {
            if animation.advance(&s.look, Instant::now()) {
                w.request_animation_frame();
            } else {
                s.transition = None;
            }
        }
    });
}

pub(super) fn apply(
    look: Look,
    settings: &Settings,
    fonts: [SharedString; 3],
    motion: bool,
    cx: &mut App,
) {
    use gpui_kit::component::{Theme, ThemeMode};
    DEVICE.with_borrow_mut(|old| *old = Sheet::new(look, settings, fonts));
    let p = palette();
    let mode = if p.dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    if Theme::global(cx).mode != mode {
        Theme::change(mode, None, cx);
    }
    Theme::update(cx, |t| {
        t.font_family = interface_font();
        t.mono_font_family = code_font();
        t.font_size = ui_px(13.);
        t.mono_font_size = code_px(12.5);
        t.radius = radius(6.);
        t.radius_lg = radius(10.);
        let c = &mut t.colors;
        c.background = rgb(p.bg).into();
        c.foreground = rgb(p.txt).into();
        c.caret = rgb(p.accent_strong).into();
        c.selection = rgba(token_rgba("selection")).into();
        c.muted = rgb(p.layer).into();
        c.muted_foreground = rgb(p.muted).into();
        c.border = rgba(token_rgba("border")).into();
        c.input = rgba(token_rgba("border-strong")).into();
        c.ring = rgba(token_rgba("focus-ring")).into();
        c.danger = rgb(token("danger")).into();
        c.link = rgb(p.accent_text).into();
        c.link_hover = rgb(p.accent_strong).into();
        c.link_active = c.link_hover;
        c.primary = rgb(p.accent).into();
        c.primary_hover = rgb(token("accent-hover")).into();
        c.primary_active = c.primary_hover;
        c.primary_foreground = rgb(p.accent_fg).into();
        c.accent = rgba(token_rgba("accent-soft")).into();
        c.accent_foreground = rgb(p.accent_text).into();
        c.popover = rgb(p.overlay).into();
        c.popover_foreground = rgb(p.txt).into();
        c.overlay = rgba(token_rgba("backdrop")).into();
        c.scrollbar_thumb = rgba(token_rgba("scrollbar")).into();
        c.scrollbar_thumb_hover = rgba(token_rgba("scrollbar-hover")).into();
    });
    cx.set_reduce_motion(!motion);
    cx.refresh_windows();
}

/// All opaque fields are RGB. Hover and active are RGBA overlays.
pub fn palette() -> Palette {
    DEVICE.with_borrow(|s| s.transition.as_ref().map_or(s.palette, |t| t.palette))
}
/// A coarse pointer or a small PWA viewport calls for larger hit targets.
pub fn touch_controls() -> bool {
    DEVICE.with_borrow(|s| s.touch)
}
/// Name of a semantic color without its CSS prefix, for opaque text and surfaces.
pub fn token(name: &str) -> u32 {
    DEVICE.with_borrow(|s| s.rendered().color(name))
}
/// Use this on a border or backdrop to preserve its source alpha.
pub fn token_rgba(name: &str) -> u32 {
    DEVICE.with_borrow(|s| s.rendered().tokens[name])
}
/// The two layers of --shadow-xl in theme.css. Use device zoom for geometry
/// and keep the shadow independent of the selected text sizes.
pub fn modal_shadows() -> Vec<BoxShadow> {
    let shadow = |y, blur, opacity| BoxShadow {
        color: rgba(opacity).into(),
        offset: point(px(0.), zoom_px(y)),
        blur_radius: zoom_px(blur),
        spread_radius: px(0.),
        inset: false,
    };
    if palette().dark {
        vec![shadow(28., 90., 0x94), shadow(4., 16., 0x4d)]
    } else {
        vec![shadow(24., 70., 0x2e), shadow(4., 16., 0x14)]
    }
}
/// Color API used by the sandboxed visual and saved screen documents. The
/// original document inside an artifact receives none of the app's CSS.
pub fn frame_colors() -> String {
    DEVICE.with_borrow(|s| {
        let p = s.palette;
        let first = s.look.color("viz-1");
        let foreground = super::colors::Color::from_rgb(first).ink().rgb();
        let scheme = if p.dark { "dark" } else { "light" };
        let mut css = format!("color-scheme:{scheme};--foreground:#{:06x};--heading:#{:06x};--card:#{:06x};--muted-foreground:#{:06x};--border:#{:06x};--primary:#{first:06x};--primary-foreground:#{foreground:06x}",
            p.prose,p.txt,p.layer,p.muted,p.strong);
        for index in 1..=6 {
            let value = s.look.color(&format!("viz-{index}"));
            css.push_str(&format!(";--viz-series-{index}:#{value:06x}"));
        }
        css
    })
}

pub fn zoom() -> f32 {
    DEVICE.with_borrow(|s| s.metrics.zoom)
}
pub fn zoom_px(size: f32) -> Pixels {
    px(size * zoom())
}
pub fn ui_px(size: f32) -> Pixels {
    px(size * DEVICE.with_borrow(|s| s.metrics.ui))
}
pub fn control_px(size: f32) -> Pixels {
    px(size * DEVICE.with_borrow(|s| s.metrics.control))
}
pub fn radius(size: f32) -> Pixels {
    px(size * DEVICE.with_borrow(|s| s.metrics.corners))
}
pub fn chat_px(size: f32) -> Pixels {
    px(size * DEVICE.with_borrow(|s| s.metrics.chat))
}
pub fn code_px(size: f32) -> Pixels {
    px(size * DEVICE.with_borrow(|s| s.metrics.code))
}
pub fn line_spacing() -> f32 {
    DEVICE.with_borrow(|s| s.metrics.leading)
}
pub fn chat_width(available: f32) -> f32 {
    let width = DEVICE.with_borrow(|s| s.metrics.width);
    if width > 0. {
        available.min(width)
    } else {
        available
    }
}
pub fn interface_font() -> SharedString {
    DEVICE.with_borrow(|s| s.fonts[Role::Interface as usize].clone())
}
pub fn chat_font() -> SharedString {
    DEVICE.with_borrow(|s| s.fonts[Role::Chat as usize].clone())
}
pub fn code_font() -> SharedString {
    DEVICE.with_borrow(|s| s.fonts[Role::Code as usize].clone())
}
pub fn code_features() -> FontFeatures {
    DEVICE.with_borrow(|s| s.features.clone())
}

#[cfg(test)]
mod tests {
    use super::{Look, Metrics, Mode, Palette, Settings};

    #[test]
    fn desktop_zoom_applies_to_each_role_once() {
        let s = Settings {
            sizes: [19.5, 21., 12.5],
            zoom: 2.,
            corners: 0.5,
            ..Default::default()
        };
        let desktop = Metrics::new(&s, true);
        let phone = Metrics::new(&s, false);
        assert_eq!(
            [
                desktop.ui,
                desktop.chat,
                desktop.code,
                desktop.corners,
                desktop.width
            ],
            [3., 3., 2., 1., 1640.]
        );
        assert_eq!(
            [phone.ui, phone.chat, phone.code, phone.corners, phone.width],
            [1.5, 1.5, 1., 0.5, 820.]
        );
        assert!((desktop.control - 2.6).abs() < 1e-6);
    }

    #[test]
    fn crossfades_keep_alpha_and_resume_from_the_last_visible_color() {
        use super::{Instant, ThemeTransition, mix_rgba};
        use std::time::Duration;

        assert_eq!(mix_rgba(0x00ff00ff, 0xff000000, 0.5), 0x00ff0080);
        assert_eq!(mix_rgba(0x0000ff00, 0x00000000, 0.5), 0);
        assert_eq!(mix_rgba(0x000000ff, 0xffffffff, 0.5), 0x808080ff);
        let s = Settings::default();
        let light = Look::new(s.theme(Mode::Light));
        let dark = Look::new(s.theme(Mode::Dark));
        let start = Instant::now();
        let mut tween = ThemeTransition::new(dark.clone(), &light);
        assert!(tween.advance(&light, start));
        assert_eq!(tween.palette.bg, dark.color("bg"));
        assert!(!tween.palette.dark);
        assert!(tween.advance(&light, start + Duration::from_millis(130)));
        let mid = tween.palette.bg;
        assert_ne!(mid, dark.color("bg"));
        assert_ne!(mid, light.color("bg"));
        let mut reverse = ThemeTransition::new(tween.visible, &dark);
        assert!(reverse.advance(&dark, start));
        assert_eq!(reverse.palette.bg, mid);
        assert!(!reverse.advance(&dark, start + Duration::from_millis(260)));
    }

    #[test]
    fn all_tokens_exist_in_both_default_modes() {
        let s = Settings::default();
        for mode in [Mode::Dark, Mode::Light] {
            let look = Look::new(s.theme(mode));
            let p = Palette::new(&look);
            assert_eq!(p.dark, mode == Mode::Dark);
            assert_ne!(p.txt, p.bg);
            assert_ne!(p.line, p.bg);
            assert_ne!(p.accent, p.accent_fg);
            assert_ne!(p.active, p.hover);
        }
    }
}
