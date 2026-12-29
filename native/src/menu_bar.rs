//! The menu bar every app has on macOS (docs/promises/desktop.md), with what Tauri gives 1.x there: About,
//! the system's services, Hide and Quit, Edit for fields and chosen text, and what one does to a window. An
//! item shows the key that is bound to the same action, the one Customize gave it among them. What is on
//! other systems above a window is its own head alone.
use crate::{
    frame::keys::{Does, Pressed},
    identity::PRODUCT_NAME,
    model::{HasModel, Place},
    text,
    window::{self, ReloadWindow, ZoomIn, ZoomOut, ZoomReset},
};
use gpui_kit::{
    App, KeyBinding, Menu, MenuItem, OsAction, SystemMenuType, Window, actions,
    base::input::{Copy, Cut, Paste, Redo, SelectAll, Undo},
};

actions!(
    menu_bar,
    [
        About,
        Settings,
        Hide,
        HideOthers,
        ShowAll,
        Quit,
        CloseWindow,
        FullScreen,
        Minimize,
        Zoom
    ]
);

/// The menu to which macOS adds what it does with windows, by this name (GPUI's platform), and two items of it.
const WINDOWS: &str = "Window";
const MINIMIZE: &str = "Minimize";
const ZOOM: &str = "Zoom";

/// Shows the bar and does what is chosen there from now on, or asked for by the keys every app has for it.
pub fn begin(cx: &mut App) {
    cx.on_action(|_: &About, _| about());
    cx.on_action(|_: &Settings, cx| {
        window::show(cx);
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Settings, cx));
    });
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Quit, cx| window::quit(cx));
    cx.on_action(|_: &CloseWindow, cx| in_window(window::close, cx));
    cx.on_action(|_: &FullScreen, cx| in_window(|window, _| window.toggle_fullscreen(), cx));
    cx.on_action(|_: &Minimize, cx| in_window(|window, _| window.minimize_window(), cx));
    cx.on_action(|_: &Zoom, cx| in_window(|window, _| window.zoom_window(), cx));
    // Where no field takes them they are for the text of the page.
    cx.on_action(|_: &Copy, cx| {
        in_window(
            |window, cx| {
                text::copy(window, cx);
            },
            cx,
        );
    });
    cx.on_action(|_: &SelectAll, cx| {
        in_window(
            |window, cx| {
                text::choose_all(window, cx);
            },
            cx,
        );
    });
    cx.bind_keys([
        KeyBinding::new("cmd-,", Settings, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("shift-cmd-w", CloseWindow, None),
        KeyBinding::new("ctrl-cmd-f", FullScreen, None),
        KeyBinding::new("cmd-m", Minimize, None),
    ]);
    show(cx);
}

/// Shows the bar with the keys that are bound now.
pub fn show(cx: &App) {
    cx.set_menus(menus());
    #[cfg(target_os = "macos")]
    if let Some(main) = objc2::MainThreadMarker::new() {
        known_to_the_system(main);
    }
}

/// macOS knows Minimize and Zoom by what they call, and has them first in the menu of windows, before what it adds
/// there. Both then act on the window in front by themselves.
#[cfg(target_os = "macos")]
fn known_to_the_system(main: objc2::MainThreadMarker) {
    use objc2_foundation::NSString;
    let bar = objc2_app_kit::NSApplication::sharedApplication(main).mainMenu();
    let windows = bar.and_then(|bar| bar.itemWithTitle(&NSString::from_str(WINDOWS)));
    let Some(windows) = windows.and_then(|item| item.submenu()) else {
        return;
    };
    for (name, does) in [
        (MINIMIZE, objc2::sel!(performMiniaturize:)),
        (ZOOM, objc2::sel!(performZoom:)),
    ] {
        if let Some(item) = windows.itemWithTitle(&NSString::from_str(name)) {
            // SAFETY: windows answer both, with the item that was chosen.
            unsafe { item.setAction(Some(does)) };
        }
    }
}

fn menus() -> [Menu; 5] {
    let line = MenuItem::separator;
    let own = |name: &str| format!("{name} {PRODUCT_NAME}");
    [
        Menu::new(PRODUCT_NAME).items([
            MenuItem::action(own("About"), About),
            line(),
            MenuItem::action("Settings\u{2026}", Settings),
            line(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            line(),
            MenuItem::action(own("Hide"), Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            line(),
            MenuItem::action(own("Quit"), Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("New Chat", Pressed::from(Does::New)),
            line(),
            MenuItem::action("Close Tab", Pressed::from(Does::Close)),
            MenuItem::action("Close Window", CloseWindow),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", Undo, OsAction::Undo),
            MenuItem::os_action("Redo", Redo, OsAction::Redo),
            line(),
            MenuItem::os_action("Cut", Cut, OsAction::Cut),
            MenuItem::os_action("Copy", Copy, OsAction::Copy),
            MenuItem::os_action("Paste", Paste, OsAction::Paste),
            MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
            line(),
            MenuItem::action("Find in Chat", Pressed::from(Does::Find)),
        ]),
        Menu::new("View").items([
            MenuItem::action("Actual Size", ZoomReset),
            MenuItem::action("Zoom In", ZoomIn),
            MenuItem::action("Zoom Out", ZoomOut),
            line(),
            MenuItem::action("Reload Window", ReloadWindow),
            // macOS adds Enter Full Screen below, and Exit Full Screen there.
            line(),
        ]),
        Menu::new(WINDOWS).items([
            MenuItem::action(MINIMIZE, Minimize),
            MenuItem::action(ZOOM, Zoom),
        ]),
    ]
}

/// Does something in the window in front, once that is done with the press that asked for it.
fn in_window(act: fn(&mut Window, &mut App), cx: &mut App) {
    if let Some(window) = cx.active_window() {
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| act(window, cx));
        });
    }
}

/// The panel in which macOS tells an app's name and version, as its bundle has them.
fn about() {
    #[cfg(target_os = "macos")]
    if let Some(main) = objc2::MainThreadMarker::new() {
        let app = objc2_app_kit::NSApplication::sharedApplication(main);
        app.orderFrontStandardAboutPanel(None);
    }
}
