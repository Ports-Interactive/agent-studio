//! Claude Code can finish its foreground turn while still awaiting work. A
//! second message can take over the same process during that idle stretch.
//! A proposed pair is private to the request until the host emits takeover.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Takeover {
    pub run_id: String,
    pub wait: u64,
    pub messages: [Arc<Message>; 2],
}

impl Settings {
    /// Model switches can be applied in-band. These choices need a relaunch.
    pub fn keeps_claude_process(&self, next: &Settings) -> bool {
        self.provider == Provider::Claude
            && next.provider == Provider::Claude
            && self.connection_id.is_some()
            && self.connection_id == next.connection_id
            && self.reasoning == next.reasoning
            && self.flag("planMode") == next.flag("planMode")
            && self.get("fastMode") == next.get("fastMode")
            && self.get("autoCompactTokens") == next.get("autoCompactTokens")
            && self.string("fallbackModel") == next.string("fallbackModel")
            && self.string("outputSchema") == next.string("outputSchema")
    }
}

impl Chat {
    pub fn waiting_turn(&self) -> Option<(&str, u64)> {
        let last = self.messages.last()?;
        if !last.running()
            || last.flag("compact")
            || !last.settings.as_ref()?.keeps_claude_process(&self.settings)
        {
            return None;
        }
        Some((
            last.run_id.as_deref()?,
            last.get("backgroundWait").as_u64().filter(|w| *w > 0)?,
        ))
    }
}

impl Takeover {
    pub fn validate(
        &self,
        previous: &Message,
        next_run: &str,
        assistant: &str,
    ) -> Result<(), String> {
        let [user, reply] = &self.messages;
        user.validate()?;
        reply.validate()?;
        if self.wait == 0
            || self.run_id == next_run
            || previous.role != Role::Assistant
            || previous.run_id.as_deref() != Some(&self.run_id)
            || previous.flag("compact")
            || !matches!(previous.status, Status::Running | Status::Complete)
            || user.id == reply.id
            || user.role != Role::User
            || user.status != Status::Complete
            || user.run_id.is_some()
            || (user.text().trim().is_empty() && user.list("images").is_empty())
            || !reply.running()
            || reply.id != assistant
            || reply.run_id.as_deref() != Some(next_run)
            || reply.string("tookOver") != previous.id
            || reply.flag("compact")
            || !reply.blocks.is_empty()
            || !previous
                .settings
                .as_ref()
                .zip(reply.settings.as_ref())
                .is_some_and(|(a, b)| a.keeps_claude_process(b))
        {
            return Err("Invalid background handoff.".into());
        }
        Ok(())
    }
}

impl Store {
    /// Build the history the new reply would see, with the previous message
    /// marked complete only in that request. Keep the editor, queue, and live
    /// activity indexes intact if the old process has moved on or refuses.
    pub fn propose_takeover(
        &self,
        id: &str,
        item_id: &str,
        options: RunOptions,
        at: u64,
    ) -> Result<Run, String> {
        if self.is_light(id) || options.compact || options.idle {
            return Err("Cannot hand off this reply.".into());
        }
        let chat = self.snapshot(id).ok_or("Chat unavailable.")?;
        let (old, wait) = chat
            .waiting_turn()
            .ok_or("The chat is no longer waiting.")?;
        let item = self
            .queue(id)
            .find(|q| q.id == item_id && !q.flag("held") && q.mentions_fit(&chat))
            .ok_or("Message no longer queued.")?;
        let user = Input::from(item);
        user.validate(&chat.settings)?;
        let PreparedReply {
            mut response,
            run_id,
            connection_id,
            environment_id,
            instructions,
        } = self.prepare_reply(&chat, &options, false, at)?;
        response.extra.insert(
            "tookOver".into(),
            json!(chat.messages.last().expect("waiting reply").id),
        );
        let turn = Takeover {
            run_id: old.to_owned(),
            wait,
            messages: [Arc::new(user.message(at)), Arc::new(response)],
        };
        Ok(Run {
            options: RunOptions {
                takeover: Some(Box::new(turn)),
                ..options
            },
            chat,
            run_id,
            connection_id,
            environment_id,
            instructions,
        })
    }
    /// The earlier run's terminal notification may reach the UI on either
    /// side of this call. Its events continue to update the earlier index.
    pub fn join_takeover(
        &mut self,
        id: &str,
        run_id: &str,
        turn: &Takeover,
        item: Option<&str>,
    ) -> Result<bool, String> {
        let [user, reply] = &turn.messages;
        if self.is_light(id) {
            return Err("Loading saved work.".into());
        }
        let chat = self.get(id).ok_or("Chat unavailable.")?;
        if chat
            .messages
            .last()
            .is_some_and(|m| m.id == reply.id && m.run_id.as_deref() == Some(run_id))
        {
            return Ok(false);
        }
        let previous = chat.messages.last().ok_or("Missing background reply.")?;
        turn.validate(previous, run_id, &reply.id)?;
        if self.owner(run_id).is_some()
            || chat
                .messages
                .iter()
                .any(|m| m.id == user.id || m.id == reply.id || m.run_id.as_deref() == Some(run_id))
        {
            return Err("Message already recorded.".into());
        }
        if let Some(item_id) = item
            && self
                .meta
                .queued_messages
                .iter()
                .flatten()
                .any(|q| q.id == item_id && q.conversation_id != id)
        {
            return Err("That message belongs to another conversation.".into());
        }
        let chat = self.edit(id).expect("checked");
        chat.extra.remove("rewind");
        if chat.archived() {
            chat.extra.insert("archived".into(), false.into());
        }
        chat.updated_at.clone_from(&reply.created_at);
        chat.messages.extend(turn.messages.iter().cloned());
        self.follow(id, run_id)?;
        if let Some(item_id) = item {
            self.unqueue(item_id);
        }
        Ok(true)
    }
}
