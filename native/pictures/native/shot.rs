//! A picture to take, as compare.mjs asks for it.
use agent_studio_native::look;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub struct Shot {
    /// The name of its files.
    pub file: String,
    pub scene: String,
    /// What of the window its picture keeps, from the top left.
    pub size: [f32; 2],
    pub window: [f32; 2],
    pub theme: String,
    pub look: Option<serde_json::Value>,
    pub steps: Vec<Vec<serde_json::Value>>,
}

impl Shot {
    /// The device's settings of the look, as the app keeps them.
    pub fn kept(&self) -> BTreeMap<String, String> {
        let mut kept =
            BTreeMap::from([(look::appearance::PREFERENCE.to_string(), self.theme.clone())]);
        if let Some(settings) = &self.look {
            kept.insert(look::appearance::SETTINGS.to_string(), settings.to_string());
        }
        kept
    }
}
