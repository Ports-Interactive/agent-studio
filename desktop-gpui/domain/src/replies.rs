//! A reply keeps the model and execution choices recorded when it ran.
use crate::{Message, Properties, Provider, Settings};
use serde_json::Value;

fn capitalize(name: &str) -> String {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    first.to_uppercase().collect::<String>() + chars.as_str()
}
pub fn format_model_name(id: &str) -> String {
    if id.is_empty() {
        return "CLI default".into();
    }
    let base = id.split(['[', '@', ':']).next().unwrap_or(id);
    if let Some((_, name)) = base.split_once("claude-") {
        let mut pieces = name.split('-');
        let family = pieces.next().unwrap_or_default();
        let mut version = pieces.collect::<Vec<_>>();
        if version
            .last()
            .is_some_and(|v| v.len() == 8 && v.bytes().all(|b| b.is_ascii_digit()))
        {
            version.pop();
        }
        if !family.is_empty()
            && family.bytes().all(|b| b.is_ascii_lowercase())
            && !version.is_empty()
            && version
                .iter()
                .all(|v| (1..=2).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_digit()))
        {
            return format!("{} {}", capitalize(family), version.join("."));
        }
    }
    if id
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("gemini-"))
    {
        return id.split('-').map(capitalize).collect::<Vec<_>>().join(" ");
    }
    let mut result = String::with_capacity(id.len());
    for part in id.split_inclusive(['-', ' ']) {
        let len = part.bytes().take_while(u8::is_ascii_lowercase).count();
        if &part[..len] == "gpt" {
            result.push_str("GPT");
            result.push_str(&part[len..]);
        } else if len > 0 {
            result.push_str(&capitalize(part));
        } else {
            result.push_str(part);
        }
    }
    result
}

pub fn selected_model_name(id: &str, catalog: &[Value]) -> String {
    catalog
        .iter()
        .find(|row| row["id"] == id)
        .and_then(|row| row["name"].as_str())
        .map(|name| {
            name.strip_prefix("CLI default")
                .and_then(|s| s.trim_start().strip_prefix('·'))
                .map_or(name, str::trim_start)
        })
        .filter(|name| !name.is_empty())
        .map_or_else(|| format_model_name(id), str::to_owned)
}

pub fn reasoning_name(id: &str) -> String {
    match id {
        "" => "Default".into(),
        "xhigh" => "Extra high".into(),
        level => capitalize(level),
    }
}

fn reported(m: &Message) -> Option<&str> {
    m.get("rerouted")["to"]
        .as_str()
        .or_else(|| {
            m.get("usage")["model"]
                .as_str()
                .filter(|id| *id != "<synthetic>")
        })
        .filter(|id| !id.is_empty())
}

pub fn reply_model_name(m: &Message) -> String {
    let model = m.settings.as_ref().map_or("", |s| s.model.as_str());
    let ran = reported(m);
    if let Some(id) = ran.filter(|id| *id != model) {
        return format_model_name(id);
    }
    if !m.string("modelName").is_empty() {
        return m.string("modelName").to_owned();
    }
    format_model_name(ran.unwrap_or(model))
}

#[derive(PartialEq, Debug)]
pub struct Mismatch {
    pub picked: String,
    pub ran: String,
    pub reason: Option<&'static str>,
}

fn resolved(name: &str) -> bool {
    let Some((family, version)) = name.split_once(' ') else {
        return false;
    };
    let mut letters = family.bytes();
    letters.next().is_some_and(|b| b.is_ascii_uppercase())
        && family.len() > 1
        && letters.all(|b| b.is_ascii_lowercase())
        && version
            .split('.')
            .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

pub fn reply_model_mismatch(m: &Message) -> Option<Mismatch> {
    let settings = m.settings.as_ref()?;
    let rerouted = m.get("rerouted");
    let picked = m.string("modelName");
    let ran = reported(m)?;
    match settings.provider {
        Provider::Codex if rerouted.is_object() => {
            let picked = if picked.is_empty() || picked == "CLI default" {
                format_model_name(rerouted["from"].as_str()?)
            } else {
                picked.into()
            };
            let ran = format_model_name(ran);
            let reason = (rerouted["reason"] == "highRiskCyberActivity")
                .then_some("Routed for possible cybersecurity risk");
            (ran != picked).then_some(Mismatch {
                picked,
                ran,
                reason,
            })
        }
        Provider::Claude if settings.model != ran && resolved(picked) => {
            let ran = format_model_name(ran);
            (picked != ran && resolved(&ran)).then(|| Mismatch {
                picked: picked.into(),
                ran,
                reason: None,
            })
        }
        _ => None,
    }
}

pub fn effort_name(settings: &Settings) -> String {
    let level = if settings.flag("persistent") {
        "Persistent".to_string()
    } else {
        reasoning_name(&settings.reasoning)
    };
    format!("{level} reasoning")
}

/// Compare the previous recorded settings, including older saves without a
/// connection id. A changed display name does not imply an account switch.
pub fn switch_notice(previous: &Settings, m: &Message, account: Option<&str>) -> Option<String> {
    let settings = m.settings.as_ref()?;
    let mut changes = Vec::new();
    if previous.connection_id.is_some()
        && settings.connection_id.is_some()
        && previous.connection_id != settings.connection_id
    {
        let label = account
            .filter(|s| !s.is_empty())
            .or_else(|| {
                m.string("executionLabel")
                    .split(" · ")
                    .next()
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or("another");
        changes.push(format!("{label} account"));
    }
    if previous.provider != settings.provider || previous.model != settings.model {
        changes.push(reply_model_name(m));
    }
    if previous.flag("persistent") != settings.flag("persistent")
        || !settings.flag("persistent") && previous.reasoning != settings.reasoning
    {
        changes.push(effort_name(settings));
    }
    if previous.flag("planMode") != settings.flag("planMode") {
        changes.push(
            if settings.flag("planMode") {
                "Plan mode"
            } else {
                "Build mode"
            }
            .into(),
        );
    }
    if previous.flag("fastMode") != settings.flag("fastMode") {
        changes.push(
            if settings.flag("fastMode") {
                "Fast mode"
            } else {
                "Standard speed"
            }
            .into(),
        );
    }
    (!changes.is_empty()).then(|| format!("Switched to {}", changes.join(" · ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn model_names_keep_versions_and_catalog_labels() {
        for (id, name) in [
            ("", "CLI default"),
            ("gemini-4-neon", "Gemini 4 Neon"),
            ("gpt-5.5-codex", "GPT-5.5-Codex"),
            ("us.anthropic.claude-haiku-4-5-20251001[1m]", "Haiku 4.5"),
            ("gpt-5 xhigh", "GPT-5 Xhigh"),
            ("α-gpt", "α-GPT"),
        ] {
            assert_eq!(format_model_name(id), name);
        }
        assert_eq!(
            selected_model_name("", &[json!({"id":"","name":"CLI default · Sonnet 5"})]),
            "Sonnet 5"
        );
        assert_eq!(reasoning_name("xhigh"), "Extra high");
    }
    #[test]
    fn compare_resolved_models_and_preserve_the_actual_answer() {
        let mut m = Message::reply(
            Settings {
                provider: Provider::Claude,
                model: "opus".into(),
                ..Default::default()
            },
            1,
        );
        m.extra.insert("modelName".into(), json!("Opus 5.5"));
        m.extra
            .insert("usage".into(), json!({"model":"<synthetic>"}));
        assert_eq!(reply_model_name(&m), "Opus 5.5");
        assert_eq!(reply_model_mismatch(&m), None);
        m.extra
            .insert("usage".into(), json!({"model":"claude-opus-4-6"}));
        assert_eq!(reply_model_mismatch(&m).unwrap().ran, "Opus 4.6");
        m.settings.as_mut().unwrap().provider = Provider::Codex;
        m.extra.insert("modelName".into(), json!("CLI default"));
        m.extra.insert(
            "rerouted".into(),
            json!({"from":"gpt-5.5","to":"gpt-5.4","reason":"highRiskCyberActivity"}),
        );
        let mismatch = reply_model_mismatch(&m).unwrap();
        assert_eq!(mismatch.picked, "GPT-5.5");
        assert_eq!(reply_model_name(&m), "GPT-5.4");
        assert!(mismatch.reason.is_some());
    }
    #[test]
    fn notices_use_recorded_settings_and_ignore_parked_effort() {
        let mut s = Settings {
            provider: Provider::Codex,
            connection_id: Some("a".into()),
            reasoning: "high".into(),
            ..Default::default()
        };
        s.toggle("persistent");
        let mut next = s.clone();
        next.reasoning = "low".into();
        assert!(switch_notice(&s, &Message::reply(next.clone(), 1), None).is_none());
        next.toggle("persistent");
        next.toggle("fastMode");
        next.toggle("planMode");
        next.connection_id = Some("b".into());
        let mut m = Message::reply(next, 1);
        m.extra
            .insert("executionLabel".into(), json!("Booked · Host"));
        assert_eq!(
            switch_notice(&s, &m, None).unwrap(),
            "Switched to Booked account · Low reasoning · Plan mode · Fast mode"
        );
        assert!(
            switch_notice(&s, &m, Some("New"))
                .unwrap()
                .starts_with("Switched to New account")
        );
    }
}
