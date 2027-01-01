//! A message the app sends to a chat whose account another computer runs: it adds
//! the message and the running reply to the chat, publishes them and asks that computer through the
//! relay for the reply, as a window does (`runAgent` in src/lib/transport.ts). That computer records
//! the reply in its copy of the chat, its end too, which the sync brings here. Only one it never took,
//! or whose computer went away, ends here with the reason.
use super::{compose, letter, letter::Standing, request, Delivered, Letter, Still, Unsent};
use crate::{
    chats,
    devices::routed::{followed, Unmet, UNREACHED},
    relay_sync::json::{get, list, text},
    workspace_file::Edited,
    App,
};
use serde_json::{json, Value};
use std::time::Duration;

/// How often the sync is tried for what that computer recorded of a reply it no longer runs.
const SYNCS: usize = 5;

/// Adds the letter's message and its reply to the chat, where that is `still` as whoever sends it read it, and
/// asks `host` for the reply.
pub(super) async fn deliver(
    app: &App,
    chat: &str,
    letter: Letter,
    host: String,
    still: Still,
) -> Result<Delivered, Unsent> {
    let handle = app.clone();
    let run_id = letter.run_id.clone();
    let made = chats::change_own(app, Some(chat), chats::By::App, move |text, index| {
        if !still(&Standing::of(text).ok_or(request::UNREADABLE)?, index) {
            return Ok((Edited::default(), None));
        }
        let answered = match &letter.answer {
            Some(answer) => Some(letter::answered(text, answer)?),
            None => None,
        };
        let text = answered.as_deref().unwrap_or(text);
        let text = &*letter::becoming(text, &letter, index)?;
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
            Ok(followed(&app, &host, "run", args, &run_id, |_| {}).await)
        };
        match crate::panics::caught(asked).await {
            // How it ended comes with its chat, also of one the relay forgot after that computer took it.
            Ok(Ok(_) | Err(Unmet::Lost { taken: true })) => {}
            Ok(Err(Unmet::Failed(why))) | Err(why) => {
                ended(&app, &chat, &run_id, &why, false).await
            }
            Ok(Err(Unmet::Lost { taken: false })) => {
                // It may have taken it right before the relay went, and the chat has something of it then.
                for _ in 0..SYNCS {
                    if crate::relay_sync::poll(&app, true).await.is_ok() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                ended(&app, &chat, &run_id, UNREACHED, true).await;
            }
        }
    });
    Ok(Delivered { message, reply })
}

/// Ends a reply that another computer never ran, or lost, with why, unless a copy of the chat that
/// the sync brought holds its end already, or with `untaken` anything of it.
async fn ended(app: &App, chat: &str, run: &str, error: &str, untaken: bool) {
    let (run, error) = (run.to_owned(), error.to_owned());
    let _ = chats::change_own(app, Some(chat), chats::By::App, move |saved, _| {
        let mut chat: Value = serde_json::from_str(saved).map_err(|_| "Unreadable chat")?;
        let messages = chat["messages"].as_array_mut();
        let reply = messages.and_then(|messages| {
            let mut replies = messages.iter_mut().rev();
            replies.find(|message| text(message, "runId") == Some(&run))
        });
        let begun =
            |reply: &Value| !list(reply, "blocks").is_empty() || get(reply, "usage").is_some();
        let Some(reply) =
            reply.filter(|reply| reply["status"] == "running" && !(untaken && begun(reply)))
        else {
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
