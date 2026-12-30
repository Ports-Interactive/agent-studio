//! A window of the checks as a Mac has it, and what a user does there, as AppKit is told of it: its events from
//! within the app, for which macOS asks nobody's permission. The windows show on the screen, and have the keyboard.
use super::{HOLDS, Held, Key, Stage};
use anyhow::{Context as _, Result, ensure};
use gpui_kit::{AsyncApp, Window};
use objc2::{
    ClassType, MainThreadMarker, MainThreadOnly, class, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Imp, NSObjectProtocol, Sel},
    sel,
};
use objc2_app_kit::{
    NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSApplication, NSEvent,
    NSEventModifierFlags, NSEventType, NSScreen, NSTrackingAreaOptions, NSView, NSWindow,
    NSWindowButton,
};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGEvent, CGEventField, CGImage,
    CGImageAlphaInfo, CGScrollEventUnit, kCGColorSpaceSRGB,
};
use objc2_foundation::{NSInteger, NSPoint, NSProcessInfo, NSSet, NSString};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    ffi::{c_char, c_void},
    ptr::NonNull,
    time::{Duration, Instant},
};

pub type Own = Retained<NSWindow>;

/// How long a window may take to come to the front.
const COMES: Duration = Duration::from_secs(5);

pub fn of(window: &Window) -> Option<Own> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };
    // SAFETY: the view of a window that is open, on the thread it belongs to.
    let window = unsafe { handle.ns_view.cast::<NSView>().as_ref() }.window()?;
    has_the_pointer();
    // The scenes begin where the system would draw these.
    for button in [
        NSWindowButton::CloseButton,
        NSWindowButton::MiniaturizeButton,
        NSWindowButton::ZoomButton,
    ] {
        if let Some(button) = window.standardWindowButton(button) {
            button.setHidden(true);
        }
    }
    Some(window)
}

/// How large a window shows what it holds for one of its pixels to take `scale` of the display's, whose own are two
/// to a point: most of the scenes are larger than a laptop's screen at that.
pub fn zoom(scale: f32) -> f32 {
    let main = MainThreadMarker::new().expect("the checks run on the main thread");
    let display = NSScreen::mainScreen(main).map_or(2., |screen| screen.backingScaleFactor());
    scale / display as f32
}

/// An event says itself what is held with it.
pub fn lets_go_of_keys() {}

/// A page takes the keyboard in the window in front alone.
pub async fn comes_forward(window: &Own, cx: &AsyncApp) -> Result<()> {
    let began = Instant::now();
    let app = NSApplication::sharedApplication(window.mtm());
    while !window.isKeyWindow() {
        ensure!(
            began.elapsed() < COMES,
            "the window does not come to the front"
        );
        #[allow(deprecated, reason = "the other way needs macOS 14")]
        app.activateIgnoringOtherApps(true);
        window.makeKeyAndOrderFront(None);
        cx.background_executor().timer(HOLDS).await;
    }
    Ok(())
}

/// What a key writes by itself, and its code on a Mac's keyboard.
fn typed(letter: char) -> Option<u16> {
    const CODES: [(char, u16); 28] = [
        ('a', 0),
        ('s', 1),
        ('d', 2),
        ('f', 3),
        ('h', 4),
        ('g', 5),
        ('z', 6),
        ('x', 7),
        ('c', 8),
        ('v', 9),
        ('b', 11),
        ('q', 12),
        ('w', 13),
        ('e', 14),
        ('r', 15),
        ('y', 16),
        ('t', 17),
        ('o', 31),
        ('u', 32),
        ('i', 34),
        ('p', 35),
        ('l', 37),
        ('j', 38),
        ('k', 40),
        ('n', 45),
        ('m', 46),
        ('.', 47),
        (' ', 49),
    ];
    let lower = letter.to_ascii_lowercase();
    let found = CODES.iter().find(|(own, _)| *own == lower);
    found.map(|(_, code)| *code)
}

impl Key {
    /// What it writes, that with Shift, and its code.
    fn parts(self) -> (&'static str, &'static str, u16) {
        match self {
            Self::Escape => ("\u{1b}", "\u{1b}", 53),
            Self::One => ("1", "!", 18),
            Self::Plus => ("=", "+", 24),
            Self::Tab => ("\t", "\u{19}", 48),
        }
    }
}

/// Has the app take a key, down or up, after what it was given before.
fn key_event(window: &NSWindow, down: bool, written: &str, code: u16, held: NSEventModifierFlags) {
    let written = NSString::from_str(written);
    let kind = match down {
        true => NSEventType::KeyDown,
        false => NSEventType::KeyUp,
    };
    let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        kind,
        NSPoint::ZERO,
        held,
        NSProcessInfo::processInfo().systemUptime(),
        window.windowNumber(),
        None,
        &written,
        &written,
        false,
        code,
    );
    give(event.as_deref(), window);
}

fn give(event: Option<&NSEvent>, window: &NSWindow) {
    if let Some(event) = event {
        NSApplication::sharedApplication(window.mtm()).postEvent_atStart(event, false);
    }
}

/// The view a press at `at` would go to.
fn beneath(window: &NSWindow, at: NSPoint) -> Option<Retained<NSView>> {
    let content = window.contentView()?;
    // SAFETY: reads where a live view is.
    let whole = unsafe { content.superview() }.unwrap_or(content);
    whole.hitTest(at)
}

/// A place of a scene as AppKit has it in the window, from the bottom.
fn placed(window: &NSWindow, [x, y]: [f32; 2], zoom: f32) -> NSPoint {
    let height = window
        .contentView()
        .map_or(0., |view| view.frame().size.height);
    NSPoint::new(f64::from(x * zoom), height - f64::from(y * zoom))
}

/// One of the pointer's, whose button was pressed `clicks` times in a row with it, or none.
fn mouse_event(
    window: &NSWindow,
    kind: NSEventType,
    at: NSPoint,
    clicks: isize,
) -> Option<Retained<NSEvent>> {
    POINTER.set(Some((window.windowNumber(), at)));
    NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        kind,
        at,
        NSEventModifierFlags::empty(),
        NSProcessInfo::processInfo().systemUptime(),
        window.windowNumber(),
        None,
        0,
        clicks,
        if kind == NSEventType::LeftMouseDown { 1. } else { 0. },
    )
}

/// By what it is made of: whoever watches one gives it a class of another name.
fn is_web(view: &Retained<NSView>) -> bool {
    view.isKindOfClass(objc2_web_kit::WKWebView::class())
}

/// Every view of the window.
fn views(window: &NSWindow) -> Vec<Retained<NSView>> {
    let mut all: Vec<_> = window.contentView().into_iter().collect();
    let mut at = 0;
    while let Some(view) = all.get(at).cloned() {
        all.extend(view.subviews());
        at += 1;
    }
    all
}

/// Tells whom the areas of a view tell of the pointer, but for the view itself.
fn tell_areas(view: &NSView, event: &NSEvent) {
    for area in view.trackingAreas() {
        let moves = area.options().contains(NSTrackingAreaOptions::MouseMoved);
        let Some(owner) = area.owner().filter(|_| moves) else {
            continue;
        };
        let is_view = std::ptr::eq(&raw const *owner, std::ptr::from_ref(view).cast());
        // SAFETY: what an area tells its owner, where that hears it.
        unsafe {
            if !is_view && msg_send![&*owner, respondsToSelector: sel!(mouseMoved:)] {
                let () = msg_send![&*owner, mouseMoved: event];
            }
        }
    }
}

/// Tells the web view at `at` that the pointer is there, which hears it from the system's own pointer alone: by areas
/// of its own, whose owners AppKit tells.
fn follow(window: &NSWindow, at: NSPoint, event: &NSEvent) {
    let mut view = beneath(window, at);
    while let Some(now) = view {
        tell_areas(&now, event);
        // SAFETY: as in `beneath`.
        view = unsafe { now.superview() };
    }
}

impl Stage {
    fn zoom(&self) -> f32 {
        zoom(self.scale)
    }

    /// Moves the pointer there, with its left button held or not.
    pub fn moves(&self, at: [f32; 2], held: bool) {
        let at = placed(&self.own, at, self.zoom());
        let kind = match held {
            true => NSEventType::LeftMouseDragged,
            false => NSEventType::MouseMoved,
        };
        let event = mouse_event(&self.own, kind, at, isize::from(held));
        give(event.as_deref(), &self.own);
        if let Some(event) = event.filter(|_| !held) {
            follow(&self.own, at, &event);
        }
    }

    /// Presses the pointer's left button there, or lets it go.
    pub fn button(&self, at: [f32; 2], down: bool) {
        if !down {
            return self.release(at)();
        }
        let at = placed(&self.own, at, self.zoom());
        let event = mouse_event(&self.own, NSEventType::LeftMouseDown, at, 1);
        give(event.as_deref(), &self.own);
    }

    /// Presses there twice in a row.
    pub async fn click_twice_at(&self, at: [f32; 2], cx: &AsyncApp) {
        self.point_at(at, cx).await;
        let at = placed(&self.own, at, self.zoom());
        for clicks in [1, 2] {
            for kind in [NSEventType::LeftMouseDown, NSEventType::LeftMouseUp] {
                give(
                    mouse_event(&self.own, kind, at, clicks).as_deref(),
                    &self.own,
                );
                cx.background_executor().timer(HOLDS).await;
            }
        }
    }

    /// Lets the pointer's left button go there, once it is called.
    pub fn release(&self, at: [f32; 2]) -> impl FnOnce() + 'static {
        let (window, at) = (self.own.clone(), placed(&self.own, at, self.zoom()));
        move || {
            let event = mouse_event(&window, NSEventType::LeftMouseUp, at, 1);
            give(event.as_deref(), &window);
        }
    }

    /// Types one character into whatever has the keyboard.
    pub fn types(&self, letter: char) {
        let code = typed(letter).unwrap_or_else(|| panic!("no key here writes {letter:?}"));
        let held = match letter.is_ascii_uppercase() {
            true => NSEventModifierFlags::Shift,
            false => NSEventModifierFlags::empty(),
        };
        let written = letter.to_string();
        key_event(&self.own, true, &written, code, held);
        key_event(&self.own, false, &written, code, held);
    }

    /// Whether the system draws the window's frame dark.
    pub fn is_framed_dark(&self) -> Result<bool> {
        let look = self.own.effectiveAppearance();
        // SAFETY: the system's own name.
        let dark = unsafe { NSAppearanceNameDarkAqua };
        Ok(look.name().isEqualToString(dark))
    }

    /// Turns the wheel by `notches`, down for more than none, each time it is called: a notch as far as one of
    /// Windows' goes, 100 of the scene's pixels.
    pub fn turns(&self, at: [f32; 2], notches: i32) -> impl Fn() + 'static {
        let (window, at) = (self.own.clone(), placed(&self.own, at, self.zoom()));
        move || turn(&window, at, -3 * notches)
    }

    /// A part of a stroke of two fingers, `by` so many of the scene's pixels, down for more than none. Answers how far
    /// it went, which the system tells in whole points.
    pub fn stroke(&self, at: [f32; 2], by: f32, part: Part) -> f32 {
        let points = (by * self.zoom()).round();
        stroke(
            &self.own,
            placed(&self.own, at, self.zoom()),
            -points as i32,
            part,
        );
        points / self.zoom()
    }

    /// Moves the pointer there for whoever follows it over any part of the window, whatever lies on top, as the
    /// system tells them.
    pub fn passes(&self, at: [f32; 2]) {
        let at = placed(&self.own, at, self.zoom());
        let Some(event) = mouse_event(&self.own, NSEventType::MouseMoved, at, 0) else {
            return;
        };
        for view in views(&self.own) {
            let within = view.convertPoint_fromView(at, None);
            if !view.isHiddenOrHasHiddenAncestor() && view.mouse_inRect(within, view.visibleRect())
            {
                tell_areas(&view, &event);
            }
        }
    }

    /// The web views of the app's windows, those that nobody sees among them: one whose video fills the screen is in
    /// another than its own meanwhile.
    pub fn web_views(&self) -> Vec<Retained<NSView>> {
        let app = NSApplication::sharedApplication(self.own.mtm());
        let all = app.windows().into_iter();
        all.flat_map(|window| views(&window))
            .filter(is_web)
            .collect()
    }

    /// Presses Escape in the window that has the keyboard now, whichever that is.
    pub async fn escapes_in_front(&self, cx: &AsyncApp) {
        let app = NSApplication::sharedApplication(self.own.mtm());
        let front = app.keyWindow().unwrap_or_else(|| self.own.clone());
        for down in [true, false] {
            key_event(&front, down, "\u{1b}", 53, NSEventModifierFlags::empty());
            cx.background_executor().timer(HOLDS).await;
        }
    }

    /// What kind of view takes a file that is dropped there, which none does where it is the window's own, and whether
    /// WebKit would have a page there take it: AppKit asks its views by a name no header has, with a set.
    pub fn takes_drops(&self, at: [f32; 2]) -> (Option<String>, bool) {
        let at = placed(&self.own, at, self.zoom());
        // The name of today, and the one GPUI asks for.
        let kinds = ["public.file-url", "NSFilenamesPboardType"].map(NSString::from_str);
        let kinds = NSSet::from_retained_slice(&kinds);
        let whole = self.own.contentView();
        // SAFETY: AppKit's own on a live window, with a place it may change and a set of names.
        let found: Option<Retained<NSView>> = unsafe {
            let whole = whole.and_then(|view| view.superview());
            whole
                .and_then(|whole| msg_send![&*whole, _hitTest: &mut at.clone(), dragTypes: &*kinds])
        };
        let would = views(&self.own).into_iter().filter(is_web).any(|page| {
            // SAFETY: as above, of the class every page's view is made from, at a place in what holds it.
            let taken: Option<Retained<NSView>> = unsafe {
                let around = page.superview();
                let mut at = around.map_or(at, |around| around.convertPoint_fromView(at, None));
                let class = objc2_web_kit::WKWebView::class();
                msg_send![super(&*page, class), _hitTest: &mut at, dragTypes: &*kinds]
            };
            taken.is_some()
        });
        let found = found.map(|found| found.class().name().to_string_lossy().into_owned());
        (found, would)
    }

    /// Whether the window itself has the keyboard, and no page in it.
    pub fn has_keyboard(&self) -> bool {
        let has = self.own.firstResponder();
        let name = has.map(|has| has.class().name().to_string_lossy().into_owned());
        name.is_some_and(|name| name == "GPUIView")
    }

    /// Presses a key in whatever has the keyboard, with others `held` down.
    pub async fn key(&self, key: Key, held: &[Held], cx: &AsyncApp) {
        let shift = held.iter().any(|held| matches!(held, Held::Shift));
        let flags = held.iter().map(|held| match held {
            Held::Main => NSEventModifierFlags::Command,
            Held::Shift => NSEventModifierFlags::Shift,
        });
        let flags = flags.fold(NSEventModifierFlags::empty(), |all, own| all | own);
        let (alone, with_shift, code) = key.parts();
        let written = if shift { with_shift } else { alone };
        for down in [true, false] {
            key_event(&self.own, down, written, code, flags);
            cx.background_executor().timer(HOLDS).await;
        }
    }

    /// All the window shows, what lies beneath its own drawing included, as sRGB has its colors.
    pub async fn whole_picture(&self, cx: &AsyncApp) -> Result<image::RgbaImage> {
        let window = self.own.windowNumber() as u32;
        // Beside the window's thread, which has to go on for anything to change between two of them.
        let picture = cx.background_executor().spawn(async move {
            // A window that opened just now has none for a moment.
            let began = Instant::now();
            let taken = loop {
                match taken(window) {
                    Some(taken) => break taken,
                    None => ensure!(began.elapsed() < COMES, "no picture was taken"),
                }
                std::thread::sleep(Duration::from_millis(10));
            };
            drawn(&taken).context("the picture could not be read")
        });
        picture.await
    }

    /// Whether the pointer at `at` looks as the system's cursor of that name.
    pub async fn is_cursor(&self, at: [f32; 2], cursor: Sel, cx: &AsyncApp) -> bool {
        self.point_at(at, cx).await;
        let cursors = class!(NSCursor);
        // SAFETY: the system's own cursors, by calls that give one each.
        unsafe {
            let now: Option<Retained<AnyObject>> = msg_send![cursors, currentCursor];
            let own: Option<Retained<AnyObject>> = msg_send![cursors, performSelector: cursor];
            let picture = |of: Option<Retained<AnyObject>>| -> Option<Retained<AnyObject>> {
                let image: Option<Retained<AnyObject>> = msg_send![&*of?, image];
                msg_send![&*image?, TIFFRepresentation]
            };
            let [now, own] = [now, own].map(picture);
            now.is_some_and(|now| own.is_some_and(|own| msg_send![&*now, isEqual: &*own]))
        }
    }
}

thread_local! {
    /// In which window the checks have the pointer, by its number, and where.
    static POINTER: Cell<Option<(NSInteger, NSPoint)>> = const { Cell::new(None) };
    /// What tells where the system has it: of a window, and of the screen.
    static ASKED: Cell<Option<[Imp; 2]>> = const { Cell::new(None) };
}

type Within = unsafe extern "C-unwind" fn(NonNull<AnyObject>, Sel) -> NSPoint;

/// Has whoever asks the system where the pointer is told of the one of the checks, once that is anywhere. The user's
/// stays where it is: WebKit asks as a page takes the keyboard, and moved its pointer there under a button that was
/// held, by which a model turned.
fn has_the_pointer() {
    unsafe extern "C-unwind" fn within(window: NonNull<AnyObject>, asks: Sel) -> NSPoint {
        // SAFETY: AppKit's own method on the window it was called for.
        let number: NSInteger = unsafe { msg_send![window.as_ref(), windowNumber] };
        match POINTER.get().filter(|(of, _)| *of == number) {
            Some((_, at)) => at,
            None => plain(0, window, asks),
        }
    }
    unsafe extern "C-unwind" fn on_screen(class: NonNull<AnyObject>, asks: Sel) -> NSPoint {
        let own = POINTER.get().and_then(|(number, at)| {
            let app = NSApplication::sharedApplication(MainThreadMarker::new()?);
            Some(app.windowWithWindowNumber(number)?.convertPointToScreen(at))
        });
        own.unwrap_or_else(|| plain(1, class, asks))
    }
    fn plain(which: usize, of: NonNull<AnyObject>, asks: Sel) -> NSPoint {
        let Some(asked) = ASKED.get() else {
            return NSPoint::ZERO;
        };
        // SAFETY: what AppKit had there, called as it was.
        unsafe { std::mem::transmute::<Imp, Within>(asked[which])(of, asks) }
    }
    if ASKED.get().is_some() {
        return;
    }
    let window = NSWindow::class().instance_method(sel!(mouseLocationOutsideOfEventStream));
    let screen = NSEvent::class().class_method(sel!(mouseLocation));
    let (Some(window), Some(screen)) = (window, screen) else {
        return;
    };
    // SAFETY: both take what theirs take and give a point, on the main thread as those.
    unsafe {
        ASKED.set(Some([window.implementation(), screen.implementation()]));
        window.set_implementation(std::mem::transmute::<Within, Imp>(within));
        screen.set_implementation(std::mem::transmute::<Within, Imp>(on_screen));
    }
}

thread_local! {
    /// The window whose wheel turns, and where in it.
    static TURNED: RefCell<Option<Own>> = const { RefCell::new(None) };
    static TURNED_AT: Cell<NSPoint> = const { Cell::new(NSPoint::ZERO) };
}

define_class!(
    // SAFETY: it has nothing of its own and changes only what is read of an event, so that one can be made it.
    #[unsafe(super(NSEvent))]
    #[name = "ChecksTurn"]
    /// A turn of the wheel at a place of a window. The system finds the window of an event by where the pointer is,
    /// which stays the user's.
    struct Turn;

    unsafe impl NSObjectProtocol for Turn {}

    impl Turn {
        #[unsafe(method(locationInWindow))]
        fn place(&self) -> NSPoint {
            TURNED_AT.get()
        }

        #[unsafe(method_id(window))]
        fn window(&self) -> Option<Own> {
            TURNED.with_borrow(Clone::clone)
        }

        #[unsafe(method(windowNumber))]
        fn number(&self) -> NSInteger {
            TURNED.with_borrow(|window| window.as_ref().map_or(0, |window| window.windowNumber()))
        }
    }
);

/// What a part of a stroke of two fingers over a touchpad is, or of what goes on by itself once they left.
#[derive(Clone, Copy, Debug)]
pub enum Part {
    Begins,
    Goes,
    Ends,
    GoesOn { first: bool },
    Rests,
}

impl Part {
    /// Its phase while the fingers are there, and after (`CGScrollPhase`, `CGMomentumScrollPhase`).
    fn phases(self) -> [i64; 2] {
        match self {
            Self::Begins => [1, 0],
            Self::Goes => [2, 0],
            Self::Ends => [4, 0],
            Self::GoesOn { first } => [0, if first { 1 } else { 2 }],
            Self::Rests => [0, 3],
        }
    }
}

/// Has the app take a turn of the wheel at a place of a window, as one the system sends: by whoever watches them, and
/// by the view AppKit gives it to.
fn give_turn(window: &Own, at: NSPoint, event: Option<CFRetained<CGEvent>>) {
    let Some(event) = event.and_then(|event| NSEvent::eventWithCGEvent(&event)) else {
        return;
    };
    TURNED.set(Some(window.clone()));
    TURNED_AT.set(at);
    // What takes another class has to be of the one above that, and as large.
    let [own, other] = [event.class(), Turn::class()];
    assert!(
        other.superclass() == Some(own) && other.instance_size() == own.instance_size(),
        "an event of the wheel is a {own}"
    );
    // SAFETY: as `Turn` says, and as was seen just now.
    unsafe { AnyObject::set_class(&event, other) };
    // As AppKit does for those of the system: what goes on by itself after the fingers left is all of
    // the view that was under the pointer as it began, and of none where nobody looked for that.
    // SAFETY: AppKit's own, which no header names, on a live window.
    unsafe {
        if msg_send![&**window, respondsToSelector: sel!(_latchViewForScrollEvent:)] {
            let () = msg_send![&**window, _latchViewForScrollEvent: &*event];
        }
    }
    NSApplication::sharedApplication(window.mtm()).sendEvent(&event);
}

/// A part of a stroke at `at`, `by` so many points, up for more than none.
fn stroke(window: &Own, at: NSPoint, by: i32, part: Part) {
    let event = CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Pixel, 1, by, 0, 0);
    let [fingers, after] = part.phases();
    for (field, value) in [
        (CGEventField::ScrollWheelEventIsContinuous, 1),
        (CGEventField::ScrollWheelEventScrollPhase, fingers),
        (CGEventField::ScrollWheelEventMomentumPhase, after),
    ] {
        CGEvent::set_integer_value_field(event.as_deref(), field, value);
    }
    give_turn(window, at, event);
}

/// Turns the wheel at `at` by `lines`, up for more than none.
fn turn(window: &Own, at: NSPoint, lines: i32) {
    let event = CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Line, 1, lines, 0, 0);
    give_turn(window, at, event);
}

/// The window as the system composes it, wherever it is and whatever covers it, without its shadow. The framework has
/// the function still, and its headers name another in its place, which asks the user for a permission.
fn taken(window: u32) -> Option<CFRetained<CGImage>> {
    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    type Take = unsafe extern "C" fn(CGRect, u32, u32, u32) -> *mut CGImage;
    /// `RTLD_DEFAULT`
    const ANYWHERE: *mut c_void = -2isize as *mut c_void;
    // The rectangle around the window, of that one alone; its bounds without the frame, at the display's own pixels.
    const OWN: CGRect = CGRect {
        origin: CGPoint::new(f64::INFINITY, f64::INFINITY),
        size: CGSize::new(0., 0.),
    };
    const ONE: u32 = 1 << 3;
    const PLAIN: u32 = 1 | 1 << 3;
    // SAFETY: the function of that name has been so since macOS 10.5, and gives a picture to keep, or none.
    unsafe {
        let take = dlsym(ANYWHERE, c"CGWindowListCreateImage".as_ptr());
        if take.is_null() {
            return None;
        }
        let take: Take = std::mem::transmute(take);
        std::ptr::NonNull::new(take(OWN, ONE, window, PLAIN))
            .map(|image| CFRetained::from_raw(image))
    }
}

/// Its pixels in the colors of sRGB.
fn drawn(picture: &CGImage) -> Option<image::RgbaImage> {
    let (width, height) = (
        CGImage::width(Some(picture)),
        CGImage::height(Some(picture)),
    );
    let mut pixels = vec![0u8; width * height * 4];
    // SAFETY: the pixels are as many as is said, and live through the drawing.
    unsafe {
        let space = CGColorSpace::with_name(Some(kCGColorSpaceSRGB))?;
        let into = CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            width,
            height,
            8,
            width * 4,
            Some(&space),
            CGImageAlphaInfo::PremultipliedLast.0,
        )?;
        let place = CGRect::new(CGPoint::ZERO, CGSize::new(width as f64, height as f64));
        CGContext::draw_image(Some(&into), place, Some(picture));
    }
    image::RgbaImage::from_raw(width as u32, height as u32, pixels)
}
