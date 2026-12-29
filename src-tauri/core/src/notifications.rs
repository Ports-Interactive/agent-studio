//! Device-local notifications: the chat's title and a plain line about its reply, prepared by
//! the page. No CLI data or user-supplied sound paths. The interface shows them and plays their
//! chime (`crate::app::Interface`; the desktop window's alerts.rs).
use crate::app::{Alert, App};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    io::Write,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    enabled: bool,
    sound: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_sent: Option<u64>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            sound: true,
            last_error: None,
            last_sent: None,
        }
    }
}
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct Saved {
    settings: Settings,
    receipts: VecDeque<String>,
    // The app these settings were chosen in, by its identifier. A file from before that was kept has
    // none, whether somebody chose what it says or the first alert saved what the app started with.
    #[serde(skip_serializing_if = "Option::is_none")]
    chosen_in: Option<String>,
}
#[derive(Default)]
pub struct Notifications(Mutex<Option<Saved>>);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Notice {
    kind: Kind,
    conversation_id: Option<String>,
    // A workflow run's alert (docs/promises/workflows.md), which opens the workflow.
    #[serde(default)]
    workflow_id: Option<String>,
    tag: String,
    // The chat's title and a line about its reply (`chatNotification` in the page). Without
    // them the notice shows the generic text of its kind.
    title: Option<String>,
    body: Option<String>,
}
// In characters, as in the page, which already cut the text at a word.
const TITLE_LIMIT: usize = 80;
const BODY_LIMIT: usize = 180;
#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Complete,
    Attention,
    Error,
    Cancelled,
    Test,
    // Shut down when chats finish began its countdown (shutdown.rs), which the window shows.
    Shutdown,
    // Commands of chats wait for PowerShell, which does not start (powershell.rs).
    Powershell,
}
impl Notice {
    fn validate(&self) -> Result<(), String> {
        let (id, event) = self.tag.split_once(':').ok_or("Invalid notification")?;
        let valid = if let Some(run) = &self.workflow_id {
            // One alert of a run, named by the run and the alert.
            uuid::Uuid::parse_str(run).is_ok()
                && id == run
                && event.strip_prefix("workflow:").is_some_and(|alert| {
                    !alert.is_empty()
                        && alert.len() <= 64
                        && alert
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
                && self.conversation_id.is_none()
                && !matches!(self.kind, Kind::Test | Kind::Shutdown | Kind::Powershell)
        } else if self.kind == Kind::Powershell {
            // Named by when it was found that none starts, it opens one of the chats that wait.
            id == "powershell"
                && event.parse::<u64>().is_ok()
                && self
                    .conversation_id
                    .as_deref()
                    .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
                && self.title.is_none()
                && self.body.is_none()
        } else if matches!(self.kind, Kind::Test | Kind::Shutdown) {
            // A notice of the app's own, with its own text.
            let name = if self.kind == Kind::Test {
                "test"
            } else {
                "shutdown"
            };
            id == name
                && uuid::Uuid::parse_str(event).is_ok()
                && self.conversation_id.is_none()
                && self.title.is_none()
                && self.body.is_none()
        } else {
            uuid::Uuid::parse_str(id).is_ok()
                && if self.kind == Kind::Attention {
                    // `attentionKeys` in the page: the first question call, then later
                    // calls and MCP input requests by their UUID.
                    event == "attention"
                        || event
                            .strip_prefix("attention:")
                            .or_else(|| event.strip_prefix("elicitation:"))
                            .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
                } else {
                    // What an agent tells while its reply goes on is named by its message
                    // (`messageKeys` in the page).
                    event == "terminal"
                        || self.kind == Kind::Complete
                            && event
                                .strip_prefix("message:")
                                .is_some_and(|id| !id.is_empty())
                }
                && self
                    .conversation_id
                    .as_deref()
                    .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
        };
        if valid {
            Ok(())
        } else {
            Err("Invalid notification".into())
        }
    }
    /// The words of the button that opens what a click opens, where the system shows one.
    fn action(&self) -> Option<&'static str> {
        if self.workflow_id.is_some() {
            Some("Open workflow")
        } else if self.conversation_id.is_some() {
            Some("Open chat")
        } else if self.kind == Kind::Shutdown {
            Some("Open Agent Studio")
        } else {
            None
        }
    }
    /// What a click opens: the chat, or `workflow:<id>` for a workflow's alert.
    fn target(&self) -> Option<String> {
        self.workflow_id
            .as_ref()
            .map(|id| format!("workflow:{id}"))
            .or_else(|| self.conversation_id.clone())
    }
    fn content(&self) -> (String, String) {
        let (title, body) = match self.kind {
            Kind::Complete => ("Reply ready", "Your agent finished its reply."),
            Kind::Attention => (
                "Your attention is needed",
                "Your agent asked for your input.",
            ),
            Kind::Error => ("Your agent needs attention", "The reply could not finish."),
            Kind::Cancelled => ("Your agent stopped", "The reply was stopped."),
            Kind::Test => (
                "Notifications are ready",
                "Agent Studio can notify you when work finishes or needs your attention.",
            ),
            // The countdown is a minute (`countdownMs` in src/lib/shutdown-watch.ts).
            Kind::Shutdown => ("Shutting down in 1 minute", "All chats finished."),
            Kind::Powershell => (
                "PowerShell does not start",
                "Commands of your chats wait for it. Only a restart of the computer helps.",
            ),
        };
        let text = |value: &Option<String>, limit, fallback: &str| {
            value
                .as_deref()
                .map(|value| line(value, limit))
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| fallback.to_owned())
        };
        (
            text(&self.title, TITLE_LIMIT, title),
            text(&self.body, BODY_LIMIT, body),
        )
    }
}
// One plain line within `limit` characters. Toast XML cannot hold control characters or
// U+FFFE/U+FFFF, even escaped, and direction controls and invisible marks could reorder or
// hide what a model wrote, so they are removed.
fn line(text: &str, limit: usize) -> String {
    let text: String = text
        .chars()
        .filter(|c| {
            !matches!(
                c,
                '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}' | '\u{2066}'..='\u{2069}' | '\u{feff}'
            )
        })
        .collect();
    let words = text
        .split(|c: char| {
            c.is_whitespace() || c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}')
        })
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if words.chars().count() <= limit {
        return words;
    }
    let mut cut: String = words.chars().take(limit - 1).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('…');
    cut
}
fn path(app: &App) -> Result<std::path::PathBuf, String> {
    Ok(app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Cannot locate notification settings")?
        .join("desktop-notifications.json"))
}
fn read(app: &App, value: &mut Option<Saved>) -> Result<Saved, String> {
    if let Some(saved) = value {
        return Ok(saved.clone());
    }
    let mut saved = match std::fs::read(path(app)?) {
        Ok(bytes) if bytes.len() <= 100_000 => serde_json::from_slice::<Saved>(&bytes)
            .map_err(|_| "Cannot read notification settings")?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Saved::default(),
        _ => return Err("Cannot read notification settings".into()),
    };
    // The app its users have tells them of everything from the first. A build that is tried out, as
    // each check starts one, tells whoever uses that computer nothing until that is chosen in it,
    // whatever an earlier build or a copy of its user's own data left there.
    let config = app.config();
    if !config.is_released() && saved.chosen_in.as_ref() != Some(&config.identifier) {
        saved.settings.enabled = false;
        saved.settings.sound = false;
    }
    *value = Some(saved.clone());
    Ok(saved)
}
fn write(app: &App, saved: &Saved) -> Result<(), String> {
    let path = path(app)?;
    let root = path.parent().ok_or("Cannot locate notification settings")?;
    std::fs::create_dir_all(root).map_err(|_| "Cannot create notification settings")?;
    let mut file = tempfile::NamedTempFile::new_in(root)
        .map_err(|_| "Cannot prepare notification settings")?;
    file.write_all(&serde_json::to_vec(saved).map_err(|_| "Cannot encode notification settings")?)
        .map_err(|_| "Cannot save notification settings")?;
    file.as_file()
        .sync_all()
        .map_err(|_| "Cannot flush notification settings")?;
    file.persist(path)
        .map_err(|_| "Cannot finish saving notification settings")?;
    Ok(())
}
/// This device's notification settings.
pub async fn settings(app: App) -> Result<Settings, String> {
    // A delivery may be waiting for macOS authorization; never block the UI thread.
    crate::panics::spawn_blocking(move || {
        let state = app.state::<Notifications>();
        let mut lock = state
            .0
            .lock()
            .map_err(|_| "Notification settings unavailable")?;
        Ok(read(&app, &mut lock)?.settings)
    })
    .await
    .map_err(|_| "Notification settings unavailable")?
}

pub async fn set(app: App, enabled: bool, sound: bool) -> Result<Settings, String> {
    crate::panics::spawn_blocking(move || {
        if enabled {
            app.interface().prepare_alerts()?;
        }
        let state = app.state::<Notifications>();
        let mut lock = state
            .0
            .lock()
            .map_err(|_| "Notification settings unavailable")?;
        let mut saved = read(&app, &mut lock)?;
        saved.settings.enabled = enabled;
        saved.settings.sound = sound;
        saved.settings.last_error = None;
        saved.chosen_in = Some(app.config().identifier.clone());
        write(&app, &saved)?;
        *lock = Some(saved.clone());
        Ok(saved.settings)
    })
    .await
    .map_err(|_| "Notification settings unavailable")?
}

/// Shows `notice` once, however many times its tag comes, with the chime where it is on.
pub async fn notify(app: App, notice: Notice) -> Result<(), String> {
    notice.validate()?;
    // No one sits at a server's screen; its replies reach phones through the relay instead.
    if crate::server::active() {
        return Ok(());
    }
    crate::panics::spawn_blocking(move || {
        let state = app.state::<Notifications>();
        // Serialize delivery/settings changes: disabling wins over queued work.
        let mut lock = state
            .0
            .lock()
            .map_err(|_| "Notification settings unavailable")?;
        let mut saved = read(&app, &mut lock)?;
        if !saved.settings.enabled || saved.receipts.contains(&notice.tag) {
            return Ok(());
        }
        saved.receipts.push_back(notice.tag.clone());
        while saved.receipts.len() > 512 {
            saved.receipts.pop_front();
        }
        write(&app, &saved)?;
        let (title, body) = notice.content();
        let alert = Alert {
            title,
            body,
            target: notice.target(),
            action: notice.action(),
        };
        let result = app.interface().alert(&alert).and_then(|()| {
            saved.settings.last_sent = Some(
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64,
            );
            if saved.settings.sound {
                app.interface().chime()?;
            }
            Ok(())
        });
        saved.settings.last_error = result.as_ref().err().cloned();
        *lock = Some(saved.clone());
        write(&app, &saved)?;
        result
    })
    .await
    .map_err(|_| "Desktop notification could not finish")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Config, Interface, Paths, RELEASED};
    use std::sync::Arc;

    /// A screen that notes the alerts it shows and the chimes it plays.
    #[derive(Clone, Default)]
    struct Screen(Arc<Mutex<Vec<String>>>);
    impl Interface for Screen {
        fn open_url(&self, _url: &str) -> bool {
            false
        }
        fn prepare_alerts(&self) -> Result<(), String> {
            Ok(())
        }
        fn alert(&self, alert: &Alert) -> Result<(), String> {
            self.0.lock().unwrap().push(alert.title.clone());
            Ok(())
        }
        fn chime(&self) -> Result<(), String> {
            self.0.lock().unwrap().push("chime".into());
            Ok(())
        }
    }

    /// A build that is tried out, as the checks of 2.0 name theirs.
    const TRIED: &str = "com.vinicius.agentstudio.native-qa";

    /// Starts the app of this name on what it keeps in `data`.
    fn start(identifier: &str, data: &std::path::Path) -> (App, Screen) {
        let config = Config {
            identifier: identifier.into(),
            product_name: None,
        };
        let screen = Screen::default();
        let app = App::with_paths(config, Paths::at(data, None), screen.clone());
        app.manage(Notifications::default());
        (app, screen)
    }
    /// What the app shows and plays as another reply of a chat ends.
    async fn tells(app: &App, screen: &Screen) -> Vec<String> {
        let ended = Notice {
            kind: Kind::Complete,
            conversation_id: Some(uuid::Uuid::new_v4().to_string()),
            workflow_id: None,
            tag: format!("{}:terminal", uuid::Uuid::new_v4()),
            title: Some("Fix the login flow".into()),
            body: None,
        };
        notify(app.clone(), ended).await.unwrap();
        std::mem::take(&mut *screen.0.lock().unwrap())
    }
    /// Whether it tells, and with the chime, as Settings shows it.
    async fn chosen(app: &App) -> (bool, bool) {
        let shown = settings(app.clone()).await.unwrap();
        (shown.enabled, shown.sound)
    }

    #[tokio::test]
    async fn the_app_its_users_have_tells_of_a_reply_from_the_first() {
        let data = tempfile::tempdir().unwrap();
        for _ in 0..2 {
            let (app, screen) = start(RELEASED, data.path());
            assert_eq!(chosen(&app).await, (true, true));
            assert_eq!(tells(&app, &screen).await, ["Fix the login flow", "chime"]);
        }
    }
    #[tokio::test]
    async fn a_build_that_is_tried_out_tells_nothing_until_that_is_chosen_in_it() {
        let left_there = [
            // Nothing.
            None,
            // What an earlier build saved by itself with the first alert it showed.
            Some(
                r#"{"settings":{"enabled":true,"sound":true,"lastSent":1790353293525},"receipts":["a:terminal"]}"#
                    .to_owned(),
            ),
            // A copy of the data of the app its user has, who chose them there.
            Some(format!(
                r#"{{"settings":{{"enabled":true,"sound":true}},"receipts":[],"chosenIn":"{RELEASED}"}}"#
            )),
            // What nothing reads.
            Some(r#"{"enabled":true,"sound":true}"#.to_owned()),
        ];
        for left in left_there {
            let data = tempfile::tempdir().unwrap();
            if let Some(left) = &left {
                std::fs::write(data.path().join("desktop-notifications.json"), left).unwrap();
            }
            let (app, screen) = start(TRIED, data.path());
            assert_eq!(chosen(&app).await, (false, false), "{left:?}");
            assert!(tells(&app, &screen).await.is_empty(), "{left:?}");
            set(app.clone(), true, false).await.unwrap();
            assert_eq!(tells(&app, &screen).await, ["Fix the login flow"]);
        }
    }
    #[tokio::test]
    async fn what_was_chosen_holds_after_the_app_started_again() {
        // In the app its users have a choice of before `chosenIn` was kept holds as well.
        for (identifier, before) in [(RELEASED, true), (RELEASED, false), (TRIED, false)] {
            for (enabled, sound) in [(false, false), (false, true), (true, false), (true, true)] {
                let data = tempfile::tempdir().unwrap();
                if before {
                    let settings = serde_json::json!({"enabled": enabled, "sound": sound});
                    let saved = serde_json::json!({"settings": settings, "receipts": []});
                    let file = data.path().join("desktop-notifications.json");
                    std::fs::write(file, saved.to_string()).unwrap();
                } else {
                    let (app, _) = start(identifier, data.path());
                    set(app, enabled, sound).await.unwrap();
                }
                let (app, screen) = start(identifier, data.path());
                assert_eq!(chosen(&app).await, (enabled, sound), "{identifier}");
                let told = tells(&app, &screen).await;
                let wanted = [("Fix the login flow", enabled), ("chime", enabled && sound)];
                let wanted = wanted.into_iter().filter(|(_, on)| *on);
                assert_eq!(told, wanted.map(|(what, _)| what).collect::<Vec<_>>());
            }
        }
    }
    #[test]
    fn accepts_only_lifecycle_notices() {
        let id = uuid::Uuid::new_v4().to_string();
        let mut n = Notice {
            kind: Kind::Complete,
            conversation_id: Some(id.clone()),
            workflow_id: None,
            tag: format!("{id}:terminal"),
            title: Some("Fix the login flow".into()),
            body: Some("Done. The login flow now keeps the session.".into()),
        };
        assert!(n.validate().is_ok());
        // Any length is accepted; the banner shows the start of it.
        n.body = Some("x".repeat(5_000));
        n.title = Some("t".repeat(5_000));
        assert!(n.validate().is_ok());
        n.title = Some("Fix the login flow".into());
        n.body = None;
        // An agent tells the user something while its reply goes on.
        n.tag = format!("{id}:message:msg_01AbC-2");
        assert!(n.validate().is_ok());
        n.kind = Kind::Error;
        assert!(n.validate().is_err());
        n.kind = Kind::Complete;
        n.tag = format!("{id}:message:");
        assert!(n.validate().is_err());
        n.tag = format!("{id}:attention");
        assert!(n.validate().is_err());
        n.kind = Kind::Attention;
        assert!(n.validate().is_ok());
        // Later question calls and MCP input requests are named by their UUID.
        for key in ["attention", "elicitation"] {
            n.tag = format!("{id}:{key}:{}", uuid::Uuid::new_v4());
            assert!(n.validate().is_ok());
        }
        n.tag = format!("{id}:elicitation:file:///private");
        assert!(n.validate().is_err());
        n.tag = format!("{id}:attention");
        n.conversation_id = Some("file:///private".into());
        assert!(n.validate().is_err());
        n.kind = Kind::Test;
        n.tag = format!("test:{id}");
        n.conversation_id = None;
        assert!(n.validate().is_err());
        n.title = None;
        assert!(n.validate().is_ok());
        // A workflow's alert names its run and the alert, and no chat.
        n.kind = Kind::Attention;
        n.workflow_id = Some(id.clone());
        n.tag = format!("{id}:workflow:a1b2");
        assert!(n.validate().is_ok());
        assert_eq!(n.target(), Some(format!("workflow:{id}")));
        assert_eq!(n.action(), Some("Open workflow"));
        n.tag = format!("{}:workflow:a1b2", uuid::Uuid::new_v4());
        assert!(n.validate().is_err());
        n.tag = format!("{id}:workflow:../x");
        assert!(n.validate().is_err());
    }
    #[test]
    fn the_alert_of_commands_that_hang_opens_a_chat_that_waits() {
        let id = uuid::Uuid::new_v4().to_string();
        let mut n = Notice {
            kind: Kind::Powershell,
            conversation_id: Some(id.clone()),
            workflow_id: None,
            tag: "powershell:1798506000000".into(),
            title: None,
            body: None,
        };
        assert!(n.validate().is_ok());
        assert_eq!(n.target(), Some(id.clone()));
        assert_eq!(n.action(), Some("Open chat"));
        assert_eq!(n.content().0, "PowerShell does not start");
        n.title = Some("A chat".into());
        assert!(n.validate().is_err());
        n.title = None;
        n.conversation_id = None;
        assert!(n.validate().is_err());
        n.conversation_id = Some(id.clone());
        for tag in [format!("powershell:{id}"), format!("{id}:terminal")] {
            n.tag = tag;
            assert!(n.validate().is_err());
        }
    }
    #[test]
    fn the_shutdown_countdown_alert_carries_only_its_own_text() {
        let id = uuid::Uuid::new_v4().to_string();
        let mut n = Notice {
            kind: Kind::Shutdown,
            conversation_id: None,
            workflow_id: None,
            tag: format!("shutdown:{id}"),
            title: None,
            body: None,
        };
        assert!(n.validate().is_ok());
        assert_eq!(n.target(), None);
        assert_eq!(n.action(), Some("Open Agent Studio"));
        assert_eq!(
            n.content(),
            (
                "Shutting down in 1 minute".to_owned(),
                "All chats finished.".to_owned()
            )
        );
        // Not a chat's alert, a test's or a workflow's.
        n.tag = format!("test:{id}");
        assert!(n.validate().is_err());
        n.tag = format!("shutdown:{id}");
        n.title = Some("Turn off".into());
        assert!(n.validate().is_err());
        n.title = None;
        n.conversation_id = Some(id.clone());
        assert!(n.validate().is_err());
        n.conversation_id = None;
        n.workflow_id = Some(id.clone());
        n.tag = format!("{id}:workflow:a1b2");
        assert!(n.validate().is_err());
    }
    #[test]
    fn shows_the_chat_title_and_reply_line_as_plain_bounded_text() {
        let id = uuid::Uuid::new_v4().to_string();
        let mut n = Notice {
            kind: Kind::Cancelled,
            conversation_id: Some(id.clone()),
            workflow_id: None,
            tag: format!("{id}:terminal"),
            title: Some("Fix\u{0}the <toast> & \u{ffff}titles\n".into()),
            body: Some(format!("Stopped: {}", "word ".repeat(60))),
        };
        let (title, body) = n.content();
        assert_eq!(title, "Fix the <toast> & titles");
        assert!(body.chars().count() <= BODY_LIMIT);
        assert!(body.starts_with("Stopped: word word") && body.ends_with("word…"));
        n.title = Some(" \t".into());
        n.body = None;
        assert_eq!(
            n.content(),
            (
                "Your agent stopped".to_owned(),
                "The reply was stopped.".to_owned()
            )
        );
        // A model cannot reorder the line with direction controls or hide text in marks.
        n.title = Some("a\u{202e}b\u{2066}c\u{2069}d\u{200b}e\u{feff}f".into());
        assert_eq!(n.content().0, "abcdef");
    }
    #[test]
    fn notifications_default_on_without_overriding_saved_disable_or_mute() {
        let saved = Saved::default();
        assert!(saved.settings.enabled);
        assert!(saved.settings.sound);
        for json in ["{}", r#"{"settings":{}}"#] {
            let restored: Saved = serde_json::from_str(json).unwrap();
            assert!(restored.settings.enabled && restored.settings.sound);
        }
        for enabled in [false, true] {
            for sound in [false, true] {
                let json = serde_json::json!({"settings": {"enabled": enabled, "sound": sound}});
                let saved: Saved = serde_json::from_value(json).unwrap();
                let encoded = serde_json::to_vec(&saved).unwrap();
                let restored: Saved = serde_json::from_slice(&encoded).unwrap();
                assert_eq!(restored.settings.enabled, enabled);
                assert_eq!(restored.settings.sound, sound);
            }
        }
    }
}
