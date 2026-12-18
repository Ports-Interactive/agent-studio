//! A reply can suggest code. Only a user's explicit action in the native
//! window of the chat's execution host can request a local console.
use studio_domain::{Chat, Fleet, Location};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shell {
    Posix,
    PowerShell,
    Cmd,
}
impl Shell {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Posix => "posix",
            Self::PowerShell => "powershell",
            Self::Cmd => "cmd",
        }
    }
    pub(super) fn for_label(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "bash" | "sh" | "shell" | "zsh" => Some(Self::Posix),
            "powershell" | "pwsh" | "ps1" | "ps" => Some(Self::PowerShell),
            "cmd" | "bat" | "batch" | "dos" => Some(Self::Cmd),
            _ => None,
        }
    }
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Posix => "Run in a console, in this chat’s folder",
            Self::PowerShell => "Run in a PowerShell console, in this chat’s folder",
            Self::Cmd => "Run in a Command Prompt, in this chat’s folder",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Console(Option<Box<Target>>);

#[derive(Clone, Debug)]
pub(super) struct Target {
    pub chat_id: String,
    pub environment_id: String,
    pub connection_id: Option<String>,
    pub location: Option<Location>,
    windows: bool,
}

impl Console {
    /// Pass the local installation ID. A viewer or a preview never has one.
    pub fn for_chat(fleet: &Fleet, installation: Option<&str>, chat: &Chat) -> Self {
        if cfg!(target_family = "wasm") {
            return Self::default();
        }
        Self(
            installation
                .and_then(|id| Self::local(fleet, id, chat))
                .map(Box::new),
        )
    }
    fn local(fleet: &Fleet, installation: &str, chat: &Chat) -> Option<Target> {
        if installation.is_empty() {
            return None;
        }
        let environment = match chat.settings.connection_id.as_deref() {
            Some(id) => fleet.environment(&fleet.connection(id)?.environment_id)?,
            None if chat.location.is_none() => fleet.environment(installation)?,
            None => return None,
        };
        let owner = environment
            .extra
            .get("discoveredOn")
            .and_then(|value| value.as_str())
            .unwrap_or(&environment.id);
        if owner != installation
            || environment.id.is_empty()
            || matches!(environment.platform.as_str(), "" | "preview")
            || chat
                .location
                .as_ref()
                .is_some_and(|folder| folder.target() != environment.id)
        {
            return None;
        }
        Some(Target {
            chat_id: chat.id.clone(),
            environment_id: environment.id.clone(),
            connection_id: chat.settings.connection_id.clone(),
            location: chat.location.clone(),
            windows: environment.platform == "windows",
        })
    }
    pub(super) fn target(&self, shell: Shell) -> Option<&Target> {
        self.0
            .as_deref()
            .filter(|t| t.windows || shell == Shell::Posix)
    }
    /// Re-check locally when handling a request. The host also validates the
    /// original chat, connection, environment, location and command.
    pub fn supports(&self, environment_id: &str, shell: Shell) -> bool {
        self.target(shell)
            .is_some_and(|t| t.environment_id == environment_id)
    }
}

#[cfg(test)]
mod tests {
    use super::{Chat, Console, Fleet, Location, Shell};
    use serde_json::json;

    #[test]
    fn aliases_are_explicit_and_transcripts_cannot_run() {
        for (shell, names) in [
            (Shell::Posix, ["bash", "SH", "shell", "zsh"]),
            (Shell::PowerShell, ["PowerShell", "pwsh", "ps1", "ps"]),
            (Shell::Cmd, ["CMD", "Bat", "batch", "dos"]),
        ] {
            for name in names {
                assert_eq!(Shell::for_label(name), Some(shell));
            }
        }
        for name in [
            "console",
            "shell-session",
            "text",
            "py",
            "",
            "constructor",
            "toString",
            "bash/../cmd",
            "cmd\"",
        ] {
            assert_eq!(Shell::for_label(name), None);
        }
    }

    fn fixture() -> (Fleet, Chat) {
        let fleet = serde_json::from_value(json!({
            "computers": [],"accounts": [],
            "environments":[
                {"id":"here","platform":"windows","computerId":"one","name":"PC"},
                {"id":"other","platform":"linux","computerId":"two","name":"Laptop"},
                {"id":"wsl","platform":"wsl","computerId":"one","name":"Ubuntu","discoveredOn":"here"},
                {"id":"preview","platform":"preview","computerId":"one","name":"Preview"}
            ],
            "connections":[
                {"id":"a","environmentId":"here","accountId":"test","profile":"isolated"},
                {"id":"b","environmentId":"other","accountId":"test","profile":"isolated"},
                {"id":"c","environmentId":"wsl","accountId":"test","profile":"isolated"}
            ]
        })).unwrap();
        (fleet, Chat::new(Default::default(), None, 10))
    }

    #[test]
    fn only_the_actual_execution_host_offers_its_own_shells() {
        let (fleet, mut chat) = fixture();
        for installation in [None, Some(""), Some("preview"), Some("unknown")] {
            assert!(Console::for_chat(&fleet, installation, &chat).0.is_none());
        }
        let here = |chat: &Chat| Console::for_chat(&fleet, Some("here"), chat);
        assert!(here(&chat).supports("here", Shell::Cmd));
        chat.settings.connection_id = Some("a".into());
        for shell in [Shell::Cmd, Shell::Posix, Shell::PowerShell] {
            assert!(here(&chat).supports("here", shell));
        }
        chat.settings.connection_id = Some("b".into());
        assert!(here(&chat).0.is_none());
        let laptop = Console::for_chat(&fleet, Some("other"), &chat);
        assert!(laptop.supports("other", Shell::Posix));
        assert!(!laptop.supports("other", Shell::Cmd));
        chat.settings.connection_id = Some("c".into());
        let ubuntu = here(&chat);
        assert!(ubuntu.supports("wsl", Shell::Posix));
        assert!(!ubuntu.supports("wsl", Shell::PowerShell));
        assert!(!ubuntu.supports("here", Shell::Posix));
        chat.location = Some(Location {
            environment_id: "here".into(),
            path: "C:\\Work".into(),
            ..Default::default()
        });
        assert!(here(&chat).0.is_none());
        chat.location.as_mut().unwrap().execution_environment_id = Some("wsl".into());
        assert!(here(&chat).supports("wsl", Shell::Posix));
        chat.settings.connection_id = None;
        assert!(here(&chat).0.is_none());
        chat.settings.connection_id = Some("missing".into());
        assert!(here(&chat).0.is_none());
    }
}
