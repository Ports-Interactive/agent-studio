//! Who the app is to the system, to its data folder and to its updates: what tauri.conf.json says,
//! which the bundler reads too (build.rs). It is 1.x's, so a 2.0 installed over it opens on the
//! same chats and settings and follows the same releases.
use agent_studio_core::app::Config;

/// Names the app's data folder, its single instance and its registrations with the system.
pub const IDENTIFIER: &str = env!("AGENT_STUDIO_IDENTIFIER");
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
