//! Comparisons as the workspace keeps them (src/lib/comparisons.ts): one task sent as several runs,
//! each a chat of its own. Every device lists one once, by its first run's chat, and the later change
//! of one stands.
use crate::{
    format::{self, Millis},
    model::settings::{Comparison, list_of},
};
use gpui_kit::SharedString;
use serde_json::{Map, Value};

/// What the workspace's settings call them.
const LIST: &str = "comparisons";

/// The comparison the chat `chat` is a run of.
pub fn of<'a>(list: &'a [Comparison], chat: &str) -> Option<&'a Comparison> {
    let runs = |comparison: &&Comparison| {
        let mut runs = comparison.runs.iter();
        runs.any(|run| run.conversation_id == chat)
    };
    list.iter().find(runs)
}

/// The chat a comparison is listed and opened by: its first run's (`leadChat`).
pub fn lead(comparison: &Comparison) -> Option<&SharedString> {
    comparison.runs.first().map(|run| &run.conversation_id)
}

/// Puts them in the order every device keeps them in, so that equal lists are equal as text.
fn sorted(list: &mut [Value]) {
    list.sort_by(|one, other| one["id"].as_str().cmp(&other["id"].as_str()));
}

/// Adds `comparison`, in place of one of its id (`withComparison`).
pub fn add(raw: &mut Map<String, Value>, comparison: &Comparison) {
    let list = list_of(raw, LIST);
    list.retain(|known| known["id"] != *comparison.id);
    list.push(serde_json::to_value(comparison).unwrap_or_default());
    sorted(list);
}

/// Changes the fields of one, and notes when (`changedComparison`): one that is none is gone.
pub fn change(
    raw: &mut Map<String, Value>,
    id: &str,
    at: Millis,
    fields: &[(&str, Option<Value>)],
) {
    let list = list_of(raw, LIST);
    let known = list.iter_mut().find(|known| known["id"] == id);
    if let Some(known) = known.and_then(Value::as_object_mut) {
        for (name, value) in fields {
            match value {
                Some(value) => known.insert((*name).to_owned(), value.clone()),
                None => known.remove(*name),
            };
        }
        known.insert("at".into(), format::iso(at).into());
    }
    sorted(list);
}

/// Takes one away, whose runs are gone (`withoutComparison`).
pub fn forget(raw: &mut Map<String, Value>, id: &str) {
    list_of(raw, LIST).retain(|known| known["id"] != id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::settings::Index;
    use serde_json::json;

    fn comparison(id: &str, runs: &[&str]) -> Comparison {
        let runs = runs.iter().enumerate().map(|(at, run)| {
            json!({ "conversationId": run, "worktree": at,
                "branch": format!("agent-studio/compare-{id}-{}", at + 1) })
        });
        serde_json::from_value(json!({
            "id": id, "createdAt": "2026-11-24T10:00:00.000Z", "isolation": "worktree",
            "runs": runs.collect::<Vec<_>>(), "at": "2026-11-24T10:00:00.000Z",
        }))
        .unwrap()
    }

    #[test]
    fn they_are_kept_by_id_and_each_change_is_noted() {
        let mut index = Index::default();
        index.change(|raw| {
            add(raw, &comparison("b", &["b1", "b2"]));
            add(raw, &comparison("a", &["a1"]));
        });
        let ids = |index: &Index| {
            let list = index.comparisons.iter();
            list.map(|it| it.id.to_string()).collect::<Vec<_>>()
        };
        assert_eq!(ids(&index), ["a", "b"]);
        let found = of(&index.comparisons, "b2").unwrap();
        assert_eq!((&*found.id, lead(found).map(|id| &**id)), ("b", Some("b1")));
        assert!(of(&index.comparisons, "c").is_none());
        let at = format::parse("2026-11-24T11:00:00.000Z").unwrap();
        index.change(|raw| change(raw, "b", at, &[("picked", Some("b2".into()))]));
        assert_eq!(index.comparisons[1].picked.as_deref(), Some("b2"));
        assert_eq!(index.comparisons[1].at, "2026-11-24T11:00:00.000Z");
        // Unpicking leaves no field behind, so what is saved says the same everywhere.
        index.change(|raw| change(raw, "b", at, &[("picked", None)]));
        assert!(index.raw()[LIST][1].get("picked").is_none());
        index.change(|raw| forget(raw, "a"));
        assert_eq!(ids(&index), ["b"]);
    }
}
