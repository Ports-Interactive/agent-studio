//! Detect the last reply's usage limit, including saved Claude progress
//! notices. Only the sender consumes an automatic continuation (1.x
//! addUserMessage → endLimitPlan), so rewind never reopens an old retry.
use crate::{Block, Chat, Message, Properties, Role, Status};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;

pub const SYNTHETIC_MODEL: &str = "<synthetic>";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct UsageLimit {
    pub revision: u64,
    pub text: String,
}

pub fn claude_limit_line(text: &str) -> bool {
    let line = text.trim().replace('’', "'");
    [
        "You've hit your",
        "You've reached your",
        "You're out of usage credits",
        "You're out of extra usage",
        "Your org is out of usage",
        "Your seat type doesn't include usage",
        "Your seat type doesn't include extra usage",
        "Your usage allocation has been disabled",
        "Your group's usage limit is set to",
    ]
    .iter()
    .any(|s| line.starts_with(s))
        || line.starts_with("Fable ")
            && line
                .chars()
                .take(64)
                .collect::<String>()
                .contains(" requires usage credits.")
}

pub fn reply_usage_limit(message: &Message) -> Option<UsageLimit> {
    if message.role != Role::Assistant || message.status == Status::Complete {
        return None;
    }
    if let Some(limit) = message.get("usageLimit").as_object() {
        let revision = limit.get("revision")?.as_u64()?;
        let text = limit.get("text")?.as_str()?.to_owned();
        return (!text.is_empty() && revision <= 9_007_199_254_740_991)
            .then_some(UsageLimit { revision, text });
    }
    if message.get("usage")["model"] != SYNTHETIC_MODEL {
        return None;
    }
    message.blocks.iter().rev().find_map(|block| {
        if let Block::Activity {
            text,
            progress: Some(_),
            ..
        } = block.as_ref()
            && claude_limit_line(text)
        {
            Some(UsageLimit {
                revision: 0,
                text: text.trim().to_owned(),
            })
        } else {
            None
        }
    })
}

pub fn limited_reply(chat: &Chat) -> Option<&Message> {
    let reply = chat.messages.last()?;
    (reply.role == Role::Assistant
        && reply.status == Status::Error
        && reply_usage_limit(reply).is_some())
    .then_some(reply)
}

impl Chat {
    pub(crate) fn append_user(&mut self, message: Message) {
        debug_assert_eq!(message.role, Role::User);
        if self.messages.last().is_some_and(|reply| {
            let plan = reply.get("autoContinue");
            plan.is_object() && plan["off"] != true
        }) && limited_reply(self).is_some()
        {
            let previous = self.messages.last_mut().expect("matched limit reply");
            let plan = &mut Arc::make_mut(previous).extra["autoContinue"];
            plan["off"] = json!(true);
            plan["changedAt"] = json!(message.created_at);
        }
        self.messages.push(Arc::new(message));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Adoption, Input, Provider, Revision, RunOptions, Settings, Store, TurnSource, decode, iso,
        new_id,
    };

    fn stopped() -> (Store, String, String) {
        let (computer, env, account, conn) = (new_id(), new_id(), new_id(), new_id());
        let mut store = Store::default();
        store.meta_mut().fleet = serde_json::from_value(json!({
            "computers":[{"id":computer,"name":"Fixture"}],
            "environments":[{"id":env,"computerId":computer,"name":"Local","platform":"windows"}],
            "accounts":[{"id":account,"name":"Local","provider":"codex","purpose":"personal"}],
            "connections":[{"id":conn,"environmentId":env,"accountId":account,"profile":"isolated"}],
        })).unwrap();
        let mut chat = Chat::new(
            Settings {
                provider: Provider::Codex,
                connection_id: Some(conn),
                ..Default::default()
            },
            None,
            1,
        );
        chat.messages
            .push(Arc::new(Message::user("First".into(), 1)));
        let mut stopped = Message::reply(chat.settings.clone(), 2);
        stopped.finish(Status::Error, Some("Try again later"), Some(202));
        stopped.extra.insert(
            "usageLimit".into(),
            json!({"text":"Try again later","revision":5}),
        );
        stopped.extra.insert(
            "autoContinue".into(),
            json!({
                "at": iso(600_000), "held": true, "changedAt":iso(205), "future": {"extra": "kept"}
            }),
        );
        stopped
            .extra
            .insert("usage".into(), json!({"inputTokens":5000,"costUsd":0.5}));
        stopped
            .extra
            .insert("accountUsage".into(), json!({"version":1,"runId":stopped.run_id,"revision":1,"before":null,"after":{"weekly":{"percent":17}}}));
        chat.messages.push(Arc::new(stopped));
        let id = chat.id.clone();
        store.insert(chat).unwrap();
        store.saved(store.revision());
        (store, id, env)
    }

    #[test]
    fn every_accepted_user_message_retires_only_the_plan() {
        for source in ["user", "queued", "limit", "workflow", "peer"] {
            let (mut store, id, env) = stopped();
            // Older snapshots and the accounting fields in the active chat are immutable.
            let prior = store.get(&id).unwrap().messages[1].clone();
            match source {
                "queued" => {
                    let item = store
                        .enqueue(&id, Input::from("Next"), &new_id(), 206)
                        .unwrap();
                    assert!(Arc::ptr_eq(&prior, &store.get(&id).unwrap().messages[1]));
                    store.start_queued(&item, 300).unwrap();
                }
                "peer" => {
                    let data = json!({"conversationId":id,"runId":new_id(),"peer":{
                        "at":300,"name":"Reader","text":"Next","chatId":new_id()
                    }});
                    assert_eq!(
                        store.adopt_peer(decode(data).unwrap(), &env),
                        Ok(Adoption::Follow)
                    );
                }
                _ => {
                    let sent_by = match source {
                        "limit" => TurnSource::Limit,
                        "workflow" => TurnSource::Workflow,
                        _ => TurnSource::User,
                    };
                    store
                        .start(
                            &id,
                            Some("Next".into()),
                            RunOptions {
                                sent_by,
                                ..Default::default()
                            },
                            300,
                        )
                        .unwrap();
                }
            }
            let chat = store.get(&id).unwrap();
            assert_eq!(chat.messages[2].role, Role::User);
            assert_eq!(chat.messages[2].created_at, iso(300));
            assert!(prior.get("autoContinue")["off"].is_null());
            let mut expected = serde_json::to_value(&prior).unwrap();
            expected["autoContinue"]["off"] = json!(true);
            expected["autoContinue"]["changedAt"] = json!(iso(300));
            assert_eq!(
                serde_json::to_value(&chat.messages[1]).unwrap(),
                expected,
                "{source}"
            );
        }
    }

    #[test]
    fn no_accepted_user_message_or_no_pending_limit_keeps_the_prior_reply_unchanged() {
        let (mut store, id, _) = stopped();
        let prior = store.get(&id).unwrap().messages[1].clone();
        assert!(
            store
                .start(&id, Some("".into()), Default::default(), 300)
                .is_err()
        );
        assert!(!store.unsaved());
        assert!(Arc::ptr_eq(&prior, &store.get(&id).unwrap().messages[1]));
        store.start(&id, None, Default::default(), 301).unwrap();
        assert!(Arc::ptr_eq(&prior, &store.get(&id).unwrap().messages[1]));

        for cause in ["off", "complete", "cancelled", "other"] {
            let (mut store, id, _) = stopped();
            let chat = store.edit(&id).unwrap();
            let prior = Arc::make_mut(&mut chat.messages[1]);
            match cause {
                "off" => prior.extra["autoContinue"]["off"] = json!(true),
                "complete" => prior.status = Status::Complete,
                "cancelled" => prior.status = Status::Cancelled,
                _ => {
                    prior.extra.remove("usageLimit");
                }
            }
            let prior = chat.messages[1].clone();
            store
                .start(&id, Some("Next".into()), Default::default(), 300)
                .unwrap();
            assert!(
                Arc::ptr_eq(&prior, &store.get(&id).unwrap().messages[1]),
                "{cause}"
            );
        }
    }

    #[test]
    fn saved_claude_notice_requires_a_synthetic_progress_block() {
        for (model, progress, limited) in [
            (SYNTHETIC_MODEL, true, true),
            ("opus", true, false),
            (SYNTHETIC_MODEL, false, false),
        ] {
            let (mut store, id, _) = stopped();
            let stopped = Arc::make_mut(&mut store.edit(&id).unwrap().messages[1]);
            stopped.extra.remove("usageLimit");
            stopped.extra["usage"]["model"] = json!(model);
            stopped.blocks.push(Arc::new(Block::Activity {
                text: "You've hit your limit".into(),
                progress: progress.then(|| Revision {
                    id: new_id(),
                    revision: 1,
                }),
                tool: None,
                order: None,
                extra: Default::default(),
            }));
            store
                .start(&id, Some("Next".into()), Default::default(), 300)
                .unwrap();
            assert_eq!(
                store.get(&id).unwrap().messages[1].get("autoContinue")["off"] == true,
                limited
            );
        }
    }
}
