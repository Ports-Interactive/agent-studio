//! Rewinding a chat as it is saved (src/lib/rewind.ts): what a rewind takes out stays in the chat
//! whole, with its images and all its replies recorded, until its next message is sent.
use crate::model::{Message, Role, UndoneEdits};
use gpui_kit::SharedString;
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// What a rewind took out that goes back to the chat's composer.
#[derive(Clone, Debug, PartialEq)]
pub struct Returned {
    pub message: Message,
    /// The reply it got.
    pub reply: Option<Message>,
    /// The rewind the chat had until then, and this one, both by when they were made.
    pub last: Option<SharedString>,
    pub rewind: SharedString,
}

/// Whether the user wrote it: not another chat's message, nor a report of background work, which are
/// nothing to return to.
pub fn is_yours(message: &Message) -> bool {
    let another = message.from_chat.is_some() || message.from_work.is_some();
    message.role == Role::User && !another && message.senders.is_empty()
}

fn fields(chat: &mut Value) -> Result<&mut Map<String, Value>, String> {
    let fields = chat.as_object_mut();
    fields.ok_or_else(|| "This chat could not be read.".into())
}

fn messages(chat: &Value) -> &[Value] {
    chat["messages"].as_array().map_or(&[], Vec::as_slice)
}

fn idle(chat: &Value) -> Result<(), String> {
    if messages(chat)
        .iter()
        .any(|message| message["status"] == "running")
    {
        return Err("Wait for the response to finish or stop it before rewinding.".into());
    }
    Ok(())
}

/// The chat's history is another from `now` on: a native session of it no longer fits.
fn change(chat: &mut Map<String, Value>, now: &str) {
    let revision = chat.get("historyRevision").and_then(Value::as_u64);
    chat.insert("historyRevision".into(), (revision.unwrap_or(0) + 1).into());
    chat.insert("updatedAt".into(), now.into());
}

/// Takes the user's message `message` and everything after it out of the chat, `now`.
pub fn rewind(chat: &mut Value, message: &str, now: &str) -> Result<Returned, String> {
    idle(chat)?;
    let last = chat["rewind"]["createdAt"].as_str();
    let last = last.map(|last| last.to_owned().into());
    let fields = fields(chat)?;
    let mut messages = match fields.remove("messages") {
        Some(Value::Array(messages)) => messages,
        _ => Vec::new(),
    };
    let own = |one: &Value| one["id"] == message && one["role"] == "user";
    let Some(at) = messages.iter().position(own) else {
        return Err("This message is no longer in the conversation.".into());
    };
    let mut removed = messages.split_off(at);
    let read = |message: &Value| serde_json::from_value::<Message>(message.clone()).ok();
    let returned = removed.first().and_then(read);
    let mut replies = removed.iter().skip(1);
    let reply = replies
        .find(|message| message["role"] == "assistant")
        .and_then(read);
    if let Some(earlier) = fields
        .get_mut("rewind")
        .and_then(|it| it["removed"].as_array_mut())
    {
        removed.append(earlier);
    }
    fields.insert("messages".into(), messages.into());
    fields.insert(
        "rewind".into(),
        json!({ "removed": removed, "createdAt": now }),
    );
    change(fields, now);
    Ok(Returned {
        message: returned.ok_or("This message could not be read.")?,
        reply,
        last,
        rewind: now.to_owned().into(),
    })
}

/// Puts back what the chat's rewind took out, and answers which rewind that was.
pub fn undo(chat: &mut Value, now: &str) -> Result<SharedString, String> {
    idle(chat)?;
    let fields = fields(chat)?;
    let Some(mut rewind) = fields.remove("rewind") else {
        return Err("There is no rewind to undo.".into());
    };
    let made = rewind["createdAt"].as_str().unwrap_or_default().to_owned();
    if let (Some(messages), Some(removed)) = (
        fields.get_mut("messages").and_then(Value::as_array_mut),
        rewind["removed"].as_array_mut(),
    ) {
        messages.append(removed);
    }
    change(fields, now);
    Ok(made.into())
}

/// How the computer that ran a reply marked what of its edits is undone.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Marked {
    pub run_id: SharedString,
    pub files_undone: bool,
    #[serde(default)]
    pub undone_edits: Option<UndoneEdits>,
}

/// Marks the replies of this copy of the chat the same way.
pub fn mark_undone(chat: &mut Value, marks: &[Marked], now: &str) -> Result<(), String> {
    let fields = fields(chat)?;
    let messages = fields.get_mut("messages").and_then(Value::as_array_mut);
    let mut marked = false;
    for reply in messages.into_iter().flatten() {
        let run = reply["runId"].as_str();
        let mark = marks.iter().find(|mark| Some(&*mark.run_id) == run);
        let (Some(mark), Some(reply)) = (mark, reply.as_object_mut()) else {
            continue;
        };
        let before = (
            reply.get("filesUndone").cloned(),
            reply.get("undoneEdits").cloned(),
        );
        match mark.files_undone {
            true => _ = reply.insert("filesUndone".into(), true.into()),
            false => _ = reply.remove("filesUndone"),
        }
        if let Some(edits) = &mark.undone_edits {
            reply.insert("undoneEdits".into(), json!(edits));
        }
        let after = (
            reply.get("filesUndone").cloned(),
            reply.get("undoneEdits").cloned(),
        );
        marked |= before != after;
    }
    if marked {
        change(fields, now);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2026-12-22T15:00:00.000Z";
    const LATER: &str = "2026-12-22T15:01:00.000Z";

    fn said(id: &str, role: &str) -> Value {
        json!({ "id": id, "role": role, "status": "complete", "createdAt": NOW, "runId": id,
            "blocks": [{ "type": "markdown", "text": format!("Text of {id}") }] })
    }

    fn chat() -> Value {
        let messages = ["u1", "a1", "u2", "a2", "u3", "a3"];
        let messages = messages.map(|id| {
            said(
                id,
                if id.starts_with('u') {
                    "user"
                } else {
                    "assistant"
                },
            )
        });
        json!({ "id": "c", "messages": messages, "updatedAt": "earlier" })
    }

    fn ids(messages: &Value) -> Vec<&str> {
        let messages = messages.as_array().into_iter().flatten();
        messages
            .filter_map(|message| message["id"].as_str())
            .collect()
    }

    #[test]
    fn a_rewind_keeps_what_it_takes_out_and_gives_the_message_back() {
        let (mut chat, whole) = (chat(), chat());
        let returned = rewind(&mut chat, "u2", NOW).unwrap();
        assert_eq!(ids(&chat["messages"]), ["u1", "a1"]);
        assert_eq!(
            chat["rewind"]["removed"].as_array().unwrap()[..],
            whole["messages"].as_array().unwrap()[2..]
        );
        assert_eq!(chat["historyRevision"], 1);
        assert_eq!(chat["updatedAt"], NOW);
        assert_eq!(returned.message.text(), "Text of u2");
        assert_eq!(returned.reply.unwrap().id, "a2");
        assert_eq!((returned.last, returned.rewind), (None, NOW.into()));
        assert_eq!(undo(&mut chat, LATER).unwrap(), NOW);
        assert_eq!(chat["messages"], whole["messages"]);
        assert!(chat.get("rewind").is_none());
        assert_eq!(chat["historyRevision"], 2);
        assert!(undo(&mut chat, LATER).is_err());
    }

    #[test]
    fn a_further_rewind_adds_to_the_one_before() {
        let (mut chat, whole) = (chat(), chat());
        rewind(&mut chat, "u3", NOW).unwrap();
        let returned = rewind(&mut chat, "u1", LATER).unwrap();
        assert_eq!(returned.last.unwrap(), NOW);
        assert!(ids(&chat["messages"]).is_empty());
        let removed = ["u1", "a1", "u2", "a2", "u3", "a3"];
        assert_eq!(ids(&chat["rewind"]["removed"]), removed);
        undo(&mut chat, LATER).unwrap();
        assert_eq!(chat["messages"], whole["messages"]);
    }

    #[test]
    fn a_chat_is_rewound_to_a_message_of_the_users_while_no_reply_runs() {
        let mut chat = chat();
        for not_yours in ["a1", "gone"] {
            let error = rewind(&mut chat.clone(), not_yours, NOW).unwrap_err();
            assert_eq!(error, "This message is no longer in the conversation.");
        }
        chat["messages"][5]["status"] = "running".into();
        assert!(rewind(&mut chat, "u1", NOW).is_err());
        assert_eq!(ids(&chat["messages"]).len(), 6);
        let sent = |more: Value| {
            let mut message = said("u", "user");
            message
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().cloned().unwrap());
            is_yours(&serde_json::from_value(message).unwrap())
        };
        assert!(sent(json!({})));
        assert!(!sent(
            json!({ "fromChat": { "chatId": "o", "name": "Other" } })
        ));
    }

    #[test]
    fn undone_files_are_marked_once_and_as_their_computer_did() {
        let mut chat = chat();
        let mark = |run: &str, all: bool, edits: Value| -> [Marked; 1] {
            let mark = json!({ "runId": run, "filesUndone": all, "undoneEdits": edits });
            [serde_json::from_value(mark).unwrap()]
        };
        // An older release says no more than that all of them are.
        let all = mark("a2", true, Value::Null);
        mark_undone(&mut chat, &all, NOW).unwrap();
        mark_undone(&mut chat, &all, LATER).unwrap();
        assert_eq!(chat["messages"][3]["filesUndone"], true);
        assert_eq!(
            (&chat["historyRevision"], &chat["updatedAt"]),
            (&1.into(), &NOW.into())
        );
        mark_undone(&mut chat, &mark("nobody", true, Value::Null), LATER).unwrap();
        assert_eq!(chat["historyRevision"], 1);
        let back = json!({ "revision": 2, "files": [] });
        mark_undone(&mut chat, &mark("a2", false, back.clone()), LATER).unwrap();
        assert!(chat["messages"][3].get("filesUndone").is_none());
        assert_eq!(chat["messages"][3]["undoneEdits"], back);
        assert_eq!(chat["historyRevision"], 2);
    }
}
