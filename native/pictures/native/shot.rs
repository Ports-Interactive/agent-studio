//! A picture to take, as compare.mjs asks for it.
use agent_studio_native::look;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Clone, Deserialize)]
pub struct Shot {
    /// The name of its files.
    pub file: String,
    pub scene: String,
    /// What of the window its picture keeps, from the top left.
    pub size: [f32; 2],
    pub window: [f32; 2],
    /// The display's scale.
    #[allow(dead_code, reason = "a window on a display has that one's")]
    pub scale: f32,
    pub theme: String,
    pub look: Option<serde_json::Value>,
    /// What differs from the design's own look and behavior (`look::Arranged`), where that is told.
    #[serde(default)]
    pub own: Option<serde_json::Value>,
    pub steps: Vec<Vec<serde_json::Value>>,
    /// The workspace the whole window stands over, for a scene of it (`Model::stage`).
    #[serde(default)]
    pub workspace: Option<serde_json::Value>,
    /// The chat or page it shows as it opens.
    #[serde(default)]
    pub place: Option<String>,
    /// The time its clock stands at.
    #[serde(default)]
    pub now: Option<String>,
    /// The connection the page it shows was opened for.
    #[serde(default)]
    pub highlight: Option<String>,
}

impl Shot {
    /// The scene `scene` as it opens, in a window of this size.
    #[allow(dead_code, reason = "the checks in a window alone name one")]
    pub fn of(scene: &str, window: [f32; 2], scale: f32) -> Self {
        Self {
            file: scene.into(),
            scene: scene.into(),
            size: window,
            window,
            scale,
            theme: "dark".into(),
            look: None,
            own: None,
            steps: Vec::new(),
            workspace: None,
            place: None,
            now: None,
            highlight: None,
        }
    }

    /// Whether it opens at a chat of its workspace, which it names by its id.
    #[allow(dead_code, reason = "only pictures ask")]
    pub fn shows_chat(&self) -> bool {
        let place = self.place.as_deref().unwrap_or_default();
        self.workspace.is_some() && place.len() == 36 && !place.contains(':')
    }

    /// The device's settings of the look, as the app keeps them.
    pub fn kept(&self) -> BTreeMap<String, String> {
        let mut kept =
            BTreeMap::from([(look::appearance::PREFERENCE.to_string(), self.theme.clone())]);
        if let Some(settings) = &self.look {
            kept.insert(look::appearance::SETTINGS.to_string(), settings.to_string());
        }
        if let Some(own) = &self.own {
            let own = serde_json::json!({"version": 1, "look": own});
            kept.insert(look::arranged::KEPT.to_string(), own.to_string());
        }
        kept
    }
}
