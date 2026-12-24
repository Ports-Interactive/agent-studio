//! A web view itself, on the thread of its own kind (thread.rs): how it is made and set up, what it
//! may do, what it loads and what it tells. Its page and the window ask things of it, and hear of
//! it, from their own thread (mod.rs).
use super::{
    ForWindow, Shared,
    thread::{Thread, Views},
};
use crate::{
    client::Client,
    web::{
        browser::{Taken, Told},
        files, journal,
        page::Site,
        site,
        wheel::Reach,
    },
};
use agent_studio_core::runtime;
use anyhow::Context as _;
use futures::channel::mpsc::UnboundedSender;
use gpui_kit::Rgba;
use gpui_platform_windows::{WindowsNativeViewMouse, WindowsNativeViewPlace};
use http::Response;
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fmt::Display,
    path::PathBuf,
    rc::{Rc, Weak},
    sync::{Arc, PoisonError, atomic::Ordering, mpsc::sync_channel},
    time::Duration,
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    BrowserProcessExitedEventHandler, CapturePreviewCompletedHandler, ContentLoadingEventHandler,
    CoreWebView2EnvironmentOptions, CreateCoreWebView2CompositionControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, CursorChangedEventHandler,
    DownloadStartingEventHandler, FocusChangedEventHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND, COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND_NORMAL,
        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, COREWEBVIEW2_COLOR,
        COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
        COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL, COREWEBVIEW2_MOUSE_EVENT_KIND,
        COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS, COREWEBVIEW2_MOVE_FOCUS_REASON,
        COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS, COREWEBVIEW2_PERMISSION_KIND,
        COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ, COREWEBVIEW2_PERMISSION_STATE_ALLOW,
        COREWEBVIEW2_PERMISSION_STATE_DENY, COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
        COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT, COREWEBVIEW2_PROCESS_FAILED_KIND,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2_4, ICoreWebView2_13,
        ICoreWebView2_19, ICoreWebView2_22, ICoreWebView2CompositionController,
        ICoreWebView2Controller, ICoreWebView2Controller2, ICoreWebView2Controller3,
        ICoreWebView2Deferral, ICoreWebView2Environment, ICoreWebView2Environment3,
        ICoreWebView2Environment5, ICoreWebView2EnvironmentOptions, ICoreWebView2Settings3,
        ICoreWebView2Settings4, ICoreWebView2Settings5, ICoreWebView2Settings6,
        ICoreWebView2WebResourceRequestedEventArgs,
    },
    MoveFocusRequestedEventHandler, NavigationStartingEventHandler, NewWindowRequestedEventHandler,
    PermissionRequestedEventHandler, ProcessFailedEventHandler, WebMessageReceivedEventHandler,
    WebResourceRequestedEventHandler, take_pwstr,
};
use windows::{
    Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::DirectComposition::IDCompositionVisual,
        System::{
            Com::{
                IStream,
                StructuredStorage::{CreateStreamOnHGlobal, GetHGlobalFromStream},
            },
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        },
        UI::{Shell::SHCreateMemStream, WindowsAndMessaging::HCURSOR},
    },
    core::{HSTRING, IUnknown, Interface, PCWSTR, PWSTR},
};

/// What runs inside the frames of visuals, artifacts and screens.
const INSIDE: &str = include_str!("../../../web/src/inside.js");
/// How long a key waits for the window to say whether it is its own, longer than any frame.
const ANSWERS: Duration = Duration::from_millis(200);

type Made<T> = Box<dyn FnOnce(Result<T, String>)>;

/// A browser and the folder that keeps its profile, shared by the pages of that profile.
pub enum Environment {
    /// Those who wait for it.
    Opening(Vec<Made<ICoreWebView2Environment3>>),
    Ready(ICoreWebView2Environment3),
}

pub type Environments = Rc<RefCell<HashMap<PathBuf, Environment>>>;

/// Hands `made` the browser of `folder`, starting it for the first page that needs it. The journal
/// hears of the browser behind a site's pages, whose profile is that of `account`.
fn environment(
    all: &Environments,
    folder: PathBuf,
    account: Option<String>,
    made: Made<ICoreWebView2Environment3>,
) {
    match all.borrow_mut().get_mut(&folder) {
        Some(Environment::Opening(waiting)) => return waiting.push(made),
        Some(Environment::Ready(environment)) => {
            let environment = environment.clone();
            // Those that come later never run before those already waiting.
            return made(Ok(environment));
        }
        None => {}
    }
    all.borrow_mut()
        .insert(folder.clone(), Environment::Opening(vec![made]));
    let kept = all.clone();
    let place = folder.clone();
    let ready = move |result: anyhow::Result<ICoreWebView2Environment3>| {
        let result = result.map_err(|error| format!("{error:#}"));
        if let Some(account) = &account {
            follow_browser(account, &result);
        }
        let before = match &result {
            Ok(environment) => kept
                .borrow_mut()
                .insert(place.clone(), Environment::Ready(environment.clone())),
            // The next page tries again.
            Err(_) => kept.borrow_mut().remove(&place),
        };
        if let Some(Environment::Opening(waiting)) = before {
            for made in waiting {
                made(result.clone());
            }
        }
    };
    let ready = Rc::new(ready);
    let created = ready.clone();
    // SAFETY: called on a thread that pumps messages; the strings live through the call, and the
    // handler until it has run.
    let started = unsafe {
        let options = CoreWebView2EnvironmentOptions::default();
        // As Tauri starts it for 1.x: without the mini menu over selected text, Edge's PDF tools
        // and its reputation checks of what is on this computer alone, and playing without a press
        // in the page, since the button of a sound is the window's.
        options.set_additional_browser_arguments(
            "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
             --autoplay-policy=no-user-gesture-required"
                .into(),
        );
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            &HSTRING::from(folder.as_path()),
            &ICoreWebView2EnvironmentOptions::from(options),
            &CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
                move |result, environment: Option<ICoreWebView2Environment>| {
                    let environment = result
                        .map_err(anyhow::Error::from)
                        .and_then(|()| environment.context("no browser"))
                        .and_then(|environment| Ok(environment.cast()?));
                    created(environment);
                    Ok(())
                },
            )),
        )
    };
    if let Err(error) = started {
        ready(Err(error.into()));
    }
}

/// Writes down how the browser behind an account's pages started, and later when it ends: once every
/// view of it closed, or failing.
fn follow_browser(account: &str, started: &Result<ICoreWebView2Environment3, String>) {
    let environment = match started {
        Ok(environment) => environment,
        Err(error) => {
            let what = format_args!("WebView2 did not start: {error}");
            return journal::note_account(account, what);
        }
    };
    journal::note_account(account, "WebView2 answered");
    let Ok(environment) = environment.cast::<ICoreWebView2Environment5>() else {
        return;
    };
    let account = account.to_owned();
    let ended = BrowserProcessExitedEventHandler::create(Box::new(move |_, args| {
        let (mut kind, mut process) = (COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND::default(), 0);
        if let Some(args) = args {
            // SAFETY: WebView2 calls this on the views' thread, with live arguments.
            unsafe {
                args.BrowserProcessExitKind(&mut kind)?;
                args.BrowserProcessId(&mut process)?;
            }
        }
        let how = match kind == COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND_NORMAL {
            true => "ended",
            false => "failed",
        };
        journal::note_account(&account, format_args!("browser {process} {how}"));
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: a live browser on its own thread, with a handler it keeps.
    let _ = unsafe { environment.add_BrowserProcessExited(&ended, &mut token) };
}

/// What a view goes to.
pub enum Target {
    /// The page that holds the app's web content (native/web).
    App,
    Site(Site),
}

/// A visual the window made for a view to draw into.
pub struct Visual(pub IDCompositionVisual);

// SAFETY: DirectComposition takes calls from any thread at any time, and this visual's content is
// the view's alone.
unsafe impl Send for Visual {}

/// What a view is made with.
pub struct Making {
    /// Which view it is, of those the app opened.
    pub id: u64,
    pub window: isize,
    pub target: Target,
    pub folder: PathBuf,
    pub client: Option<Client>,
    pub told: UnboundedSender<Told>,
    pub inside: UnboundedSender<ForWindow>,
    pub shared: Arc<Shared>,
    pub scale: f32,
    pub surface: Rgba,
    pub dark: bool,
}

/// The view itself, by each of its interfaces used here.
struct View {
    composition: ICoreWebView2CompositionController,
    controller: ICoreWebView2Controller,
    webview: ICoreWebView2,
}

/// The WebView2 behind a page, from before it exists.
pub struct Host {
    id: u64,
    own: Weak<Host>,
    thread: Thread,
    views: Weak<Views>,
    window: HWND,
    target: Target,
    folder: PathBuf,
    client: Option<Client>,
    told: RefCell<UnboundedSender<Told>>,
    inside: UnboundedSender<ForWindow>,
    shared: Arc<Shared>,
    /// Which page it serves, of those it served one after another. Its own page tells it with
    /// everything it says of one (native/web/src/app.ts).
    turn: Cell<u64>,
    /// The app's own page has loaded.
    ready: Cell<bool>,
    made: RefCell<Option<View>>,
    /// What it draws into, which GPUI places.
    visual: RefCell<Option<Visual>>,
    place: Cell<Option<WindowsNativeViewPlace>>,
    scale: Cell<f32>,
    surface: Cell<Rgba>,
    dark: Cell<bool>,
    visible: Cell<bool>,
    /// The keyboard was given to it before it existed.
    focus: Cell<Option<COREWEBVIEW2_MOVE_FOCUS_REASON>>,
    /// Messages for a page that cannot hear yet.
    waiting: RefCell<Vec<String>>,
    closed: Cell<bool>,
}

impl Host {
    pub fn new(making: Making, thread: Thread, views: &Rc<Views>) -> Rc<Self> {
        Rc::new_cyclic(|own| Self {
            id: making.id,
            own: own.clone(),
            thread,
            views: Rc::downgrade(views),
            window: HWND(making.window as _),
            target: making.target,
            folder: making.folder,
            client: making.client,
            told: RefCell::new(making.told),
            inside: making.inside,
            shared: making.shared,
            turn: Cell::new(1),
            ready: Cell::new(false),
            made: RefCell::default(),
            visual: RefCell::default(),
            place: Cell::new(None),
            scale: Cell::new(making.scale),
            surface: Cell::new(making.surface),
            dark: Cell::new(making.dark),
            visible: Cell::new(true),
            focus: Cell::new(None),
            waiting: RefCell::default(),
            closed: Cell::new(false),
        })
    }

    /// Starts its browser, or asks the one that runs, for the view.
    pub fn begin(&self) {
        let Some(views) = self.views.upgrade() else {
            return;
        };
        self.note("asks for its browser");
        let account = match &self.target {
            Target::App => None,
            Target::Site(site) => Some(site.account().to_owned()),
        };
        let own = self.own.clone();
        environment(
            &views.environments,
            self.folder.clone(),
            account,
            Box::new(move |environment| {
                if let Some(host) = own.upgrade() {
                    match environment {
                        Ok(environment) => host.make(environment),
                        Err(error) => host.fail(error),
                    }
                }
            }),
        );
    }

    /// Writes down what a site's view did (journal.rs).
    fn note(&self, what: impl Display) {
        if let Target::Site(site) = &self.target {
            journal::note(site, format_args!("view {} {what}", self.id));
        }
    }

    /// Writes down where a site's view is in the window, in the display's pixels.
    fn note_place(&self, how: &str) {
        let seen = match self.visible.get() {
            true => "shown",
            false => "hidden",
        };
        match self.place.get() {
            Some(WindowsNativeViewPlace {
                origin: (x, y),
                size: (width, height),
                ..
            }) => self.note(format_args!("{how}{seen} at {x},{y} {width}x{height}")),
            None => self.note(format_args!("{how}{seen}, nowhere yet")),
        }
    }

    /// Its browser ended or takes no more: the next page starts another.
    fn forget_browser(&self) {
        if let Some(views) = self.views.upgrade() {
            views.environments.borrow_mut().remove(&self.folder);
        }
    }

    fn tell(&self, told: Told) {
        let _ = self.told.borrow().unbounded_send(told);
    }

    fn tell_window(&self, said: ForWindow) {
        let _ = self.inside.unbounded_send(said);
    }

    /// Whether the window keeps a key for itself.
    fn window_takes(&self, key: u32, details: isize) -> bool {
        let (taken, answer) = sync_channel(1);
        self.tell_window(ForWindow::Key(key, details, taken));
        answer.recv_timeout(ANSWERS).unwrap_or(false)
    }

    fn reach(&self, reach: Reach) {
        let shared = self.shared.reach.lock();
        *shared.unwrap_or_else(PoisonError::into_inner) = reach;
    }

    /// Serves the page `turn` from now on.
    pub fn hand_over(&self, told: UnboundedSender<Told>, turn: u64) {
        *self.told.borrow_mut() = told;
        self.turn.set(turn);
        self.reach(Reach::default());
        self.focus.set(None);
        self.waiting.borrow_mut().clear();
        if self.ready.get() {
            self.tell(Told::Ready);
        }
    }

    fn fail(&self, reason: impl std::fmt::Display) {
        if !self.closed.get() {
            self.tell(Told::Failed(format!("This page could not open: {reason}")));
        }
    }

    /// Makes the view once its browser runs.
    fn make(&self, environment: ICoreWebView2Environment3) {
        if self.closed.get() {
            return;
        }
        let own = self.own.clone();
        let of = environment.clone();
        let ready = CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(
            move |result, composition: Option<ICoreWebView2CompositionController>| {
                let Some(host) = own.upgrade() else {
                    if let Some(composition) = composition {
                        // The page went while its view was made.
                        let controller = composition.cast::<ICoreWebView2Controller>();
                        // SAFETY: nothing else holds it.
                        let _ = controller.and_then(|controller| unsafe { controller.Close() });
                    }
                    return Ok(());
                };
                let made = result
                    .map_err(anyhow::Error::from)
                    .and_then(|()| composition.context("no view"))
                    .and_then(|composition| host.ready(composition, &of));
                if let Err(error) = made {
                    host.fail(format!("{error:#}"));
                }
                Ok(())
            },
        ));
        // SAFETY: the window lives as long as the native view attached to it.
        let asked =
            unsafe { environment.CreateCoreWebView2CompositionController(self.window, &ready) };
        if let Err(error) = asked {
            // A browser that ended is started again by the next page.
            self.forget_browser();
            self.fail(error);
        }
    }

    /// Sets the view up and loads what it shows.
    fn ready(
        &self,
        composition: ICoreWebView2CompositionController,
        environment: &ICoreWebView2Environment3,
    ) -> anyhow::Result<()> {
        let controller: ICoreWebView2Controller = composition.cast()?;
        // SAFETY: the view is this page's own, used on the thread that made it.
        unsafe {
            if self.closed.get() {
                controller.Close()?;
                return Ok(());
            }
            let webview = controller.CoreWebView2()?;
            controller
                .cast::<ICoreWebView2Controller3>()?
                .SetShouldDetectMonitorScaleChanges(false)?;
            *self.made.borrow_mut() = Some(View {
                composition,
                controller,
                webview: webview.clone(),
            });
            self.apply_visual();
            self.apply_surface();
            self.apply_scale();
            self.apply_scheme();
            self.apply_place();
            self.apply_visible();
            self.settle(&webview)?;
            self.listen(&webview, environment)?;
            let address = match &self.target {
                Target::App => files::HOST.to_owned(),
                Target::Site(site) => site.url.clone(),
            };
            webview.Navigate(&HSTRING::from(address))?;
        }
        self.note_place("made, ");
        Ok(())
    }

    /// What the page may do beyond drawing: little.
    unsafe fn settle(&self, webview: &ICoreWebView2) -> windows::core::Result<()> {
        let site = matches!(self.target, Target::Site(_));
        // SAFETY: as in `ready`.
        unsafe {
            let settings = webview.Settings()?;
            settings.SetIsStatusBarEnabled(false)?;
            settings.SetAreHostObjectsAllowed(false)?;
            settings.SetAreDevToolsEnabled(cfg!(debug_assertions))?;
            settings.SetIsZoomControlEnabled(false)?;
            settings.SetAreDefaultScriptDialogsEnabled(site)?;
            settings.SetIsBuiltInErrorPageEnabled(site)?;
            if let Ok(settings) = settings.cast::<ICoreWebView2Settings3>() {
                // Keys such as F5 and Ctrl+P are the app's.
                settings.SetAreBrowserAcceleratorKeysEnabled(false)?;
            }
            if let Ok(settings) = settings.cast::<ICoreWebView2Settings4>() {
                settings.SetIsPasswordAutosaveEnabled(false)?;
                settings.SetIsGeneralAutofillEnabled(false)?;
            }
            if let Ok(settings) = settings.cast::<ICoreWebView2Settings5>() {
                settings.SetIsPinchZoomEnabled(false)?;
            }
            if let Ok(settings) = settings.cast::<ICoreWebView2Settings6>() {
                settings.SetIsSwipeNavigationEnabled(false)?;
            }
        }
        Ok(())
    }

    unsafe fn listen(
        &self,
        webview: &ICoreWebView2,
        environment: &ICoreWebView2Environment3,
    ) -> anyhow::Result<()> {
        let made = self.made.borrow();
        let made = made.as_ref().context("no view")?;
        let mut token = 0;
        /// Runs a handler with the page it is for, while that lives.
        macro_rules! heard {
            ($handler:ident, |$host:ident, $args:ident| $body:block) => {{
                let own = self.own.clone();
                $handler::create(Box::new(move |_, $args| {
                    let Some($host) = own.upgrade() else {
                        return Ok(());
                    };
                    $body
                    Ok(())
                }))
            }};
        }
        // SAFETY: as in `ready`; each handler is WebView2's until the view closes, and each string
        // it is handed is freed by `take_pwstr`.
        unsafe {
            made.composition.add_CursorChanged(
                &heard!(CursorChangedEventHandler, |host, _args| {
                    host.follow_cursor();
                }),
                &mut token,
            )?;
            made.controller.add_AcceleratorKeyPressed(
                &heard!(AcceleratorKeyPressedEventHandler, |host, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                    args.KeyEventKind(&mut kind)?;
                    let pressed = kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                        || kind == COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN;
                    if !pressed {
                        return Ok(());
                    }
                    let (mut key, mut details) = (0, 0);
                    args.VirtualKey(&mut key)?;
                    args.KeyEventLParam(&mut details)?;
                    if host.window_takes(key, details as isize) {
                        args.SetHandled(true)?;
                    }
                }),
                &mut token,
            )?;
            made.controller.add_GotFocus(
                &heard!(FocusChangedEventHandler, |host, _args| {
                    host.tell_window(ForWindow::Focused);
                }),
                &mut token,
            )?;
            made.controller.add_MoveFocusRequested(
                &heard!(MoveFocusRequestedEventHandler, |host, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut reason = COREWEBVIEW2_MOVE_FOCUS_REASON::default();
                    args.Reason(&mut reason)?;
                    args.SetHandled(true)?;
                    host.tell(Told::LeftByTab {
                        back: reason == COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS,
                    });
                }),
                &mut token,
            )?;
            webview.add_ProcessFailed(
                &heard!(ProcessFailedEventHandler, |host, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                    args.ProcessFailedKind(&mut kind)?;
                    host.note(format_args!("had a process fail, kind {}", kind.0));
                    // The browser's own process, or the one that draws this page: WebView2 starts
                    // the others again by itself.
                    match kind.0 {
                        0 => {
                            host.forget_browser();
                            host.tell(Told::Ended);
                        }
                        1 => host.tell(Told::Ended),
                        _ => {}
                    }
                }),
                &mut token,
            )?;
            webview.add_PermissionRequested(
                &heard!(PermissionRequestedEventHandler, |host, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                    args.PermissionKind(&mut kind)?;
                    // What the user copied is pasted into claude.ai's pages, as in a browser.
                    let pastes = matches!(host.target, Target::Site(_))
                        && kind == COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ;
                    args.SetState(match pastes {
                        true => COREWEBVIEW2_PERMISSION_STATE_ALLOW,
                        false => COREWEBVIEW2_PERMISSION_STATE_DENY,
                    })?;
                }),
                &mut token,
            )?;
            if let Ok(webview) = webview.cast::<ICoreWebView2_4>()
                && matches!(self.target, Target::App)
            {
                webview.add_DownloadStarting(
                    &heard!(DownloadStartingEventHandler, |_host, args| {
                        if let Some(args) = args {
                            args.SetCancel(true)?;
                            args.SetHandled(true)?;
                        }
                    }),
                    &mut token,
                )?;
            }
            webview.add_NavigationStarting(
                &heard!(NavigationStartingEventHandler, |host, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut address = PWSTR::null();
                    args.Uri(&mut address)?;
                    let address = take_pwstr(address);
                    let goes = match &host.target {
                        Target::App => address == files::HOST,
                        Target::Site(_) => site::goes(&address),
                    };
                    if !goes {
                        args.SetCancel(true)?;
                        if matches!(host.target, Target::Site(_)) {
                            site::open_outside(&address);
                        }
                    }
                }),
                &mut token,
            )?;
            webview.add_NewWindowRequested(
                &heard!(NewWindowRequestedEventHandler, |host, args| {
                    let Some(args) = args else { return Ok(()) };
                    let (mut address, mut clicked) = (PWSTR::null(), Default::default());
                    args.Uri(&mut address)?;
                    args.IsUserInitiated(&mut clicked)?;
                    let address = take_pwstr(address);
                    let site = matches!(host.target, Target::Site(_)) && clicked.as_bool();
                    // Signing in with Google needs the window it opens, which WebView2 shows.
                    if site && site::signs_in(&address) {
                        return Ok(());
                    }
                    args.SetHandled(true)?;
                    if site {
                        site::open_outside(&address);
                    }
                }),
                &mut token,
            )?;
            match self.target {
                Target::App => self.serve(webview, environment)?,
                // A site says nothing of itself: it shows from where a browser would show it.
                Target::Site(_) => webview.add_ContentLoading(
                    &heard!(ContentLoadingEventHandler, |host, _args| {
                        host.note("shows a page");
                        host.tell(Told::Shown);
                    }),
                    &mut token,
                )?,
            }
        }
        Ok(())
    }

    /// Answers what the app's own page and its frames load, and hears what it says.
    unsafe fn serve(
        &self,
        webview: &ICoreWebView2,
        environment: &ICoreWebView2Environment3,
    ) -> windows::core::Result<()> {
        // SAFETY: as in `listen`.
        unsafe {
            let every = webview.cast::<ICoreWebView2_22>();
            for address in files::ADDRESSES {
                let address = HSTRING::from(format!("{address}*"));
                match &every {
                    // Frames of other addresses included.
                    Ok(webview) => webview.AddWebResourceRequestedFilterWithRequestSourceKinds(
                        &address,
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                        COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                    )?,
                    Err(_) => webview.AddWebResourceRequestedFilter(
                        &address,
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    )?,
                }
            }
            let mut token = 0;
            let (own, of) = (self.own.clone(), environment.clone());
            webview.add_WebResourceRequested(
                &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                    let (Some(host), Some(args)) = (own.upgrade(), args) else {
                        return Ok(());
                    };
                    host.answer(args, of.clone())
                })),
                &mut token,
            )?;
            webview.AddScriptToExecuteOnDocumentCreated(
                &HSTRING::from(INSIDE),
                &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| {
                    Ok(())
                })),
            )?;
            let own = self.own.clone();
            webview.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    let (Some(host), Some(args)) = (own.upgrade(), args) else {
                        return Ok(());
                    };
                    let mut message = PWSTR::null();
                    args.WebMessageAsJson(&mut message)?;
                    host.hear(&take_pwstr(message));
                    Ok(())
                })),
                &mut token,
            )
        }
    }

    unsafe fn answer(
        &self,
        args: ICoreWebView2WebResourceRequestedEventArgs,
        environment: ICoreWebView2Environment3,
    ) -> windows::core::Result<()> {
        let Some(views) = self.views.upgrade() else {
            return Ok(());
        };
        // SAFETY: as in `listen`; the arguments stay valid until their deferral is completed.
        let (address, range, deferral) = unsafe {
            let request = args.Request()?;
            let mut address = PWSTR::null();
            request.Uri(&mut address)?;
            let address = take_pwstr(address);
            let mut range = PWSTR::null();
            let headers = request.Headers()?;
            let range = headers
                .GetHeader(&HSTRING::from("Range"), &mut range)
                .is_ok()
                .then(|| take_pwstr(range));
            (address, range, args.GetDeferral()?)
        };
        let id = views.hold(Request {
            args,
            deferral,
            environment,
        });
        let (client, thread) = (self.client.clone(), self.thread.clone());
        runtime::spawn(async move {
            let answer = files::read(client, &address, range).await;
            thread.run(move |views| views.answer(id, answer));
        });
        Ok(())
    }

    /// Something the app's own page said.
    fn hear(&self, message: &str) {
        let Ok(said) = serde_json::from_str::<Value>(message) else {
            return;
        };
        let kind = said["type"].as_str().unwrap_or_default();
        if kind != "ready" && said["turn"] != self.turn.get() {
            return;
        }
        match kind {
            "ready" => {
                self.ready.set(true);
                let waiting = std::mem::take(&mut *self.waiting.borrow_mut());
                self.tell(Told::Ready);
                for message in waiting {
                    self.send(message);
                }
            }
            "shown" => self.tell(Told::Shown),
            "wheel" => {
                if let Ok(reach) = serde_json::from_value::<Reach>(said) {
                    self.reach(reach);
                }
            }
            "wheelLeft" => self.tell(Told::WheelLeft {
                x: said["x"].as_f64().unwrap_or_default() as f32,
                y: said["y"].as_f64().unwrap_or_default() as f32,
            }),
            _ => self.tell(Told::Said(said)),
        }
    }

    fn with(&self, act: impl FnOnce(&View) -> windows::core::Result<()>) {
        if let Some(made) = &*self.made.borrow() {
            // A view whose browser ended refuses everything, and says so itself (`ProcessFailed`).
            let _ = act(made);
        }
    }

    pub fn send(&self, message: String) {
        if self.made.borrow().is_none() {
            self.waiting.borrow_mut().push(message);
            return;
        }
        // SAFETY: the string lives through the call.
        self.with(|made| unsafe { made.webview.PostWebMessageAsJson(&HSTRING::from(message)) });
    }

    /// Draws into `visual` from now on, or nowhere.
    pub fn draw_into(&self, visual: Option<Visual>) {
        *self.visual.borrow_mut() = visual;
        self.apply_visual();
    }

    fn apply_visual(&self) {
        let visual = self.visual.borrow();
        let visual = visual
            .as_ref()
            .map(|visual| IUnknown::from(visual.0.clone()));
        // SAFETY: the visual is the window's own.
        self.with(|made| unsafe { made.composition.SetRootVisualTarget(visual.as_ref()) });
        self.tell_window(ForWindow::Draws);
    }

    pub fn placed(&self, place: WindowsNativeViewPlace) {
        self.place.set(Some(place));
        self.apply_place();
        self.note_place("");
    }

    fn apply_place(&self) {
        let Some(WindowsNativeViewPlace { origin, size }) = self.place.get() else {
            return;
        };
        let bounds = RECT {
            left: origin.0,
            top: origin.1,
            right: origin.0 + size.0.max(1),
            bottom: origin.1 + size.1.max(1),
        };
        // SAFETY: plain numbers.
        self.with(|made| unsafe { made.controller.SetBounds(bounds) });
    }

    /// The window moved on the display.
    pub fn window_moved(&self) {
        // SAFETY: tells the view to look where its window is.
        self.with(|made| unsafe { made.controller.NotifyParentWindowPositionChanged() });
    }

    pub fn scale(&self, scale: f32) {
        self.scale.set(scale);
        self.apply_scale();
    }

    fn apply_scale(&self) {
        let scale = f64::from(self.scale.get());
        // SAFETY: a plain number.
        self.with(|made| unsafe {
            let controller = made.controller.cast::<ICoreWebView2Controller3>()?;
            controller.SetRasterizationScale(scale)
        });
    }

    pub fn surface(&self, color: Rgba) {
        self.surface.set(color);
        self.apply_surface();
    }

    /// Opaque, so that a picture of the page is whole: a dialog blurs that over what is still
    /// live beneath it.
    fn apply_surface(&self) {
        let Rgba { r, g, b, .. } = self.surface.get();
        let [r, g, b] = [r, g, b].map(|value| (value * 255.).round() as u8);
        let color = COREWEBVIEW2_COLOR {
            A: 255,
            R: r,
            G: g,
            B: b,
        };
        // SAFETY: plain numbers.
        self.with(|made| unsafe {
            let controller = made.controller.cast::<ICoreWebView2Controller2>()?;
            controller.SetDefaultBackgroundColor(color)
        });
    }

    pub fn dark(&self, dark: bool) {
        self.dark.set(dark);
        self.apply_scheme();
    }

    fn apply_scheme(&self) {
        let scheme = match self.dark.get() {
            true => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
            false => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
        };
        // SAFETY: a plain number.
        self.with(|made| unsafe {
            let webview = made.webview.cast::<ICoreWebView2_13>()?;
            webview.Profile()?.SetPreferredColorScheme(scheme)
        });
    }

    pub fn show(&self, visible: bool) {
        self.visible.set(visible);
        self.apply_visible();
        self.note_place("");
    }

    fn apply_visible(&self) {
        let visible = self.visible.get();
        // SAFETY: plain values.
        self.with(|made| unsafe {
            if let Ok(webview) = made.webview.cast::<ICoreWebView2_19>() {
                webview.SetMemoryUsageTargetLevel(match visible {
                    true => COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
                    false => COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
                })?;
            }
            made.controller.SetIsVisible(visible)
        });
    }

    fn follow_cursor(&self) {
        self.with(|made| {
            let mut cursor = HCURSOR::default();
            // SAFETY: WebView2 fills in a cursor of its own, which it keeps.
            unsafe { made.composition.Cursor(&mut cursor)? };
            let shared = &self.shared.cursor;
            shared.store(cursor.0 as isize, Ordering::Relaxed);
            Ok(())
        });
        self.tell_window(ForWindow::Cursor);
    }

    /// A mouse message for the page.
    pub fn mouse(&self, event: WindowsNativeViewMouse) {
        // SAFETY: plain values. The kinds are the messages' own numbers, and the keys their flags.
        self.with(|made| unsafe {
            made.composition.SendMouseInput(
                COREWEBVIEW2_MOUSE_EVENT_KIND(event.message as i32),
                COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS(event.keys as i32),
                event.data as u32,
                POINT {
                    x: event.position.0,
                    y: event.position.1,
                },
            )
        });
    }

    /// Goes to its site's page again.
    pub fn load_again(&self) {
        if let Target::Site(site) = &self.target {
            self.note("loads again");
            let address = HSTRING::from(site.url.as_str());
            // SAFETY: the string lives through the call.
            self.with(|made| unsafe { made.webview.Navigate(&address) });
        }
    }

    pub fn move_focus(&self, reason: COREWEBVIEW2_MOVE_FOCUS_REASON) {
        if self.made.borrow().is_none() {
            self.focus.set(Some(reason));
            return;
        }
        // SAFETY: a plain number.
        self.with(|made| unsafe { made.controller.MoveFocus(reason) });
    }

    /// Takes the keyboard it was given before it existed. The page says so, once it is sure that nothing
    /// else in the window was given it since.
    pub fn take_keyboard(&self) {
        if let Some(reason) = self.focus.take() {
            self.move_focus(reason);
        }
    }

    pub fn picture(&self, taken: Taken) {
        let made = self.made.borrow();
        let Some(made) = made.as_ref().filter(|_| self.visible.get()) else {
            return taken(None);
        };
        // The handler runs once, or never for a view that closes first, which drops it.
        let taken = Cell::new(Some(taken));
        // SAFETY: the stream is this call's own, read once WebView2 has written it.
        unsafe {
            let Ok(stream) = CreateStreamOnHGlobal(Default::default(), true) else {
                return;
            };
            let written = stream.clone();
            let handler = CapturePreviewCompletedHandler::create(Box::new(move |result| {
                if let Some(taken) = taken.take() {
                    taken(result.ok().and_then(|()| bytes_of(&written)));
                }
                Ok(())
            }));
            let _ = made.webview.CapturePreview(
                COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                &stream,
                &handler,
            );
        }
    }

    pub fn close(&self) {
        if self.closed.replace(true) {
            return;
        }
        if let Some(made) = self.made.borrow_mut().take() {
            // SAFETY: nothing uses the view after.
            let _ = unsafe { made.controller.Close() };
        }
        self.note("closed");
    }
}

/// What a page asked to load, until it is answered.
pub struct Request {
    args: ICoreWebView2WebResourceRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
    environment: ICoreWebView2Environment3,
}

impl Request {
    pub fn answer(self, answer: Response<Vec<u8>>) {
        // SAFETY: on the thread they came on, once.
        unsafe {
            if let Ok(answer) = respond(&self.environment, answer) {
                let _ = self.args.SetResponse(&answer);
            }
            let _ = self.deferral.Complete();
        }
    }
}

/// An answer as WebView2 takes it.
fn respond(
    environment: &ICoreWebView2Environment3,
    answer: Response<Vec<u8>>,
) -> windows::core::Result<
    webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2WebResourceResponse,
> {
    let headers: Vec<_> = answer
        .headers()
        .iter()
        .filter_map(|(name, value)| Some(format!("{name}: {}", value.to_str().ok()?)))
        .collect();
    let status = answer.status();
    // SAFETY: the stream copies the bytes, and the strings live through the call.
    unsafe {
        let body: Option<IStream> = SHCreateMemStream(Some(answer.body()));
        environment
            .cast::<ICoreWebView2Environment>()?
            .CreateWebResourceResponse(
                body.as_ref(),
                i32::from(status.as_u16()),
                &HSTRING::from(status.canonical_reason().unwrap_or("OK")),
                &HSTRING::from(headers.join("\r\n")),
            )
    }
}

fn bytes_of(stream: &IStream) -> Option<Vec<u8>> {
    // SAFETY: the stream's memory is its own, locked while it is copied.
    unsafe {
        let global = GetHGlobalFromStream(stream).ok()?;
        let size = GlobalSize(global);
        let data = GlobalLock(global) as *const u8;
        if data.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(data, size).to_vec();
        let _ = GlobalUnlock(global);
        Some(bytes)
    }
}
