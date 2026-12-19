use crate::Result;
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc};
use studio_domain::{Chat, Fields, Input, Message, Properties, Role, Status, iso, new_id};

/// Only a finished assistant message can end a fork. Once a running turn
/// starts, neither its pending input nor anything after it can be replayed.
pub fn fork_point(chat: &Chat, reply: Option<&str>) -> Option<usize> {
    let mut last = None;
    for (index, message) in chat.messages.iter().enumerate() {
        if message.status == Status::Running {
            break;
        }
        if message.role == Role::Assistant {
            if let Some(id) = reply {
                if id == message.id {
                    return Some(index);
                }
            } else {
                last = Some(index);
            }
        }
    }
    last
}

fn detach(message: &mut Message, ids: &HashMap<String, String>) {
    // Historical run ids keep recorded calls, usage and steering associated
    // with the original invocation. Pending answer channels cannot survive.
    if let Some(previous) = message.extra.remove("tookOver")
        && let Some(id) = previous.as_str().and_then(|old| ids.get(old))
    {
        message.extra.insert("tookOver".into(), json!(id));
    }
    message.extra.remove("autoContinue");
    if let Some(usage) = message
        .extra
        .get_mut("usage")
        .and_then(Value::as_object_mut)
    {
        usage.remove("cache");
    }
    if let Some(questions) = message
        .extra
        .get_mut("questions")
        .and_then(Value::as_array_mut)
    {
        for q in questions.iter_mut().filter(|q| q["status"] == "pending") {
            q["status"] = json!("cancelled");
            q["revision"] = json!(3);
            if let Some(fields) = q.as_object_mut() {
                fields.remove("response");
            }
        }
    }
    if let Some(receipts) = message
        .extra
        .get_mut("elicitations")
        .and_then(Value::as_array_mut)
    {
        for r in receipts.iter_mut().filter(|r| r["status"] == "pending") {
            r["status"] = json!("cancelled");
            r["revision"] = json!(r["revision"].as_u64().unwrap_or_default().saturating_add(1));
        }
    }
}

pub fn fork(source: &Chat, reply: Option<&str>, now: u64) -> Result<Chat> {
    let end =
        fork_point(source, reply).ok_or("A finished reply is needed to fork this conversation.")?;
    let settings = reply
        .and(source.messages[end].settings.as_ref())
        .unwrap_or(&source.settings);
    let mut result = Chat::new(settings.clone(), source.location.clone(), now);
    result.title = format!("{} (fork)", source.title);
    result
        .extra
        .insert("titleStatus".into(), json!("generated"));
    result.extra.insert("archived".into(), json!(false));
    result.extra.insert("forked".into(), json!(true));
    let mut parents = vec![json!(source.id)];
    parents.extend_from_slice(source.list("forkedFrom"));
    result
        .extra
        .insert("forkedFrom".into(), Value::Array(parents));
    if let Some(tree) = source.extra.get("worktree") {
        result.extra.insert("worktree".into(), tree.clone());
    }
    let mut ids = HashMap::new();
    for original in &source.messages[..=end] {
        let mut message = (**original).clone();
        detach(&mut message, &ids);
        message.id = new_id();
        ids.insert(original.id.clone(), message.id.clone());
        result.messages.push(Arc::new(message));
    }
    result.validate()?;
    Ok(result)
}

pub fn human(message: &Message) -> bool {
    message.role == Role::User
        && message.get("fromChat").is_null()
        && message.get("fromWork").is_null()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prompt {
    pub id: String,
    pub title: String,
    pub count: usize,
}

/// Picker labels are summaries. The original prompts stay whole in storage.
pub fn prompts(chat: &Chat) -> Vec<Prompt> {
    chat.messages
        .iter()
        .enumerate()
        .filter(|(_, m)| human(m))
        .enumerate()
        .map(|(n, (index, m))| {
            let text = m.text();
            let label = if text.is_empty() {
                "Image message".to_owned()
            } else {
                text.chars().take(100).collect()
            };
            Prompt {
                id: m.id.clone(),
                title: format!("{}. {label}", n + 1),
                count: chat.messages.len() - index,
            }
        })
        .collect()
}

fn index(source: &Chat, id: &str) -> Result<usize> {
    source
        .messages
        .iter()
        .position(|m| m.id == id && human(m))
        .ok_or_else(|| "This message is no longer in the conversation.".into())
}
fn idle(source: &Chat) -> Result<()> {
    if source.messages.iter().any(|m| m.status == Status::Running) {
        return Err("Wait for the response to finish or stop it before rewinding.".into());
    }
    Ok(())
}

pub(crate) fn next_revision(source: &Chat) -> Result<u64> {
    let revision = match source.extra.get("historyRevision") {
        Some(v) => v.as_u64().ok_or("Invalid history revision.")?,
        None => 0,
    };
    revision
        .checked_add(1)
        .ok_or_else(|| "The history revision cannot be increased.".into())
}

/// Prepare a new immutable history and an optional composer submission on a
/// worker. Preserve a previous removed suffix in order across nested rewinds.
pub fn revise(source: &Chat, selected: Option<&str>, now: u64) -> Result<(Chat, Option<Input>)> {
    idle(source)?;
    let revision = next_revision(source)?;
    let mut next = source.clone();
    let stamp = iso(now);
    let mut removed = match next.extra.remove("rewind") {
        Some(Value::Object(mut data)) => match data.remove("removed") {
            Some(Value::Array(entries)) => entries,
            _ => return Err("Invalid saved rewind.".into()),
        },
        Some(_) => return Err("Invalid saved rewind.".into()),
        None if selected.is_some() => Vec::new(),
        None => return Err("There is no rewind to undo.".into()),
    };
    let returned = if let Some(id) = selected {
        let position = index(source, id)?;
        let sent = &source.messages[position];
        let answered = source.messages[position + 1..]
            .iter()
            .find(|m| m.role == Role::Assistant)
            .and_then(|m| m.settings.as_ref())
            .and_then(|s| s.connection_id.clone());
        let mut images = sent.list("images").to_vec();
        for image in &mut images {
            if let Some(fields) = image.as_object_mut() {
                fields.insert("id".into(), json!(new_id()));
            }
        }
        let input = Input {
            text: sent.text(),
            images,
            mentions: sent.list("mentions").to_vec(),
            mention_connection_id: answered,
            ..Input::default()
        };
        let mut all = Vec::with_capacity(next.messages.len() - position + removed.len());
        for message in next.messages.drain(position..) {
            all.push(
                serde_json::to_value(message)
                    .map_err(|_| "Cannot preserve the removed messages.")?,
            );
        }
        all.append(&mut removed);
        next.extra.insert(
            "rewind".into(),
            Value::Object(Fields::from_iter([
                ("removed".into(), Value::Array(all)),
                ("createdAt".into(), json!(stamp)),
            ])),
        );
        Some(input)
    } else {
        for item in removed {
            let message: Message = studio_domain::decode(item)?;
            if message.status == Status::Running {
                return Err("A saved rewind contains an unfinished reply.".into());
            }
            next.messages.push(Arc::new(message));
        }
        None
    };
    next.extra.insert("historyRevision".into(), json!(revision));
    next.updated_at = stamp;
    next.validate()?;
    Ok((next, returned))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Composer {
    pub text: String,
    pub images: Vec<Value>,
    pub mentions: Vec<Value>,
    pub stale: Vec<String>,
    pub scope: String,
}

impl Composer {
    pub fn read(text: String, images: Vec<Value>, fields: Option<&Fields>) -> Self {
        let list = |key: &str| {
            fields
                .and_then(|f| f.get(key))
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice)
        };
        Self {
            text,
            images,
            mentions: list("mentions").to_vec(),
            stale: list("staleMentions")
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            scope: fields
                .and_then(|f| f.get("mentionScope"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        }
    }
    pub fn details(&self) -> Fields {
        let mut details = Fields::new();
        if !self.mentions.is_empty() {
            details.insert("mentions".into(), json!(self.mentions));
            details.insert("mentionScope".into(), json!(self.scope));
        }
        if !self.stale.is_empty() {
            details.insert("staleMentions".into(), json!(self.stale));
        }
        details
    }
    /// Equality for deciding whether to take a returned draft back. Reloading
    /// bytes, changing mention scope or selecting a model doesn't edit text.
    pub fn unchanged(&self, placed: &Self) -> bool {
        self.text == placed.text
            && self
                .images
                .iter()
                .map(|v| &v["id"])
                .eq(placed.images.iter().map(|v| &v["id"]))
    }
    pub fn prepend(&self, mut input: Input, connection: Option<&str>, scope: &str) -> Self {
        let text = [input.text.trim(), self.text.trim()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        input.images.extend_from_slice(&self.images);
        let mut mentions = Vec::new();
        let mut stale = self.stale.clone();
        for (entries, valid) in [
            (&self.mentions, self.scope == scope),
            (
                &input.mentions,
                input.mention_connection_id.as_deref() == connection,
            ),
        ] {
            if valid {
                mentions.extend_from_slice(entries);
            } else {
                stale.extend(
                    entries
                        .iter()
                        .filter_map(|m| m["token"].as_str())
                        .map(str::to_owned),
                );
            }
        }
        Self {
            text,
            images: input.images,
            mentions,
            stale,
            scope: scope.into(),
        }
    }
}

/// Only this window can take its returned draft back. The marker and exact
/// content prevent a late save, another device or an intervening edit from
/// overwriting newer work.
#[derive(Clone, Debug)]
pub struct Placement {
    stamp: String,
    before: Composer,
    after: Composer,
}
impl Placement {
    pub fn base<'a>(&'a self, chat: &Chat, current: &'a Composer) -> &'a Composer {
        if chat.get("rewind")["createdAt"] == self.stamp && current.unchanged(&self.after) {
            &self.before
        } else {
            current
        }
    }
    pub fn new(rewound: &Chat, before: Composer, after: Composer) -> Result<Self> {
        Ok(Self {
            stamp: rewound.get("rewind")["createdAt"]
                .as_str()
                .ok_or("No saved rewind.")?
                .to_string(),
            before,
            after,
        })
    }
}
