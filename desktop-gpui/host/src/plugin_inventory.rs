// Included in the projected plugins module. A local marketplace can have
// any name, so an @builtin suffix alone does not force a read-only package.
fn bundled_plugin(row: &Value) -> bool {
    row["id"]
        .as_str()
        .is_some_and(|id| id.ends_with("@builtin"))
        && row["defaultEnabled"].is_boolean()
        && row["installPath"].is_null()
}

fn plugin_label(row: &Value) -> String {
    if bundled_plugin(row) {
        let title = plain(row, "displayName");
        if !title.trim().is_empty() {
            return title;
        }
    }
    plain(row, "id")
}

impl ResultView {
    fn read_claude_plugins(&mut self, text: &str) -> Result<(), String> {
        let value =
            serde_json::from_str(text).map_err(|_| "Unsupported Claude plugin list response")?;
        (self.built_ins, self.plugins) = claude_inventory(&value)?
            .into_iter()
            .partition(|plugin| plugin.built_in);
        Ok(())
    }

    fn claude_selection(&self, action: &Action, id: &str) -> Result<Option<&PluginView>, String> {
        let mut entries = self
            .plugins
            .iter()
            .chain(&self.built_ins)
            .filter(|p| p.id == id);
        let selected = entries.next();
        if entries.next().is_some() {
            return Err("This plugin exists in multiple scopes. Manage its scope in the CLI before changing it here.".into());
        }
        if selected.is_some_and(|p| p.built_in) && matches!(action, Action::Uninstall { .. }) {
            return Err("Built-in plugins can be disabled.".into());
        }
        Ok(selected)
    }
}

// Older viewers require a flat list with stable IDs. Preserve their view
// and send only the additional flag for a built-in, never raw CLI fields.
impl Serialize for ResultView {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Response<'a> {
            plugins: Vec<&'a PluginView>,
            message: &'a str,
            details: &'a [String],
            #[serde(flatten)]
            runtime: &'a Runtime,
        }
        Response {
            plugins: self.plugins.iter().chain(&self.built_ins).collect(),
            message: &self.message,
            details: &self.details,
            runtime: &self.runtime,
        }
        .serialize(serializer)
    }
}

#[cfg(test)]
mod bundled_tests {
    use super::*;

    fn bundled() -> Value {
        json!({"id":"notes@builtin","defaultEnabled":true,"enabled":true,"scope":"user",
            "displayName":"Notes","version":"1.0","hasUserConfig":true,"summary":"unneeded"})
    }

    #[test]
    fn installed_and_builtin_entries_keep_distinct_controls_on_the_shared_wire() {
        let mut out = ResultView::default();
        let id = "notes@builtin".to_string();
        let on_disk = json!({"id":"third@builtin","defaultEnabled":true,
            "scope":"user","version":"2.0","installPath":"local","enabled":true});
        out.read_claude_plugins(&json!([bundled(), on_disk]).to_string())
            .unwrap();
        assert_eq!(out.plugins.len(), 1);
        assert_eq!(out.built_ins.len(), 1);
        let wire = serde_json::to_value(&out).unwrap();
        assert_eq!(
            wire["plugins"],
            json!([
                {"id":"third@builtin","name":"third@builtin","version":"2.0","scope":"user","enabled":true},
                {"id":"notes@builtin","name":"Notes","version":"1.0","scope":"user","enabled":true,"builtIn":true}
            ])
        );
        assert_eq!(wire["pluginDirs"], json!([]));
        assert_eq!(wire["message"], "");
        let toggle = Action::Toggle {
            id: id.clone(),
            enabled: false,
        };
        let remove = Action::Uninstall { id: id.clone() };
        let row = out.claude_selection(&toggle, &id).unwrap().unwrap();
        assert!(row.built_in && row.scope == "user");
        assert!(out.claude_selection(&remove, &id).is_err());
        assert!(out
            .claude_selection(
                &Action::Uninstall {
                    id: "third@builtin".into()
                },
                "third@builtin"
            )
            .unwrap()
            .is_some());
        out.read_claude_plugins(&json!([bundled()]).to_string())
            .unwrap();
        assert!(out.plugins.is_empty());
        assert_eq!(serde_json::to_value(&out).unwrap()["plugins"][0]["id"], id);
        out.read_claude_plugins("[]").unwrap();
        assert!(out.plugins.is_empty() && out.built_ins.is_empty());
    }

    #[test]
    fn ambiguous_installation_never_changes_the_wrong_plugin() {
        let mut out = ResultView::default();
        let id = "notes@builtin".to_string();
        let toggle = Action::Toggle {
            id: id.clone(),
            enabled: false,
        };
        let twin = json!({"id":id,"installPath":"project","scope":"project"});
        for first in [bundled(), twin.clone()] {
            out.read_claude_plugins(&json!([first, twin]).to_string())
                .unwrap();
            assert!(out
                .claude_selection(&toggle, &id)
                .is_err_and(|e| e.contains("multiple scopes")));
        }
    }
}
