//! How the window looks and what it does: one arrangement of both (`arranged.rs`), the design's own but
//! for what the reader changed, which they can take back. The stylesheets of the window go by it
//! (`vars.rs`), and so do the tokens of 1.x's stylesheet, which `cx.look()` answers to what draws with
//! those: neither has a color or a size of its own, so all of it follows at once.
pub mod appearance;
pub mod arranged;
pub mod colors;
#[cfg(test)]
mod differential_tests;
pub mod fonts;
pub mod installed;
pub mod sheet;
pub mod themes;
mod tokens;
pub mod vars;

pub use arranged::Arranged;
pub use sheet::Mode;
pub use tokens::{Curve, Tokens, mix};

use appearance::{Appearance, Preference, ZOOM_STEPS};
use gpui_kit::{
    App, AppContext as _, Entity, Global, Window, WindowAppearance,
    base::{ReduceMotionPreference, set_reduce_motion_preference},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    rc::Rc,
    time::{Duration, Instant},
};
use themes::Theme;

/// How this release writes what the device keeps. The first one, 2.0.2's, knew the computer's meters small alone,
/// until the third the side panel had one size, whatever it showed, and until the fourth no tab for memories.
const VERSION: u64 = 4;
/// How long changes made one after another, as a drag makes them, wait to be kept together.
const KEEP_AFTER: Duration = Duration::from_millis(250);

/// A look the reader kept under a name of their own.
#[derive(Clone, Debug, PartialEq)]
pub struct Mine {
    pub id: String,
    pub name: String,
    /// What of it differs from the design's own.
    pub look: Value,
}

/// The look now, and what it follows from.
struct Shown {
    own: Rc<Arranged>,
    /// What shows in its place while the reader looks at the design's own.
    first: Option<Rc<Arranged>>,
    /// The reader's own themes and looks, the newest last.
    themes: Rc<Vec<Theme>>,
    mine: Rc<Vec<Mine>>,
    /// What Undo goes back to, the last one first, and Redo on to.
    past: Vec<Rc<Arranged>>,
    ahead: Vec<Rc<Arranged>>,
    /// What the system is, which System follows.
    system: Mode,
    /// The same as 1.x's settings say it.
    settings: Appearance,
    /// How many of the display's pixels the window shows one of its own in.
    scale: f32,
    /// What elements draw with that go by 1.x's tokens.
    tokens: Rc<Tokens>,
    /// Told what this device keeps of a change (`kept`).
    keep: Option<Keep>,
    /// Changes wait to be kept.
    waits: bool,
}

impl Global for Shown {}

/// Keeps changes to this device's settings, each by its name with its new text or none.
pub type Keep = Rc<dyn Fn(BTreeMap<String, Option<String>>, &mut App)>;

/// The look, from anything that can reach the app.
pub trait HasLook {
    fn look(&self) -> Rc<Tokens>;
    /// How the window is arranged, and what it does.
    fn own(&self) -> Rc<Arranged>;
}

impl HasLook for App {
    fn look(&self) -> Rc<Tokens> {
        self.global::<Shown>().tokens.clone()
    }

    fn own(&self) -> Rc<Arranged> {
        let shown = self.global::<Shown>();
        shown.first.as_ref().unwrap_or(&shown.own).clone()
    }
}

fn mode_of(appearance: WindowAppearance) -> Mode {
    match appearance {
        WindowAppearance::Light | WindowAppearance::VibrantLight => Mode::Light,
        WindowAppearance::Dark | WindowAppearance::VibrantDark => Mode::Dark,
    }
}

/// What the device keeps of the look: the arrangement, the reader's themes and their looks. Where it
/// keeps none yet, what 1.x's settings come to.
fn read(kept: &BTreeMap<String, String>) -> (Arranged, Vec<Theme>, Vec<Mine>) {
    let text = |name: &str| kept.get(name).map(String::as_str);
    let saved = text(arranged::KEPT).and_then(|text| serde_json::from_str::<Value>(text).ok());
    let Some(saved) = saved else {
        let settings = text(appearance::SETTINGS);
        let over = arranged::taken_over(text(appearance::PREFERENCE), settings);
        let themes = Appearance::read(settings).own;
        return (Arranged::of(&over), themes, Vec::new());
    };
    let list = |name: &str| saved[name].as_array().cloned().unwrap_or_default();
    let mut themes: Vec<Theme> = Vec::new();
    for theme in list("themes").iter().filter_map(Theme::read) {
        if themes::preset(&theme.id).is_none() && !themes.iter().any(|own| own.id == theme.id) {
            themes.push(theme);
        }
    }
    let version = saved["version"].as_u64().unwrap_or_default();
    let look_of = |own: &Value| {
        let mut look = own["look"].clone();
        if version < 3 {
            look = arranged::with_made(look);
        }
        if version < 4 {
            look = arranged::with_context(look);
        }
        look
    };
    let mine = list("mine").into_iter().filter_map(|own| {
        Some(Mine {
            id: own["id"].as_str()?.into(),
            name: own["name"].as_str()?.into(),
            look: look_of(&own),
        })
    });
    let look = match version < 2 {
        true => arranged::with_meters(look_of(&saved), text(appearance::SETTINGS)),
        false => look_of(&saved),
    };
    (Arranged::of(&look), themes, mine.collect())
}

/// Shows the look this device keeps in `kept`, its settings by name (the core's
/// `device_settings`). Called once, before a window opens.
pub fn init(kept: &BTreeMap<String, String>, keep: Option<Keep>, cx: &mut App) {
    fonts::load_own(cx);
    let (own, themes, mine) = read(kept);
    let system = mode_of(cx.window_appearance());
    let mode = own.preference().mode(system);
    let settings = own.appearance(&themes);
    let tokens = Rc::new(Tokens::new(&settings, mode, cx));
    frame(own.preference(), tokens.mode, cx);
    moves(&own, cx);
    vars::show(&own, mode, &themes, cx);
    cx.set_global(Shown {
        own: Rc::new(own),
        first: None,
        themes: Rc::new(themes),
        mine: Rc::new(mine),
        past: Vec::new(),
        ahead: Vec::new(),
        scale: tokens.scale,
        system,
        settings,
        tokens,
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

/// What the window does, whatever it looks like: the usual where nothing says otherwise yet.
pub fn acts(cx: &App) -> arranged::Acts {
    let shown = cx.try_global::<Shown>();
    shown.map_or_else(|| Arranged::default().acts, |shown| shown.own.acts.clone())
}

/// The reader's own arrangement, whatever shows in its place for a moment.
pub fn chosen(cx: &App) -> Rc<Arranged> {
    cx.global::<Shown>().own.clone()
}

/// Shows the design's own look for as long as it is `on`. What the window does stays the reader's.
pub fn show_first(on: bool, cx: &mut App) {
    let shown = cx.global_mut::<Shown>();
    if shown.first.is_some() == on {
        return;
    }
    shown.first = on.then(|| {
        Rc::new(Arranged {
            acts: shown.own.acts.clone(),
            keys: shown.own.keys.clone(),
            ..Arranged::default()
        })
    });
    show(cx);
}

/// The look as 1.x's settings say it, for what goes by those.
pub fn settings(cx: &App) -> &Appearance {
    &cx.global::<Shown>().settings
}

/// The appearance that shows, the one chosen or the system's under System. Its theme may be a pale one
/// for Dark, so what it draws with goes by `Tokens::mode` instead.
pub fn mode(cx: &App) -> Mode {
    let shown = cx.global::<Shown>();
    shown.own.preference().mode(shown.system)
}

/// The reader's own themes.
pub fn themes(cx: &App) -> Rc<Vec<Theme>> {
    cx.global::<Shown>().themes.clone()
}

/// The looks the reader kept.
pub fn mine(cx: &App) -> Rc<Vec<Mine>> {
    cx.global::<Shown>().mine.clone()
}

/// Changes the reader's themes, and shows what follows of it.
pub fn change_themes(cx: &mut App, change: impl FnOnce(&mut Vec<Theme>)) {
    change(Rc::make_mut(&mut cx.global_mut::<Shown>().themes));
    show(cx);
    keep_soon(cx);
}

pub fn change_mine(cx: &mut App, change: impl FnOnce(&mut Vec<Mine>)) {
    change(Rc::make_mut(&mut cx.global_mut::<Shown>().mine));
    cx.refresh_windows();
    keep_soon(cx);
}

/// Changes how the window looks or what it does, which Undo takes back.
pub fn change(cx: &mut App, change: impl FnOnce(&mut Arranged)) {
    begin(cx);
    drift(cx, change);
    let shown = cx.global_mut::<Shown>();
    // One that changes nothing is no step to go back.
    if shown.past.last().is_some_and(|before| *before == shown.own) {
        shown.past.pop();
    }
}

/// Puts `to` where `path` names a choice (`chat.width`), which Undo takes back.
pub fn set(path: &str, to: impl Into<Value>, cx: &mut App) {
    let to = to.into();
    change(cx, |own| *own = own.with(path, to));
}

/// Something begins to be dragged: Undo goes back to what is now.
pub fn begin(cx: &mut App) {
    let shown = cx.global_mut::<Shown>();
    shown.past.push(shown.own.clone());
    shown.ahead.clear();
}

/// Nothing came of what began.
pub fn let_go(cx: &mut App) {
    let shown = cx.global_mut::<Shown>();
    if shown.past.last().is_some_and(|before| *before == shown.own) {
        shown.past.pop();
    }
}

/// Changes it while something is dragged, as `begin` said.
pub fn drift(cx: &mut App, change: impl FnOnce(&mut Arranged)) {
    let shown = cx.global_mut::<Shown>();
    let before = shown.own.clone();
    change(Rc::make_mut(&mut shown.own));
    let now = shown.own.clone();
    if before == now {
        return;
    }
    let mut dragged = Arranged::clone(&before);
    dragged.side.width = now.side.width;
    dragged.panel = arranged::Panel {
        open: before.panel.open,
        at: before.panel.at,
        ..now.panel.clone()
    };
    match dragged == *now {
        true => edges(cx).update(cx, |_, cx| cx.notify()),
        false => show(cx),
    }
    keep_soon(cx);
}

/// How wide the sidebar is and how large the side panel, which change with every move of the pointer that
/// drags their edges: nothing else of the look does, and nothing is drawn again but what goes by that.
struct Edges;

struct Dragged(Entity<Edges>);

impl Global for Dragged {}

fn edges(cx: &mut App) -> Entity<Edges> {
    if let Some(Dragged(edges)) = cx.try_global::<Dragged>() {
        return edges.clone();
    }
    let edges = cx.new(|_| Edges);
    cx.set_global(Dragged(edges.clone()));
    edges
}

/// Has the view drawn now drawn again as an edge is dragged: the window, which lays its parts out and gives
/// each its room.
pub fn goes_by_edges(cx: &mut App) {
    let edges = edges(cx);
    let _ = edges.read(cx);
}

/// Has it be as something else keeps it, which is no choice of the reader's to take back.
pub fn learn(cx: &mut App, change: impl Fn(&mut Arranged)) {
    let shown = cx.global_mut::<Shown>();
    for own in shown.past.iter_mut().chain(&mut shown.ahead) {
        change(Rc::make_mut(own));
    }
    drift(cx, change);
}

/// Calls `does` whenever the reader's own arrangement may be another.
pub fn on_change(cx: &mut App, does: impl FnMut(&mut App) + 'static) {
    cx.observe_global::<Shown>(does).detach();
}

/// Whether there is something to take back, and to do again.
pub fn steps(cx: &App) -> (bool, bool) {
    let shown = cx.global::<Shown>();
    (!shown.past.is_empty(), !shown.ahead.is_empty())
}

pub fn undo(cx: &mut App) {
    let shown = cx.global_mut::<Shown>();
    if let Some(before) = shown.past.pop() {
        let now = std::mem::replace(&mut shown.own, before);
        shown.ahead.push(now);
        show(cx);
        keep_soon(cx);
    }
}

pub fn redo(cx: &mut App) {
    let shown = cx.global_mut::<Shown>();
    if let Some(next) = shown.ahead.pop() {
        let now = std::mem::replace(&mut shown.own, next);
        shown.past.push(now);
        show(cx);
        keep_soon(cx);
    }
}

/// Takes on a look by what differs in it from the design's own. What the window does and its keys stay.
pub fn wear(look: &Value, cx: &mut App) {
    change(cx, |own| {
        *own = Arranged {
            acts: own.acts.clone(),
            keys: own.keys.clone(),
            ..Arranged::of(look)
        };
    });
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

/// Nothing moves by itself where the reader has it so, and else as their system has it.
fn moves(own: &Arranged, cx: &mut App) {
    let preference = match own.motion {
        arranged::Motion::Off => ReduceMotionPreference::Reduce,
        arranged::Motion::Calm => ReduceMotionPreference::System,
    };
    set_reduce_motion_preference(preference, cx);
}

/// The system turned dark or light, which System follows.
pub fn system_changed(appearance: WindowAppearance, cx: &mut App) {
    let system = mode_of(appearance);
    let shown = cx.global_mut::<Shown>();
    if shown.system == system {
        return;
    }
    shown.system = system;
    if shown.own.preference() == Preference::System {
        show(cx);
    }
}

/// Shows everything larger or smaller by one step, or at its usual size for none.
pub fn step_zoom(up: Option<bool>, cx: &mut App) {
    let now = cx.own().zoom;
    let next = match up {
        Some(true) => ZOOM_STEPS.into_iter().find(|step| *step > now + 0.001),
        Some(false) => ZOOM_STEPS.into_iter().rfind(|step| *step < now - 0.001),
        None => Some(1.0),
    };
    if let Some(next) = next.filter(|next| *next != now) {
        change(cx, |own| own.zoom = next);
        keep_now(cx);
    }
}

fn show(cx: &mut App) {
    let (own, shown) = (cx.own(), cx.global::<Shown>());
    let (themes, scale) = (shown.themes.clone(), shown.scale);
    if own.preference() == Preference::System {
        // Windows with an appearance of their own hear nothing of the system's.
        cx.set_window_appearance(None);
        let system = mode_of(cx.window_appearance());
        cx.global_mut::<Shown>().system = system;
    }
    let mode = mode(cx);
    let settings = own.appearance(&themes);
    let tokens = Rc::new(Tokens {
        scale,
        ..Tokens::new(&settings, mode, cx)
    });
    frame(own.preference(), tokens.mode, cx);
    moves(&own, cx);
    vars::show(&own, mode, &themes, cx);
    let shown = cx.global_mut::<Shown>();
    shown.settings = settings;
    shown.tokens = tokens;
    cx.refresh_windows();
}

/// What this device keeps of the look.
fn kept(shown: &Shown) -> BTreeMap<String, Option<String>> {
    let look = shown.own.kept();
    let themes: Vec<_> = shown.themes.iter().map(Theme::write).collect();
    let mine: Vec<_> = shown
        .mine
        .iter()
        .map(|own| json!({"id": own.id, "name": own.name, "look": own.look}))
        .collect();
    let all = json!({
        "version": VERSION,
        "look": look.unwrap_or_else(|| json!({})),
        "themes": themes,
        "mine": mine,
    });
    BTreeMap::from([(arranged::KEPT.into(), Some(all.to_string()))])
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

/// Since when another theme takes the old one's place, while it does: it does at once.
pub fn crosses_since(_: &App) -> Option<Instant> {
    None
}

/// Gives the window its zoom, and text its lines at the scale of its display: each window's root calls
/// it as it draws.
pub fn follow(window: &mut Window, cx: &mut App) {
    let scale = window.scale_factor();
    if cx.global::<Shown>().scale != scale {
        // Text lines are as high as the display's pixels let them.
        let shown = cx.global_mut::<Shown>();
        shown.scale = scale;
        shown.tokens = Rc::new(Tokens {
            scale,
            ..(*shown.tokens).clone()
        });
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
        // What 1.x kept is taken over.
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
            assert_eq!(Some(look.bg), sheet::color("#f8f1e3"));
            assert_eq!(look.text_base, gpui_kit::px(15.));
            set("mode", "dark", cx);
            assert_eq!(cx.look().mode, Mode::Dark);
            assert_eq!(Some(cx.look().bg), sheet::color("#111113"));
            step_zoom(Some(true), cx);
            assert_eq!(cx.own().zoom, 1.1);
        });
        let last = told.borrow().last().cloned().unwrap();
        let text = last[arranged::KEPT].clone().unwrap();
        // The next start shows the same, whatever 1.x keeps meanwhile.
        let mut kept = kept.clone();
        kept.insert(arranged::KEPT.into(), text);
        cx.update(|cx| {
            init(&kept, None, cx);
            let own = cx.own();
            assert_eq!((own.text, own.zoom), (15., 1.1));
            assert_eq!(own.light.theme, "sepia");
            assert_eq!(cx.look().mode, Mode::Dark);
        });
    }

    #[gpui_kit::test]
    fn a_look_kept_before_the_meters_could_be_full_has_them_as_1x_did(cx: &mut TestAppContext) {
        let told = Rc::new(std::cell::RefCell::new(Vec::new()));
        let keep: Keep = {
            let told = told.clone();
            Rc::new(move |changes, _: &mut App| told.borrow_mut().push(changes))
        };
        let mut kept = BTreeMap::from([
            (
                appearance::SETTINGS.to_string(),
                r#"{"resourceMeters":"bars"}"#.to_string(),
            ),
            (
                arranged::KEPT.to_string(),
                r#"{"version":1,"look":{"side":{"width":320}}}"#.to_string(),
            ),
        ]);
        cx.update(|cx| {
            init(&kept, Some(keep), cx);
            let own = cx.own();
            assert_eq!((own.meters, own.side.width), (arranged::Meters::Full, 320.));
            set("meters", "compact", cx);
            keep_waiting(cx);
        });
        // What the reader chose since then stays, whatever 1.x's settings still say.
        let last = told.borrow().last().cloned().unwrap();
        kept.insert(arranged::KEPT.into(), last[arranged::KEPT].clone().unwrap());
        cx.update(|cx| {
            init(&kept, None, cx);
            let own = cx.own();
            assert_eq!(
                (own.meters, own.side.width),
                (arranged::Meters::Compact, 320.)
            );
        });
    }

    #[gpui_kit::test]
    fn what_a_reply_made_has_the_size_the_panel_had_until_one_of_them_gets_another(
        cx: &mut TestAppContext,
    ) {
        let start = |text: &str, cx: &mut App| {
            let kept = BTreeMap::from([(arranged::KEPT.to_string(), text.to_string())]);
            init(&kept, None, cx);
        };
        let widths = |cx: &App| [false, true].map(|made| cx.own().panel.size(made).width);
        // As 2.0.2 kept it, and a build before this.
        for version in [1, 2] {
            let before = json!({
                "version": version, "look": {"panel": {"width": 675}},
                "mine": [{"id": "low", "name": "Low", "look": {"panel": {"high": 500}}}],
            });
            let before = before.to_string();
            cx.update(|cx| {
                start(&before, cx);
                assert_eq!(widths(cx), [675., 675.]);
                // The design's own width is not written down, whichever of them has it.
                for (made, own) in [(false, [400., 675.]), (true, [675., 400.])] {
                    start(&before, cx);
                    drift(cx, |own| match made {
                        true => own.panel.made.width = 400.,
                        false => own.panel.width = 400.,
                    });
                    let text = kept(cx.global::<Shown>())[arranged::KEPT].clone();
                    start(&text.unwrap(), cx);
                    assert_eq!(widths(cx), own);
                }
                // So have the looks one kept.
                wear(&mine(cx)[0].look.clone(), cx);
                let panel = &cx.own().panel;
                assert_eq!(panel.size(true), panel.size(false));
                assert_eq!(panel.made.high, 500.);
            });
        }
    }

    #[gpui_kit::test]
    fn a_look_whose_tabs_were_put_in_order_gets_the_one_for_the_context_once(
        cx: &mut TestAppContext,
    ) {
        let start = |text: &str, cx: &mut App| {
            let kept = BTreeMap::from([(arranged::KEPT.to_string(), text.to_string())]);
            init(&kept, None, cx);
        };
        let tabs = |cx: &App| -> Vec<&str> {
            let own = cx.own();
            own.tabs.iter().map(|tab| tab.word()).collect()
        };
        let before = |version: u64, tabs: Value| {
            let look = json!({"tabs": tabs, "corners": "soft"});
            let mine = json!([{"id": "own", "name": "Own", "look": look}]);
            json!({"version": version, "look": look, "mine": mine}).to_string()
        };
        cx.update(|cx| {
            start(&before(3, json!(["results", "changes", "work"])), cx);
            assert_eq!(tabs(cx), ["results", "changes", "context", "work"]);
            wear(&mine(cx)[0].look.clone(), cx);
            assert_eq!(tabs(cx), ["results", "changes", "context", "work"]);
            start(&before(3, json!(["work", "details"])), cx);
            assert_eq!(tabs(cx), ["work", "details", "context"]);
            // It was the one for memories before, and stands where that did.
            start(&before(4, json!(["memory", "work"])), cx);
            assert_eq!(tabs(cx), ["context", "work"]);
            // Who takes it away from now on has it gone for good.
            set("tabs", json!(["work", "changes"]), cx);
            let text = kept(cx.global::<Shown>())[arranged::KEPT].clone().unwrap();
            start(&text, cx);
            assert_eq!(tabs(cx), ["work", "changes"]);
            // A look that never touched them has the design's own.
            start(r#"{"version":3,"look":{"corners":"soft"}}"#, cx);
            assert_eq!(
                tabs(cx),
                Arranged::default()
                    .tabs
                    .iter()
                    .map(|tab| tab.word())
                    .collect::<Vec<_>>()
            );
        });
    }

    #[gpui_kit::test]
    fn undo_takes_a_change_back_and_a_whole_drag_at_once(cx: &mut TestAppContext) {
        cx.update(|cx| {
            init(&BTreeMap::new(), None, cx);
            let width = |cx: &App| cx.own().panel.width;
            begin(cx);
            for to in [410., 420., 430.] {
                drift(cx, |own| own.panel.width = to);
            }
            set("corners", "soft", cx);
            // One that changes nothing is no step.
            set("corners", "soft", cx);
            undo(cx);
            assert_eq!(cx.own().corners, arranged::Corners::Round);
            assert_eq!(width(cx), 430.);
            undo(cx);
            assert_eq!(width(cx), 400.);
            assert_eq!(steps(cx), (false, true));
            redo(cx);
            assert_eq!(width(cx), 430.);
            // The design's own shows for a moment, and nothing of the reader's is lost.
            show_first(true, cx);
            assert_eq!((width(cx), chosen(cx).panel.width), (400., 430.));
            show_first(false, cx);
            assert_eq!(width(cx), 430.);
            // A look is taken on whole, and what the window does stays.
            set("do.enter", "line", cx);
            wear(&(arranged::LOOKS[4].own)(), cx);
            assert!(cx.own().is_pixels());
            assert_eq!(width(cx), 400.);
            assert_eq!(cx.own().acts.enter, arranged::Enter::Line);
        });
    }
}
