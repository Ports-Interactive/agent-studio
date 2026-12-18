//! Compute totals from the same cost and file records as the report and
//! Files edited. Streamed text does not invalidate a run's reported counters.
use super::*;
use std::sync::Weak;
use studio_domain::{Message, Provider, Role as Author, Status, timestamp};
use studio_usage::{chat_spend, compact_tokens, format_reply_time};

#[derive(Default)]
pub(super) struct Stats {
    key: Option<Stamp>,
    pending: Option<Task<()>>,
    value: Option<Totals>,
}

impl Stats {
    pub fn ready(&self) -> bool {
        self.value.is_some()
    }
    pub fn labels(&self, now: u64) -> [String; 4] {
        if let Some(v) = &self.value {
            let elapsed = v.live.map_or(0, |start| now.saturating_sub(start));
            [
                format_reply_time(v.spent.saturating_add(elapsed)),
                v.tokens.clone(),
                v.cost.clone(),
                v.files.clone(),
            ]
        } else {
            std::array::from_fn(|_| "—".to_owned())
        }
    }

    pub fn request(&mut self, chat: &Chat, cx: &mut Context<Repositories>) {
        if self.pending.is_some() || self.key.as_ref().is_some_and(|key| key.matches(chat)) {
            return;
        }
        self.key = Some(Stamp::new(chat));
        // The message handles are immutable and shared. No activity, tools,
        // images, prompts or transcript text are copied into a worker.
        let snapshot = Chat {
            id: chat.id.clone(),
            settings: Settings {
                provider: chat.settings.provider,
                ..Default::default()
            },
            messages: chat.messages.clone(),
            location: None,
            title: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
            extra: Default::default(),
        };
        self.pending = Some(cx.spawn(async move |weak, cx| {
            let id = snapshot.id.clone();
            let value = cx
                .background_executor()
                .spawn(async move { totals(&snapshot) })
                .await;
            let _ = weak.update(cx, |s, cx| {
                if let Some(stats) = s.grid.stats.get_mut(&id) {
                    stats.pending = None;
                    stats.value = Some(value);
                    cx.notify();
                }
            });
        }));
    }
}

/// Handles cover immutable history and replacement replies. A new usage or
/// file-change revision also counts when the active message is still streaming.
/// Older records without revisions use the reply's identity for invalidation.
struct Stamp {
    length: usize,
    provider: Provider,
    previous: Option<Weak<Message>>,
    tail: Option<Weak<Message>>,
    last: Option<Active>,
}

#[derive(PartialEq)]
struct Active {
    id: String,
    usage: Option<u64>,
    edits: Option<u64>,
    blocks: usize,
}
impl Active {
    fn read(msg: &Message) -> Option<Self> {
        if msg.status != Status::Running {
            return None;
        }
        let usage = msg.get("usage")["revision"].as_u64();
        let edits = msg.get("fileChanges")["revision"].as_u64();
        if (usage.is_none() && !msg.get("usage").is_null())
            || (edits.is_none() && !msg.get("fileChanges").is_null())
        {
            return None;
        }
        Some(Self {
            id: msg.id.clone(),
            usage,
            edits,
            blocks: if edits.is_some() { 0 } else { msg.blocks.len() },
        })
    }
}

fn same(reference: &Option<Weak<Message>>, message: Option<&Arc<Message>>) -> bool {
    match (reference, message) {
        (Some(r), Some(m)) => std::ptr::eq(r.as_ptr(), Arc::as_ptr(m)),
        (None, None) => true,
        _ => false,
    }
}
impl Stamp {
    fn new(chat: &Chat) -> Self {
        let length = chat.messages.len();
        Self {
            length,
            provider: chat.settings.provider,
            previous: chat.messages.iter().rev().nth(1).map(Arc::downgrade),
            tail: chat.messages.last().map(Arc::downgrade),
            last: chat.messages.last().and_then(|m| Active::read(m)),
        }
    }
    fn matches(&self, chat: &Chat) -> bool {
        self.length == chat.messages.len()
            && self.provider == chat.settings.provider
            && same(&self.previous, chat.messages.iter().rev().nth(1))
            && (same(&self.tail, chat.messages.last())
                || (self.last.is_some()
                    && self.last == chat.messages.last().and_then(|m| Active::read(m))))
    }
}

#[derive(Debug)]
struct Totals {
    spent: u64,
    live: Option<u64>,
    tokens: String,
    cost: String,
    files: String,
}
fn cost(value: Option<f64>) -> String {
    match value {
        None => "—".into(),
        Some(v) if v > 0. && v < 0.01 => "<$0.01".into(),
        Some(v) => format!("${v:.2}"),
    }
}
fn totals(chat: &Chat) -> Totals {
    let mut spent = 0_u64;
    let mut live = None;
    for reply in chat.messages.iter().filter(|m| m.role == Author::Assistant) {
        if reply.running() {
            live = timestamp(&reply.created_at)
        } else {
            spent = spent.saturating_add(reply.get("durationMs").as_u64().unwrap_or(0))
        };
    }
    let spend = chat_spend(chat);
    let tokens = match (spend.input, spend.output) {
        (None, None) => "—".into(),
        (i, o) => compact_tokens(i.unwrap_or(0).saturating_add(o.unwrap_or(0))),
    };
    let (paths, adds, deletes) = crate::history::file_totals(chat);
    let files = if paths == 0 {
        "0".to_owned()
    } else {
        format!("{paths} · +{adds} −{deletes}")
    };
    Totals {
        spent,
        live,
        cost: cost(spend.cost),
        tokens,
        files,
    }
}

#[cfg(test)]
mod tests {
    use super::{Stamp, cost, totals};
    use serde_json::json;
    use std::sync::Arc;
    use studio_domain::{Block, Chat, Message, Settings, Status};
    #[test]
    fn usage_and_file_changes_invalidate_totals_but_streamed_tokens_do_not() {
        let mut chat = Chat::new(Settings::default(), None, 1000);
        chat.messages
            .push(Arc::new(Message::user("task".to_string(), 1000)));
        let mut reply = Message::reply(Settings::default(), 2000);
        reply.extra.insert(
            "usage".into(),
            json!({"revision":1,"input":12,"output":78,"scope":"reply"}),
        );
        reply.blocks.push(Arc::new(Block::markdown("Text".into())));
        chat.messages.push(Arc::new(reply));
        let key = Stamp::new(&chat);
        let value = totals(&chat);
        assert_eq!(value.tokens, "90");
        assert_eq!(value.live, Some(2000));
        assert_eq!(value.files, "0");
        let mut reply = chat.messages[1].as_ref().clone();
        reply.blocks[0] = Arc::new(Block::markdown("Text is longer".into()));
        chat.messages[1] = Arc::new(reply);
        assert!(key.matches(&chat));
        Arc::make_mut(&mut chat.messages[1]).extra["usage"]["revision"] = json!(2);
        assert!(!key.matches(&chat));
        let key = Stamp::new(&chat);
        Arc::make_mut(&mut chat.messages[1])
            .extra
            .insert("fileChanges".into(), json!({"revision":1,"edits":[]}));
        assert!(!key.matches(&chat));
        let key = Stamp::new(&chat);
        Arc::make_mut(&mut chat.messages[1]).finish(Status::Complete, None, Some(2312));
        assert!(!key.matches(&chat));
        assert_eq!(totals(&chat).spent, 2312);
        assert!(totals(&chat).live.is_none());
        assert_eq!(
            [
                cost(None),
                cost(Some(0.003)),
                cost(Some(0.)),
                cost(Some(9.84))
            ],
            ["—", "<$0.01", "$0.00", "$9.84"]
        );
    }
}
