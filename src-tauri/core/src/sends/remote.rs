//! A message the app sends to a chat whose account another computer runs (docs/WORKFLOWS.md): it adds
//! the message and the running reply to the chat, publishes them and asks that computer through the
//! relay for the reply, as a window does (`runAgent` in src/lib/transport.ts). That computer records
//! the reply in its copy of the chat, which the sync brings here. A reply it never took, or lost,
//! ends here with the reason.
use super::{compose, letter, Delivered, Letter, Unsent};
use crate::{chats, relay_sync::json::text, workspace_file::Edited, App};
use serde_json::{json, Value};

/// Adds the letter's message and its reply to the chat, and asks `host` for the reply.
pub(super) async fn deliver(
    app: &App,
    chat: &str,
    letter: Letter,
    host: String,
) -> Result<Delivered, Unsent> {
    let handle = app.clone();
    let run_id = letter.run_id.clone();
    let made = chats::change_own(app, Some(chat), chats::By::App, move |text, index| {
        let answered = match &letter.answer {
            Some(answer) => Some(letter::answered(text, answer)?),
            None => None,
        };
        let text = answered.as_deref().unwrap_or(text);
        let made = compose(&handle, text, index, &letter)?;
        let joined = letter::joined(
            text,
            made.message.as_ref(),
            &made.reply,
            &letter.at,
            letter.idle,
        )?;
        let edited = Edited {
            text: Some(joined),
            index: None,
        };
        Ok((edited, Some(made)))
    })
    .await;
    let made = match made {
        Ok(Some(Some(made))) => made,
        Ok(Some(None)) => return Err(Unsent::Changed),
        Ok(None) => return Err(Unsent::Failed(super::NOT_SAVED.into())),
        Err(error) => return Err(Unsent::Failed(error)),
    };
    let (app, chat) = (app.clone(), chat.to_owned());
    let (request, connection) = (made.written, made.connection);
    let (reply, message) = (made.reply, made.message);
    crate::runtime::spawn(async move {
        let asked = async {
            // That computer reads the chat as it is published first.
            let _ = crate::relay_sync::poll(&app, true).await;
            let args = json!({"request": request, "connectionId": connection});
            crate::devices::routed::routed(&app, &host, "run", args, &run_id).await
        };
        if let Err(error) = crate::panics::caught(asked).await {
            ended(&app, &chat, &run_id, &error).await;
        }
    });
    Ok(Delivered { message, reply })
}

/// Ends a reply that another computer never ran, or lost, with why, unless a copy of the chat that
/// the sync brought holds its end already.
async fn ended(app: &App, chat: &str, run: &str, error: &str) {
    let (run, error) = (run.to_owned(), error.to_owned());
    let _ = chats::change_own(app, Some(chat), chats::By::App, move |saved, _| {
        let mut chat: Value = serde_json::from_str(saved).map_err(|_| "Unreadable chat")?;
        let messages = chat["messages"].as_array_mut();
        let reply = messages.and_then(|messages| {
            let mut replies = messages.iter_mut().rev();
            replies.find(|message| text(message, "runId") == Some(&run))
        });
        let Some(reply) = reply.filter(|reply| reply["status"] == "running") else {
            return Ok((Edited::default(), ()));
        };
        if let Some(reply) = reply.as_object_mut() {
            crate::reply_record::apply::end(reply, &Err(error), 0);
        }
        let text = serde_json::to_string(&chat).map_err(|_| "Unreadable chat")?;
        Ok((
            Edited {
                text: Some(text),
                index: None,
            },
            (),
        ))
    })
    .await;
}
