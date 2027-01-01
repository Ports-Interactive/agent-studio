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
mod inks;
pub mod installed;
pub mod sheet;
pub mod themes;
mod tokens;
pub mod vars;
pub mod ways;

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

/// A part of the window as its reader made it, kept under a name of their own.
#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    /// The part, as Customize calls it.
    pub part: String,
    pub id: String,
    pub name: String,
    /// What of the part differs from the design's own.
    pub set: Value,
}

/// All its reader made of it, which is what a step of Undo goes back to.
#[derive(Clone, PartialEq)]
struct Made {
    own: Rc<Arranged>,
    /// Their own themes, looks and templates, the newest last. Each step has all of the last two, so they share those that
    /// stay as they were.
    themes: Rc<Vec<Theme>>,
    mine: Rc<Vec<Rc<Mine>>>,
    templates: Rc<Vec<Rc<Template>>>,
}

/// A change that can be taken back or done again, by its number: what there was on its other side.
struct Step {
    number: u64,
    made: Made,
}

/// The look now, and what it follows from.
struct Shown {
    now: Made,
    /// How often the themes were changed.
    themes_at: u64,
    /// The changes Undo takes back and those Redo does again, the next one last, and the number of the newest.
    past: Vec<Step>,
    ahead: Vec<Step>,
    newest: u64,
    /// Something is dragged, whose step is the last of those past, and what Redo had as that began, until it comes to
    /// something.
    held: bool,
    aside: Vec<Step>,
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
        self.global::<Shown>().now.own.clone()
    }
}

fn mode_as(appearance: WindowAppearance) -> Mode {
    match appearance {
        WindowAppearance::Light | WindowAppearance::VibrantLight => Mode::Light,
        WindowAppearance::Dark | WindowAppearance::VibrantDark => Mode::Dark,
    }
}

/// What the device keeps of the look. Where it keeps none yet, what 1.x's settings come to.
fn read(kept: &BTreeMap<String, String>) -> Made {
    let text = |name: &str| kept.get(name).map(String::as_str);
    let saved = text(arranged::KEPT).and_then(|text| serde_json::from_str::<Value>(text).ok());
    let Some(saved) = saved else {
        let settings = text(appearance::SETTINGS);
        let over = arranged::taken_over(text(appearance::PREFERENCE), settings);
        let themes = Appearance::read(settings).own;
        return Made {
            own: Rc::new(Arranged::of(&over)),
            themes: Rc::new(themes),
            mine: Rc::default(),
            templates: Rc::default(),
        };
    };
    let beside = text(arranged::BESIDE).and_then(|text| serde_json::from_str::<Value>(text).ok());
    let beside = beside.unwrap_or_default();
    let newer = text(arranged::NEWER).and_then(|text| serde_json::from_str::<Value>(text).ok());
    let newer = newer.unwrap_or_default();
    let list = |name: &str| saved[name].as_array().cloned().unwrap_or_default();
    let mut themes: Vec<Theme> = Vec::new();
    let own = list("themes");
    let own = own
        .iter()
        .map(|own| arranged::theme_with_newer(own, &newer));
    for theme in own.filter_map(|own| Theme::read(&own)) {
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
        arranged::with_ways(look)
    };
    let mine = list("mine").into_iter().filter_map(|own| {
        Some(Rc::new(Mine {
            id: own["id"].as_str()?.into(),
            name: own["name"].as_str()?.into(),
            look: look_of(&own),
        }))
    });
    let look = match version < 2 {
        true => arranged::with_meters(look_of(&saved), text(appearance::SETTINGS)),
        false => look_of(&saved),
    };
    let look = arranged::with_way(look, &beside["way"]);
    let look = arranged::with_newer(look, &newer);
    let templates = beside["templates"].as_array().cloned().unwrap_or_default();
    let templates = templates.into_iter().filter_map(|own| {
        Some(Rc::new(Template {
            part: own["part"].as_str()?.into(),
            id: own["id"].as_str()?.into(),
            name: own["name"].as_str()?.into(),
            set: own["set"].clone(),
        }))
    });
    Made {
        own: Rc::new(Arranged::of(&look)),
        themes: Rc::new(themes),
        mine: Rc::new(mine.collect()),
        templates: Rc::new(templates.collect()),
    }
}

/// Shows the look this device keeps in `kept`, its settings by name (the core's
/// `device_settings`). Called once, before a window opens.
pub fn init(kept: &BTreeMap<String, String>, keep: Option<Keep>, cx: &mut App) {
    fonts::load_own(cx);
    let now = read(kept);
    let own = now.own.clone();
    let system = mode_as(cx.window_appearance());
    let mode = own.preference().mode(system);
    let settings = own.appearance(&now.themes);
    let tokens = Rc::new(Tokens::new(&settings, mode, cx));
    frame(own.preference(), tokens.mode, cx);
    moves(&own, cx);
    vars::show(&own, mode, &now.themes, cx);
    cx.set_global(Shown {
        now,
        themes_at: 0,
        past: Vec::new(),
        ahead: Vec::new(),
        newest: 0,
        held: false,
        aside: Vec::new(),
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
    shown.map_or_else(
        || Arranged::default().acts,
        |shown| shown.now.own.acts.clone(),
    )
}

/// The reader's own arrangement.
pub fn chosen(cx: &App) -> Rc<Arranged> {
    cx.global::<Shown>().now.own.clone()
}

/// The look as 1.x's settings say it, for what goes by those.
pub fn settings(cx: &App) -> &Appearance {
    &cx.global::<Shown>().settings
}

/// The appearance that shows, the one chosen or the system's under System. Its theme may be a pale one
/// for Dark, so what it draws with goes by `Tokens::mode` instead.
pub fn mode(cx: &App) -> Mode {
    let shown = cx.global::<Shown>();
    shown.now.own.preference().mode(shown.system)
}

/// The one `own` would show with.
pub fn mode_of(own: &Arranged, cx: &App) -> Mode {
    own.preference().mode(cx.global::<Shown>().system)
}

/// The reader's own themes.
pub fn themes(cx: &App) -> Rc<Vec<Theme>> {
    cx.global::<Shown>().now.themes.clone()
}

/// The looks the reader kept.
pub fn mine(cx: &App) -> Rc<Vec<Rc<Mine>>> {
    cx.global::<Shown>().now.mine.clone()
}

/// Changes the reader's themes, which Undo takes back, and shows what follows of it.
pub fn change_themes(cx: &mut App, change: impl FnOnce(&mut Vec<Theme>)) {
    changes(cx, |now| change(Rc::make_mut(&mut now.themes)));
}

/// A number for the reader's own themes as they are now, for what is worked out of them.
pub fn themes_at(cx: &App) -> u64 {
    cx.global::<Shown>().themes_at
}

/// The templates of parts the reader kept.
pub fn templates(cx: &App) -> Rc<Vec<Rc<Template>>> {
    cx.global::<Shown>().now.templates.clone()
}

pub fn change_templates(cx: &mut App, change: impl FnOnce(&mut Vec<Rc<Template>>)) {
    changes(cx, |now| change(Rc::make_mut(&mut now.templates)));
}

pub fn change_mine(cx: &mut App, change: impl FnOnce(&mut Vec<Rc<Mine>>)) {
    changes(cx, |now| change(Rc::make_mut(&mut now.mine)));
}

/// Changes what the reader made of their own, which Undo takes back.
fn changes(cx: &mut App, change: impl FnOnce(&mut Made)) {
    begin(cx);
    let shown = cx.global_mut::<Shown>();
    let before = shown.now.clone();
    change(&mut shown.now);
    if shown.now != before {
        shown.ahead.clear();
        came_from(before, cx);
    }
    let_go(cx);
}

/// Something else is made of it than `before`: what goes by that shows it, and it is kept.
fn came_from(before: Made, cx: &mut App) {
    let shown = cx.global_mut::<Shown>();
    let themes = !Rc::ptr_eq(&before.themes, &shown.now.themes);
    shown.themes_at += u64::from(themes);
    match themes || !Rc::ptr_eq(&before.own, &shown.now.own) {
        true => show(cx),
        false => cx.refresh_windows(),
    }
    keep_soon(cx);
}

/// Changes how the window looks or what it does, which Undo takes back.
pub fn change(cx: &mut App, change: impl FnOnce(&mut Arranged)) {
    begin(cx);
    drift(cx, change);
    let_go(cx);
}

/// All that `does` changes is one step to take back.
pub fn change_as_one(cx: &mut App, does: impl FnOnce(&mut App)) {
    let shown = cx.global::<Shown>();
    let (steps, before) = (shown.past.len(), shown.now.clone());
    does(cx);
    let shown = cx.global_mut::<Shown>();
    shown.past.truncate(steps);
    if shown.now != before {
        let number = shown.newest;
        shown.past.push(Step {
            number,
            made: before,
        });
    }
}

/// A way back from the last change, for a line that tells of it and offers that alone.
pub struct WayBack {
    number: Option<u64>,
    back: Box<dyn Fn(&mut App)>,
}

/// The one from the change that was the last to be made. `back` undoes that one alone where others came after it.
pub fn way_back(back: impl Fn(&mut App) + 'static, cx: &App) -> WayBack {
    let last = cx.global::<Shown>().past.last();
    WayBack {
        number: last.map(|step| step.number),
        back: Box::new(back),
    }
}

impl WayBack {
    /// Whether it leads anywhere still: what was taken back already is not to be told of either.
    pub fn is_there(&self, cx: &App) -> bool {
        let mut past = cx.global::<Shown>().past.iter();
        past.any(|step| Some(step.number) == self.number)
    }

    pub fn take(&self, cx: &mut App) {
        let last = cx.global::<Shown>().past.last();
        match last.is_some_and(|step| Some(step.number) == self.number) {
            true => undo(cx),
            false if self.is_there(cx) => (self.back)(cx),
            false => {}
        }
    }
}

/// Puts `to` where `path` names a choice (`chat.width`), which Undo takes back.
pub fn set(path: &str, to: impl Into<Value>, cx: &mut App) {
    let to = to.into();
    change(cx, |own| *own = own.with(path, to));
}

/// Something begins to be dragged: Undo goes back to what is now.
pub fn begin(cx: &mut App) {
    let_go(cx);
    let shown = cx.global_mut::<Shown>();
    shown.held = true;
    shown.newest += 1;
    shown.past.push(Step {
        number: shown.newest,
        made: shown.now.clone(),
    });
}

/// It is let go of. Where nothing came of it that is no step to go back, and what was taken back before can still be done
/// again.
pub fn let_go(cx: &mut App) {
    let shown = cx.global_mut::<Shown>();
    if !std::mem::take(&mut shown.held) {
        return;
    }
    let aside = std::mem::take(&mut shown.aside);
    if shown.past.last().is_some_and(|step| step.made == shown.now) {
        shown.past.pop();
        if shown.ahead.is_empty() {
            shown.ahead = aside;
        }
    }
}

/// Changes it while something is dragged, as `begin` said. Where that step was taken back meanwhile, or another change
/// came after it, what is dragged further is a step of its own.
pub fn drift(cx: &mut App, change: impl FnOnce(&mut Arranged)) {
    if !cx.global::<Shown>().held {
        begin(cx);
    }
    if put(cx, change) {
        let shown = cx.global_mut::<Shown>();
        if !shown.ahead.is_empty() {
            shown.aside = std::mem::take(&mut shown.ahead);
        }
    }
}

/// Has the window look or do as `change` says, and answers whether that is another way than before.
fn put(cx: &mut App, change: impl FnOnce(&mut Arranged)) -> bool {
    let shown = cx.global_mut::<Shown>();
    let before = shown.now.own.clone();
    change(Rc::make_mut(&mut shown.now.own));
    let now = shown.now.own.clone();
    if before == now {
        return false;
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
    true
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
    let (past, ahead) = (shown.past.iter_mut(), shown.ahead.iter_mut());
    for step in past.chain(ahead).chain(&mut shown.aside) {
        change(Rc::make_mut(&mut step.made.own));
    }
    put(cx, change);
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

/// Takes the last step back. What is dragged then is let go of as it stands, and its step is the one that goes.
pub fn undo(cx: &mut App) {
    let_go(cx);
    let shown = cx.global_mut::<Shown>();
    if let Some(step) = shown.past.pop() {
        let before = std::mem::replace(&mut shown.now, step.made);
        shown.ahead.push(Step {
            number: step.number,
            made: before.clone(),
        });
        came_from(before, cx);
    }
}

pub fn redo(cx: &mut App) {
    let_go(cx);
    let shown = cx.global_mut::<Shown>();
    if let Some(step) = shown.ahead.pop() {
        let before = std::mem::replace(&mut shown.now, step.made);
        shown.past.push(Step {
            number: step.number,
            made: before.clone(),
        });
        came_from(before, cx);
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
    let system = mode_as(appearance);
    let shown = cx.global_mut::<Shown>();
    if shown.system == system {
        return;
    }
    shown.system = system;
    if shown.now.own.preference() == Preference::System {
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
    let (themes, scale) = (shown.now.themes.clone(), shown.scale);
    if own.preference() == Preference::System {
        // Windows with an appearance of their own hear nothing of the system's.
        cx.set_window_appearance(None);
        let system = mode_as(cx.window_appearance());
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
    let now = &shown.now;
    let look = now.own.kept().unwrap_or_else(|| json!({}));
    let themes: Vec<_> = now.themes.iter().map(Theme::write).collect();
    let mine: Vec<_> = now
        .mine
        .iter()
        .map(|own| json!({"id": own.id, "name": own.name, "look": own.look}))
        .collect();
    let templates: Vec<_> = now
        .templates
        .iter()
        .map(|own| json!({"part": own.part, "id": own.id, "name": own.name, "set": own.set}))
        .collect();
    let beside = json!({ "way": arranged::at(&look, "row.way"), "templates": templates });
    let newer = arranged::newer(&look, &themes);
    let all = json!({
        "version": VERSION,
        "look": look,
        "themes": themes,
        "mine": mine,
    });
    BTreeMap::from([
        (arranged::KEPT.into(), Some(all.to_string())),
        (arranged::BESIDE.into(), Some(beside.to_string())),
        (arranged::NEWER.into(), newer.map(|own| own.to_string())),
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

    /// A release before 2.0.5 writes the look without what it does not know: that is kept beside, and is there again.
    #[gpui_kit::test]
    fn an_earlier_release_loses_nothing_of_the_rows_and_the_templates(cx: &mut TestAppContext) {
        let start = |texts: &BTreeMap<String, Option<String>>, cx: &mut App| {
            let texts = texts.iter();
            let texts = texts.filter_map(|(name, text)| Some((name.clone(), text.clone()?)));
            init(&texts.collect(), None, cx);
        };
        // What such a one makes of it, with another change of its own.
        let written_by_another = |texts: &mut BTreeMap<String, Option<String>>, row: Value| {
            let text = texts[arranged::KEPT].clone().unwrap();
            let mut own: Value = serde_json::from_str(&text).unwrap();
            own.as_object_mut().unwrap().remove("templates");
            own["look"] = json!({"corners": "soft"});
            if !row.is_null() {
                own["look"]["row"] = row;
            }
            texts.insert(arranged::KEPT.into(), Some(own.to_string()));
        };
        cx.update(|cx| {
            init(&BTreeMap::new(), None, cx);
            set("row.way.mark", json!(["edge"]), cx);
            let own = Rc::new(Template {
                part: "row".into(),
                id: "own".into(),
                name: "Mine".into(),
                set: json!({"row": {"way": {"mark": ["edge"]}}}),
            });
            change_templates(cx, |all| all.push(own.clone()));
            let mut texts = kept(cx.global::<Shown>());
            start(&texts, cx);
            assert_eq!(cx.own().row.way.mark, [ways::Mark::Edge]);
            written_by_another(&mut texts, Value::Null);
            start(&texts, cx);
            assert_eq!(cx.own().corners, arranged::Corners::Soft);
            assert_eq!(cx.own().row.way.mark, [ways::Mark::Edge]);
            assert_eq!(*templates(cx), [own]);
            // What was chosen of the rows there is the last word on them.
            written_by_another(&mut texts, json!({"lit": false}));
            start(&texts, cx);
            assert!(cx.own().row.way.mark.is_empty());
            // Rows that are as at first again are so at the next start too.
            set("row.way", json!(ways::Way::first()), cx);
            start(&kept(cx.global::<Shown>()), cx);
            assert_eq!(cx.own().row.way, ways::Way::first());
        });
    }

    /// Releases before 2.0.6 begin with Graphite and Paper, so they say nothing of those as they keep a look, which here
    /// would be Leaf. Whoever chose one of them keeps it, and whoever chose another there, or one of them, has that.
    #[gpui_kit::test]
    fn an_earlier_release_leaves_whoever_chose_its_first_themes_with_them(cx: &mut TestAppContext) {
        let start = |texts: &BTreeMap<String, Option<String>>, cx: &mut App| {
            let texts = texts.iter();
            let texts = texts.filter_map(|(name, text)| Some((name.clone(), text.clone()?)));
            init(&texts.collect(), None, cx);
            let own = cx.own();
            (own.dark.theme.clone(), own.light.theme.clone())
        };
        let written_by_another = |texts: &BTreeMap<String, Option<String>>, look: Value| {
            let mut texts = texts.clone();
            let mut own: Value =
                serde_json::from_str(texts[arranged::KEPT].as_deref().unwrap()).unwrap();
            own["look"] = look;
            texts.insert(arranged::KEPT.into(), Some(own.to_string()));
            texts
        };
        let named = |dark: &str, light: &str| (dark.to_owned(), light.to_owned());
        cx.update(|cx| {
            init(&BTreeMap::new(), None, cx);
            let first = kept(cx.global::<Shown>());
            assert_eq!(first[arranged::NEWER], None);
            assert_eq!(start(&first, cx), named("leaf-dark", "leaf-light"));
            wear(&self::named("lime"), cx);
            set("dark.colors.accent", "#ff0000", cx);
            let lime = kept(cx.global::<Shown>());
            assert_eq!(start(&lime, cx), named("graphite", "paper"));
            // It leaves out the two and keeps the color, and something else is changed there.
            let look = json!({"corners": "soft", "dark": {"colors": {"accent": "#ff0000"}}});
            let texts = written_by_another(&lime, look);
            assert_eq!(start(&texts, cx), named("graphite", "paper"));
            assert_eq!(cx.own().dark.colors["accent"], "#ff0000");
            assert_eq!(cx.own().corners, arranged::Corners::Soft);
            let texts = written_by_another(&lime, json!({"dark": {"theme": "nord"}}));
            assert_eq!(start(&texts, cx), named("nord", "paper"));
            // From another theme its user goes back there to what it begins with.
            set("dark.theme", "nord", cx);
            let nord = kept(cx.global::<Shown>());
            assert_eq!(start(&nord, cx), named("nord", "paper"));
            let texts = written_by_another(&nord, json!({"corners": "soft"}));
            assert_eq!(start(&texts, cx), named("graphite", "paper"));
            // Here they go back to what the app begins with, of which nothing is brought back.
            set("dark.theme", "leaf-dark", cx);
            set("light.theme", "leaf-light", cx);
            let texts = kept(cx.global::<Shown>());
            assert_eq!(texts[arranged::NEWER], None);
            assert_eq!(start(&texts, cx), named("leaf-dark", "leaf-light"));
        });
    }

    /// What of the look the app's own one of that name has other than the first.
    fn named(id: &str) -> Value {
        let own = arranged::LOOKS.iter().find(|look| look.id == id);
        (own.unwrap().own)()
    }

    /// A release before 2.0.6 knows no names in full color, and no color of those or of a reply's time. What it left out is
    /// there again beside whatever its reader changed there, but where that is the very thing.
    #[gpui_kit::test]
    fn an_earlier_release_loses_nothing_of_the_names_in_full_color(cx: &mut TestAppContext) {
        let start = |texts: &BTreeMap<String, Option<String>>, cx: &mut App| {
            let texts = texts.iter();
            let texts = texts.filter_map(|(name, text)| Some((name.clone(), text.clone()?)));
            init(&texts.collect(), None, cx);
        };
        let written_by_another = |texts: &mut BTreeMap<String, Option<String>>, way: Value| {
            let text = texts[arranged::KEPT].clone().unwrap();
            let mut own: Value = serde_json::from_str(&text).unwrap();
            own["look"]["row"]["way"] = way.clone();
            let colors = own["themes"][0]["colors"].as_object_mut().unwrap();
            colors.retain(|name, _| !["model", "commands"].contains(&name.as_str()));
            texts.insert(arranged::KEPT.into(), Some(own.to_string()));
            let beside = json!({"way": way, "templates": []});
            texts.insert(arranged::BESIDE.into(), Some(beside.to_string()));
        };
        cx.update(|cx| {
            init(&BTreeMap::new(), None, cx);
            wear(&named("mint"), cx);
            let leaf = cx.own().row.way.clone();
            assert!(leaf.slants());
            let mine = Theme {
                id: "mine".into(),
                from: Some("leaf-dark".into()),
                ..themes::preset("leaf-dark").unwrap().clone()
            };
            change_themes(cx, |all| all.push(mine.clone()));
            let first = kept(cx.global::<Shown>());
            start(&first, cx);
            assert_eq!((&cx.own().row.way, &themes(cx)[0]), (&leaf, &mine));
            let known = json!({"work": "green", "done": "blue"});
            let mut texts = first.clone();
            written_by_another(&mut texts, json!({ "colors": known }));
            start(&texts, cx);
            assert_eq!((&cx.own().row.way, &themes(cx)[0]), (&leaf, &mine));
            // Something else of the rows was changed there.
            let mut texts = first.clone();
            let more = json!({"power": 75, "colors": {"work": "green", "done": "pink"}});
            written_by_another(&mut texts, more);
            start(&texts, cx);
            let done = ways::Hue::Pink;
            let due = ways::Way {
                power: 75.,
                colors: ways::Hues {
                    done,
                    ..leaf.colors
                },
                ..leaf.clone()
            };
            assert_eq!(cx.own().row.way, due);
            // How names at work look is one choice, and the color of what works is part of it.
            for (chosen, work) in [
                (
                    json!({"work": ["white"], "colors": known}),
                    vec![ways::AtWork::White],
                ),
                (
                    json!({"colors": {"work": "lime", "done": "blue"}}),
                    ways::Way::first().work,
                ),
            ] {
                let mut texts = first.clone();
                written_by_another(&mut texts, chosen);
                start(&texts, cx);
                let way = cx.own().row.way.clone();
                assert_eq!(way.work, work);
                assert_eq!((way.colors.name, way.colors.sweep), (None, None));
            }
            // A color it does not know comes back by itself, whatever was chosen for others.
            wear(&named("mint"), cx);
            set("row.way.colors.asks", "aqua", cx);
            set("row.way.colors.bad", "mint", cx);
            let mut texts = kept(cx.global::<Shown>());
            let own = json!({"colors": {"work": "green", "done": "blue", "bad": "orange"}});
            written_by_another(&mut texts, own);
            start(&texts, cx);
            let colors = cx.own().row.way.colors;
            assert_eq!(
                (colors.asks, colors.bad),
                (ways::Hue::Aqua, ways::Hue::Orange)
            );
            assert_eq!(cx.own().row.way.work, leaf.work);
            // Where an earlier one knows all of it, nothing is kept for it.
            set("row.way", json!(ways::Way::first()), cx);
            change_themes(cx, Vec::clear);
            assert_eq!(kept(cx.global::<Shown>())[arranged::NEWER], None);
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
            // A look is taken on whole, and what the window does stays.
            set("do.enter", "line", cx);
            wear(&named("pixels"), cx);
            assert!(cx.own().is_pixels());
            assert_eq!(width(cx), 400.);
            assert_eq!(cx.own().acts.enter, arranged::Enter::Line);
        });
    }

    fn template(name: &str) -> Rc<Template> {
        Rc::new(Template {
            part: "row".into(),
            id: name.to_lowercase(),
            name: name.into(),
            set: json!({}),
        })
    }

    /// Whatever comes while something is dragged is in all that can be gone back to and on to, and nothing that is
    /// dragged is without a step.
    #[gpui_kit::test]
    fn what_is_dragged_can_be_taken_back_whatever_happens_meanwhile(cx: &mut TestAppContext) {
        cx.update(|cx| {
            init(&BTreeMap::new(), None, cx);
            let width = |cx: &App| cx.own().panel.width;
            let first = width(cx);
            learn(cx, |own| own.acts.chime = false);
            set("corners", "soft", cx);
            undo(cx);
            // What something else keeps is another meanwhile.
            begin(cx);
            drift(cx, |own| own.panel.width = 480.);
            learn(cx, |own| own.acts.chime = true);
            drift(cx, |own| own.panel.width = first);
            let_go(cx);
            assert_eq!(steps(cx), (false, true));
            redo(cx);
            assert_eq!(cx.own().corners, arranged::Corners::Soft);
            assert!(cx.own().acts.chime, "nobody chose another");
            undo(cx);
            // It is taken back while it is held, and dragged further from there.
            begin(cx);
            drift(cx, |own| own.panel.width = 480.);
            undo(cx);
            assert_eq!((width(cx), steps(cx)), (first, (false, true)));
            drift(cx, |own| own.panel.width = 410.);
            drift(cx, |own| own.panel.width = 420.);
            let_go(cx);
            assert_eq!((width(cx), steps(cx)), (420., (true, false)));
            undo(cx);
            assert_eq!((width(cx), steps(cx)), (first, (false, true)));
            redo(cx);
            assert_eq!(width(cx), 420.);
            // Something else is chosen while it is held, as by a key.
            begin(cx);
            drift(cx, |own| own.panel.width = 430.);
            set("corners", "square", cx);
            drift(cx, |own| own.panel.width = 440.);
            let_go(cx);
            for (wide, corners) in [
                (430., arranged::Corners::Square),
                (430., arranged::Corners::Round),
                (420., arranged::Corners::Round),
                (first, arranged::Corners::Round),
            ] {
                undo(cx);
                assert_eq!((width(cx), cx.own().corners), (wide, corners));
            }
            assert_eq!(steps(cx), (false, true));
        });
    }

    /// What changes nothing leaves what was taken back to be done again.
    #[gpui_kit::test]
    fn what_was_taken_back_can_be_done_again_until_something_is_another(cx: &mut TestAppContext) {
        cx.update(|cx| {
            init(&BTreeMap::new(), None, cx);
            set("corners", "soft", cx);
            undo(cx);
            let there = (false, true);
            assert_eq!(steps(cx), there);
            set("corners", "round", cx);
            wear(&json!({}), cx);
            change_templates(cx, |_| ());
            begin(cx);
            drift(cx, |own| own.panel.width = 400.);
            let_go(cx);
            assert_eq!(steps(cx), there);
            // One that is dragged away and back is where it was.
            begin(cx);
            for to in [430., 470., 400.] {
                drift(cx, |own| own.panel.width = to);
                assert!(!steps(cx).1, "it is on its way");
            }
            let_go(cx);
            assert_eq!(steps(cx), there);
            // What something else keeps is no choice of the reader's.
            learn(cx, |own| own.acts.chime = false);
            assert_eq!(steps(cx), there);
            redo(cx);
            assert_eq!(cx.own().corners, arranged::Corners::Soft);
            assert!(!cx.own().acts.chime);
            undo(cx);
            set("panel.width", 420, cx);
            assert_eq!(steps(cx), (true, false));
        });
    }

    #[gpui_kit::test]
    fn undo_takes_back_what_was_done_to_templates_looks_and_themes(cx: &mut TestAppContext) {
        cx.update(|cx| {
            init(&BTreeMap::new(), None, cx);
            let names = |cx: &App| -> Vec<String> {
                templates(cx).iter().map(|own| own.name.clone()).collect()
            };
            for name in ["One", "Two", "Three"] {
                change_templates(cx, |all| all.push(template(name)));
            }
            for gone in ["one", "two"] {
                change_templates(cx, |all| all.retain(|own| own.id != gone));
            }
            assert_eq!(names(cx), ["Three"]);
            undo(cx);
            assert_eq!(names(cx), ["Two", "Three"]);
            undo(cx);
            assert_eq!(names(cx), ["One", "Two", "Three"]);
            redo(cx);
            assert_eq!(names(cx), ["Two", "Three"]);
            // The window follows a theme that is taken back, as it does any other.
            let at = themes_at(cx);
            let theme = Theme {
                id: "own".into(),
                name: "Own".into(),
                ..themes::PRESETS[0].clone()
            };
            change_as_one(cx, |cx| {
                change_themes(cx, |all| all.push(theme));
                change(cx, |own| own.dark = arranged::Paint::of("own"));
            });
            assert_eq!((cx.own().dark.theme.as_str(), themes(cx).len()), ("own", 1));
            undo(cx);
            assert!(themes(cx).is_empty() && cx.own().dark.theme != "own");
            assert_eq!(themes_at(cx), at + 2);
            assert_eq!(names(cx), ["Two", "Three"]);
            redo(cx);
            assert_eq!(themes(cx).len(), 1);
        });
    }

    /// A line that offers to take something back takes that back alone, whatever was done since.
    #[gpui_kit::test]
    fn what_a_line_offers_to_take_back_is_that_change(cx: &mut TestAppContext) {
        cx.update(|cx| {
            init(&BTreeMap::new(), None, cx);
            let names = |cx: &App| -> Vec<String> {
                templates(cx).iter().map(|own| own.name.clone()).collect()
            };
            for name in ["One", "Two"] {
                change_templates(cx, |all| all.push(template(name)));
            }
            let deletes = |id: &'static str, cx: &mut App| {
                let gone = templates(cx).iter().find(|own| own.id == id).cloned();
                change_templates(cx, |all| all.retain(|own| own.id != id));
                let back = move |cx: &mut App| {
                    change_templates(cx, |all| {
                        if all.iter().all(|own| own.id != id) {
                            all.extend(gone.clone());
                        }
                    });
                };
                way_back(back, cx)
            };
            // Both come back, one by its line and the other by Undo.
            let first = deletes("one", cx);
            let back = deletes("two", cx);
            assert!(first.is_there(cx) && back.is_there(cx));
            back.take(cx);
            assert_eq!(names(cx), ["Two"]);
            undo(cx);
            assert_eq!(names(cx), ["One", "Two"]);
            // It is back already, and whatever its reader did after that stays, with all that can be done again.
            let (at, back) = (steps(cx), deletes("one", cx));
            undo(cx);
            back.take(cx);
            assert_eq!((names(cx).len(), steps(cx)), (2, (at.0, true)));
            for _ in 0..2 {
                undo(cx);
            }
            assert!(!back.is_there(cx));
            back.take(cx);
            assert_eq!((names(cx).len(), steps(cx)), (0, (false, true)));
            for _ in 0..2 {
                redo(cx);
            }
            // Another change came after it, which stays.
            let back = deletes("one", cx);
            set("corners", "soft", cx);
            back.take(cx);
            assert_eq!(names(cx), ["Two", "One"]);
            assert_eq!(cx.own().corners, arranged::Corners::Soft);
        });
    }
}
