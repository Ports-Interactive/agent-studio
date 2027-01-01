//! The desktop's notifications, as the window shows them for the core (its notifications.rs): a
//! banner of the system's own, whose click brings the window back and opens the chat or workflow
//! it names, and the chime, which `scripts/generate-notification-chime.mjs` makes. The same banners as
//! 1.x's, under the same identity, so what the user set for them in the system goes on. The bundle asks for
//! macOS 11, with which the way came that these banners show by while the app is in front.
use crate::desktop::{Ask, Desktop};
#[cfg(not(target_os = "macos"))]
use crate::identity::IDENTIFIER;
use agent_studio_core::app::Alert;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

const CHIME: &[u8] = include_bytes!("../../src-tauri/sounds/agent-chime.wav");
const UNSENT: &str = "Could not send a desktop notification. Check your system notification settings and try the test again.";
static AUDIO: Mutex<Option<Instant>> = Mutex::new(None);

/// Readies the banners: Windows shows none of an app it knows no identity of, so this registers
/// the app's, without changing the system's sounds.
pub fn prepare() -> Result<(), String> {
    // macOS remembers its answer and will not ask again.
    #[cfg(target_os = "macos")]
    if !notify_rust::request_auth_blocking().map_err(
        |_| "Cannot request notification permission. Open the installed Agent Studio app.",
    )? {
        return Err("Allow Agent Studio notifications in System Settings to enable alerts.".into());
    }
    #[cfg(windows)]
    {
        const UNREGISTERED: &str = "Cannot register Agent Studio notifications";
        let (key, _) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .create_subkey(format!("Software\\Classes\\AppUserModelId\\{IDENTIFIER}"))
            .map_err(|_| UNREGISTERED)?;
        key.set_value("DisplayName", &crate::identity::PRODUCT_NAME)
            .map_err(|_| UNREGISTERED)?;
    }
    Ok(())
}

pub fn chime() -> Result<(), String> {
    // Do not overlap or queue a chorus when several computers finish together.
    let Ok(mut last) = AUDIO.try_lock() else {
        return Ok(());
    };
    if last.is_some_and(|time| time.elapsed() < Duration::from_secs(2)) {
        return Ok(());
    }
    let begins = Instant::now();
    play()?;
    *last = Some(begins);
    Ok(())
}

const UNPLAYED: &str = "Notification sent, but the Agent Studio chime could not play.";

/// Plays the chime and waits for its end.
#[cfg(not(target_os = "macos"))]
fn play() -> Result<(), &'static str> {
    let mut stream = rodio::DeviceSinkBuilder::open_default_sink().map_err(
        |_| "Notification sent, but no audio output is available. Check your sound device.",
    )?;
    stream.log_on_drop(false);
    let player = rodio::play(stream.mixer(), std::io::Cursor::new(CHIME)).map_err(|_| UNPLAYED)?;
    player.sleep_until_end();
    Ok(())
}

/// Plays the chime and waits for its end, by macOS's own player: what plays it elsewhere (cpal) is
/// linked to a function of macOS 14.2, and no older one starts an app that holds it.
#[cfg(target_os = "macos")]
fn play() -> Result<(), &'static str> {
    objc2::rc::autoreleasepool(|_| {
        let sound = sound().ok_or(UNPLAYED)?;
        // With its lid closed a Mac works on without its screen and its sound, and plays nothing for any app ("in dark
        // wake", as AppKit logs): the chime was not missed for a fault, and its user has nothing to mend.
        if sound.play() {
            std::thread::sleep(Duration::from_secs_f64(sound.duration()));
        }
        Ok(())
    })
}

/// The chime as macOS reads it, or nothing where it cannot.
#[cfg(target_os = "macos")]
fn sound() -> Option<objc2::rc::Retained<objc2_app_kit::NSSound>> {
    use objc2::AnyThread;
    let bytes = objc2_foundation::NSData::with_bytes(CHIME);
    objc2_app_kit::NSSound::initWithData(objc2_app_kit::NSSound::alloc(), &bytes)
}

#[cfg(windows)]
pub fn show(desktop: &Desktop, alert: &Alert) -> Result<(), String> {
    prepare()?;
    let Alert {
        title,
        body,
        target,
        action: _,
    } = alert.clone();
    // The callback outlives the banner, for a click in the Notification Center later.
    let desktop = desktop.clone();
    tauri_winrt_notification::Toast::new(IDENTIFIER)
        .title(&title)
        .text1(&body)
        .sound(None)
        .on_activated(move |_| {
            open(&desktop, target.as_deref());
            Ok(())
        })
        .show()
        .map_err(|_| UNSENT.to_string())
}

#[cfg(not(windows))]
pub fn show(desktop: &Desktop, alert: &Alert) -> Result<(), String> {
    prepare()?;
    let Alert {
        title,
        body,
        target,
        action,
    } = alert.clone();
    #[cfg(not(target_os = "macos"))]
    let body = if notify_rust::get_capabilities()
        .is_ok_and(|capabilities| capabilities.iter().any(|c| c == "body-markup"))
    {
        escape_markup(&body)
    } else {
        body
    };
    let mut notification = notify_rust::Notification::new();
    notification
        .appname(crate::identity::PRODUCT_NAME)
        .summary(&title)
        .body(&body)
        .timeout(10_000);
    // macOS plays no sound of its own when none is named. Linux is told so.
    #[cfg(not(target_os = "macos"))]
    notification
        .hint(notify_rust::Hint::SuppressSound(true))
        .hint(notify_rust::Hint::DesktopEntry(IDENTIFIER.into()));
    if let Some(action) = action {
        notification.action("default", action);
    }
    let handle = notification.show().map_err(|_| UNSENT)?;
    // Every banner keeps a listener for its click. Some Linux notification servers never report a
    // dismissal, so such a listener waits until the app quits.
    let desktop = desktop.clone();
    std::thread::spawn(move || {
        let _ = handle.wait_for_response(|response: &notify_rust::NotificationResponse| {
            use notify_rust::NotificationResponse::{Action, Default};
            if matches!(response, Default)
                || matches!(response, Action(action) if action == "default")
            {
                open(&desktop, target.as_deref());
            }
        });
    });
    Ok(())
}

/// Linux servers that render body markup would read <, > and & in chat text as markup.
#[cfg(any(test, not(any(windows, target_os = "macos"))))]
fn escape_markup(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Brings the window back, which may be hidden in the tray, on what the alert named.
fn open(desktop: &Desktop, target: Option<&str>) {
    desktop.ask(match target {
        Some(target) => Ask::Open(target.into()),
        None => Ask::Show,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn the_bundled_chime_is_short_and_heard_without_clipping() {
        use rodio::Source;
        let source = rodio::Decoder::try_from(std::io::Cursor::new(CHIME)).unwrap();
        let duration = source.total_duration().unwrap().as_secs_f32();
        assert!((0.5..1.5).contains(&duration));
        let peak = source.map(f32::abs).fold(0.0, f32::max);
        assert!((0.1..0.8).contains(&peak));
    }

    #[test]
    fn chat_text_is_no_markup() {
        assert_eq!(
            escape_markup("a < b && c > d"),
            "a &lt; b &amp;&amp; c &gt; d"
        );
    }

    #[test]
    fn a_click_opens_what_the_alert_named() {
        let (desktop, mut asked) = Desktop::new();
        open(&desktop, Some("chat"));
        open(&desktop, None);
        assert_eq!(asked.try_recv().unwrap(), Ask::Open("chat".into()));
        assert_eq!(asked.try_recv().unwrap(), Ask::Show);
    }
}
