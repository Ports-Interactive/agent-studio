//! Live pages on a Mac: a WKWebView beneath the window's own drawing, which GPUI shows, clips and covers like any
//! element. The system hands it the pointer, the wheel and the keyboard by itself, as GPUI says whose those are
//! (gpui_platform_macos' native views).
//!
//! WebKit takes calls on the window's thread alone, and keeps that waiting for nothing: a page runs in a process of
//! its own, which is asked by messages. Only the first view takes a while to make there, a quarter of a second and
//! more, for which one waits for the page that opens next (pool.rs), made while nobody is at the keyboard or the
//! pointer.
mod asks;
mod hears;
#[cfg(feature = "checks")]
mod played;
mod popup;
mod saves;
mod serves;
mod sieve;
mod view;

use super::{
    browser::{Browser, Live, Opening, Taken, Told},
    files, journal,
    page::{Site, Source},
    said::{self, Said},
    wheel::{Reach, Turn, Wheel},
};
use crate::{client::Client, frame::keys, look::HasLook};
use agent_studio_core::tool_output;
use anyhow::Context as _;
use block2::RcBlock;
use futures::channel::mpsc::UnboundedSender;
use gpui_kit::{App, AsyncApp, Keystroke, NativeView, Pixels, Point, Rgba, Window, point, px};
use hears::Hears;
use objc2::{
    AllocAnyThread, MainThreadMarker, MainThreadOnly, available, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObjectProtocol, ProtocolObject},
    sel,
};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization as _, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSBitmapImageFileType, NSBitmapImageRep, NSColor, NSEvent, NSEventModifierFlags, NSEventType,
    NSImage, NSView,
};
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{CGEventSource, CGEventSourceStateID, CGEventType, CGImage};
use objc2_foundation::{
    NSBundle, NSCopying as _, NSDictionary, NSError, NSMutableURLRequest, NSPoint, NSProcessInfo,
    NSRect, NSSize, NSString, NSURL, NSURLRequestCachePolicy, NSUUID, ns_string,
};
use objc2_web_kit::{
    WKAudiovisualMediaTypes, WKContentWorld, WKSnapshotConfiguration, WKUserContentController,
    WKUserScript, WKUserScriptInjectionTime, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore,
    WKWindowFeatures,
};
use popup::Popup;
use saves::Saves;
use serde_json::{Value, json};
use serves::{HOST, SCHEMES, Serves};
use std::{
    cell::{Cell, OnceCell, RefCell},
    fmt::Display,
    ptr::NonNull,
    rc::Rc,
    sync::OnceLock,
    time::{Duration, Instant},
};
use uuid::Uuid;
use view::View;

/// What runs inside the frames of visuals, artifacts and screens, with what an older WebKit lacks before it.
const INSIDE: &str = concat!(
    include_str!("../../../web/src/older.js"),
    include_str!("../../../web/src/inside.js")
);
/// How long no view may have moved, and nobody pressed, typed or pointed at anything, for a new one to be made, which
/// holds the window's thread for a moment.
const STILL: Duration = Duration::from_millis(1000);

/// Opens pages in WebKit.
pub struct WebViews {
    client: Option<Client>,
    /// What every view is made with, whatever it shows.
    common: OnceCell<Retained<WKWebViewConfiguration>>,
    /// The app's own pages keep nothing, all of them together.
    nothing: OnceCell<Retained<WKWebsiteDataStore>>,
    saves: OnceCell<Retained<Saves>>,
    opened: Cell<u64>,
    /// When any view last moved.
    stirred: Rc<Cell<Instant>>,
}

/// Whether this macOS keeps the sessions of several accounts apart.
pub fn keeps_sessions() -> bool {
    available!(macos = 14.0)
}

impl WebViews {
    pub fn new(client: Option<Client>, cx: &App) -> Self {
        if keeps_sessions() {
            let reads = cx.background_executor().spawn(async { as_safari() });
            reads.detach();
        }
        Self {
            client,
            common: OnceCell::new(),
            nothing: OnceCell::new(),
            saves: OnceCell::new(),
            opened: Cell::new(0),
            stirred: Rc::new(Cell::new(Instant::now())),
        }
    }

    /// Where a view keeps what its pages do: that of a site in the session of its account.
    fn store(
        &self,
        site: Option<&Site>,
        main: MainThreadMarker,
    ) -> anyhow::Result<Retained<WKWebsiteDataStore>> {
        let Some(site) = site else {
            // SAFETY: on the main thread.
            let nothing = || unsafe { WKWebsiteDataStore::nonPersistentDataStore(main) };
            return Ok(self.nothing.get_or_init(nothing).clone());
        };
        anyhow::ensure!(
            keeps_sessions(),
            "This page needs macOS 14 or later to show in Agent Studio."
        );
        // From its text: objc2 takes the call by its bytes for a wrong one, and ends a development build.
        let session = NSString::from_str(&session(site.account()).to_string());
        let session = NSUUID::from_string(&session).context("an account has no session")?;
        // SAFETY: on the main thread, on a macOS that has it.
        let store = unsafe { WKWebsiteDataStore::dataStoreForIdentifier(&session, main) };
        #[cfg(feature = "checks")]
        played::leads(&store);
        Ok(store)
    }

    /// What a view is made with. Beyond drawing its page may do little.
    fn configuration(
        &self,
        store: &WKWebsiteDataStore,
        parts: Option<(&Serves, &Hears)>,
        main: MainThreadMarker,
    ) -> Retained<WKWebViewConfiguration> {
        // A copy of one is of the same pool of processes, in which WebKit has the process of the next page wait. One
        // for each view held the window's thread for some 50 ms each time, until that had started.
        let own = self.common.get_or_init(|| common(main)).copy();
        // SAFETY: changes a copy of this function's own, on the main thread.
        unsafe {
            own.setWebsiteDataStore(store);
            // The copy has that of the others.
            let page = WKUserContentController::new(main);
            own.setUserContentController(&page);
            let Some((serves, hears)) = parts else {
                own.setApplicationNameForUserAgent(Some(&NSString::from_str(as_safari())));
                return own;
            };
            for scheme in SCHEMES {
                let scheme = NSString::from_str(scheme);
                let serves = ProtocolObject::from_ref(serves);
                own.setURLSchemeHandler_forURLScheme(Some(serves), &scheme);
            }
            let inside = WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
                WKUserScript::alloc(main),
                &NSString::from_str(INSIDE),
                WKUserScriptInjectionTime::AtDocumentStart,
                false,
            );
            page.addUserScript(&inside);
            page.addScriptMessageHandler_name(
                ProtocolObject::from_ref(hears),
                ns_string!("studio"),
            );
        }
        own
    }
}

/// What WebKit knows the session of `account` by: that account's own id, or for a name one made of it.
fn session(account: &str) -> Uuid {
    let own = Uuid::parse_str(account);
    let made = || Uuid::parse_str(&tool_output::key(account));
    own.or_else(|_| made()).unwrap_or_default()
}

/// How a page of a site is told which browser this is: as Safari tells it, whose WebKit draws both. By itself WebKit
/// names none, and sites turn that away, sign-ins among them. Read once, from Safari itself, as the app starts.
fn as_safari() -> &'static str {
    static SAYS: OnceLock<String> = OnceLock::new();
    SAYS.get_or_init(|| {
        let safari = NSBundle::bundleWithPath(ns_string!("/Applications/Safari.app"));
        let version = safari.and_then(|safari| {
            let key = ns_string!("CFBundleShortVersionString");
            let version = safari.objectForInfoDictionaryKey(key)?;
            Some(version.downcast::<NSString>().ok()?.to_string())
        });
        // Who took Safari away: it is as many as macOS from 26 on, and was three more before that.
        let version = version.unwrap_or_else(|| {
            let system = NSProcessInfo::processInfo().operatingSystemVersion();
            let major = system.majorVersion;
            format!("{}.0", if major < 26 { major + 3 } else { major })
        });
        format!("Version/{version} Safari/605.1.15")
    })
}

/// What every view is made with, whatever it shows.
fn common(main: MainThreadMarker) -> Retained<WKWebViewConfiguration> {
    // SAFETY: changes what this function made, on the main thread, by what this macOS has.
    unsafe {
        let own = WKWebViewConfiguration::new(main);
        // The button of a sound is the window's, and so no press in its page.
        own.setMediaTypesRequiringUserActionForPlayback(WKAudiovisualMediaTypes::None);
        // What the window has around the page shows until that has drawn something.
        if own.respondsToSelector(sel!(_setDrawsBackground:)) {
            let () = msg_send![&*own, _setDrawsBackground: false];
        }
        let may = own.preferences();
        // One that nobody clicked for.
        may.setJavaScriptCanOpenWindowsAutomatically(false);
        // As in the window around it, whatever takes a press takes the keyboard too.
        may.setTabFocusesLinks(true);
        if available!(macos = 12.3) {
            may.setElementFullscreenEnabled(true);
        }
        own
    }
}

impl Browser for WebViews {
    fn open(
        &self,
        opening: Opening,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Rc<dyn Live>> {
        let main = MainThreadMarker::new().context("no web view opens on this thread")?;
        let site = match opening.source {
            Source::App(_) => {
                anyhow::ensure!(files::built(), "This build holds no web content.");
                None
            }
            Source::Site(site) => Some(site.clone()),
        };
        let store = self.store(site.as_ref(), main)?;
        let id = self.opened.get() + 1;
        if self.opened.replace(id) == 0 {
            view::follow_strokes();
        }
        let app = cx.to_async();
        let saves = self.saves.get_or_init(|| Saves::new(app.clone(), main));
        let front = Rc::new_cyclic(|own| {
            let hears = Hears::new(own.clone(), saves.clone(), main);
            let serves = site
                .is_none()
                .then(|| Serves::new(self.client.clone(), app.clone(), main));
            let parts = serves.as_deref().map(|serves| (serves, &*hears));
            let with = self.configuration(&store, parts, main);
            let web = View::new(own.clone(), &with, main);
            // SAFETY: this keeps both for as long as the view, which does not.
            unsafe {
                web.setNavigationDelegate(Some(ProtocolObject::from_ref(&*hears)));
                web.setUIDelegate(Some(ProtocolObject::from_ref(&*hears)));
            }
            Front {
                id,
                app,
                site,
                web,
                _hears: hears,
                serves,
                shown: OnceCell::new(),
                holder: OnceCell::new(),
                popups: RefCell::default(),
                told: RefCell::new(opening.told),
                turn: Cell::new(1),
                ready: Cell::new(false),
                stands: Cell::new(false),
                waiting: RefCell::default(),
                wheel: Wheel::default(),
                stirred: self.stirred.clone(),
                scale: Cell::new(opening.scale),
                touched: Cell::new(false),
            }
        });
        let own = NonNull::from(&*front.web).cast();
        // SAFETY: a live view that is in no other yet, which GPUI keeps for as long as it has it.
        let shown = unsafe { NativeView::new(own, window, cx) }?;
        // What a page has no use for is not the window's: a key a game listens to writes nothing in the message box.
        shown.keep_keys(window);
        let _ = front.shown.set(shown);
        if let Some(holder) = holder_of(&front.web) {
            let _ = front.holder.set(holder);
        }
        front.scale(opening.scale);
        front.surface(opening.surface);
        front.dark(cx.look().is_dark());
        front.show(true);
        // With the next turn of the window's thread, which may show a frame before that: both hold it for a while.
        let loads = Rc::downgrade(&front);
        cx.spawn(async move |_| {
            if let Some(front) = loads.upgrade() {
                front.load();
            }
        })
        .detach();
        Ok(front)
    }

    fn is_still(&self) -> bool {
        self.stirred.get().elapsed() >= STILL && since_anybody() >= STILL.as_secs_f64()
    }
}

/// How long ago somebody last typed, pressed, scrolled or pointed, in seconds.
fn since_anybody() -> f64 {
    // `kCGAnyInputEventType`
    const ANY: CGEventType = CGEventType(u32::MAX);
    CGEventSource::seconds_since_last_event_type(CGEventSourceStateID::CombinedSessionState, ANY)
}

/// What holds `view`, once that is in a window.
fn holder_of(view: &NSView) -> Option<Retained<NSView>> {
    // SAFETY: reads where a live view is.
    unsafe { view.superview() }
}

/// A live page, for as long as the window has it.
struct Front {
    /// Which view it is, of those the app opened.
    id: u64,
    app: AsyncApp,
    site: Option<Site>,
    web: Retained<View>,
    /// WebKit keeps none of those it asks.
    _hears: Retained<Hears>,
    /// What answers the app's own page.
    serves: Option<Retained<Serves>>,
    /// What shows it in the window, and GPUI's own view around it, which it shows and hides.
    shown: OnceCell<NativeView>,
    holder: OnceCell<Retained<NSView>>,
    /// The windows its page opened.
    popups: RefCell<Vec<Popup>>,
    told: RefCell<UnboundedSender<Told>>,
    /// Which page it serves, of those it served one after another. Its own page tells it with everything it says of
    /// one (native/web/src/app.ts).
    turn: Cell<u64>,
    /// The app's own page can hear.
    ready: Cell<bool>,
    /// A page of the site is there, and stays where another does not come.
    stands: Cell<bool>,
    /// Messages for a page that cannot hear yet.
    waiting: RefCell<Vec<String>>,
    wheel: Wheel,
    stirred: Rc<Cell<Instant>>,
    /// How many of the display's pixels show one of the page's.
    scale: Cell<f32>,
    touched: Cell<bool>,
}

impl Front {
    fn tell(&self, told: Told) {
        let _ = self.told.borrow().unbounded_send(told);
    }

    /// Writes down what a site's view did (journal.rs).
    fn note(&self, what: impl Display) {
        if let Some(site) = &self.site {
            journal::note(site, format_args!("view {} {what}", self.id));
        }
    }

    /// Something the app's own page said.
    fn hear(&self, message: &str) {
        match said::of(message, self.turn.get()) {
            Some(Said::Ready) => {
                self.ready.set(true);
                let waiting = std::mem::take(&mut *self.waiting.borrow_mut());
                self.tell(Told::Ready);
                for message in waiting {
                    self.say(&message);
                }
            }
            Some(Said::Reach(reach)) => self.wheel.told(reach),
            Some(Said::Told(told)) => self.tell(told),
            None => {}
        }
    }

    /// Has the app's own page hear `message` (native/web/src/system.ts).
    fn say(&self, message: &str) {
        let said = NSString::from_str(message);
        let given = NSDictionary::from_slices(&[ns_string!("said")], &[&*said]);
        // SAFETY: a call of the page's own function with a text, for whose end nobody waits.
        unsafe {
            self.web
                .callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
                    ns_string!("studioHears(JSON.parse(said))"),
                    Some(given.cast_unchecked()),
                    None,
                    &WKContentWorld::pageWorld(self.web.mtm()),
                    None,
                );
        }
    }

    /// Goes to its page, whatever of it was kept from before.
    fn load(&self) {
        let address = self.site.as_ref().map_or(HOST, |site| &site.url);
        let Some(url) = NSURL::URLWithString(&NSString::from_str(address)) else {
            return self.tell(Told::Failed(format!("This is no address: {address}")));
        };
        self.stands.set(false);
        let request = NSMutableURLRequest::requestWithURL(&url);
        request.setCachePolicy(NSURLRequestCachePolicy::ReloadIgnoringLocalCacheData);
        // SAFETY: loads an address in a live view.
        unsafe { self.web.loadRequest(&request) };
    }

    /// Has it lie whole in a corner of the window, `size` large, where nobody sees it.
    fn lie(&self, size: NSSize) {
        let place = NSRect::new(NSPoint::ZERO, size);
        if let Some(holder) = self.holder.get() {
            holder.setFrame(place);
        }
        self.web.setFrame(place);
    }

    /// How many of the display's pixels are one of the system's points where the view is.
    fn backing(&self) -> f64 {
        let window = self.holder.get().and_then(|holder| holder.window());
        window.map_or(1., |window| window.backingScaleFactor())
    }

    /// How much larger than usual the window shows what it holds.
    fn zoom(&self) -> f64 {
        f64::from(self.scale.get()) / self.backing()
    }

    fn touch(&self) {
        if !self.touched.replace(true) {
            self.tell(Told::Touched);
        }
    }

    /// Escape was pressed in the page, which had no use for it.
    fn escape(&self) {
        self.tell(Told::Said(json!({ "type": "escape" })));
    }

    /// It moves with what holds it, or takes another size.
    fn stir(&self) {
        self.stirred.set(Instant::now());
    }

    /// Where the pointer is in the window, as the window's own content has it.
    fn place_of(&self, event: &NSEvent) -> Point<Pixels> {
        let (at, zoom) = (event.locationInWindow(), self.zoom());
        // AppKit counts from the bottom, but only how far the pointer went is asked.
        point(px((at.x / zoom) as f32), px((-at.y / zoom) as f32))
    }

    fn takes_turn(&self, turn: Turn, zooms: bool, event: &NSEvent) -> bool {
        let at = self.place_of(event);
        self.wheel.takes(turn, zooms, at, Instant::now())
    }

    fn takes_stroke(&self, turn: Turn, event: &NSEvent) -> bool {
        let at = self.place_of(event);
        self.wheel.takes_stroke(turn, at, Instant::now())
    }

    /// Opens the window its page asked for.
    fn open_window(
        self: &Rc<Self>,
        own: &WKWebViewConfiguration,
        wants: &WKWindowFeatures,
    ) -> Retained<WKWebView> {
        self.note("opens a window to sign in");
        let (front, beside) = (Rc::downgrade(self), self.web.window());
        let popup = Popup::open(front, own, wants, beside.as_deref(), self.web.mtm());
        let web = popup.web();
        self.popups.borrow_mut().push(popup);
        web
    }

    /// Lets go of the windows of its page that closed.
    fn forget_closed(&self) {
        let popups = self.popups.take().into_iter();
        let (open, closed) = popups.partition(Popup::is_open);
        self.popups.replace(open);
        // With nothing borrowed, as what goes with a page asks things of the app.
        let _: Vec<_> = closed;
    }

    /// Whether what has the keyboard in its page is written in: WebKit has nothing to write with elsewhere.
    fn is_writing(&self) -> bool {
        // SAFETY: a live view on the main thread, which answers with an object or with none.
        let context: Option<Retained<AnyObject>> = unsafe { msg_send![&*self.web, inputContext] };
        context.is_some()
    }

    /// Presses a button of the pointer's at a place of the view, as the system tells of it.
    fn pointer(&self, kind: NSEventType, at: NSPoint) {
        let Some(window) = self.web.window() else {
            return;
        };
        let presses = kind != NSEventType::MouseMoved;
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,
            self.web.convertPoint_toView(at, None),
            NSEventModifierFlags::empty(),
            NSProcessInfo::processInfo().systemUptime(),
            window.windowNumber(),
            None,
            0,
            isize::from(presses),
            if presses { 1. } else { 0. },
        );
        let Some(event) = event else { return };
        match kind {
            NSEventType::LeftMouseDown => self.web.mouseDown(&event),
            NSEventType::LeftMouseUp => self.web.mouseUp(&event),
            _ => self.web.mouseMoved(&event),
        }
    }
}

impl Live for Front {
    fn hand_over(&self, _: &Source, told: UnboundedSender<Told>) {
        *self.told.borrow_mut() = told;
        // What was written in the page before is not to be taken back in this one.
        if let Some(steps) = self.web.undoManager() {
            steps.removeAllActions();
        }
        self.turn.set(self.turn.get() + 1);
        self.touched.set(false);
        self.wheel.told(Reach::default());
        self.waiting.borrow_mut().clear();
        if self.ready.get() {
            self.tell(Told::Ready);
        }
    }

    fn rest(&self) {
        // Awake as it is: a page of nothing draws nothing.
        self.send(&json!({ "type": "rest" }));
    }

    fn view(&self) -> NativeView {
        self.shown.get().expect("set as it opened").clone()
    }

    fn send(&self, message: &Value) {
        let mut message = message.clone();
        if message["type"] == "show" {
            message["turn"] = self.turn.get().into();
        }
        let message = message.to_string();
        match self.ready.get() {
            true => self.say(&message),
            false => self.waiting.borrow_mut().push(message),
        }
    }

    fn show(&self, visible: bool) {
        // GPUI shows it wherever the window draws it, and hides it anywhere else, where it stops: one that is to go
        // on there, as a page that gets ready or plays, shows without being seen.
        let Some(holder) = self.holder.get() else {
            return;
        };
        if visible && holder.isHidden() {
            self.lie(self.web.frame().size);
            holder.setAlphaValue(0.);
            holder.setHidden(false);
        } else if !visible && holder.alphaValue() == 0. {
            holder.setHidden(true);
        }
    }

    fn room(&self, (width, height): (i32, i32)) {
        let is_seen = |holder: &Retained<NSView>| !holder.isHidden() && holder.alphaValue() > 0.;
        if !self.holder.get().is_some_and(is_seen) {
            let pixels = self.backing();
            self.lie(NSSize::new(
                f64::from(width) / pixels,
                f64::from(height) / pixels,
            ));
        }
    }

    fn press(&self, at: Point<Pixels>) {
        let zoom = self.zoom();
        let at = NSPoint::new(
            f64::from(at.x.as_f32()) * zoom,
            f64::from(at.y.as_f32()) * zoom,
        );
        for kind in [
            NSEventType::MouseMoved,
            NSEventType::LeftMouseDown,
            NSEventType::LeftMouseUp,
        ] {
            self.pointer(kind, at);
        }
    }

    fn scale(&self, scale: f32) {
        self.scale.set(scale);
        // SAFETY: a plain number.
        unsafe { self.web.setPageZoom(self.zoom()) };
    }

    fn surface(&self, color: Rgba) {
        let [red, green, blue] = [color.r, color.g, color.b].map(f64::from);
        let color = NSColor::colorWithSRGBRed_green_blue_alpha(red, green, blue, 1.);
        if available!(macos = 12.0) {
            // What shows as a page is pulled beyond its end.
            // SAFETY: on a macOS that has it.
            unsafe { self.web.setUnderPageBackgroundColor(Some(&color)) };
        }
    }

    fn dark(&self, dark: bool) {
        // SAFETY: the system's own names.
        let name = unsafe {
            match dark {
                true => NSAppearanceNameDarkAqua,
                false => NSAppearanceNameAqua,
            }
        };
        let view: &NSView = &self.web;
        view.setAppearance(NSAppearance::appearanceNamed(name).as_deref());
    }

    fn moved(&self) {}

    fn picture(&self, taken: Taken) {
        let taken = Cell::new(Some(taken));
        let background = self.app.background_executor().clone();
        let then = RcBlock::new(move |picture: *mut NSImage, _: *mut NSError| {
            let Some(taken) = taken.take() else { return };
            // SAFETY: a picture that lives through the call, or none.
            let picture = unsafe { picture.as_ref() }.and_then(|picture| unsafe {
                picture.CGImageForProposedRect_context_hints(std::ptr::null_mut(), None, None)
            });
            let Some(picture) = picture.map(|picture| Drawn((&*picture).into())) else {
                return taken(None);
            };
            background
                .spawn(async move { taken(picture.into_file()) })
                .detach();
        });
        // SAFETY: a live view, asked on the main thread for what it shows now, without waiting for more.
        unsafe {
            let own = WKSnapshotConfiguration::new(self.web.mtm());
            own.setAfterScreenUpdates(false);
            self.web
                .takeSnapshotWithConfiguration_completionHandler(Some(&own), &then);
        }
    }

    /// As GPUI gives it the keyboard it goes to its first element, or its last (`NativeView::enter`).
    fn enter(&self, _back: bool) {}

    /// One that writes a letter with Option is the page's where that is written in, and the window's anywhere else.
    fn writes(&self, key: &Keystroke) -> bool {
        keys::writes_a_letter(key) && self.is_writing()
    }

    fn load_again(&self) {
        self.note("loads again");
        self.load();
    }

    fn undo(&self, again: bool) {
        // That of this view alone (the fork's native views).
        let Some(steps) = self.web.undoManager() else {
            return;
        };
        match again {
            true if steps.canRedo() => steps.redo(),
            false if steps.canUndo() => steps.undo(),
            _ => {}
        }
    }
}

impl Drop for Front {
    fn drop(&mut self) {
        // WebKit stops nothing for a view that is gone.
        if let Some(serves) = &self.serves {
            serves.forget();
        }
        // SAFETY: a live view on the main thread, which no page uses after.
        unsafe {
            self.web.stopLoading();
            self.web.setNavigationDelegate(None);
            self.web.setUIDelegate(None);
        }
        self.note("closed");
        // What goes on by itself once two fingers left is all of the view it began over: the chat would stand still at
        // once were that taken out of the window.
        if self.web.is_stroked() {
            let (web, shown) = (self.web.clone(), self.shown.take());
            let rests = self.app.spawn(async move |cx| {
                while web.is_stroked() {
                    cx.background_executor().timer(view::GOES_ON).await;
                }
                drop(shown);
            });
            rests.detach();
        }
    }
}

/// A picture of a page as the graphics hold it.
struct Drawn(CFRetained<CGImage>);

// SAFETY: nothing changes one, and any thread may read it.
unsafe impl Send for Drawn {}

impl Drawn {
    /// It as a PNG file, in the colors it says it is in.
    fn into_file(self) -> Option<Vec<u8>> {
        let bitmap = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &self.0);
        // SAFETY: no properties are none of another type.
        let file = unsafe {
            bitmap.representationUsingType_properties(
                NSBitmapImageFileType::PNG,
                &NSDictionary::new(),
            )
        };
        file.map(|file| file.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_account_has_a_session_of_its_own() {
        let id = "0f3c9a71-6a1e-4e0b-9c5d-2f1b7a4e8d30";
        assert_eq!(session(id).to_string(), id);
        let [work, home] = ["work", "home"].map(session);
        assert!(work != home && work == session("work") && !work.is_nil());
    }
}
