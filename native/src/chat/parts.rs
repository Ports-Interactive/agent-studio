//! What a reply shows: its answer, and its work in the parts its steers and its messages to the user
//! divide it into (`replyParts` in src/lib/activity-groups.ts), as the work follows them
//! (work/timeline.rs).
use super::Of;
use crate::work::{
    self,
    timeline::{self, Places, Told},
};
use gpui_kit::{App, SharedString};

/// A reply's work from one steer, or one message to its user, to the next.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    /// What began it: nothing for the first, a steer's id, or `after:` and a message's.
    pub key: SharedString,
    /// The steer that began it: `Message::steering`.
    pub steer: Option<usize>,
    /// When that was, where it is known.
    pub since: Option<SharedString>,
    /// Whether any of its work shows.
    pub works: bool,
    /// The message to the user that ends it, below the work that led to it.
    pub told: Option<Told>,
}

impl Part {
    fn of(part: &timeline::Part) -> Self {
        Self {
            key: part.key.clone(),
            steer: part.steer,
            since: part.since.clone(),
            works: !part.groups.is_empty(),
            told: part.told.clone(),
        }
    }

    /// Whether it shows more than the steer that began it.
    pub fn shows(&self) -> bool {
        self.works || self.told.is_some()
    }
}

/// What a reply shows for its answer, and its work in parts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Divided {
    pub answer: SharedString,
    /// What its text is called: as the comment among its work that it was while it was written.
    pub name: SharedString,
    pub parts: Vec<Part>,
    /// Where what its agent sent the user on the way shows.
    pub places: Places,
}

/// The reply `of` in its parts, or none once it has gone.
pub fn divided(of: &Of, cx: &mut App) -> Option<Divided> {
    let (mut parts, places, repeats) = work::timeline_of(of, cx, |timeline| {
        let parts = timeline.parts.iter().map(Part::of);
        let parts: Vec<_> = parts.collect();
        (parts, timeline.places.clone(), timeline.repeats())
    })?;
    let message = of.read(cx)?;
    // A reply that ended with nothing after its last message to the user ends with that message.
    if let [.., before, last] = parts.as_slice()
        && !message.is_running()
        && before.told.is_some()
        && last.steer.is_none()
        && !last.works
    {
        parts.pop();
    }
    let answer = timeline::answer(message).into_owned().into();
    let name = repeats.and_then(|at| timeline::comment(message.blocks.get(at)?));
    Some(Divided {
        answer,
        name: name.unwrap_or("answer".into()),
        parts,
        places,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{HasModel, Model};
    use gpui_kit::TestAppContext;
    use serde_json::{Value, json};

    /// The parts of a reply that said it was all well before it ended as `more` says.
    fn told(more: Value, cx: &mut TestAppContext) -> Divided {
        let mut reply = json!({
            "id": "reply", "role": "assistant", "status": "complete", "runId": "run",
            "createdAt": "2026-12-22T10:00:00.000Z",
            "blocks": [
                { "type": "activity", "text": "Read", "tool": { "id": "a", "category": "tool",
                    "name": "Read", "status": "complete" } },
                { "type": "activity", "text": "All well.", "progress": { "id": "p1",
                    "revision": 1 } },
            ],
        });
        let more = more.as_object().unwrap().clone();
        reply.as_object_mut().unwrap().extend(more);
        let chat = json!({ "id": "chat", "title": "A chat", "messages": [reply],
            "settings": { "provider": "claude" } });
        cx.update(|cx| {
            Model::stage(json!({ "conversations": [chat] }), 0, cx);
            let workspace = cx.model().workspace.clone();
            let chat = workspace.update(cx, |workspace, cx| workspace.hold("chat", cx));
            let of = Of {
                chat: chat.unwrap(),
                chat_id: "chat".into(),
                message: "reply".into(),
                last: true,
                read_only: false,
            };
            divided(&of, cx).unwrap()
        })
    }

    #[gpui_kit::test]
    fn a_reply_that_ended_with_a_message_to_the_user_ends_there(cx: &mut TestAppContext) {
        let interim = json!([{ "id": "p1", "at": "2026-12-22T10:00:00.000Z" }]);
        let ended = told(json!({ "interim": interim }), cx);
        assert_eq!((ended.answer.as_ref(), ended.parts.len()), ("", 1));
        assert_eq!(ended.parts[0].told.as_ref().unwrap().text, "All well.");
    }

    #[gpui_kit::test]
    fn one_that_goes_on_waits_for_what_follows_it(cx: &mut TestAppContext) {
        let interim = json!([{ "id": "p1", "at": "2026-12-22T10:00:00.000Z" }]);
        let runs = told(json!({ "interim": interim, "status": "running" }), cx);
        assert_eq!(runs.parts.len(), 2);
        assert!(!runs.parts[1].shows());
        assert_eq!(runs.parts[1].key, "after:p1");
    }

    #[gpui_kit::test]
    fn its_last_comment_stands_for_a_missing_answer(cx: &mut TestAppContext) {
        let ended = told(json!({}), cx);
        assert_eq!(ended.answer, "All well.");
        assert_eq!(ended.parts.len(), 1);
    }
}
