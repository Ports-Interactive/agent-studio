//! Construct the precise first-send contract. No chat is started until the
//! workflow store acknowledges creation, so a failed save leaves its draft.
use super::catalog::Catalog;
use serde_json::{Value, json};
use studio_domain::{Chat, Location, Provider, Role, Settings, iso, new_id};
use studio_workflow::{
    AgentChoice, Assistant, DYNAMIC_FROM_CHAT, Mission, ORCHESTRATOR_INSTRUCTIONS, RunDriverChoice,
    STATIC_FROM_CHAT, WorkflowAction, WorkflowChat, WorkflowDefinition, assistant_instructions,
    first_words, new_definition,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Static,
    Dynamic,
}
impl Kind {
    pub fn of(mode: &str) -> Self {
        if matches!(mode, "mission" | "dynamic") {
            Self::Dynamic
        } else {
            Self::Static
        }
    }
    pub fn mode(self) -> &'static str {
        if self == Self::Dynamic {
            "mission"
        } else {
            "workflow"
        }
    }
    pub fn label(self) -> &'static str {
        if self == Self::Dynamic {
            "Dynamic"
        } else {
            "Static"
        }
    }
    pub fn icon(self) -> &'static str {
        if self == Self::Dynamic {
            "target"
        } else {
            "workflow"
        }
    }
    pub fn scratch(self, id: Option<&str>) -> Value {
        let mut v = json!({"mode":self.mode()});
        if let Some(id) = id {
            v["id"] = id.into();
        }
        v
    }
}
pub(super) fn actor(here: &str) -> Value {
    let mut actor = json!({"kind":"user"});
    if !here.is_empty() {
        actor["environmentId"] = here.into();
    }
    actor
}
/// The fields to persist and pass to the first reply after a successful save.
/// None means the remote driver opens the orchestrator on its computer.
// A conversion crosses the menu and a durable save. Recheck the user's
// account, instructions, location and last turn at both boundaries. Retain
// only this descriptor while the write is pending, not a second transcript.
#[derive(Clone, PartialEq)]
struct Source {
    id: String,
    settings: Settings,
    location: Option<Location>,
    messages: usize,
    last: Option<String>,
}

impl From<&Chat> for Source {
    fn from(chat: &Chat) -> Self {
        Self {
            id: chat.id.clone(),
            settings: chat.settings.clone(),
            location: chat.location.clone(),
            messages: chat.messages.len(),
            last: chat.messages.last().map(|m| m.id.clone()),
        }
    }
}
#[derive(Clone)]
pub struct Binding {
    source: Option<Box<Source>>,
    pub conversation_id: Option<String>,
    pub document_id: String,
    pub instructions: String,
    pub request: Value,
    /// Only present on conversion from an existing chat. Otherwise keep
    /// the original text, attachments, mentions and queued input.
    pub prompt: Option<String>,
}
impl Binding {
    pub fn can_convert(expected: &Chat, current: &Chat) -> bool {
        expected.running().is_none()
            && current.running().is_none()
            && Source::from(expected) == Source::from(current)
    }
    pub fn accepts_source(&self, current: &Chat) -> bool {
        current.running().is_none() && self.source.as_deref() == Some(&Source::from(current))
    }
    pub fn matches(&self, result: &Value) -> bool {
        result["id"] == self.document_id
            && if self.request["workflowAssistant"] == true {
                result["action"] == "save"
                    && result["body"]["assistant"]["conversationId"].as_str()
                        == self.conversation_id.as_deref()
            } else {
                result["action"] == "dynamic" && result["runId"] == self.document_id
            }
    }
}
pub(super) struct Start<'a> {
    pub kind: Kind,
    pub text: &'a str,
    pub settings: &'a Settings,
    pub location: Option<&'a Location>,
    pub driver: RunDriverChoice,
    pub converting: Option<&'a Chat>,
    pub existing: Option<(&'a str, u64, &'a WorkflowDefinition)>,
}
impl Start<'_> {
    pub fn prepare(self, catalog: &Catalog, now: u64) -> Result<(WorkflowAction, Binding), String> {
        let Self {
            kind,
            text,
            settings,
            location,
            mut driver,
            converting,
            existing,
        } = self;
        let mut title = String::new();
        let mut goal = text.into();
        let mut prompt = None;
        let chat_id = if let Some(chat) = converting {
            if chat.running().is_some() {
                return Err("Wait for this reply to finish.".into());
            }
            if !matches!(chat.settings.provider, Provider::Claude | Provider::Codex) {
                return Err("Choose a Claude or Codex chat.".into());
            }
            if existing.is_some() {
                return Err("This workflow has a chat already.".into());
            }
            title = chat.title.trim().to_owned();
            if kind == Kind::Dynamic {
                if !catalog.local_connection(&chat.settings) {
                    return Err("The orchestrator needs a chat on this computer.".into());
                }
                driver = RunDriverChoice {
                    preferred: catalog.here.clone(),
                    ..Default::default()
                };
                goal = chat
                    .messages
                    .iter()
                    .rev()
                    .find(|m| {
                        m.role == Role::User && !m.extra.get("sentBy").is_some_and(Value::is_string)
                    })
                    .map(|m| m.text().trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| title.clone());
                prompt = Some(DYNAMIC_FROM_CHAT.to_owned());
            } else {
                prompt = Some(STATIC_FROM_CHAT.to_owned());
            }
            chat.id.clone()
        } else {
            new_id()
        };
        let combine = |instructions: &str| {
            let original = settings.instructions.trim();
            if original.is_empty() {
                instructions.to_owned()
            } else {
                format!("{original}\n\n{instructions}")
            }
        };
        if kind == Kind::Dynamic {
            if driver.preferred.is_empty() {
                return Err("Choose a computer to run this workflow.".into());
            }
            if existing.is_some() {
                return Err("An existing workflow takes a static assistant.".into());
            }
            let id = new_id();
            let mission = Box::new(Mission {
                text: goal,
                location: location.filter(|l| !l.path.is_empty()).cloned(),
                orchestrator: AgentChoice {
                    provider: settings.provider.id().into(),
                    connection_id: settings.connection_id.clone().unwrap_or_default(),
                    model: settings.model.clone(),
                    reasoning: settings.reasoning.clone(),
                    ..Default::default()
                },
                ..Default::default()
            });
            let here = driver.preferred == catalog.here;
            let action = if here {
                WorkflowAction::DynamicFromChat {
                    id: id.clone(),
                    title,
                    mission,
                    driver,
                    chat: WorkflowChat {
                        conversation_id: chat_id.clone(),
                        environment_id: catalog.here.clone(),
                        connection_id: settings.connection_id.clone(),
                    },
                }
            } else {
                WorkflowAction::Dynamic {
                    id: id.clone(),
                    title,
                    mission,
                    driver,
                }
            };
            return Ok((
                action,
                Binding {
                    source: converting.map(|chat| Box::new(Source::from(chat))),
                    conversation_id: here.then_some(chat_id),
                    document_id: id.clone(),
                    instructions: combine(ORCHESTRATOR_INSTRUCTIONS),
                    request: json!({"mission":{"runId":id,"role":"orchestrator"}}),
                    prompt,
                },
            ));
        }
        let by = actor(&catalog.here);
        let (id, expected, base, mut body) = if let Some((id, revision, previous)) = existing {
            if let Some(assistant) = &previous.assistant
                && catalog.chats.contains_key(&assistant.conversation_id)
            {
                return Err("This workflow has a chat already.".into());
            }
            (
                id.into(),
                Some(revision),
                Some(Box::new(previous.clone())),
                previous.clone(),
            )
        } else {
            if title.is_empty() {
                title = if text.trim().is_empty() {
                    "New workflow".into()
                } else {
                    first_words(text)
                };
            }
            (
                new_id(),
                None,
                None,
                new_definition(&title, by.clone(), now)?,
            )
        };
        body.updated_by = by;
        body.updated_at = iso(now);
        body.assistant = Some(Assistant {
            conversation_id: chat_id.clone(),
        });
        Ok((
            WorkflowAction::Save {
                id: id.clone(),
                expected,
                base,
                body: Box::new(body),
            },
            Binding {
                source: converting.map(|chat| Box::new(Source::from(chat))),
                conversation_id: Some(chat_id),
                document_id: id.clone(),
                instructions: combine(&assistant_instructions(&id)),
                request: json!({"workflowAssistant":true}),
                prompt,
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::super::catalog::{Account, Machine};
    use super::*;
    use studio_domain::Message;
    fn catalog() -> Catalog {
        Catalog {
            here: "here".into(),
            default_driver: "here".into(),
            computers: vec![Machine {
                id: "wsl".into(),
                host: "here".into(),
                ..Default::default()
            }],
            accounts: vec![Account {
                id: "choice".into(),
                environment: "wsl".into(),
                provider: "claude".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }
    fn chat() -> Chat {
        let mut c = Chat::new(
            Settings {
                provider: Provider::Claude,
                connection_id: Some("choice".into()),
                instructions: "Keep these instructions.".into(),
                ..Default::default()
            },
            None,
            1,
        );
        c.title = "A conversation".into();
        c.messages
            .push(Message::user("Primary goal".into(), 2).into());
        let mut from = Message::user("Other message".into(), 3);
        from.extra.insert("sentBy".into(), "workflow".into());
        c.messages.push(from.into());
        c
    }
    fn start(chat: &Chat) -> Start<'_> {
        Start {
            kind: Kind::Static,
            text: "A task\nSecond line",
            settings: &chat.settings,
            location: None,
            driver: catalog().driver_for(None),
            converting: None,
            existing: None,
        }
    }
    #[test]
    fn first_send_binds_only_the_acknowledged_assistant() {
        let c = chat();
        let (action, contract) = start(&c).prepare(&catalog(), 0).unwrap();
        let WorkflowAction::Save {
            body, id, expected, ..
        } = action
        else {
            panic!()
        };
        assert_eq!(expected, None);
        assert_eq!(body.name, "A task");
        assert!(
            contract
                .instructions
                .starts_with("Keep these instructions.\n\n")
        );
        assert!(contract.instructions.contains(&id));
        assert!(contract.matches(&json!({"action":"save","id":id,"body":body})));
        assert!(!contract.matches(
            &json!({"action":"save","id":id,"body":{"assistant":{"conversationId":"elsewhere"}}})
        ));
        assert!(contract.prompt.is_none());
        let (action, contract) = Start {
            converting: Some(&c),
            ..start(&c)
        }
        .prepare(&catalog(), 0)
        .unwrap();
        let WorkflowAction::Save { body, .. } = action else {
            panic!()
        };
        assert_eq!(body.name, c.title);
        assert_eq!(contract.conversation_id, Some(c.id));
        assert_eq!(contract.prompt.as_deref(), Some(STATIC_FROM_CHAT));
    }
    #[test]
    fn conversion_cannot_cross_an_account_change_or_overtake_a_new_reply() {
        let base = chat();
        let (_, binding) = Start {
            converting: Some(&base),
            ..start(&base)
        }
        .prepare(&catalog(), 1)
        .unwrap();
        let accepts = |chat: &Chat| {
            let confirmed = binding.accepts_source(chat);
            assert_eq!(Binding::can_convert(&base, chat), confirmed);
            confirmed
        };
        assert!(accepts(&base));
        let mut changed = base.clone();
        changed.settings.connection_id = Some("other".into());
        assert!(!accepts(&changed));
        changed = base.clone();
        changed.settings.instructions = "A newer instruction".into();
        assert!(!accepts(&changed));
        changed = base.clone();
        changed.location = Some(Location::default());
        assert!(!accepts(&changed));
        changed = base.clone();
        changed.messages.pop();
        changed
            .messages
            .push(Message::user("New goal".into(), 4).into());
        assert!(!accepts(&changed));
        changed = base.clone();
        changed
            .messages
            .push(Message::reply(base.settings.clone(), 5).into());
        assert!(!accepts(&changed));
    }
    #[test]
    fn converting_uses_the_last_real_question_on_this_installation_only() {
        let mut c = chat();
        let start_dynamic = |c: &Chat| {
            Start {
                kind: Kind::Dynamic,
                converting: Some(c),
                ..start(c)
            }
            .prepare(&catalog(), 1)
        };
        let (action, contract) = start_dynamic(&c).unwrap();
        let WorkflowAction::DynamicFromChat {
            mission,
            chat,
            driver,
            ..
        } = action
        else {
            panic!()
        };
        assert_eq!(mission.text, "Primary goal");
        assert_eq!(driver.preferred, "here");
        assert_eq!(chat.conversation_id, c.id);
        assert_eq!(contract.prompt.as_deref(), Some(DYNAMIC_FROM_CHAT));
        c.settings.connection_id = Some("remote".into());
        assert!(start_dynamic(&c).is_err());
        c.settings.connection_id = Some("choice".into());
        c.messages
            .push(Message::reply(c.settings.clone(), 9).into());
        assert!(start_dynamic(&c).is_err());
    }
    #[test]
    fn viewer_never_attempts_to_run_a_second_orchestrator() {
        let c = chat();
        let (action, contract) = Start {
            kind: Kind::Dynamic,
            ..start(&c)
        }
        .prepare(&Catalog::default(), 3)
        .unwrap();
        let WorkflowAction::Dynamic { id, mission, .. } = action else {
            panic!()
        };
        assert_eq!(mission.text, "A task\nSecond line");
        assert_eq!(contract.conversation_id, None);
        assert!(contract.matches(&json!({"action":"dynamic","id":id,"runId":id})));
    }
}
