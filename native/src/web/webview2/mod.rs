//! Live pages on Windows: a WebView2 that draws into a DirectComposition visual beneath the
//! window's own drawing (visual hosting), instead of in a window of its own. GPUI shows, clips and
//! covers it like any element, and hands it the pointer, the cursor and the keyboard
//! (gpui_platform_windows' `WindowsNativeView`).
//!
//! What is here runs on the window's thread and never waits for a browser: the views themselves
//! (host.rs) have a thread of their own (thread.rs).
mod host;
mod thread;

use super::{
    browser::{Browser, Live, Opening, Taken, Told},
    files,
    page::Source,
    wheel::{Reach, Turn, Wheel},
};
use crate::{client::Client, look::HasLook, window::handle};
use anyhow::Context as _;
use futures::{
    StreamExt,
    channel::mpsc::{UnboundedSender, unbounded},
};
use gpui_kit::{App, AsyncApp, NativeView, Pixels, Point, Rgba, Window, point, px};
use gpui_platform_windows::{
    WindowsNativeView, WindowsNativeViewHost, WindowsNativeViewMouse, WindowsNativeViewPlace,
};
use host::{Host, Making, Target, Visual};
use serde_json::{Value, json};
use std::{
    cell::{Cell, OnceCell, RefCell},
    path::PathBuf,
    ptr::NonNull,
    rc::{Rc, Weak},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicIsize, Ordering},
        mpsc::SyncSender,
    },
    time::{Duration, Instant},
};
use thread::Thread;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MOVE_FOCUS_REASON_NEXT, COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS,
    COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
};
use windows::Win32::{
    Graphics::DirectComposition::IDCompositionVisual,
    UI::WindowsAndMessaging::{
        HCURSOR, IDC_ARROW, LoadCursorW, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEHWHEEL,
        WM_MOUSEMOVE, WM_MOUSEWHEEL,
    },
};

/// How long a view stays where it is before it is told where that is.
const RESTS: Duration = Duration::from_millis(100);
/// How long a view nobody sees goes on, for one that soon shows again or shows another page, and how
/// long no view may have moved by then. The browser gives a view's graphics memory back as it goes
/// to rest and takes it again as it wakes, for which the display shows frames late: while the
/// reader scrolls, none does either.
const LINGERS: Duration = Duration::from_millis(1000);
/// How high a view is at least whose page is as high as what it shows, in pixels at their usual
/// size. Each other size has the browser take its graphics memory anew.
const TALL: f32 = 400.;
/// `MK_CONTROL`, with which the wheel zooms.
const CTRL: u32 = 8;
/// `MK_LBUTTON`: the left button is down.
const LEFT: u32 = 1;

/// Opens pages in WebView2.
pub struct WebViews {
    client: Option<Client>,
    /// Started with the first page.
    thread: OnceCell<Thread>,
    opened: Cell<u64>,
    /// When any view last moved.
    stirred: Rc<Cell<Instant>>,
}

impl WebViews {
    pub fn new(client: Option<Client>) -> Self {
        Self {
            client,
            thread: OnceCell::new(),
            opened: Cell::new(0),
            stirred: Rc::new(Cell::new(Instant::now())),
        }
    }

    fn thread(&self) -> anyhow::Result<Thread> {
        if let Some(thread) = self.thread.get() {
            return Ok(thread.clone());
        }
        let thread = Thread::start()?;
        Ok(self.thread.get_or_init(|| thread).clone())
    }

    /// The folder of the app's own pages, apart from every site's.
    fn folder(&self) -> PathBuf {
        let data = self.client.as_ref();
        let data = data.and_then(|client| client.core()?.path().app_local_data_dir().ok());
        data.unwrap_or_else(|| std::env::temp_dir().join("agent-studio-pictures"))
            .join("web-views")
    }
}

/// What a view's thread and the window's both know of it.
#[derive(Default)]
struct Shared {
    /// The cursor the page asks for, or 0 until it names one.
    cursor: AtomicIsize,
    /// What a turn of the wheel would do.
    reach: Mutex<Reach>,
}

/// What a view tells the window it is in.
enum ForWindow {
    /// It asks for another cursor.
    Cursor,
    /// It took the keyboard.
    Focused,
    /// It draws into its visual from now on.
    Draws,
    /// A key pressed in it, as `WM_KEYDOWN` tells of one, before its page uses it. Answered with
    /// whether the window does.
    Key(u32, isize, SyncSender<bool>),
}

impl Browser for WebViews {
    fn open(
        &self,
        opening: Opening,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Rc<dyn Live>> {
        let native = handle::of(window).context("the window has no handle")?;
        let sizes_itself = opening.source.sizes_itself();
        let (folder, target) = match opening.source {
            Source::App(_) => {
                anyhow::ensure!(files::built(), "This build holds no web content.");
                (self.folder(), Target::App)
            }
            Source::Site(site) => (site.profile.clone(), Target::Site(site.clone())),
        };
        let thread = self.thread()?;
        let id = self.opened.get() + 1;
        self.opened.set(id);
        let shared = Arc::<Shared>::default();
        let (inside, mut heard) = unbounded();
        let dark = cx.look().is_dark();
        let front = Rc::new_cyclic(|own| Front {
            own: own.clone(),
            id,
            thread: thread.clone(),
            shared: shared.clone(),
            app: cx.to_async(),
            is_site: matches!(target, Target::Site(_)),
            told: RefCell::new(opening.told.clone()),
            turn: Cell::new(1),
            wheel: Wheel::default(),
            in_window: RefCell::default(),
            stirred: self.stirred.clone(),
            sizes_itself: Cell::new(sizes_itself),
            size: Cell::default(),
            place: Cell::new(None),
            moves: Cell::new(0),
            settling: Cell::new(false),
            scale: Cell::new(opening.scale),
            dark: Cell::new(dark),
            visible: Cell::new(true),
            awake: Cell::new(true),
            drowsy: Cell::new(false),
            touched: Cell::new(false),
        });
        let making = Making {
            id,
            window: native,
            target,
            folder,
            client: self.client.clone(),
            told: opening.told,
            inside,
            shared,
            scale: opening.scale,
            surface: opening.surface,
            dark,
        };
        let own = thread.clone();
        thread.run(move |views| {
            views.add(id, Host::new(making, own, views));
            if let Some(host) = views.get(id) {
                host.begin();
            }
        });
        // It goes when this does, whatever comes of the rest.
        let page = Page {
            front: front.clone(),
            view: OnceCell::new(),
        };
        let shown: Rc<dyn WindowsNativeView> = front.clone();
        // SAFETY: GPUI clones the `Rc` this points to before the call returns.
        let view = unsafe { NativeView::new(NonNull::from(&shown).cast(), window, cx) }?;
        let _ = page.view.set(view);
        let hears = Rc::downgrade(&front);
        cx.spawn(async move |_| {
            while let Some(said) = heard.next().await {
                let Some(front) = hears.upgrade() else { break };
                front.hear(said);
            }
        })
        .detach();
        Ok(Rc::new(page))
    }

    fn is_still(&self) -> bool {
        self.stirred.get().elapsed() >= LINGERS
    }
}

/// A live page, for as long as the window shows it.
struct Page {
    front: Rc<Front>,
    view: OnceCell<NativeView>,
}

impl Drop for Page {
    fn drop(&mut self) {
        let id = self.front.id;
        self.front.thread.run(move |views| views.close(id));
    }
}

impl Live for Page {
    fn hand_over(&self, source: &Source, told: UnboundedSender<Told>) {
        let front = &self.front;
        front.sizes_itself.set(source.sizes_itself());
        *front.told.borrow_mut() = told.clone();
        front.touched.set(false);
        front.turn.set(front.turn.get() + 1);
        let turn = front.turn.get();
        front.ask(move |host| host.hand_over(told, turn));
        // It may stand where the last page did, but as high as this one is.
        if let Some(place) = front.place.get() {
            front.resize(place.size);
        }
    }

    fn rest(&self) {
        // Awake as it is: a page of nothing draws nothing, and one that sleeps wakes slowly.
        self.send(&json!({ "type": "rest" }));
    }

    fn view(&self) -> NativeView {
        self.view.get().expect("set as it opened").clone()
    }

    fn send(&self, message: &Value) {
        let mut message = message.clone();
        if message["type"] == "show" {
            message["turn"] = self.front.turn.get().into();
        }
        self.front.ask(move |host| host.send(message.to_string()));
    }

    fn show(&self, visible: bool) {
        self.front.show(visible);
    }

    fn room(&self, size: (i32, i32)) {
        let front = &self.front;
        if front.place.get().is_none() {
            let origin = (0, 0);
            front
                .place
                .set(Some(WindowsNativeViewPlace { origin, size }));
        }
        front.resize(size);
    }

    fn press(&self, at: Point<Pixels>) {
        let scale = self.front.scale.get();
        let position = (
            (at.x.as_f32() * scale).round() as i32,
            (at.y.as_f32() * scale).round() as i32,
        );
        for (message, keys) in [(WM_MOUSEMOVE, 0), (WM_LBUTTONDOWN, LEFT), (WM_LBUTTONUP, 0)] {
            self.front.mouse(WindowsNativeViewMouse {
                message,
                keys,
                data: 0,
                position,
            });
        }
    }

    fn scale(&self, scale: f32) {
        if self.front.scale.replace(scale) != scale {
            self.front.size.set((0, 0));
        }
        self.front.ask(move |host| host.scale(scale));
    }

    fn surface(&self, color: Rgba) {
        self.front.ask(move |host| host.surface(color));
    }

    fn dark(&self, dark: bool) {
        if self.front.dark.replace(dark) != dark {
            self.front.ask(move |host| host.dark(dark));
        }
    }

    fn moved(&self) {
        self.front.ask(Host::window_moved);
    }

    fn picture(&self, taken: Taken) {
        self.front.ask(move |host| host.picture(taken));
    }

    fn enter(&self, back: bool) {
        self.front.ask(move |host| {
            host.move_focus(match back {
                true => COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS,
                false => COREWEBVIEW2_MOVE_FOCUS_REASON_NEXT,
            });
        });
    }

    fn take_keyboard(&self) {
        self.front.ask(Host::take_keyboard);
    }

    fn load_again(&self) {
        self.front.ask(Host::load_again);
    }
}

/// The window's side of a view.
struct Front {
    own: Weak<Front>,
    id: u64,
    thread: Thread,
    shared: Arc<Shared>,
    app: AsyncApp,
    is_site: bool,
    told: RefCell<UnboundedSender<Told>>,
    /// Which page it serves, of those it served one after another.
    turn: Cell<u64>,
    wheel: Wheel,
    in_window: RefCell<Option<WindowsNativeViewHost>>,
    stirred: Rc<Cell<Instant>>,
    /// Whether its page is as high as what it shows. The view may be higher, and shows no more.
    sizes_itself: Cell<bool>,
    /// How large the view was told to be.
    size: Cell<(i32, i32)>,
    place: Cell<Option<WindowsNativeViewPlace>>,
    /// How often it moved, and whether something waits for it to stop.
    moves: Cell<u64>,
    settling: Cell<bool>,
    scale: Cell<f32>,
    dark: Cell<bool>,
    visible: Cell<bool>,
    /// Whether the view was told that it is seen.
    awake: Cell<bool>,
    /// Whether something waits to let it rest.
    drowsy: Cell<bool>,
    touched: Cell<bool>,
}

impl Front {
    /// Has the view's own thread do something with it, unless it closed.
    fn ask(&self, act: impl FnOnce(&Host) + Send + 'static) {
        let id = self.id;
        self.thread.run(move |views| {
            if let Some(host) = views.get(id) {
                act(&host);
            }
        });
    }

    fn hear(&self, said: ForWindow) {
        let Some(window) = self.in_window.borrow().clone() else {
            return;
        };
        match said {
            ForWindow::Cursor => window.cursor_changed(),
            ForWindow::Focused => window.focused(),
            ForWindow::Draws => window.visual_changed(),
            ForWindow::Key(key, details, taken) => {
                let _ = taken.send(window.key_down(key, details));
            }
        }
    }

    /// Does something in a while, if the view still lives then.
    fn later(&self, after: Duration, act: impl FnOnce(&Self) + 'static) {
        let own = self.own.clone();
        self.app
            .spawn(async move |cx| {
                cx.background_executor().timer(after).await;
                if let Some(front) = own.upgrade() {
                    act(&front);
                }
            })
            .detach();
    }

    /// Lets it draw and run, or rest once nobody has seen it for a while and nothing moves.
    fn show(&self, visible: bool) {
        self.visible.set(visible);
        if !visible {
            if self.awake.get() && !self.drowsy.replace(true) {
                self.rest_in_quiet();
            }
        } else if !self.awake.replace(true) {
            self.ask(|host| host.show(true));
        }
    }

    fn rest_in_quiet(&self) {
        self.later(LINGERS, |front| {
            if !front.visible.get() && front.stirred.get().elapsed() < LINGERS {
                return front.rest_in_quiet();
            }
            front.drowsy.set(false);
            if !front.visible.get() && front.awake.replace(false) {
                front.ask(|host| host.show(false));
            }
        });
    }

    /// Where the pointer is in the window.
    fn in_window_at(&self, event: WindowsNativeViewMouse) -> Point<Pixels> {
        let (x, y) = self.place.get().map_or((0, 0), |place| place.origin);
        let scaled = |at: i32| px(at as f32 / self.scale.get());
        point(scaled(x + event.position.0), scaled(y + event.position.1))
    }

    fn tell_place(&self) {
        if let Some(place) = self.place.get() {
            let size = self.size.get();
            self.ask(move |host| host.placed(WindowsNativeViewPlace { size, ..place }));
        }
    }

    /// Makes room for a page `size` large, and says whether the view was told of another size.
    fn resize(&self, (width, height): (i32, i32)) -> bool {
        let height = match self.sizes_itself.get() {
            true => {
                let tall = (TALL * self.scale.get()) as i32;
                height.max(tall).max(self.size.get().1)
            }
            false => height,
        };
        let changed = self.size.replace((width, height)) != (width, height);
        if changed {
            self.tell_place();
        }
        changed
    }

    /// Tells the view where it is once it stopped moving: only what it opens beyond itself, such
    /// as a list to choose from, goes by that.
    fn tell_place_at_rest(&self, moves: u64) {
        self.settling.set(true);
        self.later(RESTS, move |front| {
            let now = front.moves.get();
            if now == moves {
                front.settling.set(false);
                front.tell_place();
            } else {
                front.tell_place_at_rest(now);
            }
        });
    }
}

impl WindowsNativeView for Front {
    fn attached(&self, host: WindowsNativeViewHost) {
        *self.in_window.borrow_mut() = Some(host);
    }

    fn set_visual(&self, visual: Option<&IDCompositionVisual>) {
        let visual = visual.cloned().map(Visual);
        self.ask(move |host| host.draw_into(visual));
    }

    fn placed(&self, place: Option<WindowsNativeViewPlace>) {
        let Some(now) = place else { return };
        self.stirred.set(Instant::now());
        self.place.set(place);
        self.moves.set(self.moves.get() + 1);
        if !self.resize(now.size) && !self.settling.get() {
            self.tell_place_at_rest(self.moves.get());
        }
    }

    fn mouse(&self, event: WindowsNativeViewMouse) -> bool {
        let turn = match (event.message, event.data > 0) {
            (WM_MOUSEWHEEL, true) => Some(Turn::Up),
            (WM_MOUSEWHEEL, false) => Some(Turn::Down),
            (WM_MOUSEHWHEEL, true) => Some(Turn::Right),
            (WM_MOUSEHWHEEL, false) => Some(Turn::Left),
            _ => None,
        };
        if let Some(turn) = turn
            && !self.is_site
        {
            let reach = self.shared.reach.lock();
            self.wheel
                .told(*reach.unwrap_or_else(PoisonError::into_inner));
            let zooms = event.keys & CTRL != 0;
            if !self
                .wheel
                .takes(turn, zooms, self.in_window_at(event), Instant::now())
            {
                return false;
            }
        }
        if event.message == WM_LBUTTONDOWN && !self.touched.replace(true) {
            let _ = self.told.borrow().unbounded_send(Told::Touched);
        }
        self.ask(move |host| host.mouse(event));
        true
    }

    fn focus(&self) {
        self.ask(|host| host.move_focus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC));
    }

    fn cursor(&self) -> Option<HCURSOR> {
        match self.shared.cursor.load(Ordering::Relaxed) {
            // SAFETY: the system's own arrow.
            0 => unsafe { LoadCursorW(None, IDC_ARROW) }.ok(),
            cursor => Some(HCURSOR(cursor as _)),
        }
    }
}
