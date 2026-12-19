#[cfg(test)]
mod isolated;
mod outline;

use super::{Profile, protocol, published};
use crate::{
    Bounds, Content,
    core::{Command, Factory, Feedback, Renderer, Session},
};
use std::{cell::Cell, num::NonZeroIsize, ptr, rc::Rc};
use webview2_com::{
    FocusChangedEventHandler, LaunchingExternalUriSchemeEventHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        ICoreWebView2_18, ICoreWebView2_22, ICoreWebView2Controller4,
    },
    ProcessFailedEventHandler, WebMessageReceivedEventHandler, WebResourceRequestedEventHandler,
    take_pwstr,
};
use windows::core::{HSTRING, Interface, PWSTR, w};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        HiDpi::GetDpiForWindow,
        WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GetWindowThreadProcessId, SW_HIDE, SWP_NOACTIVATE,
            SWP_SHOWWINDOW, SetWindowPos, ShowWindow, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
            WS_EX_NOPARENTNOTIFY,
        },
    },
};
use wry::{
    MemoryUsageLevel, NewWindowResponse, PermissionResponse, WebContext, WebView, WebViewBuilder,
    WebViewBuilderExtWindows, WebViewExtWindows,
    dpi::{PhysicalPosition, PhysicalSize},
    raw_window_handle::{
        HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
    },
};

const CREATE: &str = "Could not start WebView2.";
const ENDED: &str = "The embedded browser stopped responding.";
const ORIGIN: &str = "https://studio-surface.localhost/";
const VIEWER: &str = "https://studio-surface.localhost/surface-viewer.html";
const OFFLINE: &str = r#"--disable-background-networking --disable-component-update --disable-sync --disable-extensions --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --no-first-run --host-resolver-rules="MAP * ~NOTFOUND""#;

pub(super) struct Browser {
    pub parent: HWND,
    pub profile: Profile,
    pub submit: Feedback,
}

struct Holder(HWND);
impl Holder {
    fn new(parent: HWND, label: &str) -> Result<Self, String> {
        let mut pid = 0;
        // SAFETY: no external HWNDs may host or receive viewer input.
        if unsafe { GetWindowThreadProcessId(parent, &mut pid) } == 0 || pid != std::process::id() {
            return Err(CREATE.into());
        }
        let title = HSTRING::from(label);
        // SAFETY: create a hidden, local child owned by this STA. STATIC
        // clips the content to GPUI's viewport independently of its layout.
        let holder = unsafe {
            CreateWindowExW(
                WS_EX_NOPARENTNOTIFY,
                windows_sys::core::w!("STATIC"),
                title.as_ptr(),
                WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                0,
                0,
                1,
                1,
                parent,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        if holder.is_null() {
            Err(CREATE.into())
        } else {
            Ok(Self(holder))
        }
    }
}
impl HasWindowHandle for Holder {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = NonZeroIsize::new(self.0 as isize).ok_or(HandleError::Unavailable)?;
        // SAFETY: held until the WebView is dropped on the same thread.
        Ok(unsafe {
            WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(handle)))
        })
    }
}
impl Drop for Holder {
    fn drop(&mut self) {
        // SAFETY: the window was created here and is released on its owner thread.
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

// Fields drop in declaration order. The child must close before the holder.
pub(super) struct Mounted {
    web: WebView,
    holder: Holder,
    outline: outline::Outline,
    visible: Rc<Cell<bool>>,
}

impl Drop for Mounted {
    fn drop(&mut self) {
        // Closing a controller can wait on WebView2. Remove the child from
        // hit testing before that wait, even when discarding a visible slot
        // directly on navigation, reload, or dismissal.
        if self.visible.replace(false) {
            // SAFETY: the holder was created on this thread and outlives us.
            unsafe {
                ShowWindow(self.holder.0, SW_HIDE);
            }
        }
    }
}

#[cfg(test)]
use super::published::trusted_sign_in;
/// Intercept all remote requests before dispatch, including requests from
/// subframes and workers. Used only by an explicitly isolated QA profile.
fn refuse_network(web: &WebView) -> windows::core::Result<()> {
    let browser = web.webview();
    let environment = web.environment();
    let mut token = 0;
    // SAFETY: register on this STA, using only COM objects from this WebView.
    unsafe {
        browser
            .cast::<ICoreWebView2_22>()?
            .AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?;
        browser.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut address = PWSTR::null();
                args.Request()?.Uri(&mut address)?;
                let uri = take_pwstr(address);
                if ![ORIGIN, "data:", "blob:", "about:blank"]
                    .iter()
                    .any(|allow| uri.starts_with(allow))
                {
                    let denied = environment.CreateWebResourceResponse(
                        None,
                        403,
                        w!("Forbidden"),
                        w!("Cache-Control: no-store"),
                    )?;
                    args.SetResponse(&denied)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

fn configure(
    web: &WebView,
    submit: &Feedback,
    session: &Session,
    source: Option<&str>,
) -> windows::core::Result<()> {
    let browser = web.webview();
    let mut token = 0;
    // SAFETY: all registration and callbacks stay on this STA. They enqueue
    // input only. No object, host script or general IPC is injected into frames.
    unsafe {
        let settings = browser.Settings()?;
        settings.SetAreHostObjectsAllowed(false)?;
        // No embedded content gets an OS protocol handler. A published
        // link is handed to GPUI separately after checking the gesture.
        browser
            .cast::<ICoreWebView2_18>()?
            .add_LaunchingExternalUriScheme(
                &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                    if let Some(args) = args {
                        args.SetCancel(true)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        settings.SetIsWebMessageEnabled(source.is_some())?;
        for focused in [true, false] {
            let session = session.clone();
            let send = submit.clone();
            let handler = FocusChangedEventHandler::create(Box::new(move |_, _| {
                let _ = send.send(Command::Focus(session.clone(), focused));
                Ok(())
            }));
            if focused {
                web.controller().add_GotFocus(&handler, &mut token)?;
            } else {
                web.controller().add_LostFocus(&handler, &mut token)?;
            }
        }
        web.controller()
            .cast::<ICoreWebView2Controller4>()?
            .SetAllowExternalDrop(false)?;
        if let Some(source) = source {
            let source = source.to_owned();
            let session = session.clone();
            let send = submit.clone();
            settings.SetAreDefaultScriptDialogsEnabled(false)?;
            browser.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut uri = PWSTR::null();
                    args.Source(&mut uri)?;
                    let uri = take_pwstr(uri);
                    if uri != source && uri != VIEWER {
                        return Ok(());
                    }
                    let mut raw = PWSTR::null();
                    if args.TryGetWebMessageAsString(&mut raw).is_ok() {
                        let _ = send.send(Command::Input(session.clone(), take_pwstr(raw)));
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
        let session = session.clone();
        let send = submit.clone();
        browser.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, _| {
                let _ = send.send(Command::Failed(session.clone(), ENDED.into()));
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

impl Factory for Browser {
    type View = Mounted;
    fn create(&mut self, session: &Session, content: &Content) -> Result<Mounted, String> {
        let (account, source) = match content {
            Content::Published { account, url } => (Some(account.as_str()), url.clone()),
            _ => (None, format!("{VIEWER}#{}", session.token)),
        };
        let path = self.profile.directory(account);
        #[cfg(test)]
        let is_sample = account.is_some() && self.profile.isolated && isolated::matches(&source);
        #[cfg(test)]
        let path = if is_sample {
            self.profile.webview_directory(account)
        } else {
            path
        };
        let path = path?;
        let holder = Holder::new(self.parent, content.label())?;
        let mut context = WebContext::new(Some(path));
        let builder = WebViewBuilder::new_with_web_context(&mut context)
            .with_visible(false)
            .with_transparent(matches!(content, Content::Files { .. }))
            .with_focused(false)
            .with_devtools(false)
            .with_browser_extensions_enabled(false)
            .with_incognito(account.is_none())
            .with_default_context_menus(false)
            .with_browser_accelerator_keys(false)
            .with_permission_handler(|_| PermissionResponse::Deny)
            .with_download_started_handler(|_, _| false);
        let builder = if account.is_none() {
            let (submit, current) = (self.submit.clone(), session.clone());
            let approved = source.clone();
            builder
                .with_https_scheme(true)
                .with_navigation_handler(move |url| url == approved)
                .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
                .with_asynchronous_custom_protocol(
                    "studio-surface".into(),
                    move |_, request, respond| protocol::serve(&submit, &current, request, respond),
                )
        } else {
            // A published page must retain the login for this account only.
            builder
        };
        #[cfg(test)]
        let builder = if is_sample {
            isolated::serve(builder)
        } else {
            builder
        };
        let builder = if self.profile.isolated {
            builder.with_additional_browser_args(OFFLINE)
        } else {
            builder
        };
        let web = builder.build_as_child(&holder).map_err(|_| CREATE)?;
        if self.profile.isolated {
            refuse_network(&web).map_err(|_| "WebView2 cannot enforce isolated networking.")?;
        }
        configure(
            &web,
            &self.submit,
            session,
            account.is_none().then_some(&source),
        )
        .map_err(|_| CREATE)?;
        let visible = Rc::new(Cell::new(false));
        if account.is_some() {
            published::attach(&web.webview(), &self.submit, session, visible.clone())
                .map_err(|_| CREATE)?;
        }
        // Wry rewrites custom URLs only for initial navigation. Navigate here
        // after registration, with the same WebView2 HTTPS mapping it uses.
        web.load_url(&source).map_err(|_| CREATE)?;
        Ok(Mounted {
            web,
            holder,
            outline: outline::Outline::default(),
            visible,
        })
    }
}

impl Renderer for Mounted {
    fn place(&mut self, bounds: Option<Bounds>) -> Result<(), String> {
        let Some((full, clip)) = bounds.and_then(|b| Some((b.content, b.visible()?))) else {
            if self.visible.replace(false) {
                // SAFETY: hide the holder we own first. A failed controller
                // must never leave its child intercepting mouse input.
                unsafe {
                    ShowWindow(self.holder.0, SW_HIDE);
                }
                self.web.set_visible(false).map_err(|_| ENDED)?;
                let _ = self.web.set_memory_usage_level(MemoryUsageLevel::Low);
            }
            return Ok(());
        };
        // SAFETY: query DPI of this child, then place it in parent client coordinates.
        let dpi = unsafe { GetDpiForWindow(self.holder.0) };
        if dpi == 0 {
            return Err(ENDED.into());
        }
        let px = |value: i32| (f64::from(value) * f64::from(dpi) / 96.).round() as i32;
        let width = |start: i32, size: i32| {
            px(start.saturating_add(size))
                .saturating_sub(px(start))
                .max(1)
        };
        let (x, y) = (px(clip.x), px(clip.y));
        let (wide, high) = (width(clip.x, clip.width), width(clip.y, clip.height));
        self.outline.apply(
            &self.holder,
            wide,
            high,
            px(bounds.map_or(0, Bounds::bottom_radius)),
        )?;
        self.web
            .set_bounds(wry::Rect {
                position: PhysicalPosition::new(
                    px(full.x).saturating_sub(x),
                    px(full.y).saturating_sub(y),
                )
                .into(),
                size: PhysicalSize::new(
                    width(full.x, full.width) as u32,
                    width(full.y, full.height) as u32,
                )
                .into(),
            })
            .map_err(|_| ENDED)?;
        if !self.visible.get() {
            let _ = self.web.set_memory_usage_level(MemoryUsageLevel::Normal);
            self.web.set_visible(true).map_err(|_| ENDED)?;
        }
        // SAFETY: the child window lives for the entire call. Never activate it on scroll.
        if unsafe {
            SetWindowPos(
                self.holder.0,
                ptr::null_mut(),
                x,
                y,
                wide,
                high,
                SWP_SHOWWINDOW | SWP_NOACTIVATE,
            )
        } == 0
        {
            return Err(ENDED.into());
        }
        self.visible.set(true);
        Ok(())
    }
    fn send(&self, message: String) -> Result<(), String> {
        // SAFETY: post an encoded string to the top-level page on this STA.
        // User content is data, never concatenated with an evaluated script.
        unsafe {
            self.web
                .webview()
                .PostWebMessageAsString(&HSTRING::from(message))
        }
        .map_err(|_| ENDED.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_go_directly_to_google_sign_in_from_a_published_pane() {
        assert!(trusted_sign_in("https://accounts.google.com/login"));
        for url in [
            "http://accounts.google.com",
            "https://accounts.google.com.attacker.test",
            "https://user@accounts.google.com",
            "file:///accounts.google.com",
            "https://accounts.google.com:1234/",
        ] {
            assert!(!trusted_sign_in(url))
        }
    }
}
