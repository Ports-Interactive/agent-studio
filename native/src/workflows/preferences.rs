//! The agent workflows start with on this device (src/lib/workflow-preferences.ts): Claude at its
//! maximum reasoning until the user chooses otherwise, then the agent, account, model and reasoning
//! chosen last, for new workflow chats and for new Agent and Screen steps. Apart from what new chats
//! start with, and never synced.
use crate::model::{ChatSettings, HasModel, Picked, Provider};
use gpui_kit::{App, SharedString};
use serde_json::{Map, Value, json};

const KEY: &str = "agent-studio.workflow-agent";
const LEVELS: [&str; 9] = [
    "", "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowAgent {
    pub provider: Provider,
    /// Empty for the least used account.
    pub connection: SharedString,
    pub model: SharedString,
    pub reasoning: SharedString,
}

fn saved(cx: &App) -> Map<String, Value> {
    cx.model().device.read(cx).read(KEY).unwrap_or_default()
}

fn write(saved: Map<String, Value>, cx: &mut App) {
    let device = cx.model().device.clone();
    device.update(cx, |device, cx| device.write(KEY, &saved, cx));
}

/// The agent to start with: `provider`, or the one chosen last (`workflowAgent`).
pub fn agent(provider: Option<Provider>, cx: &App) -> WorkflowAgent {
    let saved = saved(cx);
    let last = saved.get("provider").and_then(Value::as_str);
    let provider = provider.or_else(|| Provider::of(last?));
    let provider = provider.unwrap_or(Provider::Claude);
    let chosen = &saved.get("byProvider").cloned().unwrap_or_default()[provider.id()];
    let text = |name: &str| chosen[name].as_str().unwrap_or_default().to_owned().into();
    let reasoning = chosen["reasoning"].as_str();
    let first = match provider {
        Provider::Claude => "max",
        Provider::Codex => "xhigh",
        Provider::Gemini => "",
    };
    WorkflowAgent {
        provider,
        connection: text("connectionId"),
        model: text("model"),
        reasoning: reasoning
            .filter(|level| LEVELS.contains(level))
            .unwrap_or(first)
            .to_owned()
            .into(),
    }
}

/// Remembers what was chosen for a workflow's chat or step. A model or reasoning chosen alone leaves
/// the agent workflows start with as it was.
pub fn remember(settings: &ChatSettings, picked: Picked, cx: &mut App) {
    let connection = settings.connection_id.clone().unwrap_or_default();
    let chosen = match picked {
        Picked::Agent => json!({ "connectionId": connection }),
        Picked::Model => json!({ "model": settings.model, "reasoning": settings.reasoning }),
        Picked::Reasoning => json!({ "reasoning": settings.reasoning }),
    };
    keep(settings.provider, chosen, picked == Picked::Agent, cx);
}

/// Remembers `chosen` of `provider`, which becomes the agent workflows start with where `first`.
pub fn keep(provider: Provider, chosen: Value, first: bool, cx: &mut App) {
    let mut saved = saved(cx);
    if first {
        saved.insert("provider".into(), provider.id().into());
    }
    let all = saved.entry("byProvider").or_insert_with(|| json!({}));
    if !all.is_object() {
        *all = json!({});
    }
    let known = &mut all[provider.id()];
    if !known.is_object() {
        *known = json!({});
    }
    for (name, value) in chosen.as_object().into_iter().flatten() {
        known[name] = value.clone();
    }
    write(saved, cx);
}

/// Whether a new workflow chat makes a dynamic workflow: the kind chosen last.
pub fn starts_dynamic(cx: &App) -> bool {
    saved(cx).get("mode").and_then(Value::as_str) == Some("mission")
}

pub fn remember_kind(dynamic: bool, cx: &mut App) {
    let mut saved = saved(cx);
    let mode = if dynamic { "mission" } else { "workflow" };
    saved.insert("mode".into(), mode.into());
    write(saved, cx);
}

/// The highest level a model lists, for an agent whose remembered one it lacks.
pub fn highest(levels: &[SharedString]) -> SharedString {
    let highest = LEVELS[3..].iter().rev();
    let known = highest
        .copied()
        .find(|level| levels.iter().any(|listed| listed == level));
    known.unwrap_or_default().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Model;
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn workflows_start_with_the_agent_chosen_last_for_them(cx: &mut TestAppContext) {
        cx.update(|cx| {
            Model::stage(json!({}), 0, cx);
            let first = agent(None, cx);
            assert_eq!(
                (first.provider, first.reasoning.as_ref()),
                (Provider::Claude, "max")
            );
            let mut settings = ChatSettings {
                provider: Provider::Codex,
                connection_id: Some("c1".into()),
                model: "sol".into(),
                reasoning: "high".into(),
                ..ChatSettings::default()
            };
            // A model alone leaves the agent as it was.
            remember(&settings, Picked::Model, cx);
            assert_eq!(agent(None, cx).provider, Provider::Claude);
            assert_eq!(agent(Some(Provider::Codex), cx).model, "sol");
            remember(&settings, Picked::Agent, cx);
            let last = agent(None, cx);
            assert_eq!(last.provider, Provider::Codex);
            assert_eq!(
                (last.connection.as_ref(), last.reasoning.as_ref()),
                ("c1", "high")
            );
            settings.reasoning = "".into();
            remember(&settings, Picked::Reasoning, cx);
            assert_eq!(
                agent(None, cx).reasoning,
                "",
                "the CLI's own is a choice too"
            );
            assert_eq!(agent(Some(Provider::Gemini), cx).reasoning, "");
            assert!(!starts_dynamic(cx));
            remember_kind(true, cx);
            assert!(starts_dynamic(cx));
            assert_eq!(agent(None, cx).provider, Provider::Codex);
        });
    }

    #[test]
    fn the_highest_level_a_model_lists() {
        let levels = |levels: &[&str]| {
            let levels: Vec<SharedString> = levels
                .iter()
                .map(|level| (*level).to_owned().into())
                .collect();
            highest(&levels).to_string()
        };
        assert_eq!(levels(&["low", "max", "medium"]), "max");
        assert_eq!(levels(&["low", "ultra"]), "ultra");
        assert_eq!(levels(&["none", "minimal"]), "");
        assert_eq!(levels(&[]), "");
    }
}
