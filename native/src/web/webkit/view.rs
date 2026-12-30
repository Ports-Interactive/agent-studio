//! The web view itself: a WKWebView that leaves the wheel to the chat around it where its page has no use for that,
//! hears of the pointer only where nothing lies over it, and says when somebody works in it.
use super::{Front, sieve::Sieve};
use crate::web::wheel::{Stroke, Turn};
use block2::RcBlock;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, Message as _, define_class, msg_send,
    rc::{Retained, Weak},
    runtime::{NSObject, NSObjectProtocol},
};
use objc2_app_kit::{
    NSEvent, NSEventMask, NSEventModifierFlags, NSEventPhase, NSMenu, NSResponder, NSTrackingArea,
    NSUserInterfaceItemIdentification, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_web_kit::{WKWebView, WKWebViewConfiguration};
use std::{
    cell::{Cell, RefCell},
    ptr::NonNull,
    rc::{self, Rc},
    time::{Duration, Instant},
};

/// How large a view is until the window has a place for it.
const FIRST: NSSize = NSSize::new(800., 600.);
/// What WebKit offers of a page that means nothing here: the page is the app's, or a link to it opens in the browser.
/// It names its items so in WKMenuItemIdentifiersPrivate.h.
const NOT_OFFERED: [&str; 11] = [
    "WKMenuItemIdentifierReload",
    "WKMenuItemIdentifierGoBack",
    "WKMenuItemIdentifierGoForward",
    "WKMenuItemIdentifierDownloadImage",
    "WKMenuItemIdentifierDownloadLinkedFile",
    "WKMenuItemIdentifierDownloadMedia",
    "WKMenuItemIdentifierOpenFrameInNewWindow",
    "WKMenuItemIdentifierOpenImageInNewWindow",
    "WKMenuItemIdentifierOpenLink",
    "WKMenuItemIdentifierOpenMediaInNewWindow",
    "WKMenuItemIdentifierShareMenu",
];
const NEW_WINDOW: &str = "WKMenuItemIdentifierOpenLinkInNewWindow";
/// The key of that name (`kVK_Escape`).
const ESCAPE: u16 = 53;
/// How many seconds a page may take to answer a key: one it had a use for never comes back.
const ANSWERS: f64 = 60.;
/// How long after its last part a stroke may still go on: AppKit tells that the fingers left, and nothing where
/// nothing follows that.
pub const GOES_ON: Duration = Duration::from_millis(250);

thread_local! {
    static STROKE: RefCell<Stroke<Page, Retained<NSEvent>>> = const { RefCell::new(Stroke::NoPages) };
}

/// A page, as a stroke is known to be its: the view it is in, and which one it is of those that view served.
struct Page {
    view: Weak<View>,
    turn: u64,
}

impl Page {
    /// The view, for as long as that serves this page.
    fn view(&self) -> Option<Retained<View>> {
        let view = self.view.load()?;
        let turn = view.front()?.turn.get();
        (turn == self.turn).then_some(view)
    }
}

impl PartialEq for Page {
    fn eq(&self, other: &Self) -> bool {
        let [own, other] = [self, other].map(Self::view);
        own.is_some_and(|own| other.is_some_and(|other| std::ptr::eq(&*own, &*other)))
    }
}

/// Has the parts of a stroke that is a page's go there from now on, whatever is under the pointer. Once the page is
/// gone they go nowhere.
pub fn follow_strokes() {
    let follows = RcBlock::new(|event: NonNull<NSEvent>| {
        // SAFETY: an event of the wheel, on its way to its window.
        let part = unsafe { event.as_ref() };
        let (fingers, after) = (part.phase(), part.momentumPhase());
        if fingers.contains(NSEventPhase::Began) {
            STROKE.set(Stroke::NoPages);
        }
        let page = STROKE.with_borrow(|stroke| match stroke {
            Stroke::Page(page) => Some(page.view()),
            _ => None,
        });
        // A wheel has none, and fingers that were only put down are no part of one yet: what went on by itself may end
        // after they were.
        let is_wheel = fingers.is_empty() && after.is_empty();
        let is_part = !is_wheel && !fingers.contains(NSEventPhase::MayBegin);
        let Some(page) = page.filter(|_| is_part) else {
            return event.as_ptr();
        };
        if let Some(page) = page {
            page.scroll(part);
        }
        std::ptr::null_mut()
    });
    // AppKit keeps it for as long as the app runs.
    // SAFETY: it gives back the event it was given, or none.
    let _ = unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::ScrollWheel, &follows)
    };
}

pub struct Own {
    front: rc::Weak<Front>,
    /// When a part of a stroke came last.
    stroked: Cell<Option<Instant>>,
    /// Each Escape that a site's page was handed, for as long as it may still come back.
    escapes: RefCell<Vec<Retained<NSEvent>>>,
    /// The areas by which WebKit follows the pointer, each with the one that stands in its place.
    areas: RefCell<Vec<Area>>,
}

struct Area {
    asked: Retained<NSTrackingArea>,
    stands: Retained<NSTrackingArea>,
    /// An area keeps none of whom it tells.
    _sieve: Retained<Sieve>,
}

define_class!(
    // SAFETY: what is overridden calls WKWebView's own, but for turns of the wheel that go to what holds the view.
    #[unsafe(super(WKWebView, NSView, NSResponder))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentStudioWebView"]
    #[ivars = Own]
    pub struct View;

    unsafe impl NSObjectProtocol for View {}

    impl View {
        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            self.turn(event);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if let Some(front) = self.front() {
                front.touch();
            }
            // SAFETY: as AppKit called it.
            unsafe { msg_send![super(self), mouseDown: event] }
        }

        /// WebKit has the view hear a key again that its page had no use for, by the same event, once the page has
        /// answered, which may be after the next key. The app's own pages say themselves that they had none for Escape
        /// (native/web/src/inside.js), which can have closed a dialog there.
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let site = self.front().filter(|front| front.site.is_some());
            if event.keyCode() == ESCAPE && let Some(front) = site {
                let mut handed = self.ivars().escapes.borrow_mut();
                handed.retain(|own| event.timestamp() - own.timestamp() < ANSWERS);
                let at = handed.iter().position(|own| std::ptr::eq(&raw const **own, event));
                match at {
                    // A page answers in turn: it had a use for those before.
                    Some(at) => {
                        handed.drain(..=at);
                        front.escape();
                    }
                    None => handed.push(event.retain()),
                }
            }
            // SAFETY: as AppKit called it.
            unsafe { msg_send![super(self), keyDown: event] }
        }

        #[unsafe(method(setFrame:))]
        fn set_frame(&self, frame: NSRect) {
            if let Some(front) = self.front() {
                front.stir();
            }
            // SAFETY: as it was called.
            unsafe { msg_send![super(self), setFrame: frame] }
        }

        #[unsafe(method(addTrackingArea:))]
        fn add_tracking_area(&self, area: &NSTrackingArea) {
            let sieve = Sieve::over(self, area, self.mtm());
            let stands = sieve.as_ref().map_or(area, |(stands, _)| stands);
            // SAFETY: as it was called, with an area like the one that came.
            let () = unsafe { msg_send![super(self), addTrackingArea: stands] };
            if let Some((stands, sieve)) = sieve {
                self.ivars().areas.borrow_mut().push(Area {
                    asked: area.retain(),
                    stands,
                    _sieve: sieve,
                });
            }
        }

        #[unsafe(method(removeTrackingArea:))]
        fn remove_tracking_area(&self, area: &NSTrackingArea) {
            let own = {
                let mut areas = self.ivars().areas.borrow_mut();
                let at = areas.iter().position(|own| std::ptr::eq(&raw const *own.asked, area));
                at.map(|at| areas.remove(at))
            };
            let stands = own.as_ref().map_or(area, |own| &own.stands);
            // SAFETY: as it was called, with the area that is there.
            unsafe { msg_send![super(self), removeTrackingArea: stands] }
        }

        /// Whom what is dragged over the window goes to there, which AppKit asks by a name no header has. WebKit has
        /// its view take all of it, whatever that is registered for, and one that waits unseen for the next page too.
        /// Files are dropped on the window, for the message box: a page of a site alone has its own.
        #[unsafe(method_id(_hitTest:dragTypes:))]
        fn takes_drops(&self, at: NonNull<NSPoint>, types: &NSObject) -> Option<Retained<NSView>> {
            let is_site = self.front().is_some_and(|front| front.site.is_some());
            match is_site {
                // SAFETY: as AppKit called it.
                true => unsafe { msg_send![super(self), _hitTest: at, dragTypes: types] },
                false => None,
            }
        }

        #[unsafe(method(willOpenMenu:withEvent:))]
        fn will_open_menu(&self, menu: &NSMenu, event: &NSEvent) {
            // SAFETY: as AppKit called it.
            let () = unsafe { msg_send![super(self), willOpenMenu: menu, withEvent: event] };
            let is_site = self.front().is_some_and(|front| front.site.is_some());
            clear(menu, is_site);
        }
    }
);

impl View {
    pub fn new(
        front: rc::Weak<Front>,
        own: &WKWebViewConfiguration,
        main: MainThreadMarker,
    ) -> Retained<Self> {
        let made = Self::alloc(main).set_ivars(Own {
            front,
            stroked: Cell::new(None),
            escapes: RefCell::default(),
            areas: RefCell::default(),
        });
        let frame = NSRect::new(NSPoint::ZERO, FIRST);
        // SAFETY: WKWebView's own way to be made.
        unsafe { msg_send![super(made), initWithFrame: frame, configuration: own] }
    }

    fn front(&self) -> Option<Rc<Front>> {
        self.ivars().front.upgrade()
    }

    /// Whether a press at a place of the window would be the page's: nothing the window draws lies over it there.
    pub fn is_on_top_at(&self, place: NSPoint) -> bool {
        let content = self.window().and_then(|window| window.contentView());
        // What lies around the window's content has the buttons over it, and takes a place as the window has it.
        // SAFETY: reads where a live view is.
        let whole = content.map(|content| unsafe { content.superview() }.unwrap_or(content));
        let found = whole.and_then(|whole| whole.hitTest(place));
        found.is_some_and(|found| found.isDescendantOf(self))
    }

    /// Whether a stroke goes on over it.
    pub fn is_stroked(&self) -> bool {
        let last = self.ivars().stroked.get();
        last.is_some_and(|last| last.elapsed() < GOES_ON)
    }

    /// Gives a turn of the wheel, or a part of a stroke, to the page or to what holds it.
    fn turn(&self, event: &NSEvent) {
        let (fingers, after) = (event.phase(), event.momentumPhase());
        let is_stroke = !fingers.is_empty() || !after.is_empty();
        if is_stroke {
            let ends = after.intersects(NSEventPhase::Ended | NSEventPhase::Cancelled);
            let last = (!ends).then(Instant::now);
            self.ivars().stroked.set(last);
        }
        let Some(front) = self.front() else {
            // It is there for the rest of a stroke alone (`Front::drop`).
            return self.leave(event);
        };
        // A site has all that begins over it.
        let is_site = front.site.is_some();
        let turn = way(event);
        if !is_stroke {
            let zooms = event
                .modifierFlags()
                .contains(NSEventModifierFlags::Control);
            let takes = |turn| front.takes_turn(turn, zooms, event);
            return self.hand(event, is_site || turn.is_none_or(takes));
        }
        // They only lie there, and may go nowhere.
        if fingers.contains(NSEventPhase::MayBegin) {
            return self.hand(event, is_site);
        }
        let page = Page {
            view: Weak::new(self),
            turn: front.turn.get(),
        };
        let (is_page, parts) = STROKE.with_borrow_mut(|stroke| {
            stroke.comes(
                page,
                fingers.contains(NSEventPhase::Began),
                event.retain(),
                turn,
                |turn| is_site || front.takes_stroke(turn, event),
            )
        });
        for part in parts {
            self.hand(&part, is_page);
        }
    }

    /// Gives it to the page, or to what holds that.
    fn hand(&self, event: &NSEvent, is_page: bool) {
        match is_page {
            true => self.scroll(event),
            false => self.leave(event),
        }
    }

    fn scroll(&self, event: &NSEvent) {
        // SAFETY: as AppKit called it.
        unsafe { msg_send![super(self), scrollWheel: event] }
    }

    /// What holds the view hears it, which hands it to the window's own content (the fork's native views).
    fn leave(&self, event: &NSEvent) {
        // SAFETY: reads who hears next, which lives as long as this is in it.
        if let Some(holder) = unsafe { self.nextResponder() } {
            holder.scrollWheel(event);
        }
    }
}

/// Which way the wheel turns, or the fingers go: what is above comes into sight as the page goes down with them.
fn way(event: &NSEvent) -> Option<Turn> {
    let (x, y) = (event.scrollingDeltaX(), event.scrollingDeltaY());
    if x == 0. && y == 0. {
        return None;
    }
    Some(match (y.abs() >= x.abs(), y > 0., x > 0.) {
        (true, true, _) => Turn::Up,
        (true, false, _) => Turn::Down,
        (false, _, true) => Turn::Left,
        (false, _, false) => Turn::Right,
    })
}

/// Takes what is not offered out of the menu of a page, with the lines that part nothing any more.
fn clear(menu: &NSMenu, is_site: bool) {
    let is_offered = |name: &str| !NOT_OFFERED.contains(&name) && (is_site || name != NEW_WINDOW);
    for item in menu.itemArray() {
        let name = item.identifier().map(|name| name.to_string());
        if name.is_some_and(|name| !is_offered(&name)) {
            menu.removeItem(&item);
        }
    }
    let mut parts = true;
    for item in menu.itemArray() {
        if item.isSeparatorItem() && parts {
            menu.removeItem(&item);
        } else {
            parts = item.isSeparatorItem();
        }
    }
    if let Some(last) = menu
        .itemArray()
        .lastObject()
        .filter(|last| last.isSeparatorItem())
    {
        menu.removeItem(&last);
    }
}
