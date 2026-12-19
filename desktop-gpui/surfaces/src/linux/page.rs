//! The outer page owns only clipping and the connection to the GPUI
//! controller. The PWA viewer runs in an opaque, script-only child and
//! isolates artifact content in a second sandbox.
use crate::{
    Bounds, Content,
    core::{Command, Factory, Feedback, Renderer, Session},
};
use gtk::{
    gdk, gio, glib,
    prelude::{Cast, ContainerExt, GtkWindowExt, WidgetExt, WidgetExtManual},
};
use javascriptcore::ValueExt;
use webkit2gtk::{
    AuthenticationRequestExt, DownloadExt, FileChooserRequestExt, NavigationPolicyDecision,
    NavigationPolicyDecisionExt, PermissionRequestExt, PolicyDecisionExt, PolicyDecisionType,
    SettingsExt, URIRequestExt, UserContentInjectedFrames, UserContentManagerExt, UserScript,
    UserScriptInjectionTime, WebContext, WebContextExt, WebView, WebViewExt,
};

const CREATE: &str = "Could not create the embedded viewer.";
const ENDED: &str = "The viewer stopped. Reload this page.";
const WORLD: &str = "studio-controller";
const DENY_NETWORK: &str = r#"<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval' blob:; style-src 'unsafe-inline'; font-src data:; img-src data: blob:; media-src data: blob:; frame-src 'self'; worker-src blob:; form-action 'none'; base-uri 'none'">"#;

pub(super) struct Browser {
    pub parent: u32,
    pub scale: f64,
    pub submit: Feedback,
    pub isolated: Result<bool, String>,
}

/// Keep the GTK window and its parent wrapper on the dedicated GTK thread.
/// X11 parentage clips even accelerated child frames to the application.
struct Child {
    shell: gtk::Window,
    parent: gdk::Window,
    outline: Option<(i32, i32, i32)>,
}

/// GTK shapes the embedded X window and its input together. Use full
/// horizontal spans above the corner and round to the nearest pixel center
/// for each scanline intersecting the arc. GTK applies its own scale factor.
fn bottom_shape(width: i32, height: i32, radius: i32) -> Result<gtk::cairo::Region, String> {
    use gtk::cairo::{RectangleInt, Region};
    let mut rows = vec![RectangleInt::new(0, 0, width, height - radius)];
    let r = f64::from(radius);
    for row in 0..radius {
        let y = f64::from(row) + 0.5;
        let inset = (r - (r * r - y * y).sqrt()).round() as i32;
        rows.push(RectangleInt::new(
            inset,
            height - radius + row,
            width - 2 * inset,
            1,
        ));
    }
    let shape = Region::create_rectangles(&rows);
    shape.status().map_err(|e| e.to_string())?;
    Ok(shape)
}

impl Child {
    fn new(parent: u32, view: &WebView) -> Result<Self, String> {
        use glib::translate::{ToGlibPtr, from_glib_full};
        let display = gdk::Display::default()
            .and_then(|d| d.downcast::<gdkx11::X11Display>().ok())
            .ok_or(CREATE)?;
        // SAFETY: Both pointers belong to the GTK display on this thread.
        // Unlike the generated constructor, handle a disappearing parent
        // (null return) while GPUI is closing its window.
        let parent: gdk::Window = unsafe {
            let raw = gdkx11::ffi::gdk_x11_window_foreign_new_for_display(
                display.to_glib_none().0,
                parent.into(),
            );
            if raw.is_null() {
                return Err(CREATE.into());
            }
            from_glib_full(raw)
        };
        let child = Self {
            shell: gtk::Window::new(gtk::WindowType::Popup),
            parent,
            outline: None,
        };
        child.shell.set_focus_on_map(false);
        child.shell.set_decorated(false);
        child.shell.add(view);
        child.shell.realize();
        child
            .shell
            .window()
            .ok_or(CREATE)?
            .reparent(&child.parent, 0, 0);
        Ok(child)
    }

    fn place(
        &mut self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        radius: i32,
    ) -> Result<(), String> {
        let child = self.shell.window().ok_or(ENDED)?;
        if self.parent.is_destroyed() || child.is_destroyed() {
            return Err(ENDED.into());
        }
        let scale = child.scale_factor().max(1);
        let round = |n: i32| (f64::from(n) / f64::from(scale)).round() as i32;
        let x = round(x);
        let y = round(y);
        let width = round(width).max(1);
        let height = round(height).max(1);
        self.shell.resize(width, height);
        self.shell.move_(x, y);
        child.move_resize(x, y, width, height);
        let radius = round(radius).min(width / 2).min(height / 2);
        let outline = (radius > 0).then_some((width, height, radius));
        if self.outline != outline {
            let shape = outline.map(|(w, h, r)| bottom_shape(w, h, r)).transpose()?;
            child.shape_combine_region(shape.as_ref(), 0, 0);
            self.outline = outline;
        }
        Ok(())
    }
}
impl Drop for Child {
    fn drop(&mut self) {
        // SAFETY: The shell is private to this page and never borrowed
        // outside its GTK context. No callbacks keep a shell reference.
        unsafe {
            self.shell.destroy();
        }
    }
}

fn shell(program: &str, token: &str, private: bool) -> String {
    // Only the built-in bundle crosses this boundary. Never interpolate
    // a title, file, page source or prompt into an HTML document.
    let policy = if private { DENY_NETWORK } else { "" };
    let program = program
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;");
    format!(
        r#"<!doctype html><meta charset="utf-8">{policy}<meta name="referrer" content="no-referrer"><style>html,body,iframe{{margin:0;width:100%;height:100%;border:0;overflow:hidden;display:block}}</style><iframe id="viewer" name="{token}" sandbox="allow-scripts" referrerpolicy="no-referrer" srcdoc="{program}"></iframe>"#
    )
}

fn document(content: &Content, token: &str, private: bool) -> Result<String, String> {
    let html = match content {
        Content::Artifact { .. } => include_str!(concat!(env!("OUT_DIR"), "/surface-page.html")),
        Content::Visual { .. } | Content::Screen { .. } => {
            include_str!(concat!(env!("OUT_DIR"), "/surface-preview.html"))
        }
        Content::Files { .. } => {
            let viewer = include_str!(concat!(env!("OUT_DIR"), "/surface-viewer.html"));
            if content.contains_models() {
                let (before, after) = viewer.split_once("<!--studio-model-->").ok_or(CREATE)?;
                let model = include_str!(concat!(env!("OUT_DIR"), "/surface-model.js"));
                return Ok(shell(
                    &format!("{before}<script>{model}</script>{after}"),
                    token,
                    private,
                ));
            }
            viewer
        }
        Content::Published { .. } => return Err(CREATE.into()),
    };
    Ok(shell(html, token, private))
}

fn configure(view: &WebView, submit: &Feedback, session: &Session) -> Result<(), String> {
    if !view.is_ephemeral() {
        return Err(CREATE.into());
    }
    view.connect_decide_policy(|_, decision, kind| {
        if kind == PolicyDecisionType::Response {
            return false;
        }
        if kind == PolicyDecisionType::NavigationAction
            && let Some(uri) = decision
                .downcast_ref::<NavigationPolicyDecision>()
                .and_then(|d| d.navigation_action())
                .and_then(|a| a.request())
                .and_then(|r| r.uri())
            && matches!(uri.as_str(), "about:blank" | "about:srcdoc")
        {
            return false;
        }
        decision.ignore();
        true
    });
    view.connect_authenticate(|_, request| {
        request.cancel();
        true
    });
    view.connect_permission_request(|_, request| {
        request.deny();
        true
    });
    view.connect_script_dialog(|_, _| true);
    let settings = WebViewExt::settings(view).ok_or(CREATE)?;
    settings.set_enable_developer_extras(false);
    settings.set_allow_file_access_from_file_urls(false);
    settings.set_allow_universal_access_from_file_urls(false);
    settings.set_javascript_can_access_clipboard(false);
    settings.set_javascript_can_open_windows_automatically(false);
    settings.set_enable_media_stream(false);
    settings.set_enable_webrtc(false);
    view.connect_context_menu(|_, _, _, _| true);
    view.connect_run_file_chooser(|_, chooser| {
        chooser.cancel();
        true
    });
    view.connect_show_notification(|_, _| true);

    let manager = view.user_content_manager().ok_or(CREATE)?;
    let (reply, current) = (submit.clone(), session.clone());
    manager.connect_script_message_received(Some("studio"), move |_, result| {
        if let Some(value) = result.js_value().filter(|s| s.is_string()) {
            let _ = reply.send(Command::Input(current.clone(), value.to_string()));
        }
    });
    if !manager.register_script_message_handler_in_world("studio", WORLD) {
        return Err(CREATE.into());
    }
    manager.add_script(&UserScript::for_world(
        include_str!("controller.js"),
        UserContentInjectedFrames::TopFrame,
        UserScriptInjectionTime::Start,
        WORLD,
        &[],
        &[],
    ));
    let (reply, current) = (submit.clone(), session.clone());
    view.connect_web_process_terminated(move |_, _| {
        let _ = reply.send(Command::Failed(current.clone(), ENDED.into()));
    });
    let (reply, current) = (submit.clone(), session.clone());
    view.connect_load_failed(move |_, _, _, _| {
        let _ = reply.send(Command::Failed(current.clone(), CREATE.into()));
        true
    });
    Ok(())
}

struct Page {
    child: Child,
    web: WebView,
    submit: Feedback,
    session: Session,
    scale: f64,
    visible: bool,
    label: String,
}
pub(super) struct View(Option<Page>);

impl Factory for Browser {
    type View = View;
    fn create(&mut self, session: &Session, content: &Content) -> Result<View, String> {
        let private = self.isolated.clone()?;
        if let Content::Published { url, .. } = content {
            if private {
                return Err("Hosted pages are unavailable in this profile.".into());
            }
            self.submit
                .send(Command::External(session.clone(), url.clone()))?;
            return Ok(View(None));
        }
        if !super::x11() {
            return Err("Open this workspace in an X11 session to view embedded pages.".into());
        }
        let html = document(content, &session.token, private)?;
        // WebKit cannot enable process isolation after a view exists.
        // A separate ephemeral context per document also prevents sharing
        // cookies, cache and privileged scripts across sessions.
        let context = WebContext::new_ephemeral();
        context.set_sandbox_enabled(true);
        if !context.is_sandbox_enabled() {
            return Err(CREATE.into());
        }
        context.connect_download_started(|_, download| download.cancel());
        let web = WebView::with_context(&context);
        configure(&web, &self.submit, session)?;
        let child = Child::new(self.parent, &web)?;
        if matches!(content, Content::Files { .. }) {
            web.set_background_color(&gdk::RGBA::new(0., 0., 0., 0.));
        }
        web.load_html(&html, None);
        Ok(View(Some(Page {
            child,
            web,
            session: session.clone(),
            submit: self.submit.clone(),
            scale: self.scale,
            visible: false,
            label: content.label().to_owned(),
        })))
    }
}

impl Page {
    fn call(&self, program: &'static str, text: String) {
        // Pass data as a WebKit argument, never evaluated source.
        let args = glib::VariantDict::new(None);
        args.insert("value", text);
        let (reply, current) = (self.submit.clone(), self.session.clone());
        self.web.call_async_javascript_function(
            program,
            Some(&args.end()),
            Some(WORLD),
            None,
            None::<&gio::Cancellable>,
            move |result| {
                if result.is_err() {
                    let _ = reply.send(Command::Failed(current, ENDED.into()));
                }
            },
        );
    }
}

impl Renderer for View {
    fn send(&self, message: String) -> Result<(), String> {
        if let Some(page) = &self.0 {
            page.call("window.deliver(value)", message);
        }
        Ok(())
    }
    fn place(&mut self, bounds: Option<Bounds>) -> Result<(), String> {
        let Some(page) = &mut self.0 else {
            return Ok(());
        };
        let Some((full, clip, radius)) =
            bounds.and_then(|b| Some((b.content, b.visible()?, b.bottom_radius())))
        else {
            if page.visible {
                page.child.shell.hide();
                page.visible = false;
            }
            return Ok(());
        };
        let px = |n: i32| (f64::from(n) * page.scale).round() as i32;
        let length =
            |start: i32, n: i32| px(start.saturating_add(n)).saturating_sub(px(start)).max(1);
        page.child.place(
            px(clip.x),
            px(clip.y),
            length(clip.x, clip.width),
            length(clip.y, clip.height),
            px(radius),
        )?;
        page.call(
            "window.positionViewer(value)",
            serde_json::json!([
                full.x.saturating_sub(clip.x),
                full.y.saturating_sub(clip.y),
                full.width,
                full.height,
                page.scale,
                page.label,
            ])
            .to_string(),
        );
        if !page.visible {
            page.child.shell.show_all();
            page.visible = true;
        }
        Ok(())
    }
}
