//! What WebKit asks and tells of a view: what its page says, where it goes, and what it opens and asks its user.
use super::{Front, asks, saves::Saves, serves::HOST};
use crate::{
    kit,
    web::{Told, site},
};
use block2::DynBlock;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, available, define_class, msg_send,
    rc::Retained,
    runtime::{Bool, NSObject, NSObjectProtocol},
};
use objc2_foundation::{
    NSArray, NSError, NSHTTPURLResponse, NSInteger, NSString, NSURL, NSURLResponse, ns_string,
};
#[cfg(feature = "checks")]
use objc2_foundation::{
    NSURLAuthenticationChallenge, NSURLCredential, NSURLSessionAuthChallengeDisposition,
};
use objc2_web_kit::{
    WKDownload, WKFrameInfo, WKMediaCaptureType, WKNavigation, WKNavigationAction,
    WKNavigationActionPolicy, WKNavigationDelegate, WKNavigationResponse,
    WKNavigationResponsePolicy, WKOpenPanelParameters, WKPermissionDecision, WKScriptMessage,
    WKScriptMessageHandler, WKSecurityOrigin, WKUIDelegate, WKUserContentController, WKWebView,
    WKWebViewConfiguration, WKWindowFeatures,
};
use std::rc::{Rc, Weak};

pub struct Own {
    front: Weak<Front>,
    saves: Retained<Saves>,
}

define_class!(
    // SAFETY: NSObject asks nothing of what is made of it.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentStudioHears"]
    #[ivars = Own]
    pub struct Hears;

    unsafe impl NSObjectProtocol for Hears {}

    unsafe impl WKScriptMessageHandler for Hears {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn says(&self, _: &WKUserContentController, message: &WKScriptMessage) {
            // Whatever a frame shows can speak here as well: only the page that holds the frames is the app's own.
            // SAFETY: reads what came.
            let (is_own, said) = unsafe { (message.frameInfo().isMainFrame(), message.body()) };
            if let Some(front) = self.front().filter(|_| is_own)
                && let Ok(said) = said.downcast::<NSString>()
            {
                front.hear(&said.to_string());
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
            let front = self.front();
            let may = front.map(|front| goes(&front, action));
            decide.call((may.unwrap_or(WKNavigationActionPolicy::Cancel),));
        }

        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn takes(
            &self,
            _: &WKWebView,
            answer: &WKNavigationResponse,
            decide: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>,
        ) {
            // SAFETY: reads what came.
            let shows = unsafe { answer.canShowMIMEType() && !is_file(&answer.response()) };
            let is_site = self.front().is_some_and(|front| front.site.is_some());
            decide.call((match shows {
                true => WKNavigationResponsePolicy::Allow,
                false if is_site && saves() => WKNavigationResponsePolicy::Download,
                false => WKNavigationResponsePolicy::Cancel,
            },));
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn comes(&self, _: &WKWebView, _: Option<&WKNavigation>) {
            // The app's own page says itself what it shows.
            if let Some(front) = self.front().filter(|front| front.site.is_some()) {
                front.note("shows a page");
                front.stands.set(true);
                front.tell(Told::Shown);
            }
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn never_comes(&self, _: &WKWebView, _: Option<&WKNavigation>, error: &NSError) {
            self.fail(error);
        }

        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn breaks_off(&self, _: &WKWebView, _: Option<&WKNavigation>, error: &NSError) {
            self.fail(error);
        }

        #[cfg(feature = "checks")]
        #[unsafe(method(webView:didReceiveAuthenticationChallenge:completionHandler:))]
        fn shows_who_it_is(
            &self,
            _: &WKWebView,
            asks: &NSURLAuthenticationChallenge,
            decide: &DynBlock<dyn Fn(NSURLSessionAuthChallengeDisposition, *mut NSURLCredential)>,
        ) {
            let trusts = super::played::trusts(asks);
            decide.call(match &trusts {
                Some(trusts) => (
                    NSURLSessionAuthChallengeDisposition::UseCredential,
                    Retained::as_ptr(trusts).cast_mut(),
                ),
                None => (
                    NSURLSessionAuthChallengeDisposition::PerformDefaultHandling,
                    std::ptr::null_mut(),
                ),
            });
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn ends(&self, _: &WKWebView) {
            if let Some(front) = self.front() {
                front.note("had its process end");
                front.tell(Told::Ended);
            }
        }

        #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
        fn saves_link(&self, _: &WKWebView, _: &WKNavigationAction, file: &WKDownload) {
            self.ivars().saves.take(file);
        }

        #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
        fn saves_answer(&self, _: &WKWebView, _: &WKNavigationResponse, file: &WKDownload) {
            self.ivars().saves.take(file);
        }
    }

    unsafe impl WKUIDelegate for Hears {
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn opens(
            &self,
            _: &WKWebView,
            own: &WKWebViewConfiguration,
            action: &WKNavigationAction,
            wants: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            self.open(own, action, wants)
        }

        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn alerts(
            &self,
            web: &WKWebView,
            says: &NSString,
            _: &WKFrameInfo,
            done: &DynBlock<dyn Fn()>,
        ) {
            match self.asks() {
                true => asks::tell(web, says, done),
                false => done.call(()),
            }
        }

        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn confirms(
            &self,
            web: &WKWebView,
            asked: &NSString,
            _: &WKFrameInfo,
            done: &DynBlock<dyn Fn(Bool)>,
        ) {
            match self.asks() {
                true => asks::whether(web, asked, done),
                false => done.call((Bool::NO,)),
            }
        }

        #[unsafe(method(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:))]
        fn prompts(
            &self,
            web: &WKWebView,
            asked: &NSString,
            text: Option<&NSString>,
            _: &WKFrameInfo,
            done: &DynBlock<dyn Fn(*mut NSString)>,
        ) {
            match self.asks() {
                true => asks::text(web, asked, text, done),
                false => done.call((std::ptr::null_mut(),)),
            }
        }

        #[unsafe(method(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:))]
        fn chooses(
            &self,
            web: &WKWebView,
            wants: &WKOpenPanelParameters,
            _: &WKFrameInfo,
            done: &DynBlock<dyn Fn(*mut NSArray<NSURL>)>,
        ) {
            asks::files(web, wants, done);
        }

        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn films(
            &self,
            _: &WKWebView,
            _: &WKSecurityOrigin,
            _: &WKFrameInfo,
            _: WKMediaCaptureType,
            decide: &DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            decide.call((WKPermissionDecision::Deny,));
        }
    }

    /// WebKit's own, which no header names (WKUIDelegatePrivate.h).
    impl Hears {
        /// Tab went past the last element of the page, or back past its first with a `way` of 0.
        #[unsafe(method(_webView:takeFocus:))]
        fn leaves(&self, _: &WKWebView, way: NSInteger) {
            if let Some(front) = self.front() {
                front.tell(Told::LeftByTab { back: way == 0 });
            }
        }
    }
);

impl Hears {
    pub fn new(
        front: Weak<Front>,
        saves: Retained<Saves>,
        main: MainThreadMarker,
    ) -> Retained<Self> {
        let own = Self::alloc(main).set_ivars(Own { front, saves });
        // SAFETY: NSObject's own.
        unsafe { msg_send![super(own), init] }
    }

    fn front(&self) -> Option<Rc<Front>> {
        self.ivars().front.upgrade()
    }

    /// Whether what a page asks its user is asked: that of a site alone.
    fn asks(&self) -> bool {
        self.front().is_some_and(|front| front.site.is_some())
    }

    /// The window a site's page asks for on a click, where that is to be one of the app's.
    fn open(
        &self,
        own: &WKWebViewConfiguration,
        action: &WKNavigationAction,
        wants: &WKWindowFeatures,
    ) -> Option<Retained<WKWebView>> {
        let front = self.front().filter(|front| front.site.is_some())?;
        // SAFETY: reads where it goes.
        let address = address(unsafe { action.request() }.URL().as_deref());
        // Signing in with Google needs the window it opens.
        if site::signs_in(&address) {
            return Some(front.open_window(own, wants));
        }
        site::open_outside(&address);
        None
    }

    /// The view went to a page and did not come there, or not to its end.
    fn fail(&self, error: &NSError) {
        // One that gave way to another, and one that opened outside or was saved instead
        // (`WebKitErrorFrameLoadInterruptedByPolicyChange`).
        const GAVE_WAY: [(&str, NSInteger); 2] =
            [("NSURLErrorDomain", -999), ("WebKitErrorDomain", 102)];
        let (domain, code) = (error.domain().to_string(), error.code());
        let Some(front) = self.front() else { return };
        if GAVE_WAY.contains(&(domain.as_str(), code)) {
            return;
        }
        let why = error.localizedDescription();
        front.note(format_args!("could not be reached: {why}"));
        let says = format!("This page could not open: {why}");
        match front.stands.get() {
            // The one before stands, where WebKit says nothing of it.
            true => front.app.update(|cx| kit::tell(says, cx)),
            false => front.tell(Told::Failed(says)),
        }
    }
}

/// Whether this macOS saves what a page has it save.
fn saves() -> bool {
    available!(macos = 11.3)
}

pub fn address(url: Option<&NSURL>) -> String {
    let address = url.and_then(NSURL::absoluteString);
    address
        .map(|address| address.to_string())
        .unwrap_or_default()
}

/// Whether a page goes there.
fn goes(front: &Front, action: &WKNavigationAction) -> WKNavigationActionPolicy {
    // SAFETY: reads what is asked.
    let (address, target) = unsafe {
        (
            address(action.request().URL().as_deref()),
            action.targetFrame(),
        )
    };
    // SAFETY: as above.
    let in_frame = target.as_ref().map(|frame| unsafe { !frame.isMainFrame() });
    if front.site.is_none() {
        let own = match in_frame {
            Some(true) => address.starts_with("studio-artifact:") || address.starts_with("about:"),
            Some(false) => address == HOST,
            None => false,
        };
        return match own {
            true => WKNavigationActionPolicy::Allow,
            false => WKNavigationActionPolicy::Cancel,
        };
    }
    // SAFETY: as above.
    if saves() && unsafe { action.shouldPerformDownload() } {
        return WKNavigationActionPolicy::Download;
    }
    // Another window is asked for where it would open.
    if in_frame != Some(false) || site::goes(&address) {
        return WKNavigationActionPolicy::Allow;
    }
    site::open_outside(&address);
    WKNavigationActionPolicy::Cancel
}

/// Whether an answer is to be saved, whatever it is.
fn is_file(answer: &NSURLResponse) -> bool {
    let answer = answer.downcast_ref::<NSHTTPURLResponse>();
    let says =
        answer.and_then(|answer| answer.valueForHTTPHeaderField(ns_string!("Content-Disposition")));
    says.is_some_and(|says| {
        says.to_string()
            .trim_start()
            .to_ascii_lowercase()
            .starts_with("attachment")
    })
}
