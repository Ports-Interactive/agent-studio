//! A file of everything the workspace holds, and the chats of the command lines taken into it.
use super::parts::{section, then};
use crate::{
    history,
    kit::{el, opt, soft},
    model::HasModel,
};
use gpui_kit::{App, AppContext as _, Context, Entity, IntoElement, Render, Window};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// Where an export went, and how many of its images neither this computer nor the relay held.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Exported {
    path: String,
    #[serde(default)]
    missing_images: usize,
}

/// What the workflow store lists and reads.
#[derive(Default, Deserialize)]
struct Workflows {
    #[serde(default)]
    docs: Vec<Map<String, Value>>,
    #[serde(default)]
    events: Value,
}

pub(super) struct WorkspaceData {
    exporting: bool,
}

/// What the window tells of an export.
fn told(exported: &Exported) -> String {
    let missing = match exported.missing_images {
        0 => String::new(),
        1 => " 1 image was not available and keeps its reference.".into(),
        many => format!(" {many} images were not available and keep their references."),
    };
    format!("Workspace exported to {}.{missing}", exported.path)
}

impl WorkspaceData {
    pub(super) fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|_| Self { exporting: false })
    }

    /// Writes the workspace to a file in Downloads, with its workflows from their own store. The app
    /// writes each chat as it is saved, so the window names them alone.
    fn export(&mut self, cx: &mut Context<Self>) {
        if self.exporting {
            return;
        }
        self.exporting = true;
        let model = cx.model().clone();
        let workspace = model.workspace.read(cx);
        let saved = workspace.saved();
        let mut whole = workspace.settings().raw().clone();
        let chats = workspace.rows().map(|row| json!({ "id": row.id }));
        whole.insert("conversations".into(), chats.collect());
        // Those wait for replies on this workspace's computers.
        whole.remove("queuedMessages");
        let client = model.client.clone();
        let work = async move {
            saved.await;
            let ask = |request: Value| {
                client.call::<Workflows>("workflow_store", json!({ "request": request }))
            };
            // An export without them is still one.
            let listed = ask(json!({ "op": "list", "since": 0 })).await;
            let listed = listed.map(|listed| listed.docs).unwrap_or_default();
            let ids = listed.iter().filter_map(|doc| doc["id"].as_str());
            let since: BTreeMap<&str, u64> = ids.map(|id| (id, 0)).collect();
            if !since.is_empty() {
                let ids: Vec<&&str> = since.keys().collect();
                let read = ask(json!({ "op": "read", "ids": ids, "events": since })).await;
                if let Ok(mut read) = read {
                    for doc in &mut read.docs {
                        doc.remove("seq");
                    }
                    let store = json!({ "docs": read.docs, "events": read.events });
                    whole.insert("workflowStore".into(), store);
                }
            }
            let arguments = json!({ "workspace": whole, "saved": true });
            client.call::<Exported>("export_workspace", arguments).await
        };
        then(cx, work, |card, came, cx| {
            card.exporting = false;
            let words = match &came {
                Ok(exported) => told(exported),
                Err(error) => error.clone(),
            };
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.tell(words, cx));
        });
        cx.notify();
    }
}

impl Render for WorkspaceData {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let own = cx.weak_entity();
        let label = if self.exporting {
            "Exports…"
        } else {
            "Export"
        };
        let export = soft(label)
            .key("export")
            .disabled(self.exporting)
            .press(move |_, _, cx| {
                let _ = own.update(cx, |card, cx| card.export(cx));
            });
        let import = soft("Choose")
            .key("import")
            .press(|_, _, cx| history::import(cx));
        let from = Some("From Claude Code and Codex".into());
        section("workspace-data")
            .child(el("h4").child("Chats"))
            .child(opt("Bring chats in", from, vec![import.into()]))
            .child(opt("Export everything", None, vec![export.into()]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_export_says_where_it_went_and_what_it_lacks() {
        let of = |missing_images| {
            told(&Exported {
                path: "C:\\Downloads\\a.json".into(),
                missing_images,
            })
        };
        assert_eq!(of(0), "Workspace exported to C:\\Downloads\\a.json.");
        assert!(of(1).ends_with(". 1 image was not available and keeps its reference."));
        assert!(of(3).ends_with(". 3 images were not available and keep their references."));
    }
}
