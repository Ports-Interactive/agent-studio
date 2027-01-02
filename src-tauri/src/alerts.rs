//! The desktop's notifications, as the window shows them for the core
//! (core/src/notifications.rs): a banner of the system's own, whose click brings the window back
//! and opens the chat or workflow it names, and the chime, which
//! `scripts/generate-notification-chime.mjs` makes. The bundle asks for macOS 11, with which
//! the way came that these banners show by while the app is in front.
use agent_studio_core::app::Alert;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};

const CHIME: &[u8] = include_bytes!("../sounds/agent-chime.wav");
static AUDIO: Mutex<Option<Instant>> = Mutex::new(None);

// Windows requires an application identity even in an unpackaged/dev build.
// Register only this app's identifier, without modifying system sound settings.
pub fn prepare(app: &AppHandle) -> Result<(), String> {
    // Default-on delivery must also request authorization, without requiring a trip
    // through Connections. macOS remembers the answer and will not prompt again.
    #[cfg(target_os = "macos")]
    if !notify_rust::request_auth_blocking().map_err(|_| {
        "Cannot request notification permission. Open the installed Agent Studio app."
    })? {
        return Err("Allow Agent Studio notifications in System Settings to enable alerts.".into());
    }
    #[cfg(target_os = "windows")]
    {
        let (key, _) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .create_subkey(format!(
                "Software\\Classes\\AppUserModelId\\{}",
                app.config().identifier
            ))
            .map_err(|_| "Cannot register Agent Studio notifications")?;
        key.set_value(
            "DisplayName",
            &app.config()
                .product_name
                .as_deref()
                .unwrap_or("Agent Studio"),
        )
        .map_err(|_| "Cannot register Agent Studio notifications")?;
    }
    #[cfg(not(target_os = "windows"))]
    let _ = app;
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
    let mut stream = rodio::DeviceSinkBuilder::open_default_sink().map_err(|_| {
        "Notification sent, but no audio output is available. Check your sound device."
    })?;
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

// Linux servers that render body markup would read <, > and & in chat text as markup.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn escape_markup(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn show(app: &AppHandle, alert: &Alert) -> Result<(), String> {
    prepare(app)?;
    let Alert {
        title,
        body,
        target,
        action,
    } = alert.clone();
    #[cfg(target_os = "windows")]
    {
        let _ = action;
        // Retain the native callback after banner dismissal for Notification Center clicks.
        let handle = app.clone();
        tauri_winrt_notification::Toast::new(&app.config().identifier)
            .title(&title).text1(&body).sound(None)
            .on_activated(move |_| { open(&handle, target.as_deref()); Ok(()) })
            .show().map_err(|_| "Could not send a desktop notification. Check your system notification settings and try the test again.".to_string())
    }
    #[cfg(not(target_os = "windows"))]
    {
        #[cfg(all(unix, not(target_os = "macos")))]
        let body = if notify_rust::get_capabilities()
            .is_ok_and(|capabilities| capabilities.iter().any(|c| c == "body-markup"))
        {
            escape_markup(&body)
        } else {
            body
        };
        let mut notification = notify_rust::Notification::new();
        notification
            .appname("Agent Studio")
            .summary(&title)
            .body(&body)
            .timeout(10_000);
        // No sound_name: macOS UNNotificationContent.sound is nil.
        // Linux needs an explicit hint.
        #[cfg(all(unix, not(target_os = "macos")))]
        notification
            .hint(notify_rust::Hint::SuppressSound(true))
            .hint(notify_rust::Hint::DesktopEntry(
                app.config().identifier.clone(),
            ));
        if let Some(action) = action {
            notification.action("default", action);
        }
        let handle = notification.show().map_err(|_| "Could not send a desktop notification. Check your system notification settings and try the test again.")?;
        // Every banner keeps a listener for its click. Some Linux notification servers never
        // report a dismissal, so such a listener waits until the app quits.
        let app = app.clone();
        std::thread::spawn(move || {
            let _ = handle.wait_for_response(|response: &notify_rust::NotificationResponse| {
                if matches!(response, notify_rust::NotificationResponse::Default)
                    || matches!(response, notify_rust::NotificationResponse::Action(action) if action == "default") {
                    open(&app, target.as_deref());
                }
            });
        });
        Ok(())
    }
}

fn open(app: &AppHandle, id: Option<&str>) {
    // The window may be hidden in the tray.
    crate::tray::show_window(app);
    if let (Some(window), Some(id)) = (app.get_webview_window("main"), id) {
        let _ = window.emit("studio-notification-open", id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_reads_the_chime() {
        let sound = sound().expect("a sound");
        assert!((0.7..1.1).contains(&sound.duration()));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn bundled_chime_is_short_audible_pcm_without_clipping() {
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
}
