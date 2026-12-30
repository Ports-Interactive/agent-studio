//! A window a page of a site opens and takes something from, as Google's sign-in is one (site.rs). It shows where it
//! is, and closes with its page.
use super::{Front, hears::address};
use crate::web::site;
use block2::DynBlock;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::{Retained, Weak},
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_app_kit::{
    NSBackingStoreType, NSEvent, NSEventModifierFlags, NSResponder, NSWindow, NSWindowDelegate,
    NSWindowStyleMask,
};
use objc2_foundation::{NSNotification, NSNumber, NSPoint, NSRect, NSSize, NSString};
use objc2_web_kit::{
    WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKUIDelegate,
    WKWebView, WKWebViewConfiguration, WKWindowFeatures,
};

/// How large it is where its page does not say.
const SIZE: [f64; 2] = [520., 640.];

struct Own {
    window: Weak<NSWindow>,
    /// The page that opened it.
    front: std::rc::Weak<Front>,
}

define_class!(
    // SAFETY: NSObject asks nothing of what is made of it.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentStudioPopup"]
    #[ivars = Own]
    struct Hears;

    unsafe impl NSObjectProtocol for Hears {}

    unsafe impl NSWindowDelegate for Hears {
        #[unsafe(method(windowWillClose:))]
        fn closed(&self, _: &NSNotification) {
            // It is there until this has run.
            let own = self.ivars();
            if let Some(front) = own.front.upgrade() {
                let (front, app) = (own.front.clone(), front.app.clone());
                let forgets = app.spawn(async move |_| {
                    if let Some(front) = front.upgrade() {
                        front.forget_closed();
                    }
                });
                forgets.detach();
            }
        }
    }

    unsafe impl WKUIDelegate for Hears {
        #[unsafe(method(webViewDidClose:))]
        fn closes(&self, _: &WKWebView) {
            if let Some(window) = self.ivars().window.load() {
                window.close();
            }
        }
    }

    unsafe impl WKNavigationDelegate for Hears {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn goes(
            &self,
            _: &WKWebView,
            action: &WKNavigationAction,
            decide: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            // SAFETY: reads what is asked.
            let (to, target) = unsafe { (action.request(), action.targetFrame()) };
            // SAFETY: as above.
            let in_frame = target.is_some_and(|frame| unsafe { !frame.isMainFrame() });
            let to = address(to.URL().as_deref());
            decide.call((match in_frame || site::goes(&to) || to == "about:blank" {
                true => WKNavigationActionPolicy::Allow,
                false => WKNavigationActionPolicy::Cancel,
            },));
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn comes(&self, web: &WKWebView, _: Option<&WKNavigation>) {
            // SAFETY: reads where it is.
            let host = unsafe { web.URL() }.and_then(|url| url.host());
            if let (Some(window), Some(host)) = (self.ivars().window.load(), host) {
                window.setTitle(&host);
            }
        }
    }
);

define_class!(
    // SAFETY: what is overridden calls NSWindow's own for every key but one.
    #[unsafe(super(NSWindow, NSResponder))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentStudioPopupWindow"]
    struct Frame;

    unsafe impl NSObjectProtocol for Frame {}

    impl Frame {
        /// The menu bar has Command and W for a tab of the app's own window.
        #[unsafe(method(performKeyEquivalent:))]
        fn does(&self, key: &NSEvent) -> bool {
            let held = key.modifierFlags() & NSEventModifierFlags::DeviceIndependentFlagsMask;
            let is_w = key.charactersIgnoringModifiers().is_some_and(|key| key.to_string() == "w");
            if is_w && held == NSEventModifierFlags::Command {
                self.performClose(None);
                true
            } else {
                // SAFETY: as AppKit called it.
                unsafe { msg_send![super(self), performKeyEquivalent: key] }
            }
        }
    }
);

pub struct Popup {
    window: Retained<NSWindow>,
    web: Retained<WKWebView>,
    /// WebKit keeps none of those it asks.
    _hears: Retained<Hears>,
}

impl Popup {
    /// Opens it over `beside`, as its page wants it, with the session of the page that asked.
    pub fn open(
        front: std::rc::Weak<Front>,
        own: &WKWebViewConfiguration,
        wants: &WKWindowFeatures,
        beside: Option<&NSWindow>,
        main: MainThreadMarker,
    ) -> Self {
        let side = |said: Option<Retained<NSNumber>>, usual: f64| {
            said.map_or(usual, |said| said.doubleValue().max(200.))
        };
        // SAFETY: reads what the page says.
        let size =
            unsafe { NSSize::new(side(wants.width(), SIZE[0]), side(wants.height(), SIZE[1])) };
        let style =
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Resizable;
        // SAFETY: a window of the system's own, which this keeps itself after it closed.
        let window: Retained<NSWindow> = unsafe {
            let frame = Frame::alloc(main).set_ivars(());
            let window: Retained<Frame> = msg_send![super(frame),
                initWithContentRect: NSRect::new(NSPoint::ZERO, size),
                styleMask: style,
                backing: NSBackingStoreType::Buffered,
                defer: false];
            window.setReleasedWhenClosed(false);
            window.into_super()
        };
        // SAFETY: made as WebKit asks for it, with what it gave for that.
        let web = unsafe {
            let frame = NSRect::new(NSPoint::ZERO, size);
            WKWebView::initWithFrame_configuration(WKWebView::alloc(main), frame, own)
        };
        let hears = Hears::alloc(main).set_ivars(Own {
            window: Weak::from_retained(&window),
            front,
        });
        // SAFETY: NSObject's own.
        let hears: Retained<Hears> = unsafe { msg_send![super(hears), init] };
        // SAFETY: both live as long as the window (Popup).
        unsafe {
            web.setUIDelegate(Some(ProtocolObject::from_ref(&*hears)));
            web.setNavigationDelegate(Some(ProtocolObject::from_ref(&*hears)));
        }
        window.setDelegate(Some(ProtocolObject::from_ref(&*hears)));
        window.setContentView(Some(&web));
        window.setTitle(&NSString::from_str(""));
        match beside.map(|beside| beside.frame()) {
            Some(NSRect {
                origin,
                size: around,
            }) => window.setFrameOrigin(NSPoint::new(
                origin.x + (around.width - size.width) / 2.,
                origin.y + (around.height - size.height) / 2.,
            )),
            None => window.center(),
        }
        window.makeKeyAndOrderFront(None);
        Self {
            window,
            web,
            _hears: hears,
        }
    }

    pub fn web(&self) -> Retained<WKWebView> {
        self.web.clone()
    }

    pub fn is_open(&self) -> bool {
        self.window.isVisible() || self.window.isMiniaturized()
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        self.window.setDelegate(None);
        if self.is_open() {
            self.window.close();
        }
    }
}
