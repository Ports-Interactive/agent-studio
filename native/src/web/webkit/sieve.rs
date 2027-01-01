//! Keeps the pointer from a page where something of the window lies over it, as a menu does. WebKit follows the
//! pointer by tracking areas, of which AppKit tells wherever the pointer is over them, whatever lies on top there:
//! the page would light up, and set the cursor, beneath what one points at.
use super::view::View;
use objc2::{
    AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::{Retained, Weak},
    runtime::{AnyObject, NSObject, NSObjectProtocol, Sel},
    sel,
};
use objc2_app_kit::{
    NSEvent, NSEventModifierFlags, NSEventType, NSTrackingArea, NSTrackingAreaOptions,
};
use objc2_foundation::{NSPoint, NSProcessInfo};
use std::cell::Cell;

/// Outside of any page.
const OUTSIDE: NSPoint = NSPoint::new(-40., -40.);

pub struct Own {
    view: Weak<View>,
    /// What WebKit has hear of the pointer, which it keeps as long as the area.
    hears: Weak<AnyObject>,
    /// The page knows the pointer to be over it.
    is_over: Cell<bool>,
}

define_class!(
    // SAFETY: NSObject asks nothing of what is made of it.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentStudioSieve"]
    #[ivars = Own]
    pub struct Sieve;

    unsafe impl NSObjectProtocol for Sieve {}

    impl Sieve {
        #[unsafe(method(mouseEntered:))]
        fn enters(&self, event: &NSEvent) {
            if self.comes(event) {
                self.pass(sel!(mouseEntered:), event);
            }
        }

        #[unsafe(method(mouseMoved:))]
        fn moves(&self, event: &NSEvent) {
            if self.comes(event) {
                self.pass(sel!(mouseMoved:), event);
            }
        }

        #[unsafe(method(mouseExited:))]
        fn leaves(&self, event: &NSEvent) {
            self.ivars().is_over.set(false);
            self.pass(sel!(mouseExited:), event);
        }

        #[unsafe(method(cursorUpdate:))]
        fn asks_for_cursor(&self, event: &NSEvent) {
            if self.ivars().is_over.get() {
                self.pass(sel!(cursorUpdate:), event);
            }
        }
    }
);

impl Sieve {
    /// The area that takes the place of `area`, if that is one by which WebKit follows the pointer over `view`.
    pub fn over(
        view: &View,
        area: &NSTrackingArea,
        main: MainThreadMarker,
    ) -> Option<(Retained<NSTrackingArea>, Retained<Self>)> {
        let hears = area.owner()?;
        // What is the view's own AppKit asks for, and by one that hears only that the pointer comes and goes WebKit
        // learns which keys are held.
        let is_own = std::ptr::eq(&raw const *hears, std::ptr::from_ref(view).cast());
        let follows = area.options().contains(NSTrackingAreaOptions::MouseMoved);
        if is_own || !follows {
            return None;
        }
        let own = Self::alloc(main).set_ivars(Own {
            view: Weak::new(view),
            hears: Weak::from_retained(&hears),
            is_over: Cell::new(false),
        });
        // SAFETY: NSObject's own.
        let own: Retained<Self> = unsafe { msg_send![super(own), init] };
        // SAFETY: it hears the four that AppKit tells an owner, and is kept as long as the area (view.rs).
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                area.rect(),
                area.options(),
                Some(&own),
                None,
            )
        };
        Some((area, own))
    }

    /// Whether the page is to hear of the pointer where it is now. Where it no longer is, it hears that once.
    fn comes(&self, event: &NSEvent) -> bool {
        let own = self.ivars();
        let Some(view) = own.view.load() else {
            return false;
        };
        let is_over = view.is_on_top_at(event.locationInWindow());
        if own.is_over.replace(is_over) && !is_over {
            // By that it left, and not by where it is now: since macOS 27 WebKit hears of no move to where its view is
            // not on top, and leaves the page as it was.
            // SAFETY: AppKit's own, for an area that has no data.
            let away = unsafe {
                NSEvent::enterExitEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_trackingNumber_userData(
                    NSEventType::MouseExited,
                    view.convertPoint_toView(OUTSIDE, None),
                    NSEventModifierFlags::empty(),
                    NSProcessInfo::processInfo().systemUptime(),
                    event.windowNumber(),
                    None,
                    0,
                    0,
                    std::ptr::null_mut(),
                )
            };
            if let Some(away) = away {
                self.pass(sel!(mouseExited:), &away);
            }
        }
        is_over
    }

    /// Tells WebKit's own what AppKit told this, where it hears that.
    fn pass(&self, says: Sel, event: &NSEvent) {
        let Some(hears) = self.ivars().hears.load() else {
            return;
        };
        // SAFETY: any object answers this, and AppKit's own four take an event and give nothing back.
        unsafe {
            if !msg_send![&*hears, respondsToSelector: says] {
            } else if says == sel!(mouseMoved:) {
                msg_send![&*hears, mouseMoved: event]
            } else if says == sel!(mouseEntered:) {
                msg_send![&*hears, mouseEntered: event]
            } else if says == sel!(mouseExited:) {
                msg_send![&*hears, mouseExited: event]
            } else {
                msg_send![&*hears, cursorUpdate: event]
            }
        }
    }
}
