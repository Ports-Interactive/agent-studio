use crate::Result;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use studio_domain::{
    Activity, Chat, Event, Fleet, Location, Message, Meta, Properties, Provider, Role, Settings,
    Status, iso, uuid,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub fn picker_model(provider: Provider, model: &str) -> &str {
    if provider == Provider::Claude
        && let Some(rest) = model.strip_prefix("claude-")
        && let Some((family, release)) = rest.split_once('-')
        && matches!(family, "opus" | "sonnet" | "haiku" | "fable")
        && release.as_bytes().first().is_some_and(u8::is_ascii_digit)
    {
        return family;
    }
    model
}

pub fn timestamp(value: &str) -> Option<u64> {
    let date = if value.len() == 10 {
        format!("{value}T00:00:00Z")
    } else {
        value.to_owned()
    };
    let stamp = OffsetDateTime::parse(&date, &Rfc3339).ok()?;
    u64::try_from(stamp.unix_timestamp_nanos() / 1_000_000).ok()
}
fn supported(provider: Provider) -> Result<()> {
    match provider {
        Provider::Claude | Provider::Codex => Ok(()),
        Provider::Gemini => Err("Unsupported chat source.".into()),
    }
}

fn valid_image(image: &Value) -> bool {
    image["id"].as_str().is_some_and(|id| uuid(id).is_ok())
        && image["name"].as_str().is_some_and(|name| !name.is_empty())
        && image["hash"]
            .as_str()
            .is_some_and(|hash| crate::digest(hash, 64))
        && matches!(
            image["mediaType"].as_str(),
            Some("image/png" | "image/jpeg" | "image/webp")
        )
        && image["bytes"].as_u64().is_some_and(|n| n > 0)
        && image.get("data").is_none()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportedMessage {
    role: Role,
    #[serde(default)]
    text: String,
    #[serde(default)]
    images: Vec<Value>,
    run_id: Option<String>,
    status: Status,
    error: Option<String>,
    created_at: String,
    duration_ms: Option<u64>,
    model: Option<String>,
    reasoning: Option<String>,
    #[serde(default)]
    events: Vec<Event>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Imported {
    title: String,
    provider: Provider,
    model: String,
    reasoning: String,
    #[serde(default)]
    persistent: bool,
    location: Option<Location>,
    connection_id: Option<String>,
    created_at: String,
    updated_at: String,
    messages: Vec<ImportedMessage>,
    #[serde(default)]
    notes: Vec<String>,
}

#[derive(Debug)]
pub struct ImportResult {
    pub chat: Chat,
    pub notes: Vec<String>,
}

fn execution_label(fleet: &Fleet, settings: &Settings) -> Option<String> {
    let selected = fleet.connection(settings.connection_id.as_deref()?)?;
    let name = &fleet.account(&selected.account_id)?.name;
    let computer = &fleet.environment(&selected.environment_id)?.name;
    Some(format!("{computer} · {name}"))
}

impl ImportedMessage {
    fn convert(
        self,
        settings: &Settings,
        reported: &str,
        execution: Option<&str>,
        now: u64,
    ) -> Result<Message> {
        let at = timestamp(&self.created_at).unwrap_or(now);
        if self.status == Status::Running {
            return Err("An imported message cannot be running.".into());
        }
        if self.role == Role::User {
            let mut message = Message::user(self.text, at);
            if !self.images.is_empty() {
                if !self.images.iter().all(valid_image) {
                    return Err("Invalid imported image.".into());
                }
                message
                    .extra
                    .insert("images".into(), Value::Array(self.images));
            }
            return Ok(message);
        }
        let model = self.model.as_deref().unwrap_or(reported);
        let mut choice = settings.clone();
        choice.model = picker_model(choice.provider, model).into();
        if let Some(reasoning) = self.reasoning {
            choice.reasoning = reasoning;
        }
        let mut message = Message::reply(choice, at);
        if let Some(run) = &self.run_id {
            uuid(run)?;
            message.run_id = Some(run.clone());
        }
        message.extra.insert(
            "modelName".into(),
            json!(studio_usage::format_model_name(model)),
        );
        if let Some(execution) = execution {
            message
                .extra
                .insert("executionLabel".into(), json!(execution));
        }
        let mut activity = Activity::from_message(&message);
        for event in self.events {
            activity.apply(&mut message, event);
        }
        message.finish(self.status, self.error.as_deref(), self.duration_ms);
        if self.run_id.is_none() {
            message.run_id = None;
        }
        Ok(message)
    }
}

/// Convert the host's decoded events through the normal Rust stream reducer.
/// No full CLI transcript, provider identity or answer channel is opened here.
pub fn imported_chat(value: Value, id: String, meta: &Meta, now: u64) -> Result<ImportResult> {
    uuid(&id)?;
    let data: Imported = serde_json::from_value(value).map_err(|_| "Invalid imported chat.")?;
    supported(data.provider)?;
    if let Some(location) = &data.location {
        uuid(&location.computer_id)?;
        uuid(&location.environment_id)?;
        if let Some(target) = &location.execution_environment_id {
            uuid(target)?;
        }
    }
    if let Some(id) = &data.connection_id {
        uuid(id)?;
    }
    let model = picker_model(data.provider, &data.model);
    let mut settings = Settings {
        provider: data.provider,
        connection_id: data.connection_id,
        model: model.to_string(),
        reasoning: if model == "haiku" {
            String::new()
        } else {
            data.reasoning
        },
        ..Settings::default()
    };
    if data.persistent {
        settings.extra.insert("persistent".into(), json!(true));
    }
    if settings.connection_id.is_some() {
        meta.fleet
            .validate_selection(&settings, data.location.as_ref())?;
    }
    let execution = execution_label(&meta.fleet, &settings);
    let mut chat = Chat::new(
        settings,
        data.location,
        timestamp(&data.created_at).unwrap_or(now),
    );
    chat.id = id;
    chat.title = data.title.split_whitespace().collect::<Vec<_>>().join(" ");
    if chat.title.is_empty() {
        chat.title = "Imported chat".into();
    }
    chat.updated_at = iso(timestamp(&data.updated_at).unwrap_or(now));
    chat.extra.insert("titleStatus".into(), json!("generated"));
    chat.extra.insert("archived".into(), json!(true));
    for message in data.messages {
        let turn = message.convert(&chat.settings, &data.model, execution.as_deref(), now)?;
        chat.messages.push(Arc::new(turn));
    }
    if let Some(size) = meta
        .defaults_for(data.provider)
        .get("autoCompactTokens")
        .as_u64()
    {
        chat.settings
            .extra
            .insert("autoCompactTokens".into(), json!(size));
    }
    chat.validate()?;
    Ok(ImportResult {
        chat,
        notes: data.notes,
    })
}
