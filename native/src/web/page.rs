//! A page of web content: what it shows, and what stands for it now, a live view, a still or
//! nothing yet.
use super::{
    browser::{Live, Opening, Told},
    journal,
    looked::{self, Looks},
    pool::Pool,
};
use crate::{
    chat::{FindNext, FindPrevious},
    frame::keys,
    look::{self, Arranged, HasLook, appearance, arranged::Motion, themes::Theme, vars},
    pictures::Picture,
    ui,
    window::{ReloadWindow, ZoomIn, ZoomOut, ZoomReset},
};
use futures::{StreamExt, channel::mpsc};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, Context, Entity, EventEmitter,
    FocusHandle, Focusable, Hsla, NativeView, Pixels, Point, Rgba, SharedString, Size,
    Subscription, Task, WeakEntity, Window, px,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    ffi::OsStr,
    fmt::Display,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

/// How long a page stays on screen before it opens: one scrolled past opens nothing. One that lies
/// still for a third of that opens at once, as in a chat that was opened there.
pub(super) const SETTLE: Duration = Duration::from_millis(120);
const LOOKS: u32 = 3;
/// How long a press on what stands for a page waits for it: later the reader has given up on it.
const PRESSED: Duration = Duration::from_secs(5);
/// How high a visual is until its page has told.
const HEIGHT: f32 = 96.;
/// A page whose browser ends opens again by itself, but not when it ends again this soon.
const ENDS_AGAIN: Duration = Duration::from_secs(30);

/// What the app's own page shows (native/web/src/app.ts).
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Content {
    /// A visual of a reply, as high as what it shows. It reaches no network.
    Visual { source: String },
    /// An artifact's page, whose scripts may load from the hosts its policy names, or a visual
    /// opened large. `scroll` is where the reader left it.
    Artifact {
        source: String,
        visual: bool,
        scroll: Vec<Value>,
    },
    /// A screen, whose calls come as `PageEvent::Screen`.
    Screen {
        source: String,
        screen: Named,
        values: Value,
        shell: String,
    },
    /// A 3D model. In a chat the wheel zooms it only while the reader works with its card
    /// (`WebPage::change`).
    Model {
        name: String,
        format: String,
        url: String,
        lighting: String,
        chat: bool,
        #[serde(flatten)]
        left: Left,
    },
    /// Pictures of a 3D model from around it, `side` pixels each way, which it tells and never shows
    /// (unseen.rs).
    Views {
        format: String,
        url: String,
        count: usize,
        side: u32,
    },
    /// A video in the browser's own player, from `time` on, where it had `ended` or not.
    Video {
        name: String,
        url: String,
        time: f64,
        ended: bool,
    },
    /// A sound, which the window draws the controls of.
    Audio {
        name: String,
        url: String,
        time: f64,
        ended: bool,
    },
}

/// Where the reader left a 3D model, for one that opens again to go on from there.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Left {
    /// `CameraView` in src/lib/model-scene.ts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera: Option<Value>,
    /// Which of its animations, and whether it plays: as the system asks until someone says.
    pub clip: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub playing: Option<bool>,
    /// How far that animation had run, in seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Named {
    pub id: String,
    pub title: String,
}

/// A page of a site, as claude.ai's artifacts are, in a browser profile of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    pub url: String,
    /// The folder that keeps the profile, with the sign-in in it.
    pub profile: PathBuf,
}

impl Site {
    /// Whose session its profile keeps.
    pub fn account(&self) -> &str {
        let folder = self.profile.file_name();
        folder.and_then(OsStr::to_str).unwrap_or_default()
    }

    /// What its address calls it.
    pub fn name(&self) -> &str {
        self.url.rsplit('/').next().unwrap_or_default()
    }
}

#[derive(Clone, Debug)]
pub enum Source {
    App(Content),
    Site(Site),
}

impl Source {
    /// Whether it is as high as what it shows, rather than as what holds it.
    pub fn sizes_itself(&self) -> bool {
        matches!(self, Self::App(Content::Visual { .. }))
    }
}

/// What a page tells the window that shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum PageEvent {
    /// Another height, for a visual.
    Height(Pixels),
    /// Where the reader scrolled an artifact.
    Scrolled(Vec<Value>),
    /// A call of a screen's, answered with `WebPage::answer`.
    Screen(Value),
    /// How a model's or a player's page stands, where the reader moved a model's camera, or that
    /// Escape was pressed in any (`is_escape`).
    Status(Value),
    /// A turn of the wheel the page left, in the window's pixels.
    WheelLeft { x: Pixels, y: Pixels },
}

impl PageEvent {
    /// Whether Escape was pressed in the page, which had no use for it.
    pub fn is_escape(&self) -> bool {
        matches!(self, Self::Status(said) if said["type"] == "escape")
    }
}

/// How a page stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Phase {
    /// No live view stands behind it.
    #[default]
    Closed,
    /// It loads.
    Opening,
    /// It shows its content.
    Shown,
    Failed(SharedString),
}

/// A picture of a page, as a file, and as the window draws it while something lays the page out.
struct Still {
    file: Arc<Vec<u8>>,
    /// How many of its rows the page has, where it goes on below it.
    rows: Option<u32>,
    picture: Option<Arc<Picture>>,
}

pub struct WebPage {
    source: Source,
    phase: Phase,
    live: Option<Rc<dyn Live>>,
    view: Option<NativeView>,
    /// The window both are in.
    window: Option<AnyWindowHandle>,
    /// Where Tab enters it from the window.
    entry: FocusHandle,
    /// Its last picture, over the live view wherever that shows nothing yet or cannot be drawn
    /// over.
    still: Option<Still>,
    /// The still covers a live view, which something blurs.
    covered: bool,
    /// Its live view is being pictured, and has to show what it shows until then.
    pictured: bool,
    /// How high a visual is, once its page has told.
    height: Option<f32>,
    /// How many elements lay it out: two in the frame it goes from one place to another, where it
    /// goes on showing.
    places: usize,
    /// The window those are in.
    laid_in: Option<AnyWindowHandle>,
    on_screen: bool,
    /// Where an element last laid it out.
    pub(super) lies: Cell<Bounds<Pixels>>,
    /// When it last came on screen or left it, or its reader came near it.
    seen: Instant,
    /// The reader's press on what stands for it, which goes on to the page once that is there.
    pressed: Option<Pressed>,
    /// The reader worked in it, so that it has a state to lose.
    touched: bool,
    /// It plays a video or a sound, which goes on out of sight.
    playing: bool,
    /// When the browser behind it last ended by itself.
    ended: Option<Instant>,
    /// The look its page was told.
    look: Option<Value>,
    /// What names its picture among those of the pages the chats have.
    looks: Option<Looks>,
    /// What the window has around it.
    surface: Hsla,
    scale: f32,
    settling: Option<Task<()>>,
    hearing: Option<Task<()>>,
}

/// A press on what stands for a page.
struct Pressed {
    /// Where, from the page's corner.
    at: Point<Pixels>,
    when: Instant,
    /// The reader pressed something else since.
    left: bool,
}

impl EventEmitter<PageEvent> for WebPage {}

impl WebPage {
    pub fn new(source: Source, cx: &mut App) -> Entity<Self> {
        let seen = cx.background_executor().now();
        // The window has the controls of a sound: its page shows nothing.
        let shows = !matches!(source, Source::App(Content::Audio { .. }));
        let entry = cx.focus_handle().tab_stop(shows);
        let page = cx.new(|cx| {
            cx.on_release(|page: &mut Self, cx| page.let_go(cx))
                .detach();
            Self {
                source,
                phase: Phase::default(),
                live: None,
                view: None,
                window: None,
                entry,
                still: None,
                covered: false,
                pictured: false,
                height: None,
                places: 0,
                laid_in: None,
                on_screen: false,
                lies: Cell::default(),
                seen,
                pressed: None,
                touched: false,
                playing: false,
                ended: None,
                look: None,
                looks: None,
                surface: Hsla::default(),
                scale: 1.,
                settling: None,
                hearing: None,
            }
        });
        Pool::add(&page, cx);
        page
    }

    pub fn source(&self) -> &Source {
        &self.source
    }

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    /// How high a visual is, in the window's pixels.
    pub fn height(&self) -> Pixels {
        px(self.height.unwrap_or(HEIGHT))
    }

    /// Writes down what a site's page did, for whoever looks for why it stayed empty.
    fn note(&self, what: impl Display) {
        if let Source::Site(site) = &self.source {
            journal::note(site, what);
        }
    }

    /// Whether a live view stands behind it.
    pub fn is_live(&self) -> bool {
        self.live.is_some()
    }

    pub fn is_on_screen(&self) -> bool {
        self.on_screen
    }

    /// Whether something of it shows: the page itself, or its last picture.
    pub fn stands(&self) -> bool {
        self.phase == Phase::Shown || self.still().is_some()
    }

    /// Whether its live view must stay out of sight too: while it plays, and for a screen's page or a
    /// site's, which go on as the user left them for as long as something keeps them.
    pub(super) fn stays(&self) -> bool {
        let source = &self.source;
        self.playing
            || matches!(
                source,
                Source::Site(_) | Source::App(Content::Screen { .. })
            )
    }

    /// Whether another page can have its live view, which lives in `window` if any is named: the
    /// view is out of sight, and what it showed was pictured.
    pub(super) fn rests(&self, window: Option<AnyWindowHandle>) -> bool {
        let here = window.is_none_or(|window| self.window == Some(window));
        here && self.is_live() && !self.on_screen && !self.pictured && !self.stays()
    }

    pub(super) fn touched(&self) -> bool {
        self.touched
    }

    pub(super) fn seen(&self) -> Instant {
        self.seen
    }

    pub(super) fn view(&self) -> Option<NativeView> {
        self.view.clone()
    }

    pub(super) fn entry(&self) -> &FocusHandle {
        &self.entry
    }

    /// Has its picture kept as that of the page `looks` names, for what lists it.
    pub fn known_as(&mut self, looks: Looks) {
        self.looks = Some(looks);
    }

    /// Its last picture, while that is what shows.
    pub(super) fn still(&self) -> Option<Arc<Picture>> {
        let live = self.phase == Phase::Shown && !self.covered;
        let still = self.still.as_ref().filter(|_| !live)?;
        still.picture.clone()
    }

    /// Tells its page something of its own kind: a model's or a player's controls.
    pub fn send(&self, message: &Value) {
        if let Some(live) = &self.live {
            live.send(message);
        }
    }

    /// Changes how a model shows, and has it start so once it opens again: `lighting`, `clip`,
    /// `playing`, `camera` or `engaged`, as native/web/src/app.ts names them.
    pub fn change(&mut self, message: &Value) {
        if let Source::App(Content::Model {
            lighting,
            chat,
            left,
            ..
        }) = &mut self.source
        {
            match message["type"].as_str().unwrap_or_default() {
                "lighting" => {
                    lighting.clear();
                    lighting.push_str(message["lighting"].as_str().unwrap_or_default());
                }
                "clip" => {
                    left.clip = message["clip"].as_u64().unwrap_or_default() as usize;
                    left.time = None;
                }
                "playing" => left.playing = message["playing"].as_bool(),
                "camera" => left.camera = Some(message["camera"].clone()),
                "engaged" => *chat = message["engaged"] != true,
                _ => {}
            }
        }
        self.send(message);
    }

    /// Has a screen's page find `values` as those it keeps, where it opens again by itself.
    pub fn keep_values(&mut self, kept: Value) {
        if let Source::App(Content::Screen { values, .. }) = &mut self.source {
            *values = kept;
        }
    }

    /// Answers a call of its screen's.
    pub fn answer(&self, id: &Value, result: Result<Value, String>) {
        let mut answer = json!({ "type": "answer", "id": id, "ok": result.is_ok() });
        match result {
            Ok(value) => answer["value"] = value,
            Err(error) => answer["error"] = error.into(),
        }
        self.send(&answer);
    }

    /// Loads it again from the start. A site's page stays until it has come again, as in a browser.
    pub fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.source, Source::Site(_))
            && self.phase == Phase::Shown
            && let Some(live) = &self.live
        {
            return live.load_again();
        }
        self.close(cx);
        self.let_go_of_still(cx);
        self.phase = Phase::Closed;
        if self.on_screen {
            self.open(window, cx);
        }
        cx.notify();
    }

    /// An element of `window` lays it out.
    fn come(&mut self, window: AnyWindowHandle, cx: &mut Context<Self>) {
        if self
            .laid_in
            .replace(window)
            .is_some_and(|last| last != window)
        {
            // The window that showed it is gone, with what of it was there, and told nothing of it.
            self.places = 0;
            self.on_screen = false;
            self.settling = None;
            self.close(cx);
        }
        self.places += 1;
    }

    /// An element that laid it out went.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.places -= 1;
        if self.places > 0 {
            return;
        }
        self.place(false, window, cx);
        if let Some(picture) = self.still.as_mut().and_then(|still| still.picture.take()) {
            picture.let_go(cx);
        }
    }

    /// The element that shows it is on screen, or has left it.
    pub(super) fn place(&mut self, on_screen: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.on_screen == on_screen {
            return;
        }
        self.on_screen = on_screen;
        self.note(match on_screen {
            true => "on screen",
            false => "out of sight",
        });
        self.seen = cx.background_executor().now();
        if on_screen {
            if let Some(live) = &self.live {
                live.show(true);
            } else if !matches!(self.phase, Phase::Failed(_)) {
                let mut lay = self.lies.get();
                self.settling = Some(cx.spawn_in(window, async move |page, cx| {
                    for _ in 0..LOOKS {
                        cx.background_executor().timer(SETTLE / LOOKS).await;
                        let lies = page.read_with(cx, |page, _| page.lies.get());
                        let Ok(lies) = lies else { return };
                        if std::mem::replace(&mut lay, lies) == lies {
                            break;
                        }
                    }
                    let _ = page.update_in(cx, |page, window, cx| {
                        if page.on_screen && page.live.is_none() {
                            page.open(window, cx);
                        }
                    });
                }));
            }
        } else {
            self.settling = None;
            self.pressed = None;
            self.rest(window, cx);
        }
        Pool::balance(cx);
        cx.notify();
    }

    /// Opens it before its reader comes to it, `size` large on `surface`, so that it shows from the
    /// frame that brings it on screen: one beside the view, which rests once it has drawn. Answers
    /// whether it is there or comes, and no for one on screen by now.
    pub fn get_ready(
        &mut self,
        size: Size<Pixels>,
        surface: Hsla,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.on_screen || matches!(self.phase, Phase::Failed(_)) {
            return false;
        }
        // Of those that rest it is the last another page takes the view of.
        self.seen = cx.background_executor().now();
        if self.live.is_none() {
            self.surface = surface;
            self.open(window, cx);
            if let Some(live) = &self.live {
                let whole = |side: Pixels| (side.as_f32() * self.scale).round() as i32;
                live.room((whole(size.width), whole(size.height)));
            }
        }
        self.is_live()
    }

    /// The reader pressed what stands for it, `at` from its corner. The press is the page's, once that
    /// is there, which it hurries.
    pub(super) fn press(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.pressed = Some(Pressed {
            at,
            when: cx.background_executor().now(),
            left: false,
        });
        if self.live.is_none() && self.on_screen {
            self.settling = None;
            self.open(window, cx);
        }
        // The keyboard goes with the press, as in a browser, and never after it: once the page is there
        // its reader may have it elsewhere.
        self.focus(window, cx);
        cx.notify();
    }

    /// Whether the video it shows plays, and the second that is at, by its own word.
    #[cfg(feature = "checks")]
    pub(super) fn film(&self) -> Option<(bool, f64)> {
        match &self.source {
            Source::App(Content::Video { time, .. }) => Some((self.playing, *time)),
            _ => None,
        }
    }

    /// A press waits for its page.
    pub(super) fn is_pressed(&self) -> bool {
        self.pressed.is_some()
    }

    /// The reader pressed something else in the window.
    pub(super) fn press_elsewhere(&mut self) {
        if let Some(pressed) = &mut self.pressed {
            pressed.left = true;
        }
    }

    /// Nothing comes of a press any more.
    pub(super) fn forget_press(&mut self) {
        self.pressed = None;
    }

    /// Does what was pressed, now that the page is there. A reader who went on to something else, by
    /// another press or with the keyboard, keeps that: pressing the page would bring the keyboard back to
    /// it. A video they asked for plays all the same, and any other page is left alone. What a dialog
    /// covers by now takes no press at all.
    fn take_press(&mut self, window: &Window, cx: &App) {
        let now = cx.background_executor().now();
        let Some(Pressed { at, when, left }) = self.pressed.take() else {
            return;
        };
        if now.saturating_duration_since(when) >= PRESSED || ui::is_covered(&self.entry, window, cx)
        {
            return;
        }
        if !left && self.has_focus(window, cx) {
            if let Some(live) = &self.live {
                live.press(at);
            }
        } else if matches!(self.source, Source::App(Content::Video { .. })) {
            self.send(&json!({ "type": "playing", "playing": true }));
        }
    }

    /// Whether what stands for it takes a press for it: its last picture, or for a video, which one
    /// asks to play wherever one presses it, also the room it comes into.
    pub(super) fn takes_presses(&self) -> bool {
        let video = matches!(self.source, Source::App(Content::Video { .. }));
        match self.phase {
            Phase::Closed | Phase::Opening => video || self.still().is_some(),
            Phase::Shown | Phase::Failed(_) => false,
        }
    }

    /// Lets a live view nobody sees rest, once its picture was taken, which stands for it until it
    /// shows again.
    fn rest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A model says where it is, to go on from there should another page take its view.
        if matches!(self.source, Source::App(Content::Model { .. })) {
            self.send(&json!({ "type": "leaves" }));
        }
        self.take_still(window, cx, |page, _, _| {
            if !page.on_screen
                && let Some(live) = &page.live
            {
                live.show(page.playing);
            }
        });
    }

    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if Pool::is_idle(cx) {
            return;
        }
        let (told, mut heard) = mpsc::unbounded();
        self.scale = window.scale_factor();
        let opening = Opening {
            source: &self.source,
            scale: self.scale,
            surface: self.surface.into(),
            told,
        };
        self.look = None;
        let opened = match Pool::take(&self.source, cx.entity_id(), window, cx) {
            Some(live) => {
                // It shows once it has what to show (`show_content`): waking one that slept takes the
                // browser a while, which all that is asked of it after that waits for.
                live.hand_over(&self.source, opening.told);
                live.scale(self.scale);
                live.surface(opening.surface);
                Ok(live)
            }
            None => Pool::browser(cx).open(opening, window, cx),
        };
        match opened {
            Ok(live) => {
                let view = live.view();
                view.set_background(self.surface, cx);
                // What the window's own keys do, whatever has the keyboard.
                view.reserve_action::<ReloadWindow>();
                view.reserve_action::<ZoomIn>();
                view.reserve_action::<ZoomOut>();
                view.reserve_action::<ZoomReset>();
                view.reserve_action::<keys::Pressed>();
                view.reserve_action::<FindNext>();
                view.reserve_action::<FindPrevious>();
                let writes = Rc::downgrade(&live);
                view.own_keys(move |key, cx| {
                    let writes = writes.upgrade().is_some_and(|live| live.writes(key));
                    writes || keys::is_for_a_message(key, cx)
                });
                self.view = Some(view);
                self.live = Some(live);
                self.window = Some(window.window_handle());
                self.phase = Phase::Opening;
                let here = window.window_handle();
                self.hearing = Some(cx.spawn(async move |page, cx| {
                    while let Some(told) = heard.next().await {
                        let hears =
                            |page: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                                page.hear(told, window, cx);
                            };
                        if Self::update_at(&page, here, cx, hears).is_err() {
                            break;
                        }
                    }
                }));
            }
            Err(error) => self.phase = Phase::Failed(format!("{error:#}").into()),
        }
        Pool::balance(cx);
        cx.notify();
    }

    /// Changes `page`, whose view is in `window`. GPUI knows the window of what it drew alone, and a page
    /// may be ready before it was ever drawn.
    fn update_at(
        page: &WeakEntity<Self>,
        window: AnyWindowHandle,
        cx: &mut AsyncApp,
        change: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>),
    ) -> anyhow::Result<()> {
        window.update(cx, |_, window, cx| {
            page.update(cx, |page, cx| change(page, window, cx))
        })?
    }

    /// Hands the live view on to the next page that opens.
    fn let_go(&mut self, cx: &mut App) {
        self.hearing = None;
        self.view = None;
        if let (Some(live), Some(window)) = (self.live.take(), self.window)
            && matches!(self.source, Source::App(_))
        {
            Pool::give_back(live, window, cx);
        }
    }

    /// Lets the live view go. What it last showed stays, as a still.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.let_go(cx);
        self.covered = false;
        self.touched = false;
        self.pressed = None;
        self.playing = false;
        if !matches!(self.phase, Phase::Failed(_)) {
            self.phase = Phase::Closed;
        }
        cx.notify();
    }

    fn fail(&mut self, reason: impl Into<SharedString>, cx: &mut Context<Self>) {
        let reason = reason.into();
        self.note(format_args!("the panel says {reason:?}"));
        self.live = None;
        self.close(cx);
        self.phase = Phase::Failed(reason);
        Pool::balance(cx);
    }

    fn hear(&mut self, told: Told, window: &mut Window, cx: &mut Context<Self>) {
        match told {
            Told::Ready => {
                self.keep_keyboard(window, cx);
                self.show_content(cx);
            }
            Told::Shown => {
                self.phase = Phase::Shown;
                if !self.covered {
                    self.let_go_of_still(cx);
                }
                self.look_behind(window, cx);
                if !self.on_screen {
                    // It got ready beside the view, or left it as it opened.
                    self.rest(window, cx);
                }
                self.keep_keyboard(window, cx);
                self.take_press(window, cx);
                cx.notify();
            }
            Told::Failed(reason) => self.fail(reason, cx),
            Told::Ended => {
                let now = cx.background_executor().now();
                let last = self.ended.replace(now);
                // Nothing more comes of it.
                self.live = None;
                if last.is_some_and(|last| now.saturating_duration_since(last) < ENDS_AGAIN) {
                    return self.fail("This page stopped.", cx);
                }
                self.close(cx);
                if self.on_screen {
                    self.open(window, cx);
                }
            }
            Told::WheelLeft { x, y } => cx.emit(PageEvent::WheelLeft { x: px(x), y: px(y) }),
            Told::Touched => self.touched = true,
            Told::LeftByTab { back: false } => window.focus_next(cx),
            Told::LeftByTab { back: true } => {
                // What comes before it is before where Tab enters it.
                self.entry.focus(window, cx);
                window.focus_prev(cx);
            }
            Told::Said(said) => self.said(&said, window, cx),
        }
    }

    fn said(&mut self, said: &Value, window: &mut Window, cx: &mut Context<Self>) {
        match said["type"].as_str().unwrap_or_default() {
            "height" => {
                let Some(height) = said["height"].as_f64() else {
                    return;
                };
                let height = height as f32;
                if self.height != Some(height) {
                    self.height = Some(height);
                    cx.emit(PageEvent::Height(px(height)));
                    cx.notify();
                }
            }
            "scrolled" => {
                let places = said["places"].as_array().cloned().unwrap_or_default();
                // It opens there again after its live view went.
                if let Source::App(Content::Artifact { scroll, .. }) = &mut self.source {
                    scroll.clone_from(&places);
                }
                cx.emit(PageEvent::Scrolled(places));
            }
            "screen" => cx.emit(PageEvent::Screen(said["call"].clone())),
            "media" => {
                // A player goes on where it was.
                if let Source::App(
                    Content::Video { time, ended, .. } | Content::Audio { time, ended, .. },
                ) = &mut self.source
                {
                    *time = said["time"].as_f64().unwrap_or(*time);
                    *ended = said["ended"] == true;
                }
                let played = self.playing;
                self.playing = said["playing"] == true;
                if played && !self.playing && !self.on_screen {
                    self.rest(window, cx);
                    Pool::balance(cx);
                }
                cx.emit(PageEvent::Status(said.clone()));
            }
            "camera" => {
                if let Source::App(Content::Model { left, .. }) = &mut self.source {
                    left.camera = Some(said["camera"].clone());
                }
                cx.emit(PageEvent::Status(said.clone()));
            }
            "left" => {
                if let Source::App(Content::Model { left, .. }) = &mut self.source {
                    left.camera = Some(said["camera"].clone());
                    left.time = said["time"].as_f64();
                }
            }
            "model" | "escape" => cx.emit(PageEvent::Status(said.clone())),
            _ => {}
        }
    }

    fn show_content(&mut self, cx: &mut Context<Self>) {
        let Source::App(content) = &self.source else {
            return;
        };
        let look = look_of(self.surface, cx);
        let mut page = serde_json::to_value(content).unwrap_or_default();
        if self.source.sizes_itself() {
            page["height"] = self.height.into();
        }
        self.send(&json!({ "type": "show", "page": page, "look": look }));
        self.look = Some(look);
        if let Some(live) = &self.live {
            // A browser loads no video or sound for a page nobody could see.
            live.show(true);
        }
    }

    /// Follows another look, or another scale of the window, on what is `surface` around it.
    pub(super) fn follow(&mut self, scale: f32, surface: Hsla, cx: &mut Context<Self>) {
        let changed = std::mem::replace(&mut self.surface, surface) != surface;
        let Some(live) = &self.live else { return };
        if self.scale != scale {
            self.scale = scale;
            live.scale(scale);
        }
        if changed {
            live.surface(surface.into());
            if let Some(view) = &self.view {
                view.set_background(surface, cx);
            }
        }
        live.dark(cx.look().is_dark());
        let look = look_of(surface, cx);
        if self.look.as_ref().is_some_and(|told| *told != look) {
            live.send(&json!({ "type": "look", "look": look }));
            self.look = Some(look);
        }
    }

    /// The window moved on the display.
    pub(super) fn moved(&self) {
        if let Some(live) = &self.live {
            live.moved();
        }
    }

    /// Lets a still take the live view's place while something the window drew over it blurs what
    /// lies beneath, and gives the place back after.
    pub(super) fn look_behind(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_blurred(window) {
            if std::mem::take(&mut self.covered) {
                self.note("no longer covered");
                self.let_go_of_still(cx);
                cx.notify();
            }
            return;
        }
        if self.phase != Phase::Shown || self.covered {
            return;
        }
        self.take_still(window, cx, |page, window, cx| {
            page.covered = page.live.is_some() && page.is_blurred(window);
            if page.covered {
                page.note("covered: its picture stands for it");
            }
            if !page.covered && page.on_screen {
                page.let_go_of_still(cx);
            }
        });
    }

    fn is_blurred(&self, window: &Window) -> bool {
        let view = self.view.as_ref();
        view.is_some_and(|view| view.is_behind_blur(window))
    }

    /// Its picture is no longer needed while the live view shows.
    fn let_go_of_still(&mut self, cx: &mut Context<Self>) {
        if let Some(picture) = self.still.take().and_then(|still| still.picture) {
            picture.let_go(cx);
        }
    }

    /// Takes a picture of what it shows now, then does `then`.
    fn take_still(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let live = self.live.clone().filter(|_| self.phase == Phase::Shown);
        let Some(live) = live else {
            return then(self, window, cx);
        };
        let (take, taken) = futures::channel::oneshot::channel();
        live.picture(Box::new(move |picture| {
            let _ = take.send(picture);
        }));
        self.pictured = true;
        let sizes_itself = self.source.sizes_itself();
        let rows = sizes_itself.then(|| (self.height().as_f32() * self.scale).round() as u32);
        let here = window.window_handle();
        let looks = self.looks.clone();
        cx.spawn(async move |page, cx| {
            let file = taken.await.ok().flatten().map(Arc::new);
            // The view can serve another page from here on.
            let _ = page.update(cx, |page, cx| {
                page.pictured = false;
                Pool::balance(cx);
                if let (Some(looks), Some(file)) = (looks, &file) {
                    looked::keep(looks, file.clone(), cx);
                }
            });
            let still = match file {
                Some(file) => {
                    let read = file.clone();
                    let picture = cx
                        .background_spawn(async move { Picture::read(&read, rows) })
                        .await;
                    Some(Still {
                        file,
                        rows,
                        picture,
                    })
                }
                None => None,
            };
            let _ = Self::update_at(&page, here, cx, |page, window, cx| {
                if let Some(still) = still {
                    page.let_go_of_still(cx);
                    page.still = Some(still);
                }
                then(page, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Reads the picture of a page that was out of the way.
    fn draw_still(&mut self, cx: &mut Context<Self>) {
        let still = self.still.as_ref().filter(|still| still.picture.is_none());
        let Some((file, rows)) = still.map(|still| (still.file.clone(), still.rows)) else {
            return;
        };
        cx.spawn(async move |page, cx| {
            let read = file.clone();
            let picture = cx
                .background_spawn(async move { Picture::read(&read, rows) })
                .await;
            let _ = page.update(cx, |page, cx| {
                if let Some(still) = &mut page.still
                    && page.places > 0
                    && Arc::ptr_eq(&still.file, &file)
                {
                    still.picture = picture;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Whether the keyboard is in it.
    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        let view = self.view.as_ref();
        view.is_some_and(|view| view.focus_handle(cx).is_focused(window))
    }

    /// Gives the keyboard to a view that was not made yet as the window moved it there, unless its reader
    /// has it elsewhere by now.
    fn keep_keyboard(&self, window: &Window, cx: &App) {
        if let Some(live) = self.live.as_ref().filter(|_| self.has_focus(window, cx)) {
            live.take_keyboard();
        }
    }

    /// Moves the keyboard into it.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        if let Some(view) = &self.view {
            window.focus(&view.focus_handle(cx), cx);
        }
    }

    /// Tab came to it: the keyboard goes on to its first element, or its last.
    pub(super) fn enter(&self, window: &mut Window, cx: &mut App) {
        if let (Some(live), Some(view)) = (&self.live, &self.view) {
            let back = window.modifiers().shift;
            view.enter(back, window, cx);
            live.enter(back);
        }
    }

    /// Takes back what was written in it last, or with `again` writes it once more.
    pub(super) fn undo(&self, again: bool) {
        if let Some(live) = &self.live {
            live.undo(again);
        }
    }
}

/// A page's place in the window, for as long as an element lays it out there.
pub(super) struct Place {
    _follows: [Subscription; 2],
}

impl Place {
    pub(super) fn new(page: &Entity<WebPage>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let entry = page.read(cx).entry().clone();
        let entered = page.downgrade();
        let left = page.downgrade();
        let here = window.window_handle();
        page.update(cx, |page, cx| page.come(here, cx));
        let laid_out = page.clone();
        window.defer(cx, move |_, cx| {
            laid_out.update(cx, |page, cx| page.draw_still(cx));
        });
        cx.on_release_in(window, move |_, window, cx| {
            let _ = left.update(cx, |page, cx| page.leave(window, cx));
        })
        .detach();
        let moved = page.downgrade();
        Self {
            _follows: [
                cx.on_focus(&entry, window, move |_, window, cx| {
                    if let Some(page) = entered.upgrade() {
                        page.update(cx, |page, cx| page.enter(window, cx));
                    }
                }),
                cx.observe_window_bounds(window, move |_, _, cx| {
                    let _ = moved.read_with(cx, |page, _| page.moved());
                }),
            ],
        }
    }
}

/// What the kit of screens and visuals draws with (src/lib/kit), of the values the window's own sheets
/// go by. Its letters come with the settings, whose fonts a page gets as data.
const KIT: [&str; 50] = [
    "--bg",
    "--surface-1",
    "--surface-2",
    "--surface-3",
    "--surface-overlay",
    "--hover",
    "--active",
    "--selected",
    "--input-bg",
    "--border",
    "--border-strong",
    "--border-hover",
    "--text",
    "--text-secondary",
    "--text-muted",
    "--text-faint",
    "--accent",
    "--accent-hover",
    "--accent-fg",
    "--accent-strong",
    "--accent-text",
    "--accent-soft",
    "--accent-soft-hover",
    "--accent-border",
    "--focus-ring",
    "--success",
    "--warning",
    "--danger",
    "--danger-solid",
    "--info",
    "--pace-good",
    "--pace-steady",
    "--pace-watch",
    "--pace-danger",
    "--c-work",
    "--c-done",
    "--meter-track",
    "--code-bg",
    "--scrollbar",
    "--shadow-lg",
    "--fs",
    "--fs-s",
    "--fs-xs",
    "--code-fs",
    "--r1",
    "--r2",
    "--r3",
    "--pill",
    "--dot",
    "--liga",
];

/// The look as pages are told it, and what it was worked out from: they ask at every frame.
struct Worked {
    own: Rc<Arranged>,
    themes: Rc<Vec<Theme>>,
    mode: look::Mode,
    told: Value,
}

thread_local! {
    static WORKED: RefCell<Option<Worked>> = const { RefCell::new(None) };
}

/// The look its own page works out what it shows from (native/web/src/app.ts).
pub(super) fn look_of(surface: Hsla, cx: &App) -> Value {
    let (own, themes, mode) = (cx.own(), look::themes(cx), look::mode(cx));
    let mut told = WORKED.with_borrow_mut(|worked| {
        let known = worked.as_ref().filter(|known| {
            known.mode == mode && Rc::ptr_eq(&known.own, &own) && Rc::ptr_eq(&known.themes, &themes)
        });
        if let Some(known) = known {
            return known.told.clone();
        }
        let values = vars::values(&own, mode, &themes).into_iter();
        let values: serde_json::Map<String, Value> = values
            .filter(|(name, _)| KIT.contains(&name.as_str()))
            .map(|(name, value)| (name, value.into()))
            .collect();
        let told = json!({
            "appearance": look::settings(cx).text(),
            "mode": match cx.look().mode {
                look::Mode::Dark => appearance::Preference::Dark.text(),
                look::Mode::Light => appearance::Preference::Light.text(),
            },
            "own": {
                "values": values,
                "pixels": own.is_pixels(),
                "lines": own.lines.word(),
                "still": own.motion == Motion::Off,
            },
        });
        *worked = Some(Worked {
            own,
            themes,
            mode,
            told: told.clone(),
        });
        told
    });
    let color = Rgba::from(surface);
    let [r, g, b] = [color.r, color.g, color.b].map(|value| (value * 255.).round());
    told["surface"] = format!("rgb({r} {g} {b})").into();
    told
}
