//! A page of web content: what it shows, and what stands for it now, a live view, a still or
//! nothing yet.
use super::{
    browser::{Live, Opening, Told},
    pool::Pool,
};
use crate::{
    look::{self, HasLook, appearance},
    pictures::Picture,
    window::{ReloadWindow, ZoomIn, ZoomOut, ZoomReset},
};
use futures::{StreamExt, channel::mpsc};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    Hsla, NativeView, Pixels, Rgba, SharedString, Subscription, Task, Window, px,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

/// How long a page stays on screen before it opens: one scrolled past opens nothing.
pub(super) const SETTLE: Duration = Duration::from_millis(120);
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
    /// A 3D model. In a chat the wheel zooms it only while it has the keyboard.
    Model {
        name: String,
        format: String,
        url: String,
        lighting: String,
        chat: bool,
    },
    /// A video in the browser's own player, from `time` on.
    Video {
        name: String,
        url: String,
        time: f64,
    },
    /// A sound, which the window draws the controls of.
    Audio {
        name: String,
        url: String,
        time: f64,
    },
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
    /// How a model's or a player's page stands.
    Status(Value),
    /// A turn of the wheel the page left, in the window's pixels.
    WheelLeft { x: Pixels, y: Pixels },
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
    laid_out: bool,
    on_screen: bool,
    /// When it last came on screen or left it.
    seen: Instant,
    /// The reader worked in it, so that it has a state to lose.
    touched: bool,
    /// It plays a video or a sound, which goes on out of sight.
    playing: bool,
    /// When the browser behind it last ended by itself.
    ended: Option<Instant>,
    /// The look its page was told.
    look: Option<Value>,
    /// What the window has around it.
    surface: Hsla,
    scale: f32,
    settling: Option<Task<()>>,
    hearing: Option<Task<()>>,
}

impl EventEmitter<PageEvent> for WebPage {}

impl WebPage {
    pub fn new(source: Source, cx: &mut App) -> Entity<Self> {
        let seen = cx.background_executor().now();
        let entry = cx.focus_handle().tab_stop(true);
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
                laid_out: false,
                on_screen: false,
                seen,
                touched: false,
                playing: false,
                ended: None,
                look: None,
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

    /// Answers a call of its screen's.
    pub fn answer(&self, id: &Value, result: Result<Value, String>) {
        let mut answer = json!({ "type": "answer", "id": id, "ok": result.is_ok() });
        match result {
            Ok(value) => answer["value"] = value,
            Err(error) => answer["error"] = error.into(),
        }
        self.send(&answer);
    }

    /// Loads it again from the start.
    pub fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close(cx);
        self.let_go_of_still(cx);
        self.phase = Phase::Closed;
        if self.on_screen {
            self.open(window, cx);
        }
        cx.notify();
    }

    /// An element lays it out, or none does any more.
    pub(super) fn lay_out(&mut self, laid_out: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.laid_out = laid_out;
        if laid_out {
            self.draw_still(cx);
        } else {
            self.place(false, window, cx);
            if let Some(picture) = self.still.as_mut().and_then(|still| still.picture.take()) {
                picture.let_go(cx);
            }
        }
    }

    /// The element that shows it is on screen, or has left it.
    pub(super) fn place(&mut self, on_screen: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.on_screen == on_screen {
            return;
        }
        self.on_screen = on_screen;
        self.seen = cx.background_executor().now();
        if on_screen {
            if let Some(live) = &self.live {
                live.show(true);
            } else if !matches!(self.phase, Phase::Failed(_)) {
                self.settling = Some(cx.spawn_in(window, async move |page, cx| {
                    cx.background_executor().timer(SETTLE).await;
                    let _ = page.update_in(cx, |page, window, cx| {
                        if page.on_screen && page.live.is_none() {
                            page.open(window, cx);
                        }
                    });
                }));
            }
        } else {
            self.settling = None;
            self.rest(window, cx);
        }
        Pool::balance(cx);
        cx.notify();
    }

    /// Lets a live view nobody sees rest, once its picture was taken, which stands for it until it
    /// shows again.
    fn rest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take_still(window, cx, |page, _, _| {
            if !page.on_screen
                && !page.playing
                && let Some(live) = &page.live
            {
                live.show(false);
            }
        });
    }

    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
                live.hand_over(&self.source, opening.told);
                live.scale(self.scale);
                live.surface(opening.surface);
                live.show(true);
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
                self.view = Some(view);
                self.live = Some(live);
                self.window = Some(window.window_handle());
                self.phase = Phase::Opening;
                self.hearing = Some(cx.spawn_in(window, async move |page, cx| {
                    while let Some(told) = heard.next().await {
                        let heard = page.update_in(cx, |page, window, cx| {
                            page.hear(told, window, cx);
                        });
                        if heard.is_err() {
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
    pub(super) fn close(&mut self, cx: &mut Context<Self>) {
        self.let_go(cx);
        self.covered = false;
        self.touched = false;
        self.playing = false;
        if !matches!(self.phase, Phase::Failed(_)) {
            self.phase = Phase::Closed;
        }
        cx.notify();
    }

    fn fail(&mut self, reason: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.live = None;
        self.close(cx);
        self.phase = Phase::Failed(reason.into());
        Pool::balance(cx);
    }

    fn hear(&mut self, told: Told, window: &mut Window, cx: &mut Context<Self>) {
        match told {
            Told::Ready => self.show_content(cx),
            Told::Shown => {
                self.phase = Phase::Shown;
                if !self.covered {
                    self.let_go_of_still(cx);
                }
                self.look_behind(window, cx);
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
                if let Source::App(Content::Video { time, .. } | Content::Audio { time, .. }) =
                    &mut self.source
                {
                    *time = said["time"].as_f64().unwrap_or(*time);
                }
                let played = self.playing;
                self.playing = said["playing"] == true;
                if played && !self.playing && !self.on_screen {
                    self.rest(window, cx);
                    Pool::balance(cx);
                }
                cx.emit(PageEvent::Status(said.clone()));
            }
            "model" => cx.emit(PageEvent::Status(said.clone())),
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
    /// lies beneath, as a dialog does, and gives the place back after.
    pub(super) fn look_behind(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_blurred(window) {
            if std::mem::take(&mut self.covered) {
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
        cx.spawn_in(window, async move |page, cx| {
            let file = taken.await.ok().flatten().map(Arc::new);
            // The view can serve another page from here on.
            let _ = page.update(cx, |page, cx| {
                page.pictured = false;
                Pool::balance(cx);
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
            let _ = page.update_in(cx, |page, window, cx| {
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
                    && page.laid_out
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

    /// Moves the keyboard into it.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        if let Some(view) = &self.view {
            window.focus(&view.focus_handle(cx), cx);
        }
    }

    /// Tab came to it: the keyboard goes on to its first element, or its last.
    pub(super) fn enter(&self, window: &mut Window, cx: &mut App) {
        if let Some(live) = &self.live {
            self.focus(window, cx);
            live.enter(window.modifiers().shift);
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
        let laid_out = page.clone();
        window.defer(cx, move |window, cx| {
            laid_out.update(cx, |page, cx| page.lay_out(true, window, cx));
        });
        cx.on_release_in(window, move |_, window, cx| {
            let _ = left.update(cx, |page, cx| page.lay_out(false, window, cx));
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

/// The look its own page works out what it shows from (native/web/src/app.ts).
fn look_of(surface: Hsla, cx: &App) -> Value {
    let color = Rgba::from(surface);
    let [r, g, b] = [color.r, color.g, color.b].map(|value| (value * 255.).round());
    json!({
        "surface": format!("rgb({r} {g} {b})"),
        "appearance": look::settings(cx).text(),
        "mode": match cx.look().mode {
            look::Mode::Dark => appearance::Preference::Dark.text(),
            look::Mode::Light => appearance::Preference::Light.text(),
        },
    })
}
