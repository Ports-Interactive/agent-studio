//! A window that is never shown over a sample world, in the letters of the app's own fonts, and all it drew.
use super::{
    seen::{Drawn, Look, What},
    tour::clocked,
    worlds::World,
};
use crate::{
    format, look,
    model::{HasModel, Place, staged::Staged},
    screens,
    shell::Shell,
    text,
    ui::{self, Measures},
    web::{self, Browser, Live, Opening},
    wheel,
};
use agent_studio_markup::rules::{Part, name_parts, seen, watch};
use gpui_kit::{
    App, AppContext as _, Bounds, DevicePixels, Entity, Font, FontId, FontMetrics, FontRun,
    GlyphId, KeyUpEvent, Keystroke, LineLayout, Modifiers, MouseButton, MouseDownEvent,
    MouseUpEvent, OperatingSystem, Pixels, PlatformTextSystem, Point, RenderGlyphParams,
    ScrollDelta, ScrollEvent, Size, TestAppContext, TestDispatcher, TextRenderingMode,
    VisualTestContext, Window, base::Root, point, px, size,
};
use rustc_hash::FxHashMap;
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::BTreeMap,
    rc::Rc,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

/// A frame of a display of 240 Hz.
const FRAME: Duration = Duration::from_millis(4);
/// The display's scale of whoever asked for these rules.
pub const SCALE: f32 = 1.5;
/// As small as the window gets, as large as it is on a display of 4K at that scale, and one between them, so high that
/// most of a page is in sight.
pub const SMALLEST: [f32; 2] = [840., 640.];
pub const LARGEST: [f32; 2] = [2560., 1392.];
pub const USUAL: [f32; 2] = [1400., 1600.];

/// No page comes in a window nobody sees.
struct NoPages;

impl Browser for NoPages {
    fn open(&self, _: Opening, _: &mut Window, _: &mut App) -> anyhow::Result<Rc<dyn Live>> {
        anyhow::bail!(NO_PAGES)
    }
}

/// A line as it was asked for: its text, the size of its letters, and its runs.
type Asked = (String, u32, Vec<(usize, FontId)>);

/// The system's own letters, whose pictures nobody looks at here. Every window sets the same lines, which the system
/// takes most of a test's time for, so each is set once for all of them.
struct Letters {
    own: Arc<dyn PlatformTextSystem>,
    lines: Mutex<FxHashMap<Asked, Arc<LineLayout>>>,
    rooms: Mutex<FxHashMap<RenderGlyphParams, Bounds<DevicePixels>>>,
}

impl PlatformTextSystem for Letters {
    fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) -> anyhow::Result<()> {
        self.own.add_fonts(fonts)
    }

    fn all_font_names(&self) -> Vec<String> {
        self.own.all_font_names()
    }

    fn font_id(&self, font: &Font) -> anyhow::Result<FontId> {
        self.own.font_id(font)
    }

    fn font_metrics(&self, font: FontId) -> FontMetrics {
        self.own.font_metrics(font)
    }

    fn typographic_bounds(&self, font: FontId, glyph: GlyphId) -> anyhow::Result<Bounds<f32>> {
        self.own.typographic_bounds(font, glyph)
    }

    fn advance(&self, font: FontId, glyph: GlyphId) -> anyhow::Result<Size<f32>> {
        self.own.advance(font, glyph)
    }

    fn glyph_for_char(&self, font: FontId, letter: char) -> Option<GlyphId> {
        self.own.glyph_for_char(font, letter)
    }

    fn glyph_raster_bounds(
        &self,
        params: &RenderGlyphParams,
    ) -> anyhow::Result<Bounds<DevicePixels>> {
        if let Some(known) = self.rooms.lock().unwrap().get(params) {
            return Ok(*known);
        }
        let room = self.own.glyph_raster_bounds(params)?;
        self.rooms.lock().unwrap().insert(params.clone(), room);
        Ok(room)
    }

    fn rasterize_glyph(
        &self,
        params: &RenderGlyphParams,
        bounds: Bounds<DevicePixels>,
    ) -> anyhow::Result<(Size<DevicePixels>, Vec<u8>)> {
        let each = if params.subpixel_rendering || params.is_emoji {
            4
        } else {
            1
        };
        let bytes = i32::from(bounds.size.width) * i32::from(bounds.size.height) * each;
        Ok((bounds.size, vec![0; bytes.max(0) as usize]))
    }

    fn layout_line(&self, text: &str, size: Pixels, runs: &[FontRun]) -> LineLayout {
        let known = runs.iter().map(|run| (run.len, run.font_id)).collect();
        let asked = (text.to_owned(), size.as_f32().to_bits(), known);
        let known = self.lines.lock().unwrap().get(&asked).cloned();
        let line = known.unwrap_or_else(|| {
            let line = Arc::new(self.own.layout_line(text, size, runs));
            self.lines.lock().unwrap().insert(asked, line.clone());
            line
        });
        LineLayout {
            font_size: line.font_size,
            width: line.width,
            ascent: line.ascent,
            descent: line.descent,
            runs: line.runs.clone(),
            len: line.len,
        }
    }

    fn recommended_rendering_mode(&self, font: FontId, size: Pixels) -> TextRenderingMode {
        self.own.recommended_rendering_mode(font, size)
    }
}

/// One for all windows here: reading the fonts takes a moment.
fn letters() -> Arc<dyn PlatformTextSystem> {
    static LETTERS: LazyLock<Arc<dyn PlatformTextSystem>> = LazyLock::new(|| {
        #[cfg(target_os = "macos")]
        let own: Arc<dyn PlatformTextSystem> =
            Arc::new(gpui_platform_apple::AppleTextSystem::new());
        #[cfg(not(target_os = "macos"))]
        let own = gpui_kit::platform::current_platform(false).text_system();
        // The app loads each once, and into whichever window of these tests came first.
        look::fonts::load_all(&*own);
        Arc::new(Letters {
            own,
            lines: Mutex::default(),
            rooms: Mutex::default(),
        })
    });
    LETTERS.clone()
}

/// What stands in the place of a page of the web, which is none of the app's own words.
pub const NO_PAGES: &str = "no pages in this check";

/// What of the window is no place and stays as one goes elsewhere: the page of Settings and of Usage, what each chat's
/// panel shows, and how the window is arranged.
#[derive(Clone)]
pub struct Kept {
    place: Place,
    /// The tabs, with the way back of each and the page of Usage and of Settings.
    stood: crate::model::nav::Stood,
    /// Whether a part of the window was customized, and which is or would be, with how wide its choices were made.
    customizes: bool,
    choices: (&'static str, Option<f32>),
    panel: Option<(gpui_kit::SharedString, crate::frame::Panel)>,
    list: look::arranged::List,
    arranged: look::Arranged,
    /// What the device kept, and the settings of all devices: a switch that is remembered shows something else the next time.
    device: BTreeMap<String, String>,
    settings: serde_json::Map<String, Value>,
    /// What was chosen in Usage, which the window remembers for as long as it runs.
    usage: crate::usage::state::Chosen,
}

/// A picture of one pixel, as a file.
const PIXEL: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 0, 0,
    0, 0, 58, 126, 155, 85, 0, 0, 0, 10, 73, 68, 65, 84, 120, 156, 99, 104, 0, 0, 0, 130, 0, 129,
    119, 205, 114, 182, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

/// Has the app keep the settings it is told, as it does: each is answered with all of them and what changed.
fn answers(staged: &Staged, world: &World, changed: Arc<AtomicBool>) {
    let kept = world.part("answers");
    for (set, read) in [
        ("set_desktop_notifications", "desktop_notification_settings"),
        ("set_pc_settings", "pc_settings"),
        ("set_worktree_folder", "worktree_folder"),
        ("check_cli_updates", "cli_update_status"),
        ("set_shutdown_watch", "shutdown_watch"),
    ] {
        let held = Arc::new(Mutex::new(
            kept[read].as_object().cloned().unwrap_or_default(),
        ));
        let known = held.clone();
        staged.answers(read, move |_| {
            Ok(Value::Object(known.lock().unwrap().clone()))
        });
        staged.answers(set, move |asked| {
            let mut held = held.lock().unwrap();
            for (name, value) in asked.as_object().into_iter().flatten() {
                held.insert(name.clone(), value.clone());
                if name == "folder" {
                    held.insert("chosen".into(), value.clone());
                }
            }
            Ok(Value::Object(held.clone()))
        });
    }
    let updates = Mutex::new(kept["cli_update_status"].clone());
    staged.answers("set_cli_auto_update", move |asked| {
        let mut updates = updates.lock().unwrap();
        if let Some(provider) = asked["provider"].as_str() {
            updates["automatic"][provider] = asked["automatic"].clone();
        }
        Ok(updates.clone())
    });
    // Whatever the world has an answer of its own to is answered so.
    let says = |name: &str, answer: fn(&Value) -> Result<Value, String>| {
        if kept[name].is_null() {
            staged.answers(name, answer);
        }
    };
    // What does as it is told, and has nothing to say of it.
    for told in [
        "desktop_notification",
        "answer_question",
        "take_back_told",
        "steer_run",
        "stop_background_work",
        "remove_comparison_worktrees",
        "shut_down_computer",
    ] {
        says(told, |_| Ok(Value::Null));
    }
    says("save_artifact", |_| Ok("C:\\Downloads\\page.html".into()));
    says("comparison_changes", |_| {
        Ok(json!([{ "path": "src/lib/tide.ts", "status": "modified" }]))
    });
    says("manage_context_files", |_| Ok(Value::Null));
    says("manage_mcp", |_| {
        Ok(json!({ "status": "complete", "servers": [], "message": "Done." }))
    });
    says("read_chat_image", |_| Ok(json!(PIXEL)));
    says("read_native_instructions", |_| {
        Ok(
            json!({ "checkedAt": 1_798_124_280_000_i64, "notice": "", "studioGuidance": "What the app says to the agent.",
            "blocks": [{ "label": "System prompt", "text": "What the provider says to it.", "version": "2.1.339" }] }),
        )
    });
    says("sign_in", |asked| {
        Ok(
            json!({ "id": "s", "provider": asked["provider"], "connectionId": asked["connectionId"],
            "phase": "waiting", "url": "https://example.com/sign-in", "code": true,
            "message": "Finish signing in in your browser." }),
        )
    });
    says("undo_files", |asked| {
        let part = json!({ "name": "src/lib/tide.ts", "paths": ["src/lib/tide.ts"], "undone": false, "changed": false });
        let is_done = asked["commit"] == true;
        Ok(
            json!({ "files": ["src/lib/tide.ts"], "undone": is_done, "parts": [part], "receipt": "it" }),
        )
    });
    says("export_workspace", |_| {
        Ok(json!({ "path": "C:\\Exports\\workspace.json" }))
    });
    // The relay has the phones told, or not, and says who they are.
    let phones = kept["relay_request"]["v1/devices"].clone();
    let relay = staged.clone();
    let known = kept["relay_request"].clone();
    relay.answers("relay_request", move |asked| {
        let path = asked["path"].as_str().unwrap_or_default();
        let mut answer = known.get(path).cloned();
        if path == "v1/devices/alerts" && phones.is_object() {
            let mut own = phones.clone();
            own["body"]["alerts"] = asked["body"]["on"].clone();
            answer = Some(own);
        }
        answer.ok_or_else(|| "The relay does not know that.".to_owned())
    });
    staged.answers("import_chat", |_| Err("That chat is gone.".into()));
    keeps_trees(staged, kept["manage_worktrees"].clone(), changed.clone());
    keeps_flows(staged, kept["workflow_store"].clone(), changed);
}

/// Has a worktree that is taken away be told of no more, and says so by `changed`.
fn keeps_trees(staged: &Staged, told: Value, changed: Arc<AtomicBool>) {
    fn drops(told: &mut Value, slot: &Value) {
        if let Some(all) = told.as_array_mut() {
            all.retain(|own| own["slot"] != *slot);
        }
        let within: Vec<&mut Value> = match told {
            Value::Array(all) => all.iter_mut().collect(),
            Value::Object(all) => all.values_mut().collect(),
            _ => Vec::new(),
        };
        within.into_iter().for_each(|own| drops(own, slot));
    }
    let told = Mutex::new(told);
    staged.answers("manage_worktrees", move |asked| {
        let mut told = told.lock().unwrap();
        if asked["request"]["op"] == "remove" {
            changed.store(true, Ordering::Relaxed);
            drops(&mut told, &asked["request"]["slot"]);
        }
        Ok(told.clone())
    });
}

/// Has the app keep what is changed of a workflow it holds, and says so by `changed`.
fn keeps_flows(staged: &Staged, store: Value, changed: Arc<AtomicBool>) {
    let store = Mutex::new(store);
    staged.answers("workflow_store", move |asked| {
        let mut store = store.lock().unwrap();
        let request = &asked["request"];
        let docs = store["docs"].as_array_mut();
        let doc = docs.and_then(|docs| docs.iter_mut().find(|own| own["id"] == request["id"]));
        let Some(doc) = doc.filter(|_| request["op"] == "put") else {
            return Ok(store.clone());
        };
        changed.store(true, Ordering::Relaxed);
        let revision = doc["revision"].as_u64().unwrap_or_default() + 1;
        doc["body"] = request["body"].clone();
        doc["revision"] = revision.into();
        store["revision"] = (store["revision"].as_u64().unwrap_or_default() + 1).into();
        let mut answer = store.clone();
        answer["doc"] = json!({ "revision": revision });
        Ok(answer)
    });
}

/// What was drawn since this was asked last: every pass, of which only the last of a frame showed.
type Film = Rc<RefCell<Vec<Rc<Drawn>>>>;

pub struct Stand {
    app: TestAppContext,
    pub cx: VisualTestContext,
    pub staged: Staged,
    shell: Entity<Shell>,
    /// The app holds something of its own that it did not before: no other place is gone to in this window.
    changed: Arc<AtomicBool>,
    film: Film,
    /// The last frame of what was asked for before.
    last: Rc<Drawn>,
    /// The elements of the last pass that was watched.
    parts: Rc<RefCell<Vec<Part>>>,
    /// How often something was opened outside of the window: a page in the browser, a file or its folder.
    outside: Arc<AtomicUsize>,
}

impl Drop for Stand {
    fn drop(&mut self) {
        // A window that panicked is left as it is.
        if !std::thread::panicking() {
            self.staged.refuses_all();
            self.app.quit();
            // What still waits for its time holds what it is to do then, and that the one who has it wait.
            self.app.dispatcher.drain_tasks();
        }
    }
}

impl Stand {
    /// A window of this size over `world`, at `place` as the pictures name it.
    pub fn new(world: &World, place: Option<&str>, look: Option<&Value>, room: [f32; 2]) -> Self {
        clocked("open", || Self::opens(world, place, look, room))
    }

    fn opens(world: &World, place: Option<&str>, look: Option<&Value>, room: [f32; 2]) -> Self {
        let mut app =
            TestAppContext::build_with_text_system(TestDispatcher::new(0), None, letters());
        format::set_locale("en-US");
        wheel::forget_movement();
        name_parts(true);
        let outside = Arc::new(AtomicUsize::new(0));
        let goes_out = outside.clone();
        let staged = app.update(|cx| {
            let kept = look.map(|look| {
                let kept = serde_json::json!({ "version": 1, "look": look });
                (look::arranged::KEPT.to_owned(), kept.to_string())
            });
            look::init(&BTreeMap::from_iter(kept), None, cx);
            ui::init(cx);
            cx.set_text_rendering_mode(TextRenderingMode::Subpixel);
            cx.set_global(Measures::default());
            web::init_with(Rc::new(NoPages), cx);
            // A press on a link opens nothing on the computer these run on.
            cx.set_global(text::links::Opener(Rc::new(move |_| {
                goes_out.fetch_add(1, Ordering::Relaxed);
                Ok(())
            })));
            let staged = super::scenes::world::stage(world.workspace(), world.now, cx);
            staged.answers_for_others();
            screens::begin(cx);
            crate::customize::begin(cx);
            super::scenes::world::opens_at(place, cx);
            // What moves is there at once: a place is looked at as it comes to be.
            cx.set_reduce_motion(true);
            crate::usage::read_all(false, cx);
            staged
        });
        // What the app reads as it starts it knows before there is a window, which each answer would draw.
        app.run_until_parked();
        // Each of them would draw the window anew each time a page asks them all again: they are being asked from now on.
        for asked in ["read_usage", "detect_connection"] {
            staged.holds(asked);
        }
        let changed = Arc::new(AtomicBool::new(false));
        answers(&staged, world, changed.clone());
        let (unread, feed) = (world.part("unread"), world.part("feed"));
        let mut shell = None;
        let window = app.open_window(size(px(room[0]), px(room[1])), |window, cx| {
            let own = cx.new(|cx| Shell::new(window, cx));
            shell = Some(own.clone());
            super::scenes::world::tells(unread, &feed, cx);
            Root::new(own, window, cx)
        });
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        let film = Film::default();
        let parts = Rc::new(RefCell::new(Vec::new()));
        let (drawn, laid) = (film.clone(), parts.clone());
        cx.update(|window, _| {
            window.activate_window();
            window.observe_passes(move |window, pass| {
                drawn.borrow_mut().push(Rc::new(Drawn::of(window, pass)));
                // The first pass of a frame lays out all there is, and one after it what that changed alone.
                let own = seen();
                let most = laid.borrow().len();
                if !own.is_empty() && own.len() >= most {
                    *laid.borrow_mut() = own;
                }
                if most > 0 || !laid.borrow().is_empty() {
                    watch();
                }
            });
        });
        let mut stand = Self {
            app,
            cx,
            staged,
            shell: shell.expect("the window has it"),
            changed,
            film,
            last: Rc::default(),
            parts,
            outside,
        };
        stand.cx.simulate_scale_factor_change(SCALE);
        stand.cx.simulate_accessibility_activation();
        stand.rests();
        stand
    }

    pub fn app<R>(&mut self, does: impl FnOnce(&mut App) -> R) -> R {
        self.cx.update(|_, cx| does(cx))
    }

    /// Does all there is to do now. What calls for more of itself without end fails, and says what of the window that
    /// draws.
    fn parks(&mut self) {
        const ENOUGH: usize = 100_000;
        for _ in 0..ENOUGH {
            if !self.cx.executor().tick() {
                return;
            }
        }
        panic!("it never comes to rest, and draws {:?}", ui::drawn());
    }

    /// Does all there is to do now, and draws the frame that comes of it.
    pub fn frame(&mut self) {
        self.parks();
        self.cx.executor().advance_clock(FRAME);
        self.cx.update(|window, cx| window.simulate_next_frame(cx));
        self.parks();
    }

    /// Lets everything that moves come to its end.
    pub fn rests(&mut self) {
        clocked("rest", || self.comes_to_rest());
    }

    fn comes_to_rest(&mut self) {
        // A place that is read waits a quarter of a second for its first answers.
        for step in [4, 4, 120, 200, 4] {
            self.parks();
            self.cx
                .executor()
                .advance_clock(Duration::from_millis(step));
            self.cx.update(|window, cx| window.simulate_next_frame(cx));
        }
        self.parks();
    }

    /// Lets what is told for a moment go again.
    pub fn waits(&mut self) {
        self.pauses(7000);
    }

    pub fn pauses(&mut self, long: u64) {
        self.cx
            .executor()
            .advance_clock(Duration::from_millis(long));
        self.rests();
    }

    /// Has the accounts answer again as they are asked.
    pub fn answers_all(&mut self) {
        for asked in ["read_usage", "detect_connection"] {
            self.staged.goes_on(asked);
        }
        self.rests();
    }

    /// Every frame that showed since this was asked last.
    pub fn film(&mut self) -> Vec<Rc<Drawn>> {
        let mut all = self.film.borrow_mut().split_off(0);
        let shows: Vec<bool> = (0..all.len())
            .map(|at| all.get(at + 1).is_none_or(|next| next.pass == 1))
            .collect();
        let mut shows = shows.into_iter();
        all.retain(|_| shows.next().unwrap_or(true));
        if let Some(last) = all.last() {
            self.last = last.clone();
        }
        all
    }

    /// The frame that shows, which may be one from before: nothing is drawn where nothing changed.
    pub fn shows(&mut self) -> Rc<Drawn> {
        self.film();
        self.last.clone()
    }

    /// How the window stands now, all of it drawn anew.
    pub fn look(&mut self) -> Look {
        clocked("look", || self.looks())
    }

    fn looks(&mut self) -> Look {
        watch();
        self.cx.update(|window, _| window.refresh());
        self.parks();
        // Nothing is watched while nobody asks.
        seen();
        let parts = self.parts.take();
        self.cx.update(|window, cx| {
            let over = cx.model().nav.read(cx).over();
            let over = over.map(|(id, _)| id.to_string()).collect();
            let at_a = match cx.model().nav.read(cx).place() {
                Place::NewChat => "new chat",
                Place::Now => "now",
                Place::Chat(_) => "chat",
                Place::Settings => "settings",
                Place::Usage => "usage",
                Place::Workflow(_) => "workflow",
                Place::Screen { .. } => "screen",
                Place::Result { .. } => "result",
                Place::Agent { .. } => "agent",
            };
            Look::of(window, parts, over, at_a)
        })
    }

    /// Its user makes it this large, with what they looked at in sight again: a small window has the side panel over the
    /// page, once it is asked for.
    pub fn resizes(&mut self, room: [f32; 2]) {
        let had_panel = self.shows().keyed("panel").is_some();
        let [wide, high] = room.map(px);
        self.cx.simulate_resize(gpui_kit::size(wide, high));
        self.rests();
        if had_panel && self.shows().keyed("panel").is_none() {
            self.app(|cx| {
                let frame = cx.model().frame.clone();
                frame.update(cx, |frame, cx| {
                    frame.sheet = true;
                    cx.notify();
                });
            });
            self.rests();
        }
    }

    /// Nothing of the window has the keyboard any more.
    pub fn blurs(&mut self) {
        self.cx.update(|window, cx| {
            window.blur(cx);
            // One that has the menu of its field open would go on.
            let frame = cx.model().frame.clone();
            frame.update(cx, |frame, _| frame.naming = false);
        });
        self.rests();
    }

    pub fn points(&mut self, at: Point<Pixels>) {
        self.cx.simulate_mouse_move(at, None, Modifiers::default());
    }

    pub fn presses(&mut self, at: Point<Pixels>, button: MouseButton) {
        self.holds(at, button);
        self.lets_go(at, button);
    }

    /// Presses where nothing answers it, as one does to be done with something.
    pub fn presses_beside(&mut self) {
        let room = self.cx.update(|window, _| window.viewport_size());
        let corner = point(room.width - px(1.), room.height - px(1.));
        self.presses(corner, MouseButton::Left);
    }

    /// Presses `button` at `at` and keeps it down.
    pub fn holds(&mut self, position: Point<Pixels>, button: MouseButton) {
        self.cx.simulate_event(MouseDownEvent {
            position,
            button,
            click_count: 1,
            ..MouseDownEvent::default()
        });
    }

    pub fn drags(&mut self, to: Point<Pixels>, button: MouseButton) {
        self.cx
            .simulate_mouse_move(to, Some(button), Modifiers::default());
    }

    pub fn lets_go(&mut self, position: Point<Pixels>, button: MouseButton) {
        self.cx.simulate_event(MouseUpEvent {
            position,
            button,
            click_count: 1,
            ..MouseUpEvent::default()
        });
    }

    /// How often something was opened outside of the window so far.
    pub fn went_out(&self) -> usize {
        self.outside.load(Ordering::Relaxed)
    }

    /// Turns the wheel at `at` by so many notches, down for more than none.
    pub fn wheel(&mut self, at: Point<Pixels>, notches: f32) {
        wheel::forget_movement();
        self.cx.simulate_event(ScrollEvent {
            position: at,
            delta: ScrollDelta::Lines(point(0., -3. * notches)),
            ..ScrollEvent::default()
        });
    }

    pub fn key(&mut self, key: &str) {
        let key = match cfg!(target_os = "macos") {
            true => key.replace("ctrl-", "cmd-"),
            false => key.to_owned(),
        };
        self.cx.simulate_keystrokes(&key);
        let keystroke = Keystroke::parse_with_os(&key, OperatingSystem::Windows).unwrap();
        self.cx.simulate_event(KeyUpEvent { keystroke });
    }

    /// Where what the pictures call `name` lies, brought into sight where it is out of it.
    pub fn place(&mut self, name: &str) -> Option<Bounds<Pixels>> {
        self.cx.update(|window, cx| {
            cx.global_mut::<Measures>().0.clear();
            window.refresh();
        });
        self.parks();
        self.app(|cx| cx.global::<Measures>().0.get(name).copied())
    }

    /// One step of a place of the pictures, as they take it.
    pub fn steps(&mut self, step: &[Value]) -> Result<(), String> {
        let text = |at: usize| step.get(at).and_then(Value::as_str).unwrap_or_default();
        let (what, on) = (text(0), text(1));
        let count = step.get(2).and_then(Value::as_i64);
        let at = |stand: &mut Self| {
            let place = stand.place(on).ok_or_else(|| format!("there is no {on}"))?;
            let at = place.center();
            stand.points(at);
            Ok::<_, String>(at)
        };
        match what {
            "wait" => {
                let long = step.get(1).and_then(Value::as_u64).unwrap_or_default();
                self.cx
                    .executor()
                    .advance_clock(Duration::from_millis(long));
            }
            "hover" => {
                at(self)?;
            }
            "press" => {
                let position = at(self)?;
                let button = MouseButton::Left;
                self.cx
                    .simulate_mouse_down(position, button, Modifiers::default());
            }
            "click" | "menu" | "middle" => {
                let position = at(self)?;
                let button = match what {
                    "menu" => MouseButton::Right,
                    "middle" => MouseButton::Middle,
                    _ => MouseButton::Left,
                };
                self.presses(position, button);
            }
            "away" => {
                let room = self.cx.update(|window, _| window.viewport_size());
                self.points(point(room.width - px(2.), room.height - px(2.)));
            }
            "key" => (0..count.unwrap_or(1)).for_each(|_| self.key(on)),
            "type" => {
                for letter in on.chars() {
                    self.cx.simulate_input(&letter.to_string());
                }
            }
            "customize" => {
                let on = on.to_owned();
                self.app(|cx| crate::frame::customize(&on, cx));
            }
            "tell" => {
                let news = step.get(2).cloned().unwrap_or_default();
                let on = on.to_owned();
                self.app(|cx| cx.model().client.clone().tell(&on, &news, cx));
            }
            "wheel" => {
                let position = at(self)?;
                self.wheel(position, count.unwrap_or(1) as f32);
            }
            // These are none of the pictures': a part of the window kept as a template of one's own, and the other button on
            // the line from one thing to another below it, and on a word that was chosen by two clicks.
            "keep" => {
                let own = look::Template {
                    part: on.to_owned(),
                    id: "mine".into(),
                    name: "Mine".into(),
                    set: json!({}),
                };
                self.app(|cx| look::change_templates(cx, |all| all.push(own.into())));
            }
            "line" => {
                let missing = |name: &str| format!("there is no {name}");
                let from = self.place(on).ok_or_else(|| missing(on))?;
                let to = self.place(text(2)).ok_or_else(|| missing(text(2)))?;
                // Halfway stands the button that adds a step.
                let below = (to.top() - from.bottom()) * 0.2;
                let position = point(from.center().x, from.bottom() + below);
                self.points(position);
                self.rests();
                self.presses(position, MouseButton::Right);
            }
            "word" => {
                let look = self.look();
                let mut texts = look.texts.iter().filter(|(text, _)| text.contains(on));
                let (_, lies) = texts.next().ok_or_else(|| format!("nothing says {on}"))?;
                let position = point(lies.left() + px(12.), lies.center().y);
                self.points(position);
                for click_count in [1, 2] {
                    self.cx.simulate_event(MouseDownEvent {
                        position,
                        click_count,
                        ..MouseDownEvent::default()
                    });
                    self.cx.simulate_event(MouseUpEvent {
                        position,
                        click_count,
                        ..MouseUpEvent::default()
                    });
                }
                self.rests();
                self.presses(position, MouseButton::Right);
            }
            other => return Err(format!("there is no step {other}")),
        }
        self.rests();
        Ok(())
    }

    /// What this device keeps by the name `key`.
    pub fn device(&mut self, key: &str) -> Option<String> {
        self.app(|cx| cx.model().device.read(cx).get(key).map(str::to_owned))
    }

    /// Goes to the place the pictures name so, as its reader does.
    pub fn goes(&mut self, place: Option<&str>) {
        let place = self.app(|cx| super::scenes::world::named(place, cx));
        self.goes_to(place);
    }

    /// Opens on it, as the app does on a place: nobody was anywhere before.
    pub fn opens_at(&mut self, place: Option<&str>) {
        self.app(|cx| super::scenes::world::opens_at(place, cx));
    }

    /// What is open over the window's page, the topmost last: what lies there by `Nav`, and what of the frame does.
    pub fn open(&mut self) -> Vec<String> {
        let shown = self.shows();
        let shows = |key: &str| shown.keyed(key).is_some();
        let (finds, offers) = (shows("find-close"), shows("offers"));
        // One that waits for what it opens with is not to be seen, and nothing is in it.
        let is_empty = |id: &str| {
            let at = (shown.things.iter()).position(|own| own.what == What::Part(id.to_owned()));
            at.is_some_and(|at| !shown.things.iter().any(|own| own.around == Some(at)))
        };
        self.cx.update(|window, cx| {
            let model = cx.model();
            let frame = model.frame.read(cx);
            let lies_over = crate::panel::stands(window, cx).is_some_and(|(_, over)| over);
            let mut open = Vec::new();
            open.extend(finds.then(|| "find".to_owned()));
            open.extend(offers.then(|| "offers".to_owned()));
            open.extend(lies_over.then(|| "side panel".to_owned()));
            open.extend(frame.drawer.then(|| "drawer".to_owned()));
            open.extend(model.nav.read(cx).over().map(|(id, _)| id.to_string()));
            open.pop_if(|id| is_empty(id));
            open.extend(shown.menus.iter().cloned());
            open
        })
    }

    /// Closes every tab but the one that shows.
    pub fn closes_others(&mut self) {
        self.app(|cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| {
                let shown = nav.tab();
                let others: Vec<u64> = nav
                    .tabs()
                    .iter()
                    .map(|tab| tab.id)
                    .filter(|id| *id != shown)
                    .collect();
                others.into_iter().for_each(|id| nav.close_tab(id, cx));
            });
        });
    }

    /// Puts away all that was opened, for a place that is gone to next in the same window. Answers whether that came
    /// to an end.
    pub fn puts_away(&mut self, kept: &Kept) -> bool {
        if self.toast().is_some() {
            self.waits();
        }
        for _ in 0..4 {
            let open = self.app(|cx| {
                let model = cx.model().clone();
                model.frame.update(cx, |frame, cx| {
                    frame.drawer = false;
                    frame.sheet = false;
                    frame.naming = false;
                    cx.notify();
                });
                model.nav.read(cx).over().count()
            });
            if open == 0 {
                break;
            }
            self.key("escape");
            self.rests();
        }
        self.closes_others();
        self.takes_back(kept);
        self.rests();
        let shell = self.shell.clone();
        self.app(|cx| shell.update(cx, |shell, cx| shell.forgets(cx)));
        self.open().is_empty() && self.tabs() == 1 && !self.changed.load(Ordering::Relaxed)
    }

    /// Everything the look's own colors are, by the name of a theme.
    pub fn wears(&mut self, theme: &look::themes::Theme) {
        let (id, mode) = (theme.id.clone(), theme.mode);
        self.app(|cx| {
            let name = match mode {
                look::Mode::Dark => "dark",
                look::Mode::Light => "light",
            };
            look::set(&format!("{name}.theme"), id.to_string(), cx);
            look::set("mode", name, cx);
        });
        self.rests();
    }
}

impl Stand {
    /// The place that shows.
    pub fn shown(&mut self) -> Place {
        self.app(|cx| cx.model().nav.read(cx).place().clone())
    }

    /// What is told for a moment.
    pub fn toast(&mut self) -> Option<String> {
        self.app(|cx| {
            let over = crate::kit::over(cx);
            over.read(cx).toast().map(|toast| toast.text.to_string())
        })
    }

    /// What stands in the side panel of the chat that shows, in place of its tabs.
    pub fn in_panel(&mut self) -> Option<&'static str> {
        self.app(|cx| {
            let model = cx.model();
            let chat = model.nav.read(cx).chat()?;
            let panel = model.frame.read(cx).panel(chat, cx);
            panel.at.filter(|_| panel.open).map(|at| at.kind)
        })
    }

    pub fn tabs(&mut self) -> usize {
        self.app(|cx| cx.model().nav.read(cx).tabs().len())
    }

    pub fn keeps(&mut self) -> Kept {
        self.app(|cx| {
            let list = crate::sidebar::lists(cx).read(cx).list();
            let model = cx.model();
            let (nav, frame) = (model.nav.read(cx), model.frame.read(cx));
            Kept {
                place: nav.place().clone(),
                stood: nav.stood(),
                customizes: crate::frame::customized(cx).is_some(),
                choices: (frame.part, frame.choices),
                list,
                panel: nav.chat().map(|chat| (chat.clone(), frame.panel(chat, cx))),
                arranged: (*look::chosen(cx)).clone(),
                device: model.device.read(cx).all().clone(),
                settings: model.workspace.read(cx).settings().raw().clone(),
                usage: crate::usage::state::held(cx)
                    .map(|usage| (usage.read(cx).choices.clone(), usage.read(cx).time.clone()))
                    .unwrap_or_default(),
            }
        })
    }

    /// Whether the window still shows the place it did then, and Customize where that showed.
    pub fn is_still(&mut self, kept: &Kept) -> bool {
        let customizes = self.app(|cx| crate::frame::customized(cx).is_some());
        self.shown() == kept.place && customizes == kept.customizes
    }

    /// Has all of that as it was, whatever changed it.
    pub fn takes_back(&mut self, kept: &Kept) {
        let kept = kept.clone();
        self.app(|cx| {
            if *look::chosen(cx) != kept.arranged {
                look::change(cx, |own| *own = kept.arranged);
            }
            let model = cx.model().clone();
            model.device.update(cx, |device, cx| {
                let now = device.all().clone();
                let others = now.keys().filter(|name| !kept.device.contains_key(*name));
                for name in kept.device.keys().chain(others) {
                    device.set(name, kept.device.get(name).cloned(), cx);
                }
            });
            if let Some(usage) = crate::usage::state::held(cx) {
                usage.update(cx, |usage, cx| {
                    (usage.choices, usage.time) = kept.usage;
                    cx.notify();
                });
            }
            if *model.workspace.read(cx).settings().raw() != kept.settings {
                model.workspace.update(cx, |workspace, cx| {
                    workspace.change_settings(|raw| *raw = kept.settings, cx);
                });
            }
            model.frame.update(cx, |frame, cx| {
                (frame.part, frame.choices) = kept.choices;
                if let Some((chat, panel)) = kept.panel
                    && frame.panel(&chat, cx) != panel
                {
                    frame.change_panel(&chat, |own| *own = panel, cx);
                }
                cx.notify();
            });
            model
                .nav
                .update(cx, |nav, cx| nav.stands_as(&kept.stood, cx));
            crate::sidebar::lists(cx).update(cx, |lists, cx| lists.show_list(kept.list, cx));
        });
    }

    pub fn is_at(&mut self, page: &str) -> bool {
        match self.shown() {
            Place::Now => page == "now",
            Place::Settings => page == "settings",
            Place::Usage => page == "usage",
            _ => false,
        }
    }

    pub fn goes_to(&mut self, place: Place) {
        self.app(|cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(place, cx));
        });
    }
}
