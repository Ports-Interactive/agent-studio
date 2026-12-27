//! What an agent writes with Claude Code's own SendMessage. A message to another session is recorded
//! as one `chat_message` sends is, with its words and the chat it went to (requested 2026-12-27:
//! "Could you also include the "Messages sent with Claude Code's own SendMessage"?"). The words an
//! agent has for its own sub-agents stay out of the record. Which of the two a call was, its answer
//! tells (`reservations::peers`).
use super::*;
use crate::reservations::peers;

/// What a call takes along, and to whom.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Letter {
    to: String,
    text: String,
    /// What it is about, in a few words its agent wrote for whoever watches.
    summary: Option<String>,
}

impl Letter {
    /// Of a call's input: none of one that can go to an agent of the session's own alone, nor of one
    /// without words.
    pub(super) fn of(input: &Value) -> Option<Self> {
        Some(Self {
            to: clean(peers::recipient(input)?),
            text: field(input, "message")?,
            summary: field(input, "summary"),
        })
    }
}

impl ToolActivity {
    /// Takes in what a SendMessage call was answered with: one whose message went to another session is
    /// a message to a chat.
    pub(super) fn went(&mut self, answer: &Value) {
        let letter = self.letter.take();
        let Some(letter) = letter.filter(|_| peers::message_id(answer).is_some()) else {
            return;
        };
        self.name = "Message a chat".into();
        self.detail = Some(peers::called(peers::name(&letter.to)));
        self.facts.clear();
        if let Some(summary) = letter.summary {
            fact(self, "Summary", summary);
        }
        fact(self, "Message", letter.text);
        self.addressee = Some(letter.to);
    }

    /// The session a message went to, as its call names it, for whoever can say which chat's that is.
    pub fn take_addressee(&mut self) -> Option<String> {
        self.addressee.take()
    }

    /// Says which chat its message went to, as tools name chats (`Broker::named`).
    pub fn went_to(&mut self, chat: &str) {
        self.detail = Some(clean(chat));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The call and its answer as Claude Code 2.1.358 prints them (2026-12-27).
    fn send(d: &mut ToolDecoder, input: Value, answer: Value) -> ToolActivity {
        let call = json!({"type":"tool_use","id":"toolu_1","name":"SendMessage","input":input});
        d.decode(
            "claude",
            &json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[call]}}),
        );
        let words = serde_json::to_string(&d.tools).unwrap();
        assert!(!words.contains("PRIVATE"), "{words}");
        let answered = d.decode("claude", &json!({"type":"user","parent_tool_use_id":null,
            "message":{"role":"user","content":[{"tool_use_id":"toolu_1","type":"tool_result","content":[{"type":"text","text":"{}"}]}]},
            "tool_use_result":answer}));
        answered.last().expect("its record").clone()
    }
    fn facts(tool: &ToolActivity) -> Vec<(&str, &str)> {
        let facts = tool.facts.iter();
        facts
            .map(|f| (f.label.as_str(), f.value.as_str()))
            .collect()
    }

    #[test]
    fn a_message_to_another_session_is_recorded_as_one_to_a_chat() {
        let by_name = json!({"to":"reader-probe-d1","summary":"By its name","message":"PRIVATE until then.\nSecond line.",
            "type":"message","recipient":"reader-probe-d1","recipient_kind":"name","content":"PRIVATE until th…"});
        let answer = json!({"success":true,"message":"“By its name” → reader-probe-d1 (another Claude session on this machine; in that session's inbox, not yet read by its Claude)",
            "display":"“By its name” → sent to reader-probe-d1","msg_id":"b89bf5f0-4edf-4bcc-9a4c-bc71f4d1c3b7"});
        let mut sent = send(&mut ToolDecoder::default(), by_name, answer.clone());
        assert_eq!(
            (sent.name.as_str(), sent.status.as_str()),
            ("Message a chat", "complete")
        );
        assert_eq!(sent.operation.as_deref(), Some("sendMessage"));
        assert_eq!(
            sent.detail(),
            Some("the Claude session \"reader-probe-d1\"")
        );
        assert_eq!(
            facts(&sent),
            [
                ("Summary", "By its name"),
                ("Message", "PRIVATE until then.\nSecond line.")
            ]
        );
        // Whoever knows whose session that is says so.
        assert_eq!(sent.take_addressee().as_deref(), Some("reader-probe-d1"));
        sent.went_to("the chat \"Reader\" (id 3f2a91c0)");
        let saved = serde_json::to_value(&sent).unwrap();
        assert_eq!(saved["detail"], "the chat \"Reader\" (id 3f2a91c0)");
        assert!(saved.get("addressee").is_none() && saved.get("letter").is_none());
        // By its pipe, which names nobody, and without a summary.
        let pipe = r"uds:\\.\pipe\LOCAL\cc-msg-ff74";
        let by_pipe = json!({"to":pipe,"message":"PRIVATE until then.","type":"message","recipient":pipe,"recipient_kind":"session"});
        let mut sent = send(&mut ToolDecoder::default(), by_pipe, answer);
        assert_eq!(sent.detail(), Some("another Claude session"));
        assert_eq!(facts(&sent), [("Message", "PRIVATE until then.")]);
        assert_eq!(sent.take_addressee().as_deref(), Some(pipe));
    }

    #[test]
    fn what_an_agent_writes_to_its_own_stays_out_and_what_nobody_took_failed() {
        let input = |to: &str, kind: &str| json!({"to":to,"summary":"Go on","message":"PRIVATE_BODY","type":"message","recipient":to,"recipient_kind":kind});
        // Its own sub-agents' messages have no id, by their id as by their name.
        for (to, kind, answer) in [
            (
                "a4ab9ea1aa0b68462",
                "agent",
                json!({"success":true,"message":"Message queued for delivery to a4ab9ea1aa0b68462","pin":{"id":"a4ab9ea1aa0b68462"}}),
            ),
            (
                "reviewer",
                "name",
                json!({"success":true,"message":"Resuming agent a23112e","resumedAgentId":"a23112e72e2c46d1b"}),
            ),
        ] {
            let mut told = send(&mut ToolDecoder::default(), input(to, kind), answer);
            assert_eq!(
                (told.name.as_str(), told.status.as_str()),
                ("Message agent", "complete")
            );
            assert_eq!(told.detail(), Some("Go on"));
            assert_eq!(
                facts(&told),
                [("Recipient", to), ("Message type", "message")]
            );
            assert_eq!(told.take_addressee(), None);
        }
        let nobody = json!({"success":false,"message":"No agent named 'nobody-here-zz' is reachable.","display":"Not sent"});
        let mut lost = send(
            &mut ToolDecoder::default(),
            input("nobody-here-zz", "name"),
            nobody,
        );
        assert_eq!(
            (lost.name.as_str(), lost.status.as_str()),
            ("Message agent", "error")
        );
        assert_eq!(lost.take_addressee(), None);
    }
}
