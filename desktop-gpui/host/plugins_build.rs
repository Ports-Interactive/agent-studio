//! Extend the private host's plugin inventory for CLIs which also return
//! built-in features. Keep the public service and 1.x relay shape intact.
use super::replace_once;

pub(super) fn mirror(source: &mut String) {
    *source = source.replace("\r\n", "\n");
    replace_once(
        source,
        "pub struct PluginView {\n    id: String,",
        "pub struct PluginView {\n    #[serde(skip_serializing_if = \"std::ops::Not::not\")]\n    built_in: bool,\n    id: String,",
    );
    replace_once(
        source,
        "name: plain(p, \"id\"),",
        "built_in: bundled_plugin(p),\n            name: plugin_label(p),",
    );
    replace_once(
        source,
        "name: plain(p, \"name\"),",
        "built_in: false,\n                name: plain(p, \"name\"),",
    );
    // Internal actions must distinguish installed packages from built-ins.
    // The response serializer joins both in a single 1.x-compatible list.
    replace_once(
        source,
        "#[derive(Clone, Default, Serialize)]\n#[serde(rename_all = \"camelCase\")]\npub struct ResultView {\n    plugins: Vec<PluginView>,",
        "#[derive(Clone, Default)]\npub struct ResultView {\n    plugins: Vec<PluginView>,\n    built_ins: Vec<PluginView>,",
    );
    replace_once(
        source,
        "    #[serde(flatten)]\n    runtime: Runtime,",
        "    runtime: Runtime,",
    );
    replace_once(
        source,
        "    out.plugins = claude_inventory(\n        &serde_json::from_str(&text).map_err(|_| \"Unsupported Claude plugin list response\")?,\n    )?;",
        "    out.read_claude_plugins(&text)?;",
    );
    replace_once(
        source,
        "let installed = out.plugins.iter().find(|p| p.id == *id);",
        "let installed = out.claude_selection(action, id)?;",
    );
    replace_once(
        source,
        "    if out.plugins.iter().filter(|p| p.id == *id).count() > 1 {\n        return Err(\"This plugin exists in multiple scopes. Manage its scope in the CLI before changing it here.\".into());\n    }\n",
        "",
    );
    source.push_str(
        "\ninclude!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/src/plugin_inventory.rs\"));\n",
    );
}
