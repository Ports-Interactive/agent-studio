//! The reply id alone survives switching logins, archive, hold or a new
//! decision to continue. A read used to advance a turn belongs to that
//! exact decision and to the account selected for the next message.
use super::{AutoContinue, ContinueStep, auto_continue, continue_step, limited_reply};
use crate::UsageSnapshot;
use studio_domain::{Chat, Provider};

#[derive(Debug, PartialEq, Eq)]
pub struct ResetTarget {
    reply: String,
    connection: String,
    provider: Provider,
    model: String,
    environment: Option<String>,
    archived: bool,
    plan: AutoContinue,
}

impl ResetTarget {
    pub fn capture(chat: &Chat) -> Option<Self> {
        let reply = limited_reply(chat)?;
        let plan = auto_continue(reply).filter(|p| !p.off)?;
        Some(Self {
            reply: reply.id.clone(),
            connection: chat.settings.connection_id.clone()?,
            provider: chat.settings.provider,
            model: chat.settings.model.clone(),
            environment: chat.location.as_ref().map(|l| l.target().to_owned()),
            archived: chat.archived(),
            plan,
        })
    }

    pub fn connection(&self) -> &str {
        &self.connection
    }

    pub fn matches(&self, chat: &Chat) -> bool {
        chat.settings.connection_id.as_deref() == Some(self.connection.as_str())
            && chat.settings.provider == self.provider
            && chat.settings.model == self.model
            && chat.location.as_ref().map(|l| l.target()) == self.environment.as_deref()
            && chat.archived() == self.archived
            && limited_reply(chat).is_some_and(|r| {
                r.id == self.reply && auto_continue(r).as_ref() == Some(&self.plan)
            })
    }
}

/// A sparse live event or a kept reading can reveal another exhausted
/// window. Neither is proof of capacity on a newly selected login.
pub fn scheduled_step(
    chat: &Chat,
    snapshot: Option<&UsageSnapshot>,
    now: u64,
    read: bool,
) -> ContinueStep {
    let step = continue_step(chat, snapshot, now, read);
    if step == ContinueStep::Send && !read && snapshot.is_some_and(|s| s.partial || s.kept) {
        ContinueStep::Read
    } else {
        step
    }
}
