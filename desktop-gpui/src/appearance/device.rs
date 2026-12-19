//! Device storage. Nothing in this module reads chats, workspace snapshots,
//! provider state or a production application data directory.
use super::{
    settings::{Preference, Settings},
    *,
};
use serde_json::{Value, json};

#[derive(Clone, Default)]
pub(super) struct Saved {
    pub mode: Preference,
    pub settings: Settings,
}

impl Saved {
    fn decode(text: &str) -> Self {
        let Ok(value) = serde_json::from_str::<Value>(text) else {
            return Self::default();
        };
        Self {
            mode: Preference::read(value["mode"].as_str().unwrap_or_default()),
            settings: Settings::read(&value["settings"]),
        }
    }
    fn encode(mode: Preference, s: &Settings) -> String {
        json!({"mode":mode.name(),"settings":s.value(),"opening":s.openings()}).to_string()
    }
}

#[cfg(not(target_family = "wasm"))]
pub(crate) use desktop::prepare_device;
#[cfg(not(target_family = "wasm"))]
pub(super) use desktop::{load, store};

#[cfg(not(target_family = "wasm"))]
mod desktop {
    use super::*;
    use std::{
        cell::RefCell,
        fs::{self, OpenOptions},
        io::{self, Write},
        path::{Path, PathBuf},
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        thread::{self, JoinHandle},
    };

    const FILE: &str = "appearance.json";
    const MARKER: &str = ".studio-gpui";
    const PROFILE: &str = "agent-studio/2";

    fn marked(root: &Path) -> bool {
        let marker = root.join(MARKER);
        fs::symlink_metadata(root).is_ok_and(|m| m.is_dir())
            && fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file())
            && fs::read_to_string(marker).is_ok_and(|s| s.trim_end_matches(['\r', '\n']) == PROFILE)
    }
    thread_local! {
        static DOCUMENT:RefCell<Option<Document>>=const{RefCell::new(None)};
    }
    #[derive(Clone)]
    struct Document {
        initial: Saved,
        tx: mpsc::Sender<Option<String>>,
        failed: Arc<AtomicBool>,
    }
    pub(crate) struct Guard(Option<(mpsc::Sender<Option<String>>, JoinHandle<()>)>);
    impl Drop for Guard {
        fn drop(&mut self) {
            if let Some((tx, worker)) = self.0.take() {
                // This guard lives outside Application::run. Drain the final
                // edit even when the settings panel and last window just closed.
                let _ = tx.send(None);
                let _ = worker.join();
            }
        }
    }

    fn replace(root: &Path, text: &str) -> io::Result<()> {
        if !marked(root) {
            return Err(io::Error::other("Missing Studio profile marker"));
        }
        let path = root.join(FILE);
        let mut suffix = 0u64;
        let (tmp, mut file) = loop {
            let tmp = root.join(format!(".appearance-{}-{suffix}.tmp", std::process::id()));
            match OpenOptions::new().write(true).create_new(true).open(&tmp) {
                Ok(file) => break (tmp, file),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => suffix += 1,
                Err(e) => return Err(e),
            }
        };
        let result = (|| {
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            drop(file);
            if !marked(root) {
                return Err(io::Error::other("Missing Studio profile marker"));
            }
            fs::rename(&tmp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
    fn open(root: PathBuf) -> (Document, Guard) {
        let path = root.join(FILE);
        let initial = fs::symlink_metadata(&path)
            .ok()
            .filter(|metadata| metadata.is_file())
            .and_then(|_| fs::read_to_string(path).ok())
            .map(|s| Saved::decode(&s))
            .unwrap_or_default();
        let (tx, rx) = mpsc::channel::<Option<String>>();
        let failed = Arc::new(AtomicBool::new(false));
        let flag = failed.clone();
        let worker = thread::Builder::new()
            .name("appearance".into())
            .spawn(move || {
                while let Ok(Some(mut text)) = rx.recv() {
                    let mut closing = false;
                    while let Ok(next) = rx.try_recv() {
                        match next {
                            Some(value) => text = value,
                            None => {
                                closing = true;
                                break;
                            }
                        }
                    }
                    let error = replace(&root, &text).is_err();
                    flag.store(error, Ordering::Release);
                    if error {
                        eprintln!("Could not save appearance");
                    }
                    if closing {
                        break;
                    }
                }
            });
        let guard = Guard(worker.ok().map(|handle| (tx.clone(), handle)));
        (
            Document {
                initial,
                tx,
                failed,
            },
            guard,
        )
    }
    /// Call after resolving the isolated profile and before starting GPUI.
    /// None is a fully memory-only preview.
    pub(crate) fn prepare_device(root: Option<&Path>) -> Guard {
        let (doc, guard) = match root.filter(|root| marked(root)) {
            Some(root) => {
                let (d, g) = open(root.to_owned());
                (Some(d), g)
            }
            None => (None, Guard(None)),
        };
        DOCUMENT.with_borrow_mut(|cell| *cell = doc);
        guard
    }
    pub(in crate::appearance) fn load() -> Saved {
        DOCUMENT.with_borrow(|doc| doc.as_ref().map(|d| d.initial.clone()).unwrap_or_default())
    }
    pub(in crate::appearance) fn store(mode: Preference, s: &Settings) -> bool {
        DOCUMENT.with_borrow(|doc| {
            let Some(d) = doc else {
                return true;
            };
            d.tx.send(Some(Saved::encode(mode, s))).is_ok() && !d.failed.load(Ordering::Acquire)
        })
    }

    #[cfg(test)]
    mod tests {
        use super::{
            FILE, MARKER, PROFILE, Preference, Settings, Value, fs, load, prepare_device, replace,
            store,
        };
        #[test]
        fn native_profile_is_sparse_and_the_last_write_survives_immediate_exit() {
            let root = std::env::temp_dir().join(format!(
                "gpui-look-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            assert!(!root.exists());
            {
                let _guard = prepare_device(None);
                assert!(store(Preference::Light, &Settings::default()));
                assert_eq!(load().mode, Preference::Dark);
            }
            {
                let _guard = prepare_device(Some(&root));
                assert!(store(Preference::Light, &Settings::default()));
                assert!(!root.exists());
            }
            fs::create_dir(&root).unwrap();
            let marker = root.join(MARKER);
            let file = root.join(FILE);
            let foreign = r#"{"mode":"light","settings":{"zoom":2}}"#;
            fs::write(&file, foreign).unwrap();
            for invalid in [None, Some("another app")] {
                if let Some(value) = invalid {
                    fs::write(&marker, value).unwrap();
                }
                let _guard = prepare_device(Some(&root));
                assert_eq!(load().mode, Preference::Dark);
                assert!(store(Preference::Dark, &Settings::default()));
                assert!(replace(&root, "wrong").is_err());
                assert_eq!(fs::read_to_string(&file).unwrap(), foreign);
            }
            fs::write(&marker, PROFILE).unwrap();
            {
                let _guard = prepare_device(Some(&root));
                assert_eq!(load().mode, Preference::Light);
                let mut s = Settings::default();
                for i in 0..64 {
                    s.zoom = 1. + f64::from(i) / 100.;
                    assert!(store(Preference::System, &s));
                }
            }
            {
                assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
                let _guard = prepare_device(Some(&root));
                let last = load();
                assert_eq!(last.mode, Preference::System);
                assert_eq!(last.settings.zoom, 1.63);
                assert!(store(Preference::Dark, &Settings::default()));
            }
            let value: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
            assert!(value["settings"].is_null());
            fs::remove_file(marker).unwrap();
            assert!(replace(&root, "wrong").is_err());
            fs::remove_file(file).unwrap();
            fs::remove_dir(root).unwrap();
        }
    }
}

#[cfg(target_family = "wasm")]
use wasm_bindgen::prelude::*;
#[cfg(target_family = "wasm")]
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=studioHost)]
    fn read_appearance() -> String;
    #[wasm_bindgen(js_namespace=studioHost)]
    fn store_appearance(json: &str) -> bool;
    #[wasm_bindgen(js_namespace=studioHost)]
    fn observe_appearance(cb: &Closure<dyn FnMut(bool)>);
    #[wasm_bindgen(js_namespace=studioHost)]
    fn system_light() -> bool;
    #[wasm_bindgen(js_namespace=studioHost)]
    fn system_reduce() -> bool;
    #[wasm_bindgen(js_namespace=studioHost)]
    pub(super) fn touch_controls() -> bool;
    #[wasm_bindgen(js_namespace=studioHost)]
    fn page_theme(base: &str, bg: &str, ink: &str);
}
#[cfg(not(target_family = "wasm"))]
pub(super) const fn touch_controls() -> bool {
    false
}
#[cfg(target_family = "wasm")]
pub(super) fn load() -> Saved {
    Saved::decode(&read_appearance())
}
#[cfg(target_family = "wasm")]
pub(super) fn store(mode: Preference, s: &Settings) -> bool {
    store_appearance(&Saved::encode(mode, s))
}

pub(super) fn os(cx: &App) -> (bool, bool) {
    #[cfg(target_family = "wasm")]
    {
        let _ = cx;
        (system_light(), system_reduce())
    }
    #[cfg(not(target_family = "wasm"))]
    {
        #[cfg(windows)]
        let reduce = {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
            };
            let mut animate = 1i32;
            // SAFETY: SPI_GETCLIENTAREAANIMATION writes a single Windows BOOL.
            let ok = unsafe {
                SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animate).cast(), 0)
            };
            ok != 0 && animate == 0
        };
        #[cfg(not(windows))]
        let reduce = false;
        (
            matches!(
                cx.window_appearance(),
                WindowAppearance::Light | WindowAppearance::VibrantLight
            ),
            reduce,
        )
    }
}

pub(super) fn apply_window(preference: Preference, cx: &App) {
    #[cfg(target_family = "wasm")]
    {
        let _ = (preference, cx);
        let p = palette();
        page_theme(
            if p.dark { "dark" } else { "light" },
            &format!("#{:06x}", p.bg),
            &format!("#{:06x}", p.sub),
        );
    }
    #[cfg(not(target_family = "wasm"))]
    {
        let appearance = if palette().dark {
            WindowAppearance::Dark
        } else {
            WindowAppearance::Light
        };
        cx.set_window_appearance((preference != Preference::System).then_some(appearance));
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::sync::{Arc, Mutex};
    use windows_sys::Win32::{
        Foundation::HWND,
        Graphics::Dwm::{
            DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR,
            DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
        },
        UI::WindowsAndMessaging::GetWindowThreadProcessId,
    };
    use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    type Values = [u32; 4];
    #[derive(Default)]
    struct Pending {
        writing: bool,
        latest: Option<Values>,
    }
    /// The HWND belongs to this GPUI window only. An OS theme change or a
    /// user changing colors can enqueue a newer value while DWM is busy.
    pub(in crate::appearance) struct Chrome {
        handle: Option<usize>,
        applied: Option<Values>,
        pending: Arc<Mutex<Pending>>,
    }
    impl Chrome {
        pub(in crate::appearance) fn new(w: &Window) -> Self {
            let handle =
                HasWindowHandle::window_handle(w)
                    .ok()
                    .and_then(|raw| match raw.as_raw() {
                        RawWindowHandle::Win32(v) => Some(v.hwnd.get() as usize),
                        _ => None,
                    });
            Self {
                handle,
                applied: None,
                pending: Default::default(),
            }
        }
        pub(in crate::appearance) fn apply(&mut self, cx: &App) {
            let Some(hwnd) = self.handle else {
                return;
            };
            let p = palette();
            let colorref = |rgb: u32| rgb.swap_bytes() >> 8;
            let values = [
                u32::from(p.dark),
                colorref(p.strong),
                colorref(p.nav),
                colorref(p.txt),
            ];
            if self.applied == Some(values) {
                return;
            }
            self.applied = Some(values);
            let pending = self.pending.clone();
            {
                let mut q = pending.lock().unwrap_or_else(|error| error.into_inner());
                q.latest = Some(values);
                if q.writing {
                    return;
                }
                q.writing = true;
            }
            cx.background_executor()
                .spawn(async move {
                    loop {
                        let next = {
                            let mut q = pending.lock().unwrap_or_else(|error| error.into_inner());
                            let Some(values) = q.latest.take() else {
                                q.writing = false;
                                return;
                            };
                            values
                        };
                        write(hwnd as HWND, next);
                    }
                })
                .detach();
        }
    }
    fn write(hwnd: HWND, values: Values) {
        let mut pid = 0;
        // SAFETY: Windows validates the HWND. pid is a writable DWORD.
        unsafe { GetWindowThreadProcessId(hwnd, &raw mut pid) };
        if pid != std::process::id() {
            return;
        }
        let attributes = [
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            DWMWA_BORDER_COLOR,
            DWMWA_CAPTION_COLOR,
            DWMWA_TEXT_COLOR,
        ];
        for (attribute, value) in attributes.into_iter().zip(values) {
            // SAFETY: the first attribute takes a BOOL, the other three
            // COLORREFs. All four are 32-bit values copied by this call.
            // Older Windows versions may reject optional color attributes.
            unsafe {
                DwmSetWindowAttribute(
                    hwnd,
                    attribute as u32,
                    (&raw const value).cast(),
                    size_of::<u32>() as u32,
                )
            };
        }
    }
}
#[cfg(windows)]
pub(super) use windows::Chrome;

// External device state takes precedence over a drag or form belonging to
// the previous palette. A normal close would persist the abandoned drag.
// Return keyboard focus just as for Escape, and discard any validation alert.
fn dismiss_previous_palette(s: &mut Studio, w: &mut Window, cx: &mut Context<Studio>) {
    s.look.drag = None;
    if s.look.editor.is_some() {
        s.close_editor(w, cx);
    }
}

pub(super) fn watch(w: &mut Window, cx: &mut Context<Studio>) {
    #[cfg(not(target_family = "wasm"))]
    {
        let check = |s: &mut Studio, w: &mut Window, cx: &mut Context<Studio>| {
            let current = os(cx);
            if s.look.os != current {
                if s.look.current() != s.look.mode.resolve(current.0) {
                    dismiss_previous_palette(s, w, cx);
                }
                s.refresh_appearance(cx);
            }
        };
        cx.observe_window_appearance(w, check).detach();
        cx.observe_window_activation(w, check).detach();
    }
    #[cfg(target_family = "wasm")]
    {
        let view = cx.weak_entity();
        let mut window = w.to_async(cx);
        let changed = Closure::new(move |reload: bool| {
            let _ = view.update_in(&mut window, |s, w, cx| {
                if reload || s.look.current() != s.look.mode.resolve(system_light()) {
                    dismiss_previous_palette(s, w, cx);
                }
                if reload {
                    let saved = load();
                    s.look.mode = saved.mode;
                    s.look.settings = saved.settings;
                }
                s.refresh_appearance(cx);
            });
        });
        observe_appearance(&changed);
        changed.forget();
    }
}
