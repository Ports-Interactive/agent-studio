//! What an agent writes with Claude Code's own SendMessage. A message to another session is recorded
//! as one `chat_message` sends is, with its words and the chat it went to (requested 2026-12-27:
//! "Could you also include the "Messages sent with Claude Code's own SendMessage"?"). The words an
//! agent has for its own sub-agents stay out of the record. Which of the two a call was, its answer
//! tells (`reservations::peers`).
use super::*;
use crate::reservations::peers;

/// What a call is named until its answer tells of a message to another session.
pub(super) const TO_AGENT: &str = "Message agent";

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
    /// Takes in what a SendMessage call was `answered` with. One whose message went to another session is
    /// a message to a chat: its record, with the session the call names, is given back. The record of any
    /// other says that it went to an agent of the session's own, for a name can be either's, and which one
    /// that is, for several may have one name.
    pub(super) fn went(&mut self, answered: Option<&Value>) -> Option<(String, String)> {
        let letter = self.letter.take();
        let answered = answered.filter(|own| self.name == TO_AGENT && own["success"] == true)?;
        if peers::message_id(answered).is_none() {
            let to = self.facts.iter_mut().find(|own| own.label == "Recipient")?;
            to.label = "Sub-agent".into();
            let resumed = field(answered, "resumedAgentId");
            self.to_agent = resumed.or_else(|| field(&answered["pin"], "id"));
            return None;
        }
        let letter = letter?;
        self.name = "Message a chat".into();
        self.detail = Some(peers::called(peers::name(&letter.to)));
        self.facts.clear();
        if let Some(summary) = letter.summary {
            fact(self, "Summary", summary);
        }
        fact(self, "Message", letter.text);
        Some((self.id.clone(), letter.to))
    }
}

impl ToolDecoder {
    /// The messages that went to other sessions, told of since the last call, by the records of the calls
    /// that sent them, with the session each names, for whoever can say which chat's that is (`went_to`).
    pub fn take_letters(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.letters)
    }

    /// The message that the call of `record` sent went to `chat`, as tools name chats (`Broker::named`).
    pub fn went_to(&mut self, record: &str, chat: &str) -> Option<ToolActivity> {
        let mut tool = self.existing(record)?;
        tool.detail = Some(clean(chat));
        let mut out = vec![];
        self.publish(tool, &mut out);
        out.pop()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The call and its answer as Claude Code 2.1.358 prints them (2026-12-27).
    fn call(id: &str, input: Value) -> Value {
        let call = json!({"type":"tool_use","id":id,"name":"SendMessage","input":input});
        json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[call]}})
    }
    fn answer(id: &str, answer: Value) -> Value {
        json!({"type":"user","parent_tool_use_id":null,
            "message":{"role":"user","content":[{"tool_use_id":id,"type":"tool_result","content":[{"type":"text","text":"{}"}]}]},
            "tool_use_result":answer})
    }
    fn send(d: &mut ToolDecoder, id: &str, input: Value, answered: Value) -> ToolActivity {
        d.decode("claude", &call(id, input));
        // Until its answer tells, its record says nothing of its words.
        let words = serde_json::to_string(&d.tools.last()).unwrap();
        assert!(!words.contains("PRIVATE"), "{words}");
        let told = d.decode("claude", &answer(id, answered));
        told.last().expect("its record").clone()
    }
    fn to(to: &str, kind: &str, text: &str) -> Value {
        json!({"to":to,"message":text,"type":"message","recipient":to,"recipient_kind":kind})
    }
    fn taken(id: &str) -> Value {
        json!({"success":true,"message":"In that session's inbox","msg_id":id})
    }
    fn facts(tool: &ToolActivity) -> Vec<(&str, &str)> {
        let facts = tool.facts.iter();
        facts
            .map(|f| (f.label.as_str(), f.value.as_str()))
            .collect()
    }
    fn stands(tool: &ToolActivity) -> (&str, &str) {
        (&tool.name, &tool.status)
    }

    #[test]
    fn a_message_to_another_session_is_recorded_as_one_to_a_chat() {
        let mut d = ToolDecoder::default();
        let by_name = json!({"to":"reader-probe-d1","summary":"By its name","message":"PRIVATE until then.\nSecond line.",
            "type":"message","recipient":"reader-probe-d1","recipient_kind":"name","content":"PRIVATE until th…"});
        let sent = send(&mut d, "by-name", by_name, taken("b89bf5f0"));
        assert_eq!(stands(&sent), ("Message a chat", "complete"));
        assert_eq!(sent.operation.as_deref(), Some("sendMessage"));
        let session = "the Claude session \"reader-probe-d1\"";
        assert_eq!(sent.detail(), Some(session));
        let says = [
            ("Summary", "By its name"),
            ("Message", "PRIVATE until then.\nSecond line."),
        ];
        assert_eq!(facts(&sent), says);
        assert!(serde_json::to_value(&sent).unwrap().get("letter").is_none());
        assert_eq!(sent.to_agent, None);
        // Whoever knows whose session that is is asked once, and says so.
        let asked = |record: &str, to: &str| [(record.to_string(), to.to_string())];
        assert_eq!(d.take_letters(), asked("claude:by-name", "reader-probe-d1"));
        assert_eq!(d.take_letters(), []);
        let chat = "the chat \"Reader\" (id 3f2a91c0)";
        let named = d.went_to("claude:by-name", chat).unwrap();
        assert_eq!(named.detail(), Some(chat));
        assert_eq!(named.revision, sent.revision + 1);
        assert_eq!(
            (stands(&named), facts(&named)),
            (stands(&sent), facts(&sent))
        );
        assert_eq!(d.went_to("claude:by-name", chat), None);
        // By its pipe, which names nobody, and without a summary.
        let pipe = r"uds:\\.\pipe\LOCAL\cc-msg-ff74";
        let by_pipe = to(pipe, "session", "By its pipe.");
        let sent = send(&mut d, "by-pipe", by_pipe, taken("14574887"));
        assert_eq!(sent.detail(), Some("another Claude session"));
        assert_eq!(facts(&sent), [("Message", "By its pipe.")]);
        assert_eq!(d.take_letters(), asked("claude:by-pipe", pipe));
    }

    #[test]
    fn what_an_agent_writes_to_its_own_stays_out_and_what_nobody_took_failed() {
        let input = |to: &str, kind: &str| json!({"to":to,"summary":"Go on","message":"PRIVATE_BODY","type":"message","recipient":to,"recipient_kind":kind});
        // Its own sub-agents' messages have no id, by their id as by their name, which can look like that
        // of a session. The answer has theirs in any case.
        let (one, other) = ("a4ab9ea1aa0b68462", "a23112e72e2c46d1b");
        let queued =
            json!({"success":true,"message":"Message queued for delivery","pin":{"id":one}});
        let resumed =
            json!({"success":true,"message":"Resuming agent a23112e","resumedAgentId":other});
        for (to, kind, answer, id) in [
            (one, "agent", queued.clone(), one),
            ("models-3d", "name", queued, one),
            ("models-3d", "name", resumed, other),
        ] {
            let mut d = ToolDecoder::default();
            let told = send(&mut d, "own", input(to, kind), answer);
            assert_eq!(stands(&told), (TO_AGENT, "complete"));
            assert_eq!(told.detail(), Some("Go on"));
            assert_eq!(
                facts(&told),
                [("Sub-agent", to), ("Message type", "message")]
            );
            assert_eq!(told.to_agent.as_deref(), Some(id));
            assert_eq!(d.take_letters(), []);
        }
        let nobody = json!({"success":false,"message":"No agent named 'nobody-here-zz' is reachable.","display":"Not sent"});
        let mut d = ToolDecoder::default();
        let lost = send(&mut d, "lost", input("nobody-here-zz", "name"), nobody);
        assert_eq!(stands(&lost), (TO_AGENT, "error"));
        assert_eq!(facts(&lost)[0], ("Recipient", "nobody-here-zz"));
        assert_eq!(lost.to_agent, None);
        assert_eq!(d.take_letters(), []);
    }

    /// What a line says beside an answer is of one call. One that answers several, or tells of a failure,
    /// brings no words of any into the record.
    #[test]
    fn an_answer_that_may_be_another_calls_brings_no_words_out() {
        let input = || to("reviewer-a1", "name", "PRIVATE_BODY");
        let mut several = answer("own", taken("m-1"));
        let other = json!({"tool_use_id":"other","type":"tool_result","content":[]});
        let results = several["message"]["content"].as_array_mut().unwrap();
        results.push(other);
        let mut wrong = answer("own", taken("m-1"));
        wrong["message"]["content"][0]["is_error"] = json!(true);
        for (line, status) in [(several, "complete"), (wrong, "error")] {
            let mut d = ToolDecoder::default();
            d.decode("claude", &call("own", input()));
            let told = d.decode("claude", &line);
            assert_eq!(stands(&told[0]), (TO_AGENT, status));
            // Nor does it say whose the name is.
            assert_eq!(facts(&told[0])[0], ("Recipient", "reviewer-a1"));
            assert!(!serde_json::to_string(&told).unwrap().contains("PRIVATE"));
            assert_eq!(d.take_letters(), []);
        }
    }
}
