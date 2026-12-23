//! What models, levels and replies are called (src/lib/replies.ts and models.ts): the model a reply
//! ran, by what it reported, by its catalog's name as it was sent, or by its id.
use super::{ChatSettings, HasModel, Message, Provider, accounts::ModelInfo};
use agent_studio_core::sends::places;
use gpui_kit::{App, SharedString};

/// Codex's Persistent mode, as the Reasoning slider names it.
pub const PERSISTENT_NAME: &str = "Persistent";
/// The model Claude Code names its own messages with, such as its line about a usage limit: no
/// model ran.
const SYNTHETIC: &str = "<synthetic>";

/// A model's name by its id alone (`formatModelName`).
pub fn model_name(id: &str) -> SharedString {
    places::model_name(id).into()
}

/// The name of the model `id` as its catalog lists it (`selectedModelName`).
pub fn selected_model_name(id: &str, catalog: &[ModelInfo]) -> SharedString {
    let listed = catalog.iter().find(|model| model.id == id);
    match listed.map(|model| places::listed_name(&model.name)) {
        Some(name) if !name.is_empty() => name.to_owned().into(),
        _ => model_name(id),
    }
}

/// The model a message sent with `settings` goes to, as its account's catalog names it
/// (`sentModelName`).
pub fn sent_model_name(settings: &ChatSettings, cx: &mut App) -> SharedString {
    let accounts = cx.model().accounts.clone();
    let connection = settings.connection_id.as_ref();
    let catalog = accounts.update(cx, |accounts, cx| {
        accounts.models(settings.provider, connection, cx)
    });
    selected_model_name(&settings.model, &catalog)
}

/// What a level is called (`reasoningName`).
pub fn reasoning_name(level: &str) -> SharedString {
    match level {
        "" => "Default".into(),
        "none" => "None".into(),
        "minimal" => "Minimal".into(),
        "low" => "Low".into(),
        "medium" => "Medium".into(),
        "high" => "High".into(),
        "xhigh" => "Extra high".into(),
        "max" => "Max".into(),
        "ultra" => "Ultra".into(),
        other => other.to_owned().into(),
    }
}

/// What a reply runs at, as notices and the next message's hint name it (`effortName`).
pub fn effort_name(settings: &ChatSettings) -> String {
    let level = if settings.persists() {
        PERSISTENT_NAME.into()
    } else {
        reasoning_name(&settings.reasoning)
    };
    format!("{level} reasoning")
}

/// The speed a reply runs at (`fastModeName`).
pub fn speed_name(settings: &ChatSettings) -> &'static str {
    if settings.fast() {
        "Fast mode"
    } else {
        "Standard speed"
    }
}

/// The model a reply says answered it.
fn reported(message: &Message) -> Option<&SharedString> {
    if let Some(rerouted) = &message.rerouted {
        return Some(&rerouted.to);
    }
    let model = message.usage.as_ref()?.model.as_ref()?;
    (!model.is_empty() && model != SYNTHETIC).then_some(model)
}

/// What the heading of a reply calls it (`replyModelName`).
pub fn reply_model_name(message: &Message) -> SharedString {
    let asked = message.settings.as_ref().map(|settings| &settings.model);
    match reported(message) {
        Some(model) if asked != Some(model) => model_name(model),
        known => {
            let named = message.model_name.clone();
            let named = named.filter(|name| !name.is_empty());
            named.unwrap_or_else(|| model_name(known.or(asked).map_or("", |model| model.as_ref())))
        }
    }
}

/// A reply that ran another model than the one it was sent to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mismatch {
    pub picked: SharedString,
    pub ran: SharedString,
    pub reason: Option<&'static str>,
}

/// Whether `name` is a Claude model's with its version, as Opus 5.5 is and Opus alone is not.
fn is_versioned(name: &str) -> bool {
    let Some((family, version)) = name.split_once(' ') else {
        return false;
    };
    let mut letters = family.chars();
    letters
        .next()
        .is_some_and(|first| first.is_ascii_uppercase())
        && family.len() > 1
        && letters.all(|letter| letter.is_ascii_lowercase())
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|digit| digit.is_ascii_digit()))
}

/// The model picked for a reply and the one that ran, where they differ (`replyModelMismatch`): an
/// older CLI can mean an older model by an alias, a fallback can answer, and Codex says when it
/// routes a request elsewhere. Replies sent before names had versions have nothing to compare.
pub fn mismatch(message: &Message) -> Option<Mismatch> {
    let settings = message.settings.as_ref()?;
    let named = message.model_name.clone().filter(|name| !name.is_empty());
    if let Some(rerouted) = message
        .rerouted
        .as_ref()
        .filter(|_| settings.provider == Provider::Codex)
    {
        let ran = model_name(&rerouted.to);
        let picked = named.filter(|name| name != "CLI default");
        let picked = picked.unwrap_or_else(|| model_name(&rerouted.from));
        let reason = match rerouted.reason.as_deref() {
            Some("highRiskCyberActivity") => Some("Routed for possible cybersecurity risk"),
            _ => None,
        };
        return (picked != ran).then_some(Mismatch {
            picked,
            ran,
            reason,
        });
    }
    let (reported, picked) = (reported(message)?, named?);
    if settings.provider != Provider::Claude || *reported == settings.model {
        return None;
    }
    let ran = model_name(reported);
    (is_versioned(&picked) && is_versioned(&ran) && picked != ran).then_some(Mismatch {
        picked,
        ran,
        reason: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn a_model_is_named_as_its_catalog_names_it() {
        let names = [
            ("claude-opus-5-5", "Opus 5.5"),
            ("claude-haiku-4-5-20251001", "Haiku 4.5"),
            ("claude-fable-5-1[1m]", "Fable 5.1"),
            ("gpt-6-astra", "GPT-6-Astra"),
            ("gemini-4-neon", "Gemini 4 Neon"),
            ("gemini-3.8-flash", "Gemini 3.8 Flash"),
            ("", "CLI default"),
        ];
        for (id, name) in names {
            assert_eq!(model_name(id), name);
        }
    }

    fn reply(provider: &str, name: Option<&str>, model: &str, reported: Option<&str>) -> Message {
        let mut message = json!({
            "id": "reply", "role": "assistant", "createdAt": "",
            "settings": { "provider": provider, "model": model },
        });
        if let Some(name) = name {
            message["modelName"] = name.into();
        }
        if let Some(reported) = reported {
            message["usage"] = json!({ "model": reported });
        }
        serde_json::from_value(message).unwrap()
    }

    #[test]
    fn a_reply_is_named_for_the_model_that_ran() {
        let named = |message: &Message| reply_model_name(message).to_string();
        let claude = |name, model, reported| reply("claude", name, model, reported);
        assert_eq!(
            named(&claude(Some("Opus 5.5"), "opus", Some("claude-opus-5"))),
            "Opus 5"
        );
        assert_eq!(named(&claude(None, "", None)), "CLI default");
        // Claude Code's own messages ran none.
        assert_eq!(
            named(&claude(Some("Opus 5.5"), "opus", Some("<synthetic>"))),
            "Opus 5.5"
        );
        assert_eq!(
            named(&reply("codex", None, "gpt-5.6-sol", None)),
            "GPT-5.6-Sol"
        );
        let catalog = [ModelInfo {
            name: "CLI default · GPT-6-Astra".into(),
            ..ModelInfo::default()
        }];
        assert_eq!(selected_model_name("", &catalog), "GPT-6-Astra");
        assert_eq!(
            selected_model_name("gemini-4-neon", &catalog),
            "Gemini 4 Neon"
        );
    }

    #[test]
    fn a_claude_reply_says_when_another_model_ran_than_the_one_picked() {
        let ran = |name, reported| {
            let found = mismatch(&reply("claude", name, "opus", reported));
            found.map(|found| format!("{} for {}", found.ran, found.picked))
        };
        assert_eq!(
            ran(Some("Opus 5.5"), Some("claude-opus-5")).as_deref(),
            Some("Opus 5 for Opus 5.5")
        );
        for (name, reported) in [
            (Some("Opus 5.5"), Some("claude-opus-5-5")),
            (Some("Opus (latest)"), Some("claude-opus-5")),
            (Some("Opus"), Some("claude-opus-5")),
            (Some("Opus 5.5"), None),
            (None, Some("claude-opus-5")),
            (Some("CLI default"), Some("claude-fable-5-1")),
        ] {
            assert_eq!(ran(name, reported), None, "{name:?}, {reported:?}");
        }
    }

    #[test]
    fn a_codex_reply_names_the_model_it_was_routed_to() {
        let codex = |name: Option<&str>, reason: &str| {
            let mut message = reply("codex", name, "gpt-6.3-astra", Some("gpt-6.3-astra"));
            let rerouted: Value =
                json!({ "from": "gpt-6.3-astra", "to": "gpt-5.6-terra", "reason": reason });
            message.rerouted = serde_json::from_value(rerouted).unwrap();
            message
        };
        let routed = codex(Some("GPT-6.3 Astra"), "highRiskCyberActivity");
        assert_eq!(reply_model_name(&routed), "GPT-5.6-Terra");
        let found = mismatch(&routed).unwrap();
        assert_eq!(
            (&*found.picked, &*found.ran),
            ("GPT-6.3 Astra", "GPT-5.6-Terra")
        );
        assert_eq!(found.reason, Some("Routed for possible cybersecurity risk"));
        // CLI default is named by the model Codex was asked for.
        let unnamed = mismatch(&codex(Some("CLI default"), "somethingNew")).unwrap();
        assert_eq!((&*unnamed.picked, unnamed.reason), ("GPT-6.3-Astra", None));
        let quiet = reply("codex", Some("GPT-6.3 Astra"), "gpt-6.3-astra", None);
        assert_eq!(mismatch(&quiet), None);
    }
}
