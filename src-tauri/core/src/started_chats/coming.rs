//! What replies answer whose chats do not have that yet: a turn that a CLI began by itself, a reply that took over
//! another's process, and one that another computer asked for, whose chat comes here by the sync. Each says so
//! itself as it begins (`RunRequest::answers`), and is asked until its chat has it: who asks others in it, and
//! for whom, never waits for the chat, nor is it taken for what that was asked before.
use super::{
    follow::{lock, Look},
    requests::{came_through, message_in, reply_in, through, Asker},
    settings_of, StartedChats,
};
use crate::{
    peer_replies::Begun,
    providers::RunRequest,
    relay_sync::json::{list, text},
    App,
};
use serde_json::{json, Value};
use std::sync::Arc;

/// What a reply answers that its chat has yet to get.
#[derive(Clone)]
pub(super) struct Coming {
    chat: String,
    /// That message without its words (`requests::without_words`).
    message: Arc<Value>,
    /// The reply runs in Plan mode.
    plans: bool,
}

/// A reply begins on this computer whose chat may not have it yet.
pub fn begins(app: &App, request: &RunRequest) {
    let chats = app.try_state::<StartedChats>();
    let answers = request
        .conversation_id
        .as_ref()
        .zip(request.answers.clone());
    let (Some(chats), Some((chat, answers))) = (chats, answers) else {
        return;
    };
    let own = Coming {
        chat: chat.clone(),
        message: Arc::new(answers),
        plans: request.agent.plan_mode,
    };
    lock(&chats.coming).insert(request.run_id.clone(), own);
}

/// What a turn answers that a chat's CLI began by itself, by the id its message has there.
pub fn by_itself(begun: &Begun) -> Value {
    let mut message = json!({"id": begun.ids().message_id, "role": "user"});
    match begun {
        Begun::Peer(peer) => message["fromChat"] = json!({"chatId": peer.chat_id}),
        Begun::Report(report) => message["fromWork"] = json!({"kind": report.kind}),
    }
    message
}

impl StartedChats {
    /// The agent of the reply that runs so in a chat, as that is saved, or as the reply said where it is not there.
    pub(super) fn asker(&self, chat: &Value, run: &str) -> Asker {
        let id = text(chat, "id").unwrap_or_default();
        let coming = lock(&self.coming);
        match coming.get(run).filter(|own| own.chat == id) {
            Some(own) => Asker::named(id, text(&own.message, "id").unwrap_or_default()),
            None => Asker::of(chat, run),
        }
    }
    /// Whether that reply runs in Plan mode.
    pub(super) fn plans(&self, chat: &Value, run: &str) -> bool {
        let coming = lock(&self.coming).get(run).map(|own| own.plans);
        coming.unwrap_or_else(|| settings_of(chat, run)["planMode"] == true)
    }
    /// The chats through whose agents what such an agent does now came to it, its own first
    /// (`requests::through`).
    pub(super) fn through(&self, chat: &Value, by: &Asker) -> Vec<String> {
        let above = match self.coming(&by.chat, by.needed_for()) {
            Some(message) if message.get("fromWork").is_none() => came_through(&message),
            // What the chat had left running reports to what that was asked before.
            Some(_) => through(chat, None),
            None => through(chat, by.message.as_deref()),
        };
        let mut chats = vec![by.chat.clone()];
        chats.extend(above.into_iter().filter(|above| *above != by.chat));
        chats
    }
    /// A message that a chat has yet to get, and that a reply of it answers.
    pub(super) fn coming(&self, chat: &str, message: &str) -> Option<Arc<Value>> {
        let coming = lock(&self.coming);
        let mut its = coming.values().filter(|own| own.chat == chat);
        let own = its.find(|own| text(&own.message, "id") == Some(message))?;
        Some(own.message.clone())
    }
    /// Whether this computer runs a reply of a chat that has yet to get it here.
    pub(super) fn is_coming(&self, chat: &str) -> bool {
        lock(&self.coming).values().any(|own| own.chat == chat)
    }
}

impl Look<'_> {
    /// Lets go of what the chats have by now.
    pub(super) fn those_came(&self) {
        let coming = lock(&self.chats.coming).clone();
        for (run, own) in coming {
            let has = |chat: &Value| {
                let message = text(&own.message, "id").unwrap_or_default();
                // Its user may have taken it back by the time it came.
                let mut back = list(&chat["rewind"], "removed").iter();
                back.any(|own| text(own, "id") == Some(message))
                    || (message_in(chat, message).is_some() && reply_in(chat, &run).is_some())
            };
            if self.light(&own.chat).is_some_and(|chat| has(&chat)) {
                lock(&self.chats.coming).remove(&run);
            }
        }
    }
}
