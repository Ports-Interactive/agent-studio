//! Test-only geometry for driving real pointer input. A desktop session requires a
//! disposable CLI profile. Never include the contents of editors, replies or errors.
use super::*;
use std::{cell::RefCell, rc::Rc};

#[derive(Default, Clone)]
pub(super) struct Probe {
    controls: Rc<RefCell<HashMap<SharedString, [f32; 4]>>>,
    #[cfg(not(target_family = "wasm"))]
    publish: Option<std::sync::mpsc::Sender<Value>>,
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
    pub fn bounds(&self, id: SharedString) -> impl IntoElement + use<> {
        let items = self.controls.clone();
        canvas(
            move |bounds, _, _| {
                let point = bounds.origin;
                let extent = bounds.size;
                items.borrow_mut().insert(
                    id,
                    [
                        point.x.into(),
                        point.y.into(),
                        extent.width.into(),
                        extent.height.into(),
                    ],
                );
            },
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
