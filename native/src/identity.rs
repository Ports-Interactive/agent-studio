//! Who the app is to the system, to its data folder and to its updates: what tauri.conf.json says,
//! which the bundler reads too (build.rs). It is 1.x's, so a 2.0 installed over it opens on the
//! same chats and settings and follows the same releases.
use agent_studio_core::app::Config;

/// Names the app's data folder, its single instance and its registrations with the system.
pub const IDENTIFIER: &str = env!("AGENT_STUDIO_IDENTIFIER");
/// What the app its users have is called: a build that is tried out beside it has a name of its own.
pub const RELEASED: &str = "com.vinicius.agentstudio";
/// The app's name as the system shows it.
pub const PRODUCT_NAME: &str = env!("AGENT_STUDIO_PRODUCT_NAME");
pub const VERSION: &str = env!("AGENT_STUDIO_VERSION");
/// The key releases are signed for, as Tauri's configuration holds it.
pub const UPDATER_KEY: &str = env!("AGENT_STUDIO_UPDATER_KEY");
/// Where the newest release is described, apart from one another by spaces.
pub const UPDATER_ENDPOINTS: &str = env!("AGENT_STUDIO_UPDATER_ENDPOINTS");

pub fn config() -> Config {
    Config {
        identifier: IDENTIFIER.into(),
        product_name: Some(PRODUCT_NAME.into()),
    }
}

#[cfg(test)]
mod tests {
    use agent_studio_core::{profiles, providers::sessions};

    /// The core saves who and where a chat is as fingerprints of JSON, by which 1.x and 2.0 take
    /// each other's chats for their own. This window's libraries change how JSON is written
    /// (src-tauri/core/src/canonical.rs), and 2.0.0 took none of 1.x's: it is held here too, where
    /// the core is built as the window has it.
    #[test]
    fn a_chat_of_1_x_is_the_same_chat_here() {
        let location = r#"{"computerId":"22222222-2222-4222-8222-222222222222","environmentId":"33333333-3333-4333-8333-333333333333","path":"C:/work/app"}"#;
        let location = serde_json::from_str(location).unwrap();
        let profile = profiles::Profile {
            folder_distribution: Some("Ubuntu".into()),
            namespace: "com.example.studio".into(),
            ..Default::default()
        };
        let place = futures::executor::block_on(profiles::scope(profile, async {
            sessions::location_scope("claude", Some(&location))
        }))
        .unwrap();
        assert_eq!(place.text, "20c03f66-b6f6-5ea7-aae8-7adcbbbd7b05");
    }
}
