//! Test-only geometry for driving real pointer input. A desktop session requires a
//! disposable CLI profile. Never include the contents of editors, replies or errors.
use super::*;
use std::{cell::RefCell, rc::Rc};

#[derive(Default, Clone)]
pub(super) struct Probe {
    controls: Rc<RefCell<HashMap<SharedString, [f32; 4]>>>,
    #[cfg(not(target_family = "wasm"))]
    publish: Option<std::sync::mpsc::Sender<Value>>,
    #[cfg(not(target_family = "wasm"))]
    page_attempts: Rc<std::cell::Cell<usize>>,
}

impl Studio {
    /// Called only with static appearance control IDs and numeric indices.
    pub(crate) fn appearance_marker(&self, id: impl std::fmt::Display) -> Option<AnyElement> {
        let probe = self.workspace.as_ref()?.inspect.as_ref()?;
        Some(probe.bounds(format!("look-{id}").into()).into_any_element())
    }
}

impl Workspace {
    /// A readiness snapshot in fleet order, without names, addresses, paths,
    /// account IDs, version strings or the CLI's untrusted diagnostic text.
    pub(super) fn readiness_report(&self) -> Value {
        let fleet = &self.store.meta.fleet;
        let items = fleet
            .connections
            .iter()
            .map(|c| {
                let status = self.status(&c.id);
                let auth = match status["auth"].as_str() {
                    Some("ready") => "ready",
                    Some("login") => "login",
                    Some(_) => "unverified",
                    None => "pending",
                };
                json!({
                    "provider": fleet.account(&c.account_id).map(|a| a.provider.id()),
                    "auth": auth,
                    "installed": status["installed"].as_bool(),
                    "failed": status["checkFailed"] == true,
                    "permission": status["sharingPermission"] == true,
                    "source": if c.extra.get("sharedContextConnectionId").is_some_and(Value::is_string) { "account" }
                        else if c.extra.get("sharedContext").is_some_and(|v| v == "none") { "none" }
                        else { "computer" }
                })
            })
            .collect();
        Value::Array(items)
    }
}

impl Probe {
    #[cfg(not(target_family = "wasm"))]
    pub fn start() -> Option<Self> {
        if std::env::var_os("STUDIO_GPUI_PROBE").is_none()
            || (std::env::var_os("STUDIO_GPUI_TEST_CLI_DIR").is_none()
                && native::installed_verification().is_none())
            || std::env::var_os("STUDIO_GPUI_PROFILE").is_none()
        {
            return None;
        }
        let dir = crate::profile_dir()?.to_owned();
        let (tx, rx) = std::sync::mpsc::channel::<Value>();
        std::thread::Builder::new()
            .name("qa-frames".into())
            .spawn(move || {
                let marker = if native::installed_verification().is_some() {
                    ".studio-installed-clis"
                } else {
                    ".studio-qa"
                };
                let target = dir.join("tmp").join("geometry.json");
                let work = target.with_extension("new");
                let mut last = Value::Null;
                for frame in rx {
                    if last == frame || !dir.join(marker).is_file() {
                        continue;
                    }
                    if let Ok(bytes) = serde_json::to_vec(&frame)
                        && std::fs::write(&work, bytes).is_ok()
                        && std::fs::rename(&work, &target).is_ok()
                    {
                        last = frame;
                    }
                }
            })
            .ok()?;
        Some(Self {
            publish: Some(tx),
            ..Self::default()
        })
    }
    #[cfg(target_family = "wasm")]
    pub fn start() -> Option<Self> {
        browser::inspecting().then(Self::default)
    }
    /// Capture only the attempt count. Private MCP pages must never leave
    /// an isolated Windows QA session or appear in its geometry output.
    #[cfg(not(target_family = "wasm"))]
    pub fn intercept_page(&self) -> Result<(), String> {
        let attempt = self.page_attempts.get() + 1;
        self.page_attempts.set(attempt);
        if attempt == 1 && std::env::var_os("STUDIO_GPUI_TEST_PAGE_FAILURE").is_some() {
            Err("Page unavailable.".into())
        } else {
            Ok(())
        }
    }
    pub fn record(&self, id: SharedString, bounds: Bounds<Pixels>) {
        let point = bounds.origin;
        let extent = bounds.size;
        self.controls.borrow_mut().insert(
            id,
            [
                point.x.into(),
                point.y.into(),
                extent.width.into(),
                extent.height.into(),
            ],
        );
    }
    pub fn bounds(&self, id: SharedString) -> impl IntoElement + use<> {
        let probe = self.clone();
        canvas(
            move |bounds, _, _| probe.record(id, bounds),
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
    }
    pub fn paint(&self, mut report: Value, window: &mut Window) {
        let mut controls = serde_json::Map::new();
        for (id, rect) in self.controls.borrow_mut().drain() {
            controls.insert(id.to_string(), json!(rect));
        }
        report["controls"] = Value::Object(controls);
        #[cfg(not(target_family = "wasm"))]
        if let Some(publish) = &self.publish {
            report["pid"] = json!(std::process::id());
            report["pageLaunches"] = json!(self.page_attempts.get());
            let _ = publish.send(report);
            window.set_window_title("[GPUI workspace]");
        }
        #[cfg(target_family = "wasm")]
        {
            let _ = window;
            browser::frame(&report.to_string());
        }
    }
}
