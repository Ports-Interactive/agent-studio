//! How the window looks (docs/DESIGN-SYSTEM.md): the design tokens of 1.x's stylesheet, the themes
//! and the choices of Settings → Appearance written over them, and the fonts. Every element draws
//! with the tokens `cx.look()` answers, never with a color or a size of its own, so all of them
//! follow another theme at once.
pub mod appearance;
pub mod colors;
#[cfg(test)]
mod differential_tests;
pub mod fonts;
pub mod sheet;
pub mod themes;
mod tokens;

pub use sheet::Mode;
pub use tokens::{Curve, Tokens, mix, parsed};

use crate::motion::{EASE, eased};
use appearance::{Appearance, Preference};
use gpui_kit::{App, Global, Window, WindowAppearance};
use std::{
    collections::BTreeMap,
    rc::Rc,
    time::{Duration, Instant},
};

/// How long changes made one after another, as a drag makes them, wait to be kept together.
const KEEP_AFTER: Duration = Duration::from_millis(250);

/// The look now, and what it follows from.
struct Shown {
    preference: Preference,
    /// What the system is, which System follows.
    system: Mode,
    settings: Appearance,
    /// How many of the display's pixels the window shows one of its own in.
    scale: f32,
    /// What elements draw with: the look chosen, or a frame of the way to it.
    tokens: Rc<Tokens>,
    crossing: Option<Crossing>,
    /// Told what this device keeps of a change (`kept`).
    keep: Option<Keep>,
    /// Changes wait to be kept.
    waits: bool,
}

impl Global for Shown {}

/// Another theme takes the old one's place over a moment, instead of flashing.
struct Crossing {
    from: Rc<Tokens>,
    to: Rc<Tokens>,
    started: Instant,
    /// The time it was taken to last: it goes no further until time does.
    at: Option<Instant>,
}

/// Keeps changes to this device's settings, each by its name with its new text or none.
pub type Keep = Rc<dyn Fn(BTreeMap<String, Option<String>>, &mut App)>;

/// The look, from anything that can reach the app.
pub trait HasLook {
    fn look(&self) -> Rc<Tokens>;
}

impl HasLook for App {
    fn look(&self) -> Rc<Tokens> {
        self.global::<Shown>().tokens.clone()
    }
}

fn mode_of(appearance: WindowAppearance) -> Mode {
    match appearance {
        WindowAppearance::Light | WindowAppearance::VibrantLight => Mode::Light,
        WindowAppearance::Dark | WindowAppearance::VibrantDark => Mode::Dark,
    }
}

/// Shows the look this device keeps in `kept`, its settings by name (the core's
/// `device_settings`). Called once, before a window opens.
pub fn init(kept: &BTreeMap<String, String>, keep: Option<Keep>, cx: &mut App) {
    fonts::load_own(cx);
    let text = |name: &str| kept.get(name).map(String::as_str);
    let preference = Preference::read(text(appearance::PREFERENCE));
    let settings = Appearance::read(text(appearance::SETTINGS));
    let system = mode_of(cx.window_appearance());
    let tokens = Rc::new(Tokens::new(&settings, preference.mode(system), cx));
    frame(preference, tokens.mode, cx);
    cx.set_global(Shown {
        scale: tokens.scale,
        preference,
        system,
        settings,
        tokens,
        crossing: None,
        keep,
        waits: false,
    });
    cx.on_app_quit(|cx| {
        keep_waiting(cx);
        async {}
    })
    .detach();
}

/// Keeps at once what waits for more to change, as the app ends.
pub fn keep_waiting(cx: &mut App) {
    if cx.try_global::<Shown>().is_some_and(|shown| shown.waits) {
        keep_now(cx);
    }
}

/// What Settings → Appearance holds now.
pub fn settings(cx: &App) -> &Appearance {
    &cx.global::<Shown>().settings
}

pub fn preference(cx: &App) -> Preference {
    cx.global::<Shown>().preference
}

/// The appearance that shows, the one chosen or the system's under System. Its theme may be a pale one
/// for Dark, so what it draws with goes by `Tokens::mode` instead.
pub fn mode(cx: &App) -> Mode {
    let shown = cx.global::<Shown>();
    shown.preference.mode(shown.system)
}

/// Changes what Settings → Appearance holds, and keeps it; `fade` crosses over to other colors.
pub fn change(cx: &mut App, fade: bool, change: impl FnOnce(&mut Appearance)) {
    change(&mut cx.global_mut::<Shown>().settings);
    show(fade, cx);
    keep_soon(cx);
}

/// Has the system draw its own part of the windows, the frame around them, dark or light as the
/// look is. Under System both follow it.
fn frame(preference: Preference, mode: Mode, cx: &App) {
    cx.set_window_appearance(match (preference, mode) {
        (Preference::System, _) => None,
        (_, Mode::Dark) => Some(WindowAppearance::Dark),
        (_, Mode::Light) => Some(WindowAppearance::Light),
    });
}

/// Chooses Dark, Light or System, and keeps it.
pub fn prefer(preference: Preference, cx: &mut App) {
    if preference == Preference::System {
        // Windows with an appearance of their own hear nothing of the system's.
        cx.set_window_appearance(None);
        let system = mode_of(cx.window_appearance());
        cx.global_mut::<Shown>().system = system;
    }
    cx.global_mut::<Shown>().preference = preference;
    show(true, cx);
    keep_now(cx);
}

/// The system turned dark or light, which System follows.
pub fn system_changed(appearance: WindowAppearance, cx: &mut App) {
    let system = mode_of(appearance);
    let shown = cx.global_mut::<Shown>();
    if shown.system == system {
        return;
    }
    shown.system = system;
    if shown.preference == Preference::System {
        show(true, cx);
    }
}

/// Shows everything larger or smaller by one step, or at its usual size for none.
pub fn step_zoom(up: Option<bool>, cx: &mut App) {
    let next = match up {
        Some(up) => settings(cx).zoom_step(up),
        None => Some(1.0),
    };
    if let Some(next) = next
        && next != settings(cx).zoom
    {
        change(cx, false, |settings| settings.zoom = next);
        keep_now(cx);
    }
}

fn show(fade: bool, cx: &mut App) {
    let shown = cx.global::<Shown>();
    let mode = shown.preference.mode(shown.system);
    let tokens = Rc::new(Tokens {
        scale: shown.scale,
        ..Tokens::new(&shown.settings, mode, cx)
    });
    frame(shown.preference, tokens.mode, cx);
    let fade = fade && !cx.reduce_motion() && !cx.windows().is_empty();
    let started = cx.background_executor().now();
    let shown = cx.global_mut::<Shown>();
    shown.crossing = fade.then(|| Crossing {
        // From what shows now, which may be on its way itself.
        from: shown.tokens.clone(),
        to: tokens.clone(),
        started,
        at: None,
    });
    if !fade {
        shown.tokens = tokens;
    }
    cx.refresh_windows();
}

/// What this device keeps of the look, as 1.x keeps it.
fn kept(shown: &Shown) -> BTreeMap<String, Option<String>> {
    BTreeMap::from([
        (
            appearance::PREFERENCE.into(),
            Some(shown.preference.text().into()),
        ),
        (appearance::SETTINGS.into(), shown.settings.text()),
    ])
}

/// Keeps the look a moment later, with what else changes meanwhile.
fn keep_soon(cx: &mut App) {
    if std::mem::replace(&mut cx.global_mut::<Shown>().waits, true) {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(KEEP_AFTER).await;
        cx.update(keep_waiting);
    })
    .detach();
}

fn keep_now(cx: &mut App) {
    let shown = cx.global_mut::<Shown>();
    shown.waits = false;
    if let Some(keep) = shown.keep.clone() {
        let changes = kept(shown);
        keep(changes, cx);
    }
}

/// Since when another theme takes the old one's place, while it does.
pub fn crosses_since(cx: &App) -> Option<Instant> {
    let shown = cx.try_global::<Shown>()?;
    shown.crossing.as_ref().map(|crossing| crossing.started)
}

/// Takes the look a frame further while it crosses over, and gives the window its zoom: each
/// window's root calls it as it draws.
pub fn follow(window: &mut Window, cx: &mut App) {
    let scale = window.scale_factor();
    if cx.global::<Shown>().scale != scale {
        // Text lines are as high as the display's pixels let them.
        let at_scale = |tokens: &Tokens| {
            Rc::new(Tokens {
                scale,
                ..tokens.clone()
            })
        };
        let shown = cx.global_mut::<Shown>();
        shown.scale = scale;
        shown.tokens = at_scale(&shown.tokens);
        if let Some(crossing) = &mut shown.crossing {
            crossing.to = at_scale(&crossing.to);
        }
    }
    let now = cx.background_executor().now();
    let crossing = cx.global::<Shown>().crossing.as_ref();
    if let Some(crossing) = crossing.filter(|crossing| crossing.at != Some(now)) {
        let took = now.saturating_duration_since(crossing.started);
        let share = took.as_secs_f32() / crossing.to.duration_slow.as_secs_f32();
        let arrived = share >= 1.0;
        let tokens = if arrived {
            crossing.to.clone()
        } else {
            Rc::new(crossing.to.crossing(&crossing.from, eased(EASE, share)))
        };
        let shown = cx.global_mut::<Shown>();
        shown.tokens = tokens;
        if arrived {
            shown.crossing = None;
        } else {
            shown.crossing = shown.crossing.take().map(|crossing| Crossing {
                at: Some(now),
                ..crossing
            });
            window.request_animation_frame();
        }
        // Views that did not change draw with the look too.
        cx.refresh_windows();
    }
    let zoom = cx.look().zoom;
    if window.content_zoom() != zoom {
        window.defer(cx, move |window, cx| window.set_content_zoom(zoom, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn the_look_a_device_kept_shows_from_the_start_and_changes_are_kept(cx: &mut TestAppContext) {
        let told = Rc::new(std::cell::RefCell::new(Vec::new()));
        let keep: Keep = {
            let told = told.clone();
            Rc::new(move |changes, _: &mut App| told.borrow_mut().push(changes))
        };
        let kept = BTreeMap::from([
            (appearance::PREFERENCE.to_string(), "light".to_string()),
            (
                appearance::SETTINGS.to_string(),
                r#"{"themes":{"light":"sepia"},"sizes":{"interface":15}}"#.to_string(),
            ),
        ]);
        cx.update(|cx| {
            init(&kept, Some(keep), cx);
            let look = cx.look();
            assert_eq!(look.mode, Mode::Light);
            assert_eq!(look.bg, parsed("#f8f1e3", look.text));
            assert_eq!(look.text_base, gpui_kit::px(15.));
            // Text the sheet writes in pixels grows with it, and controls at three fifths of that.
            assert!((look.control_md.as_f32() - 32.0 * (0.4 + 0.6 * 15.0 / 13.0)).abs() < 1e-3);
            prefer(Preference::Dark, cx);
            assert_eq!(cx.look().mode, Mode::Dark);
            assert_eq!(cx.look().bg, parsed("#111113", look.text));
            step_zoom(Some(true), cx);
            assert_eq!(settings(cx).zoom, 1.1);
        });
        let told = told.borrow();
        assert_eq!(told[0][appearance::PREFERENCE].as_deref(), Some("dark"));
        let last = told[1][appearance::SETTINGS].clone().unwrap();
        assert!(
            last.contains("\"zoom\":1.1") && last.contains("sepia"),
            "{last}"
        );
    }
}
