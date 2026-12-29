//! claude.ai artifacts shown inside the window (requested 2026-10-29: "When creating artifact
//! can you allow to open it in-app like happens on claude code app? Right now it's opening in
//! the chrome"). claude.ai refuses to be framed (`frame-ancestors 'self'`), so the window shows
//! an artifact in a WebView2 of its own that the page places over the panel or dialog holding it
//! (`ClaudePageViewer.svelte`): a wry child webview of the main window, made outside Tauri, so it
//! carries no IPC, no init scripts and no custom protocols, and what it loads reaches nothing of
//! the app. An artifact is private to the account that published it, so each Claude account has
//! a claude.ai session of its own, a WebView2 profile folder under app data `claude-ai/<account>/`,
//! which the reader signs in to once. Windows only: elsewhere the link opens in the browser. See
//! docs/decisions/pages-on-claude-ai.md.
use serde::Deserialize;

/// The event that tells the page whether a pane has keyboard focus, which the window still has.
#[cfg_attr(not(windows), allow(dead_code))]
const FOCUS_EVENT: &str = "studio-claude-page-focus";
/// The event that tells the page an account's pane ended with its browser process.
#[cfg_attr(not(windows), allow(dead_code))]
const ENDED_EVENT: &str = "studio-claude-page-ended";
/// The event that tells the page an account's pane could not start, and why.
#[cfg_attr(not(windows), allow(dead_code))]
const FAILED_EVENT: &str = "studio-claude-page-failed";

/// What the page hears of a pane that could not start.
#[derive(Clone, serde::Serialize)]
#[cfg_attr(not(windows), allow(dead_code))]
struct Failure {
    account: String,
    error: String,
}
#[cfg(not(windows))]
const UNSUPPORTED: &str = "claude.ai artifacts open in the browser on this computer.";

/// What the page asks of the pane of the view it shows.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Request {
    /// Orders the page's requests: one that arrives after a later one changes nothing.
    pub seq: u64,
    /// The view asking, so that a view going away hides only a pane it showed.
    pub view: String,
    /// The Claude account whose claude.ai session shows the artifact.
    pub account: String,
    pub url: String,
    /// Which loading of the artifact the view shows: a new one loads the artifact again.
    pub load: String,
    /// The view's slot in the window, in CSS pixels, or none while it is hidden or covered.
    pub bounds: Option<Bounds>,
    pub dark: bool,
    /// Why the view hides its pane, as the page saw it, for the journal (`native::journal`).
    #[serde(default)]
    pub why: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A name the page gives a view or a loading: a UUID, or anything as short and plain.
#[cfg_attr(not(windows), allow(dead_code))]
fn plain(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// An account's id as its profile folder is named.
fn account_id(id: &str) -> Result<String, String> {
    uuid::Uuid::parse_str(id)
        .ok()
        .filter(|_| id.len() == 36)
        .map(|id| id.to_string())
        .ok_or_else(|| "Unknown account".into())
}

impl Request {
    /// The request as it is carried out, or why it is refused: only an artifact's own link on
    /// claude.ai, in a slot inside the window.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn checked(mut self) -> Result<Self, String> {
        if !plain(&self.view) || !plain(&self.load) {
            return Err("Unknown view".into());
        }
        self.account = account_id(&self.account)?;
        if !crate::providers::published_artifacts::valid_url(&self.url) {
            return Err("Only claude.ai artifacts open here".into());
        }
        self.bounds = match self.bounds {
            Some(b) if [b.x, b.y, b.width, b.height].iter().any(|v| !v.is_finite()) => {
                return Err("Unknown place".into())
            }
            // A slot not laid out yet shows nothing.
            Some(b) if b.width < 1.0 || b.height < 1.0 => None,
            bounds => bounds,
        };
        // Only a short line of plain text goes to the journal.
        self.why = self
            .why
            .filter(|why| why.len() <= 200 && !why.chars().any(char::is_control));
        Ok(self)
    }
}

/// Where a link the pane follows opens.
#[derive(Debug, PartialEq)]
#[cfg_attr(not(windows), allow(dead_code))]
enum Destination {
    /// In the pane: claude.ai, and every page it signs in through.
    Pane,
    /// In the browser, or the mail or phone app.
    Outside,
    /// Nowhere: files, scripts and the browser's own pages.
    Nowhere,
}

#[cfg_attr(not(windows), allow(dead_code))]
fn destination(url: &str) -> Destination {
    let scheme = url
        .split_once(':')
        .map(|(scheme, _)| scheme.to_ascii_lowercase());
    match scheme.as_deref() {
        Some("https") => Destination::Pane,
        Some("http" | "mailto" | "tel") => Destination::Outside,
        _ => Destination::Nowhere,
    }
}

/// Whether a window a page opens on a click stays in the pane's session instead of going to the
/// browser. Continue with Google opens Google's sign-in in a window and takes the result from it
/// through `window.opener`, which a window in the browser does not have: it ended blank at
/// `gsi/transform`, and claude.ai, handed no window, showed its sign-in error.
#[cfg_attr(not(windows), allow(dead_code))]
fn answers_its_opener(url: &str) -> bool {
    tauri::Url::parse(url)
        .is_ok_and(|url| url.scheme() == "https" && url.host_str() == Some("accounts.google.com"))
}

/// Shows an artifact in its account's pane, or hides the pane a view showed.
#[tauri::command]
pub async fn claude_page(
    app: tauri::AppHandle,
    call: crate::calls::Call,
    request: Request,
) -> Result<(), String> {
    crate::panics::caught(async move {
        call.once(async move {
            #[cfg(windows)]
            {
                let request = request.checked()?;
                native::on_window(&app, move |app| native::apply(app, request)).await
            }
            #[cfg(not(windows))]
            {
                let _ = (app, request);
                Err(UNSUPPORTED.into())
            }
        })
        .await
    })
    .await
}

/// Closes the panes of every account but `keep`, the accounts whose artifacts chats still show.
#[tauri::command]
pub async fn close_claude_pages(
    app: tauri::AppHandle,
    call: crate::calls::Call,
    keep: Vec<String>,
) -> Result<(), String> {
    crate::panics::caught(async move {
        call.once(async move {
            let keep = keep
                .iter()
                .map(|id| account_id(id))
                .collect::<Result<Vec<_>, _>>()?;
            #[cfg(windows)]
            {
                native::on_window(&app, move |app| {
                    native::journal::open(app);
                    native::close_except(&keep);
                    Ok(())
                })
                .await
            }
            #[cfg(not(windows))]
            {
                let _ = (app, keep);
                Ok(())
            }
        })
        .await
    })
    .await
}

/// A new document in the window shows no panes, and numbers its requests from the start.
pub fn page_loaded(app: &tauri::AppHandle) {
    #[cfg(windows)]
    {
        native::journal::open(app);
        let _ = app.run_on_main_thread(native::reset);
    }
    #[cfg(not(windows))]
    let _ = app;
}

/// The page's background or zoom changed, which the panes over it share.
pub fn restyle(app: &tauri::AppHandle) {
    #[cfg(windows)]
    {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || native::restyle(&handle));
    }
    #[cfg(not(windows))]
    let _ = app;
}

/// The window moved, which WebView2 needs to hear to place the pane's own menus and dialogs.
/// Runs on the window thread, as the window's events do.
pub fn window_moved() {
    #[cfg(windows)]
    native::moved();
}

#[cfg(windows)]
mod native {
    use super::{
        answers_its_opener, destination, Bounds, Destination, Failure, Request, ENDED_EVENT,
        FAILED_EVENT, FOCUS_EVENT,
    };
    use crate::appearance::Appearance;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::time::{Duration, Instant};
    use tauri::{AppHandle, Manager};
    use webview2_com::{
        CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler,
        CreateCoreWebView2EnvironmentCompletedHandler,
        Microsoft::Web::WebView2::Win32::{
            CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2Controller,
            ICoreWebView2Environment, ICoreWebView2EnvironmentOptions,
        },
    };
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::{
        Foundation::HWND,
        Globalization::{
            GetUserDefaultUILanguage, LCIDToLocaleName, LOCALE_ALLOW_NEUTRAL_NAMES, MAX_LOCALE_NAME,
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GetClassNameW, GetParent, GetWindow, ShowWindow,
            GW_CHILD, GW_HWNDNEXT, SW_HIDE, WINDOW_EX_STYLE, WS_CHILD,
        },
    };
    use wry::{
        dpi::{LogicalPosition, LogicalSize},
        MemoryUsageLevel, Rect, Theme, WebView, WebViewBuilder, WebViewBuilderExtWindows,
        WebViewExtWindows,
    };

    /// How long a pane's WebView2 may take to start before a new request starts it again: its
    /// loader gives up after about a minute (65 seconds for a profile that could not start, seen
    /// 2026-12-08), so one that never answers has stopped.
    const START_PATIENCE: Duration = Duration::from_secs(120);

    struct Pane {
        account: String,
        webview: WebView,
        /// The window wry made to hold it, inside the main window.
        container: isize,
        /// The main window it was made in: one built again (window_recovery.rs) needs new panes.
        window: isize,
        url: String,
        load: String,
        dark: bool,
    }

    #[derive(Default)]
    struct Panes {
        list: Vec<Pane>,
        /// The latest request that showed a pane: a hide must come from its view, and a pane
        /// still starting shows as it asks once it can.
        shown: Option<Request>,
        /// The latest request carried out.
        seq: u64,
        /// The accounts whose WebView2 is starting, since when.
        starting: HashMap<String, Instant>,
    }

    /// An account's WebView2 that started, and made a controller of its own in a hidden window:
    /// it answers, so wry makes the pane at once.
    struct Started {
        environment: ICoreWebView2Environment,
        _probe: Probe,
    }

    /// The controller that showed WebView2 answers, and the hidden window that holds it, which
    /// go once the pane is made or not wanted.
    struct Probe {
        controller: ICoreWebView2Controller,
        holder: isize,
    }
    impl Drop for Probe {
        fn drop(&mut self) {
            // SAFETY: a controller and a window made on this thread, which only this holds.
            unsafe {
                let _ = self.controller.Close();
                let _ = DestroyWindow(HWND(self.holder as _));
            }
        }
    }

    /// What the page asked of the panes and what they did, a line each in app data
    /// `diagnostics/claude-pages.log`, written off the window thread (2026-12-10: a panel the
    /// user could not close after a rewind left nothing that told what its pane did). The file
    /// starts again once it passes a megabyte, keeping the one before as `claude-pages.old.log`.
    pub mod journal {
        use std::io::Write;
        use std::path::{Path, PathBuf};
        use std::sync::{mpsc, OnceLock};
        use tauri::{AppHandle, Manager};

        static LINES: OnceLock<mpsc::Sender<String>> = OnceLock::new();
        const NAME: &str = "claude-pages.log";
        const BEFORE: &str = "claude-pages.old.log";
        const KEEP: u64 = 1 << 20;

        /// Starts the journal of this run in the app's diagnostics folder, once.
        pub fn open(app: &AppHandle) {
            if LINES.get().is_some() {
                return;
            }
            let Ok(data) = app.path().app_local_data_dir() else {
                return;
            };
            let folder = data.join("diagnostics");
            LINES.get_or_init(|| {
                let (lines, written) = mpsc::channel::<String>();
                let _ = std::thread::Builder::new()
                    .name("claude-pages-journal".into())
                    .spawn(move || written.into_iter().for_each(|line| write(&folder, &line)));
                lines
            });
        }

        /// Notes what happened now, if the journal is open.
        pub fn note(what: impl std::fmt::Display) {
            let Some(lines) = LINES.get() else { return };
            let _ = lines.send(format!("{} {what}\n", now()));
        }

        fn now() -> String {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .and_then(|since| i64::try_from(since.as_millis()).ok())
                .and_then(chrono::DateTime::from_timestamp_millis)
                .map(|time| time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
                .unwrap_or_default()
        }

        pub fn write(folder: &Path, line: &str) {
            let path: PathBuf = folder.join(NAME);
            if std::fs::metadata(&path).is_ok_and(|file| file.len() > KEEP) {
                let _ = std::fs::rename(&path, folder.join(BEFORE));
            }
            let _ = std::fs::create_dir_all(folder);
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
            {
                let _ = file.write_all(line.as_bytes());
            }
        }
    }

    /// The first characters of an id, enough to tell views, loads and accounts apart.
    fn short(id: &str) -> &str {
        id.get(..8).unwrap_or(id)
    }

    thread_local! {
        static PANES: RefCell<Panes> = RefCell::new(Panes::default());
        /// Each account's WebView2 as it answers, until the window thread builds its pane.
        static STARTED: RefCell<HashMap<String, Result<Started, String>>> =
            RefCell::new(HashMap::new());
    }

    /// Runs `work` on the window thread, where WebView2 lives, and waits for its answer.
    pub async fn on_window<T: Send + 'static>(
        app: &AppHandle,
        work: impl FnOnce(&AppHandle) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let (done, answer) = tokio::sync::oneshot::channel();
        let handle = app.clone();
        app.run_on_main_thread(move || {
            let _ = done.send(work(&handle));
        })
        .map_err(|_| "The window is not answering")?;
        answer.await.map_err(|_| "The window is not answering")?
    }

    /// A slot's place in the window, whose page shows each of its pixels `zoom` times as large.
    pub fn rect(bounds: Bounds, zoom: f64) -> Rect {
        Rect {
            position: LogicalPosition::new(bounds.x * zoom, bounds.y * zoom).into(),
            size: LogicalSize::new(bounds.width * zoom, bounds.height * zoom).into(),
        }
    }

    /// The page's background while claude.ai loads, so a pane never flashes.
    fn background(app: &AppHandle) -> (u8, u8, u8, u8) {
        app.state::<Appearance>()
            .background()
            .map_or((17, 17, 19, 255), Into::into)
    }

    fn zoom(app: &AppHandle) -> f64 {
        app.state::<Appearance>().zoom()
    }

    pub fn restyle(app: &AppHandle) {
        PANES.with_borrow(|panes| {
            for pane in &panes.list {
                let _ = pane.webview.set_background_color(background(app));
                let _ = pane.webview.zoom(zoom(app));
            }
        });
    }

    pub fn apply(app: &AppHandle, request: Request) -> Result<(), String> {
        let window = app
            .get_webview_window("main")
            .ok_or("The window is not open")?;
        let hwnd = window.hwnd().map_err(|_| "The window is not open")?.0 as isize;
        journal::open(app);
        let asked = format!(
            "{} {} asks {}",
            request.seq,
            short(&request.view),
            short(&request.account)
        );
        let Some(bounds) = request.bounds else {
            let why = request.why.as_deref().unwrap_or("hidden");
            PANES.with_borrow_mut(|panes| {
                if !newer(panes, request.seq) {
                    return journal::note(format_args!("{asked} to hide ({why}): late"));
                }
                match panes.shown.as_ref() {
                    Some(shown) if shown.view == request.view => {
                        panes.shown = None;
                        for pane in &panes.list {
                            hide(pane);
                        }
                        journal::note(format_args!("{asked} to hide ({why}): hidden"));
                    }
                    shown => journal::note(format_args!(
                        "{asked} to hide ({why}): left to {}",
                        shown.map_or("nobody", |shown| short(&shown.view))
                    )),
                }
            });
            return Ok(());
        };
        let asked = format!(
            "{asked} to show {} at {:.0},{:.0} {:.0}x{:.0} (load {})",
            request.url.rsplit('/').next().unwrap_or_default(),
            bounds.x,
            bounds.y,
            bounds.width,
            bounds.height,
            short(&request.load)
        );
        PANES.with_borrow_mut(|panes| {
            if !newer(panes, request.seq) {
                journal::note(format_args!("{asked}: late"));
                return Ok(());
            }
            // Panes of a window that is gone went with it.
            let (kept, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut panes.list)
                .into_iter()
                .partition(|pane| pane.window == hwnd);
            panes.list = kept;
            gone.into_iter().for_each(close);
            panes.shown = Some(request.clone());
            for pane in panes.list.iter().filter(|p| p.account != request.account) {
                hide(pane);
            }
            if let Some(pane) = panes
                .list
                .iter_mut()
                .find(|pane| pane.account == request.account)
            {
                let loads = pane.url != request.url || pane.load != request.load;
                let shown = show(app, pane, &request, bounds);
                journal::note(format_args!(
                    "{asked}: {}{}",
                    if loads { "loaded, " } else { "" },
                    match &shown {
                        Ok(()) => placed(pane),
                        Err(error) => error.clone(),
                    }
                ));
                return shown;
            }
            // Its WebView2 starts without holding up the window thread, where every other pane,
            // the page's next requests and the window's own controls wait while wry makes one:
            // a profile that could not start held them for 65 seconds, and its pane stayed over
            // the page, empty, for good (2026-12-08). The pane shows once it can, as the page asks
            // then (`begun`).
            let now = Instant::now();
            let starting = panes
                .starting
                .get(&request.account)
                .is_some_and(|since| now.duration_since(*since) < START_PATIENCE);
            if starting {
                journal::note(format_args!("{asked}: waits for its start"));
            } else {
                if let Err(error) = start(app, &request.account, hwnd) {
                    journal::note(format_args!("{asked}: {error}"));
                    return Err(error);
                }
                journal::note(format_args!("{asked}: starting"));
                panes.starting.insert(request.account.clone(), now);
            }
            Ok(())
        })
    }

    /// Starts an account's WebView2, in its own profile folder, as wry starts one: without Edge's
    /// mini menu and SmartScreen, in the user's language. A controller of its own, in a hidden
    /// window, then shows it answers: making one is the step that held the window thread for 65
    /// seconds when wry made it, and its answer comes back to the window thread, which then has
    /// wry make the pane at once (`begun`).
    fn start(app: &AppHandle, account: &str, main: isize) -> Result<(), String> {
        let folder = app
            .path()
            .app_local_data_dir()
            .map_err(|_| "Cannot locate app data")?
            .join("claude-ai")
            .join(account);
        std::fs::create_dir_all(&folder).map_err(|e| format!("Cannot keep claude.ai here: {e}"))?;
        let options = CoreWebView2EnvironmentOptions::default();
        // SAFETY: setters of options this function owns.
        unsafe {
            options.set_additional_browser_arguments(
                "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection".into(),
            );
            options.set_are_browser_extensions_enabled(false);
            options.set_language(language());
        }
        // SAFETY: a hidden child of the main window, on its thread.
        let holder = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                PCWSTR::null(),
                WS_CHILD,
                0,
                0,
                0,
                0,
                Some(HWND(main as _)),
                None,
                None,
                None,
            )
        }
        .map_err(|e| format!("claude.ai did not start: {}", described(&e)))?
        .0 as isize;
        let (handle, named) = (app.clone(), account.to_owned());
        let answered = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
            move |error, environment| {
                let environment = match error
                    .map_err(|e| described(&e))
                    .and_then(|()| environment.ok_or_else(String::new))
                {
                    Ok(environment) => environment,
                    Err(error) => {
                        settle(&handle, &named, Err(error), holder);
                        return Ok(());
                    }
                };
                watch_browser(&environment, &named);
                let (app, account, answering) =
                    (handle.clone(), named.clone(), environment.clone());
                let made = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                    move |error, controller| {
                        let started = error
                            .map_err(|e| described(&e))
                            .and_then(|()| controller.ok_or_else(String::new))
                            .map(|controller| Started {
                                environment: answering.clone(),
                                _probe: Probe { controller, holder },
                            });
                        settle(&app, &account, started, holder);
                        Ok(())
                    },
                ));
                // SAFETY: a live environment and the hidden window made for it, on the window
                // thread, with a handler WebView2 keeps until it answers.
                if let Err(error) =
                    unsafe { environment.CreateCoreWebView2Controller(HWND(holder as _), &made) }
                {
                    settle(&handle, &named, Err(described(&error)), holder);
                }
                Ok(())
            },
        ));
        // SAFETY: WebView2's own entry point, with a folder and options that outlive the call
        // and a handler it keeps until it answers.
        unsafe {
            CreateCoreWebView2EnvironmentWithOptions(
                PCWSTR::null(),
                &HSTRING::from(folder.as_os_str()),
                &ICoreWebView2EnvironmentOptions::from(options),
                &answered,
            )
        }
        .map_err(|e| {
            // SAFETY: the hidden window made above, which nothing else holds.
            let _ = unsafe { DestroyWindow(HWND(holder as _)) };
            format!("claude.ai did not start: {}", described(&e))
        })
    }

    /// Notes when the browser of an account's WebView2 ends, and how: once every pane of it
    /// closed, or failing.
    fn watch_browser(environment: &ICoreWebView2Environment, account: &str) {
        use webview2_com::{
            BrowserProcessExitedEventHandler,
            Microsoft::Web::WebView2::Win32::{
                ICoreWebView2Environment5, COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND,
                COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND_NORMAL,
            },
        };
        use windows::core::Interface;
        let Ok(environment) = environment.cast::<ICoreWebView2Environment5>() else {
            return;
        };
        let account = short(account).to_string();
        let ended = BrowserProcessExitedEventHandler::create(Box::new(move |_, args| {
            let (mut kind, mut process) = (COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND::default(), 0);
            if let Some(args) = args {
                // SAFETY: WebView2 calls this on the window thread with live event arguments.
                unsafe {
                    let _ = args.BrowserProcessExitKind(&mut kind);
                    let _ = args.BrowserProcessId(&mut process);
                }
            }
            let how = if kind == COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND_NORMAL {
                "ended"
            } else {
                "failed"
            };
            journal::note(format_args!("{account}: browser {process} {how}"));
            Ok(())
        }));
        let mut token = 0;
        // SAFETY: a live environment on the window thread, with a handler it keeps.
        let _ = unsafe { environment.add_BrowserProcessExited(&ended, &mut token) };
    }

    /// Keeps how an account's WebView2 answered for the window thread, which builds its pane
    /// after what it is doing now. One that failed leaves no window.
    fn settle(app: &AppHandle, account: &str, started: Result<Started, String>, holder: isize) {
        journal::note(format_args!(
            "{}: WebView2 {}",
            short(account),
            match &started {
                Ok(_) => "answered".to_string(),
                Err(error) => format!("did not start: {error}"),
            }
        ));
        let started = started.map_err(|error| {
            // SAFETY: the hidden window made for it, which nothing else holds.
            let _ = unsafe { DestroyWindow(HWND(holder as _)) };
            if error.is_empty() {
                "claude.ai did not start.".to_string()
            } else {
                format!("claude.ai did not start: {error}")
            }
        });
        // One it replaces closes its probe after the borrow, which nothing then holds.
        let replaced = STARTED.with_borrow_mut(|all| all.insert(account.to_owned(), started));
        drop(replaced);
        let account = account.to_owned();
        later(app, move |app| begun(app, &account));
    }

    /// The user's display language, as wry tells WebView2 it.
    fn language() -> String {
        let mut name = [0u16; MAX_LOCALE_NAME as usize];
        // SAFETY: a buffer as long as the longest locale name.
        unsafe {
            LCIDToLocaleName(
                GetUserDefaultUILanguage() as u32,
                Some(&mut name),
                LOCALE_ALLOW_NEUTRAL_NAMES,
            );
        }
        String::from_utf16_lossy(&name)
    }

    /// A Windows error as a line for the panel.
    fn described(error: &windows::core::Error) -> String {
        let message = error.message();
        let message = message.trim().trim_end_matches('.');
        if message.is_empty() {
            format!("{:#010X}", error.code().0)
        } else {
            message.to_string()
        }
    }

    /// Runs `work` on the window thread after what it is doing now: WebView2's callbacks run on
    /// that thread, where Tauri would run the work at once, inside the callback.
    fn later(app: &AppHandle, work: impl FnOnce(&AppHandle) + Send + 'static) {
        let app = app.clone();
        std::thread::spawn(move || {
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || work(&handle));
        });
    }

    /// An account's WebView2 answered: its pane is built for what the page asks of that account
    /// now, hidden until it can show it, or the page hears why it could not start.
    fn begun(app: &AppHandle, account: &str) {
        let Some(started) = STARTED.with_borrow_mut(|all| all.remove(account)) else {
            return;
        };
        PANES.with_borrow_mut(|panes| panes.starting.remove(account));
        // Its probe goes when this ends, once wry made the pane with WebView2 answering.
        let Started {
            environment,
            _probe: _answers,
        } = match started {
            Ok(started) => started,
            Err(error) => return failed(app, account, error),
        };
        // Another chat, Settings or a closed panel may have come meanwhile; the environment
        // goes then, and its browser with it.
        let Some((request, bounds)) = PANES.with_borrow(|panes| wanted(panes, account)) else {
            journal::note(format_args!("{}: not wanted any more", short(account)));
            return;
        };
        let Some(window) = app.get_webview_window("main") else {
            return;
        };
        let Ok(hwnd) = window.hwnd().map(|hwnd| hwnd.0 as isize) else {
            return;
        };
        let pane = match build(app, &window, hwnd, &request, bounds, environment) {
            Ok(pane) => pane,
            Err(error) => {
                journal::note(format_args!("{}: {error}", short(account)));
                return failed(app, account, error);
            }
        };
        let shown = PANES.with_borrow_mut(|panes| {
            if panes.list.iter().any(|p| p.account == account) {
                close(pane);
                return Ok(());
            }
            let mut pane = pane;
            // Requests carried out while WebView2 made it may have moved or hidden it.
            let shown = match wanted(panes, account) {
                Some((now, bounds)) => show(app, &mut pane, &now, bounds),
                None => {
                    hide(&pane);
                    Ok(())
                }
            };
            journal::note(format_args!(
                "{}: made, {}",
                short(account),
                match &shown {
                    Ok(()) => placed(&pane),
                    Err(error) => error.clone(),
                }
            ));
            panes.list.push(pane);
            shown
        });
        if let Err(error) = shown {
            failed(app, account, error);
        }
    }

    /// The request the page last made of an account's pane, and where, while it wants it shown.
    fn wanted(panes: &Panes, account: &str) -> Option<(Request, Bounds)> {
        let shown = panes
            .shown
            .as_ref()
            .filter(|shown| shown.account == account)?;
        Some((shown.clone(), shown.bounds?))
    }

    /// Tells the page why an account's pane cannot show.
    fn failed(app: &AppHandle, account: &str, error: String) {
        journal::note(format_args!("{}: the page hears {error:?}", short(account)));
        let failure = Failure {
            account: account.to_owned(),
            error,
        };
        let _ = tauri::Emitter::emit_to(app, "main", FAILED_EVENT, failure);
    }

    /// Whether a request is later than every one carried out, which it then becomes.
    fn newer(panes: &mut Panes, seq: u64) -> bool {
        if seq <= panes.seq {
            return false;
        }
        panes.seq = seq;
        true
    }

    fn show(
        app: &AppHandle,
        pane: &mut Pane,
        request: &Request,
        bounds: Bounds,
    ) -> Result<(), String> {
        let failed = |e: wry::Error| format!("Cannot show claude.ai here: {e}");
        if pane.dark != request.dark {
            pane.dark = request.dark;
            let _ = pane.webview.set_theme(theme(request.dark));
        }
        if pane.url != request.url || pane.load != request.load {
            pane.webview.load_url(&request.url).map_err(failed)?;
            pane.url = request.url.clone();
            pane.load = request.load.clone();
        }
        pane.webview
            .set_bounds(rect(bounds, zoom(app)))
            .map_err(failed)?;
        let _ = pane
            .webview
            .set_memory_usage_level(MemoryUsageLevel::Normal);
        pane.webview.set_visible(true).map_err(failed)
    }

    /// Where a pane's window is, as Windows has it: shown or not, its place from the main
    /// window's corner in physical pixels, and the windows shown above it there.
    fn placed(pane: &Pane) -> String {
        use windows::Win32::{
            Foundation::RECT,
            UI::WindowsAndMessaging::{GetWindowRect, IsWindowVisible, GW_HWNDPREV},
        };
        let holder = HWND(pane.container as _);
        let (mut rect, mut main) = (RECT::default(), RECT::default());
        // SAFETY: reads of windows of this thread.
        unsafe {
            let shown = IsWindowVisible(holder).as_bool();
            let _ = GetWindowRect(holder, &mut rect);
            let _ = GetWindowRect(HWND(pane.window as _), &mut main);
            let mut above = vec![];
            let mut next = GetWindow(holder, GW_HWNDPREV).ok();
            while let Some(window) = next {
                if IsWindowVisible(window).as_bool() {
                    let mut class = [0u16; 32];
                    let length = GetClassNameW(window, &mut class);
                    let length = usize::try_from(length).unwrap_or(0).min(class.len());
                    above.push(String::from_utf16_lossy(&class[..length]));
                }
                next = GetWindow(window, GW_HWNDPREV).ok();
            }
            format!(
                "{} at {},{} {}x{}, above it: {}",
                if shown { "shown" } else { "hidden" },
                rect.left - main.left,
                rect.top - main.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                if above.is_empty() {
                    "nothing".to_string()
                } else {
                    above.join(", ")
                }
            )
        }
    }

    fn hide(pane: &Pane) {
        let _ = pane.webview.set_visible(false);
        // A hidden pane gives back what memory it can until it shows again.
        let _ = pane.webview.set_memory_usage_level(MemoryUsageLevel::Low);
    }

    fn theme(dark: bool) -> Theme {
        if dark {
            Theme::Dark
        } else {
            Theme::Light
        }
    }

    /// Makes the pane of a request's account in the WebView2 it started, hidden until the page
    /// wants it shown.
    fn build(
        app: &AppHandle,
        window: &tauri::WebviewWindow,
        hwnd: isize,
        request: &Request,
        bounds: Bounds,
        environment: ICoreWebView2Environment,
    ) -> Result<Pane, String> {
        let before = containers(hwnd);
        let opener = app.clone();
        let built = WebViewBuilder::new()
            .with_environment(environment)
            .with_url(&request.url)
            .with_bounds(rect(bounds, zoom(app)))
            .with_visible(false)
            .with_focused(false)
            .with_background_color(background(app))
            .with_devtools(cfg!(debug_assertions))
            .with_hotkeys_zoom(true)
            .with_clipboard(true)
            .with_navigation_handler(move |url| match destination(&url) {
                Destination::Pane => true,
                Destination::Outside => {
                    open_outside(&opener, &url);
                    false
                }
                Destination::Nowhere => false,
            })
            .build_as_child(window);
        let webview = match built {
            Ok(webview) => webview,
            Err(error) => {
                // wry makes the window that holds a pane before WebView2 makes its own, and
                // leaves it behind when WebView2 then fails: it would lie over the page, empty,
                // until the app quits.
                let panes: Vec<isize> =
                    PANES.with_borrow(|panes| panes.list.iter().map(|p| p.container).collect());
                for left in containers(hwnd) {
                    if !before.contains(&left) && !panes.contains(&left) {
                        // SAFETY: a window wry made inside the main window on this thread, which
                        // nothing holds.
                        let _ = unsafe { DestroyWindow(HWND(left as _)) };
                    }
                }
                return Err(format!("Cannot show claude.ai here: {error}"));
            }
        };
        let _ = webview.set_theme(theme(request.dark));
        let _ = webview.zoom(zoom(app));
        let controller = webview.controller();
        let mut container = HWND::default();
        // SAFETY: the pane's live WebView2 controller, on the window thread.
        let _ = unsafe { controller.ParentWindow(&mut container) };
        let container = container.0 as isize;
        watch(app, &webview, &request.account, container);
        Ok(Pane {
            account: request.account.clone(),
            webview,
            container,
            window: hwnd,
            url: request.url.clone(),
            load: request.load.clone(),
            dark: request.dark,
        })
    }

    /// The windows wry made to hold webviews inside the main window: its own page's and the
    /// panes'.
    fn containers(main: isize) -> Vec<isize> {
        let mut found = vec![];
        // SAFETY: walks the main window's children on its own thread.
        let mut next = unsafe { GetWindow(HWND(main as _), GW_CHILD) }.ok();
        while let Some(window) = next {
            let mut class = [0u16; 32];
            // SAFETY: a buffer of the length passed.
            let length = unsafe { GetClassNameW(window, &mut class) };
            let length = usize::try_from(length).unwrap_or(0).min(class.len());
            if String::from_utf16_lossy(&class[..length]) == "WRY_WEBVIEW" {
                found.push(window.0 as isize);
            }
            next = unsafe { GetWindow(window, GW_HWNDNEXT) }.ok();
        }
        found
    }

    /// Tells the page when the pane takes or leaves keyboard focus, opens the windows its pages
    /// ask for in the browser, as a click did, but for a sign-in window that answers the page
    /// that opened it, which WebView2 opens itself, and closes the pane once its browser process
    /// ends, which leaves it empty for good: Reload then builds it again.
    fn watch(app: &AppHandle, webview: &WebView, account: &str, container: isize) {
        use webview2_com::{
            FocusChangedEventHandler,
            Microsoft::Web::WebView2::Win32::{
                COREWEBVIEW2_PROCESS_FAILED_KIND,
                COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
            },
            NewWindowRequestedEventHandler, ProcessFailedEventHandler,
        };
        use windows::core::{BOOL, PWSTR};
        let focus = |focused: bool| {
            let app = app.clone();
            FocusChangedEventHandler::create(Box::new(move |_, _| {
                let _ = tauri::Emitter::emit_to(&app, "main", FOCUS_EVENT, focused);
                Ok(())
            }))
        };
        let opener = app.clone();
        let windows = NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            // SAFETY: WebView2 calls this on the window thread with live event arguments, and
            // the address it returns is freed by `take_pwstr`.
            unsafe {
                let mut clicked = BOOL(0);
                args.IsUserInitiated(&mut clicked)?;
                let clicked = clicked.as_bool();
                let mut uri = PWSTR::null();
                args.Uri(&mut uri)?;
                let uri = webview2_com::take_pwstr(uri);
                // Not handled, which undoes wry's own handler before this one, WebView2 opens
                // the window itself in this session, with its address shown and no way into the
                // app, and it closes with the app.
                let opens_here = clicked && answers_its_opener(&uri);
                args.SetHandled(!opens_here)?;
                if clicked && !opens_here && destination(&uri) != Destination::Nowhere {
                    open_outside(&opener, &uri);
                }
            }
            Ok(())
        }));
        let (handle, account) = (app.clone(), account.to_owned());
        let exited = ProcessFailedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            // SAFETY: WebView2 calls this on the window thread with live event arguments.
            unsafe { args.ProcessFailedKind(&mut kind)? };
            journal::note(format_args!(
                "{}: a process failed, kind {}",
                short(&account),
                kind.0
            ));
            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
                // What it showed went with it: nothing empty stays over the page meanwhile.
                // SAFETY: the pane's holder, on the window thread that made it.
                let _ = unsafe { ShowWindow(HWND(container as _), SW_HIDE) };
                let account = account.clone();
                later(&handle, move |app| ended(app, &account, container));
            }
            Ok(())
        }));
        let controller = webview.controller();
        let mut token = 0;
        // SAFETY: the pane's live WebView2, on the window thread.
        unsafe {
            let _ = controller.add_GotFocus(&focus(true), &mut token);
            let _ = controller.add_LostFocus(&focus(false), &mut token);
            if let Ok(webview) = controller.CoreWebView2() {
                let _ = webview.add_NewWindowRequested(&windows, &mut token);
                let _ = webview.add_ProcessFailed(&exited, &mut token);
            }
        }
    }

    /// The pane of `account` held in `container` lost its browser process: it closes, and the
    /// page hears so.
    fn ended(app: &AppHandle, account: &str, container: isize) {
        let gone = PANES.with_borrow_mut(|panes| {
            let index = panes
                .list
                .iter()
                .position(|p| p.account == account && p.container == container)?;
            Some(panes.list.remove(index))
        });
        if let Some(pane) = gone {
            close(pane);
            journal::note(format_args!("{}: ended with its browser", short(account)));
            let _ = tauri::Emitter::emit_to(app, "main", ENDED_EVENT, account);
        }
    }

    /// Opens a link in the browser off the window thread, which WebView2's events run on.
    fn open_outside(app: &AppHandle, url: &str) {
        use tauri_plugin_opener::OpenerExt;
        let (app, url) = (app.clone(), url.to_owned());
        crate::panics::spawn_blocking(move || {
            let _ = app.opener().open_url(url, None::<&str>);
        });
    }

    /// Closes a pane. wry's own drop would also remove the main window's hook that keeps Tauri's
    /// webview the size of the window (`dettach_parent_subclass`, which it runs for a child
    /// webview too), so the pane closes its WebView2 and its holder itself and leaves wry's
    /// handle unused.
    fn close(pane: Pane) {
        journal::note(format_args!("{}: closed", short(&pane.account)));
        let Pane {
            webview,
            container,
            window,
            ..
        } = pane;
        // SAFETY: the pane's controller, on the window thread; its holder is destroyed only
        // while it is still the window wry made inside this pane's main window.
        unsafe {
            let _ = webview.controller().Close();
            let holder = HWND(container as _);
            if GetParent(holder).is_ok_and(|parent| parent.0 as isize == window) {
                let _ = DestroyWindow(holder);
            }
        }
        std::mem::forget(webview);
    }

    pub fn close_except(keep: &[String]) {
        let kept: Vec<_> = keep.iter().map(|account| short(account)).collect();
        journal::note(format_args!("keeps {}", kept.join(" ")));
        PANES.with_borrow_mut(|panes| {
            let (kept, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut panes.list)
                .into_iter()
                .partition(|pane| keep.contains(&pane.account));
            panes.list = kept;
            gone.into_iter().for_each(close);
        });
    }

    pub fn reset() {
        journal::note("a new page: panes closed");
        PANES.with_borrow_mut(|panes| {
            std::mem::take(&mut panes.list).into_iter().for_each(close);
            panes.shown = None;
            panes.seq = 0;
            panes.starting.clear();
        });
    }

    pub fn moved() {
        let _ = PANES.try_with(|cell| {
            if let Ok(panes) = cell.try_borrow() {
                for pane in &panes.list {
                    // SAFETY: the pane's live controller, on the window thread.
                    let _ = unsafe {
                        pane.webview
                            .controller()
                            .NotifyParentWindowPositionChanged()
                    };
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(bounds: Option<Bounds>) -> Request {
        Request {
            seq: 1,
            view: "8d7cf1b4-6a0f-4b8e-9a52-2f8c7c3d1e90".into(),
            account: "6C3F1E2A-8B9D-4E7F-A1B2-C3D4E5F60718".into(),
            url: "https://claude.ai/artifact/D6UUK2MDNtEQ65Mn61b3ax".into(),
            load: "1".into(),
            bounds,
            dark: true,
            why: None,
        }
    }
    const SLOT: Bounds = Bounds {
        x: 760.0,
        y: 48.0,
        width: 520.5,
        height: 700.0,
    };

    #[test]
    fn only_a_claude_ai_artifact_opens_in_a_pane_inside_the_window() {
        let checked = request(Some(SLOT)).checked().unwrap();
        // The account names its profile folder in one form.
        assert_eq!(checked.account, "6c3f1e2a-8b9d-4e7f-a1b2-c3d4e5f60718");
        assert_eq!(checked.bounds, Some(SLOT));
        for url in [
            "https://claude.ai/",
            "https://claude.ai/login",
            "https://example.com/artifact/D6UUK2MDNtEQ65Mn61b3ax",
            "file:///C:/Windows/win.ini",
        ] {
            let mut asked = request(Some(SLOT));
            asked.url = url.into();
            assert!(asked.checked().is_err(), "{url}");
        }
        let mut asked = request(Some(SLOT));
        asked.account = "../../profiles".into();
        assert!(asked.checked().is_err());
        let mut asked = request(Some(SLOT));
        asked.view = "a b".into();
        assert!(asked.checked().is_err());
    }

    #[test]
    fn a_slot_without_room_hides_the_pane_and_a_broken_one_is_refused() {
        let flat = Bounds {
            height: 0.0,
            ..SLOT
        };
        assert_eq!(request(Some(flat)).checked().unwrap().bounds, None);
        assert_eq!(request(None).checked().unwrap().bounds, None);
        let broken = Bounds {
            x: f64::NAN,
            ..SLOT
        };
        assert!(request(Some(broken)).checked().is_err());
    }

    #[test]
    fn why_a_view_hides_its_pane_is_kept_only_as_a_short_line() {
        let why = |why: &str| {
            Request {
                why: Some(why.into()),
                ..request(None)
            }
            .checked()
            .unwrap()
            .why
        };
        assert_eq!(
            why("covered by div.toast").as_deref(),
            Some("covered by div.toast")
        );
        assert_eq!(why("covered\nby a line"), None);
        assert_eq!(why(&"x".repeat(201)), None);
    }

    #[cfg(windows)]
    #[test]
    fn the_journal_starts_again_past_a_megabyte_and_keeps_the_one_before() {
        let folder = tempfile::tempdir().unwrap();
        let line = format!("{}\n", "a".repeat(1023));
        for _ in 0..1025 {
            native::journal::write(folder.path(), &line);
        }
        native::journal::write(folder.path(), "the next\n");
        let before = std::fs::read_to_string(folder.path().join("claude-pages.old.log")).unwrap();
        let now = std::fs::read_to_string(folder.path().join("claude-pages.log")).unwrap();
        assert_eq!(before.len(), 1025 * 1024);
        assert_eq!(now, "the next\n");
    }

    #[cfg(windows)]
    #[test]
    fn a_pane_covers_its_slot_at_any_zoom_of_the_page() {
        use wry::dpi::{LogicalPosition, LogicalSize};
        let rect = native::rect(SLOT, 1.5);
        assert_eq!(rect.position, LogicalPosition::new(1140.0, 72.0).into());
        assert_eq!(rect.size, LogicalSize::new(780.75, 1050.0).into());
    }

    #[test]
    fn only_google_s_sign_in_window_keeps_its_opener() {
        for url in [
            "https://accounts.google.com/o/oauth2/v2/auth?client_id=x&display=popup",
            "https://accounts.google.com/gsi/select",
            "HTTPS://ACCOUNTS.GOOGLE.COM/",
        ] {
            assert!(answers_its_opener(url), "{url}");
        }
        for url in [
            "http://accounts.google.com/",
            "https://accounts.google.com.example.com/",
            "https://accounts.google.com@example.com/",
            "https://example.com/accounts.google.com",
            "https://example.com/?u=https://accounts.google.com/",
            "https://google.com/",
            "https://claude.ai/",
            "https://appleid.apple.com/auth/authorize",
            "javascript:alert(1)",
            "about:blank",
            "",
        ] {
            assert!(!answers_its_opener(url), "{url}");
        }
    }

    #[test]
    fn claude_ai_and_its_sign_in_pages_stay_in_the_pane_and_other_links_leave_it() {
        assert_eq!(
            destination("https://claude.ai/code/artifact/x"),
            Destination::Pane
        );
        assert_eq!(
            destination("https://accounts.google.com/o/oauth2"),
            Destination::Pane
        );
        assert_eq!(destination("HTTP://example.com"), Destination::Outside);
        assert_eq!(destination("mailto:a@example.com"), Destination::Outside);
        for url in [
            "file:///C:/",
            "javascript:alert(1)",
            "data:text/html,hi",
            "about:blank",
            "edge://settings",
            "",
        ] {
            assert_eq!(destination(url), Destination::Nowhere, "{url}");
        }
    }
}
