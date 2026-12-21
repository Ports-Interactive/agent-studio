//! What this device keeps of its interface (the core's device_settings.rs), as the window's page
//! reads and changes it. The page reads them as it starts, before it could ask the app for
//! anything: app.html shows the chosen theme's background from them before the app has loaded,
//! and the page's modules read their widths and choices as they load. So the window hands them
//! over in a script that runs before the page's own (src/lib/device-storage.ts), which a window
//! made again carries as they are then, and a reload of the page takes from the page itself.
//! Earlier releases kept them in WebView2's own storage, which a fresh WebView2 profile loses
//! (docs/RUST-MIGRATION.md, ticket 10).
use crate::interface::{Core, CoreExt};
use agent_studio_core::device_settings::{self, Changes, Values};
use tauri::{utils::config::WindowConfig, AppHandle, WebviewWindowBuilder, Wry};

/// The name the page finds them under.
const GLOBAL: &str = "__AGENT_STUDIO_SETTINGS__";

/// The main window its config describes, with what its page keeps.
pub fn window<'a>(
    app: &'a AppHandle,
    config: &WindowConfig,
) -> tauri::Result<WebviewWindowBuilder<'a, Wry, AppHandle>> {
    let values = device_settings::kept(app.core());
    Ok(WebviewWindowBuilder::from_config(app, config)?
        .initialization_script(script(&origins(app), values.as_ref())))
}

/// Where the app's own page loads from: its assets, and in a build that loads the page from a
/// development server, that server.
fn origins(app: &AppHandle) -> Vec<String> {
    let mut origins: Vec<String> = [
        "http://tauri.localhost",
        "https://tauri.localhost",
        "tauri://localhost",
    ]
    .map(String::from)
    .into();
    if tauri::is_dev() {
        if let Some(url) = &app.config().build.dev_url {
            origins.push(url.origin().ascii_serialization());
        }
    }
    origins
}

/// The script that gives the page what is kept, or none while nothing is: then the page copies
/// over what an earlier release kept in WebView2's storage. Only the app's own page in the
/// window's top frame gets it.
fn script(origins: &[String], values: Option<&Values>) -> String {
    let origins = serde_json::to_string(origins).unwrap_or_else(|_| "[]".into());
    // JSON is JavaScript, its line and paragraph separators included.
    let values = serde_json::to_string(&values).unwrap_or_else(|_| "null".into());
    format!(
        "(() => {{\n  if (window.top !== window || !{origins}.includes(location.origin)) return;\n  const values = {values};\n  Object.defineProperty(window, '{GLOBAL}', {{\n    value: Object.freeze({{ values: values && Object.freeze(values) }}),\n  }});\n}})();\n"
    )
}

/// Keeps a change the page made: each name with its new text, or none to forget it. `copied`
/// changes are what an earlier release kept in WebView2's storage, which the app takes only while
/// it keeps nothing.
#[tauri::command]
pub async fn change_device_settings(
    app: Core,
    call: crate::calls::Call,
    changes: Changes,
    copied: Option<bool>,
) -> Result<(), String> {
    crate::panics::caught(call.once(device_settings::change(
        app.0,
        changes,
        copied.unwrap_or(false),
    )))
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(pairs: &[(&str, &str)]) -> Values {
        pairs
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn the_script_hands_over_what_is_kept_as_javascript_reads_it() {
        let origins = ["http://tauri.localhost".to_string()];
        let kept = values(&[
            ("agent-studio.theme", "light"),
            ("agent-studio.appearance", "{\"zoom\":1.25}"),
            ("odd", "\u{2028}\u{2029}</script><!--'\"\\`${x}"),
        ]);
        let script = script(&origins, Some(&kept));
        assert!(script.starts_with("(() => {\n  if (window.top !== window || "));
        assert!(script.contains(r#"!["http://tauri.localhost"].includes(location.origin)"#));
        // What the page reads back is what was kept, as JSON gives it.
        let given = script
            .split("const values = ")
            .nth(1)
            .and_then(|rest| rest.split(";\n").next())
            .unwrap();
        assert_eq!(serde_json::from_str::<Values>(given).unwrap(), kept);
        assert!(script.contains("Object.defineProperty(window, '__AGENT_STUDIO_SETTINGS__'"));
        // Nothing kept yet.
        assert!(script_of(None).contains("const values = null;\n"));
    }

    fn script_of(values: Option<&Values>) -> String {
        script(&["tauri://localhost".to_string()], values)
    }
}
