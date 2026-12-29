//! Keeps Agent Studio running in the system tray (the menu bar on macOS) after its window closes,
//! so replies, relay jobs, parked CLIs and notifications carry on, unless this device turns that
//! off (app data `tray.json`, which 1.x keeps too). The icon exists only while that is on: a click
//! on it shows the window, Reload window builds the window again with everything running on, and
//! Quit ends the app. See docs/promises/desktop.md.
use crate::desktop::Desktop;
use agent_studio_core::App as Core;
use serde::{Deserialize, Serialize};
use std::{io::Write, path::Path};

const FILE: &str = "tray.json";
const UNSAVED: &str = "Cannot save the tray setting";

/// Whether closing the window keeps the app running, on unless turned off on this device.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct Settings {
    close_to_tray: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            close_to_tray: true,
        }
    }
}

/// The tray icon and what it is for. It belongs to the window's thread.
pub struct Tray {
    settings: Settings,
    icon: Option<icon::Icon>,
    /// Why no icon could be shown, so closing the window quits.
    unavailable: Option<&'static str>,
    desktop: Desktop,
}

impl Tray {
    /// Reads this device's choice and adds the icon when closing keeps the app running.
    pub fn new(core: &Core, desktop: &Desktop) -> Self {
        icon::listen(desktop);
        let folder = core.path().app_local_data_dir().ok();
        let mut tray = Self {
            settings: folder.as_deref().map(read).unwrap_or_default(),
            icon: None,
            unavailable: None,
            desktop: desktop.clone(),
        };
        tray.show_icon();
        tray
    }

    /// Whether closing the window should only hide it, keeping the app running.
    pub fn keeps_running(&self) -> bool {
        self.settings.close_to_tray && self.icon.is_some()
    }

    /// Whether this device keeps the app running after its window closes.
    pub fn close_to_tray(&self) -> bool {
        self.settings.close_to_tray
    }

    pub fn unavailable(&self) -> Option<&'static str> {
        self.unavailable
    }

    /// Turns it on or off for this device, once kept.
    pub fn set_close_to_tray(&mut self, enabled: bool, core: &Core) -> Result<(), String> {
        let settings = Settings {
            close_to_tray: enabled,
        };
        let folder = core.path().app_local_data_dir().map_err(|_| UNSAVED)?;
        write(&folder, settings)?;
        self.settings = settings;
        self.show_icon();
        Ok(())
    }

    fn show_icon(&mut self) {
        if !self.settings.close_to_tray {
            self.icon = None;
            return;
        }
        if self.icon.is_none() {
            match icon::Icon::new(&self.desktop) {
                Ok(icon) => {
                    self.icon = Some(icon);
                    self.unavailable = None;
                }
                Err(reason) => self.unavailable = Some(reason),
            }
        }
    }
}

fn read(folder: &Path) -> Settings {
    std::fs::read(folder.join(FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn write(folder: &Path, settings: Settings) -> Result<(), String> {
    let bytes = serde_json::to_vec(&settings).map_err(|_| UNSAVED)?;
    std::fs::create_dir_all(folder).map_err(|_| UNSAVED)?;
    let mut file = tempfile::NamedTempFile::new_in(folder).map_err(|_| UNSAVED)?;
    file.write_all(&bytes).map_err(|_| UNSAVED)?;
    file.as_file().sync_all().map_err(|_| UNSAVED)?;
    file.persist(folder.join(FILE)).map_err(|_| UNSAVED)?;
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
mod icon {
    use crate::{
        desktop::{Ask, Desktop},
        identity::PRODUCT_NAME,
    };
    use tray_icon::{
        MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
        menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    };

    const OPEN: &str = "open";
    const RELOAD: &str = "reload";
    const QUIT: &str = "quit";
    const UNAVAILABLE: &str = "The system tray is unavailable on this computer, so closing the window quits Agent Studio.";
    /// A left click on the icon opens the window on Windows. macOS menu bar icons open their menu.
    const CLICK_OPENS: bool = cfg!(windows);

    pub struct Icon(#[allow(dead_code)] TrayIcon);

    /// Hears the icon and its menu for the app's life: the handlers are the process's own, and an
    /// icon added again answers through the same ones.
    pub fn listen(desktop: &Desktop) {
        let menu = desktop.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| match event.id().as_ref() {
            OPEN => menu.ask(Ask::Show),
            RELOAD => menu.ask(Ask::Reload),
            QUIT => menu.ask(Ask::Quit),
            _ => {}
        }));
        let icon = desktop.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            if opens_window(&event) {
                icon.ask(Ask::Show);
            }
        }));
    }

    pub fn opens_window(event: &TrayIconEvent) -> bool {
        CLICK_OPENS
            && matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            )
    }

    impl Icon {
        pub fn new(_desktop: &Desktop) -> Result<Self, &'static str> {
            let menu = Menu::with_items(&[
                &MenuItem::with_id(OPEN, format!("Open {PRODUCT_NAME}"), true, None),
                &MenuItem::with_id(RELOAD, "Reload window", true, None),
                &PredefinedMenuItem::separator(),
                &MenuItem::with_id(QUIT, format!("Quit {PRODUCT_NAME}"), true, None),
            ])
            .map_err(|_| UNAVAILABLE)?;
            TrayIconBuilder::new()
                .with_icon(drawing().ok_or(UNAVAILABLE)?)
                .with_tooltip(PRODUCT_NAME)
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(!CLICK_OPENS)
                .build()
                .map(Self)
                .map_err(|_| UNAVAILABLE)
        }
    }

    /// Windows draws tray icons at the small icon size (24 pixels at 150% scaling), for which the
    /// app's icon has drawings of its own.
    #[cfg(windows)]
    fn drawing() -> Option<tray_icon::Icon> {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetSystemMetrics, SM_CXSMICON, SM_CYSMICON,
        };
        // SAFETY: reads two system metrics.
        let (width, height) =
            unsafe { (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON)) };
        let size = (width.max(16) as u32, height.max(16) as u32);
        // The executable's icon (build.rs).
        tray_icon::Icon::from_resource(1, Some(size)).ok()
    }

    /// The menu bar shows the app's icon at half its pixels, sharp on a Retina display.
    #[cfg(target_os = "macos")]
    fn drawing() -> Option<tray_icon::Icon> {
        let file = include_bytes!("../../src-tauri/icons/64x64.png");
        let drawing = image::load_from_memory(file).ok()?.into_rgba8();
        let (width, height) = drawing.dimensions();
        tray_icon::Icon::from_rgba(drawing.into_raw(), width, height).ok()
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod icon {
    use crate::desktop::Desktop;

    const NO_INDICATOR: &str =
        "This computer shows no tray icons for Agent Studio yet, so closing the window quits it.";

    pub struct Icon;

    pub fn listen(_: &Desktop) {}

    impl Icon {
        pub fn new(_: &Desktop) -> Result<Self, &'static str> {
            Err(NO_INDICATOR)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_keeps_the_app_running_unless_turned_off_here() {
        let folder = tempfile::tempdir().unwrap();
        assert!(read(folder.path()).close_to_tray);
        let off = Settings {
            close_to_tray: false,
        };
        write(folder.path(), off).unwrap();
        assert_eq!(read(folder.path()), off);
        // As 1.x writes and reads it.
        let text = std::fs::read_to_string(folder.path().join(FILE)).unwrap();
        assert_eq!(text, r#"{"closeToTray":false}"#);
        std::fs::write(folder.path().join(FILE), "nonsense").unwrap();
        assert!(read(folder.path()).close_to_tray);
    }

    #[cfg(windows)]
    #[test]
    fn a_left_click_opens_the_window() {
        use tray_icon::{MouseButton, MouseButtonState, Rect, TrayIconEvent};
        let click = |button, button_state| TrayIconEvent::Click {
            id: "tray".into(),
            position: Default::default(),
            rect: Rect::default(),
            button,
            button_state,
        };
        let opens = |button, state| icon::opens_window(&click(button, state));
        assert!(opens(MouseButton::Left, MouseButtonState::Up));
        assert!(!opens(MouseButton::Left, MouseButtonState::Down));
        assert!(!opens(MouseButton::Right, MouseButtonState::Up));
    }
}
