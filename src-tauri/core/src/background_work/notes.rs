//! What a chat's own agent is told of its sub-agents while no call of its brings it (`Watch::note`).
//!
//! What the user wrote to a sub-agent has to reach the agent that started it before that one's report does.
//! In a call it hears with the hook of its end (`tells`). Writing or waiting it has none, and the report may
//! begin its next turn, whose own hook is never asked for. So it is told at once, by a message that begins no
//! turn (`shouldQuery`), Claude Code's way for what a host adds to a conversation. The words say that they are
//! the app's. Marked as nobody's (`isSynthetic`) an agent took them for a claim it could not check, and in the
//! middle of a turn Claude Code gives such a message out as one to be answered, which is why a call's hook is
//! the better way where there is one (2.1.358, tried 2026-12-29).
//!
//! The CLI takes such messages in order with everything else: with the next call of the turn that runs, or
//! after that, in a turn without a request, several in one. The lines of this one are for nobody, whoever reads
//! the CLI by then, a reply, the next one or none: what sees every line of the process first keeps them
//! (`Watch::observe`). What is due as a message goes out goes with that instead (`Watch::tells_ahead`).
use crate::providers::{background::unanswered, visualize::empty_result};
use serde_json::{json, Value};

/// A CLI that has this says which message it takes, by which the turn that takes a note is known.
const SAYS: &str = "msg_lifecycle_v1";

/// What the CLI of a chat has yet to take of this.
#[derive(Default)]
pub(super) struct Notes {
    says: bool,
    /// Those on their way.
    going: Vec<Going>,
}

struct Going {
    id: String,
    /// The numbers of what it says.
    says: Vec<u64>,
    /// The CLI is in the turn that takes it.
    takes: bool,
}

/// What a line of the CLI is to those.
#[derive(Debug, PartialEq)]
pub(super) enum Seen {
    Nothing,
    /// It is of the turn that takes them, and for nobody.
    Own,
    /// So it is, and the last of one: the agent has this.
    Heard(Vec<u64>),
}

impl Notes {
    /// The CLI says with `init` what it can, as each of its turns begins.
    pub(super) fn begins(&mut self, init: &Value) {
        let all = init["capabilities"].as_array();
        self.says = all.is_some_and(|all| all.iter().any(|own| own == SAYS));
    }

    /// Whether this CLI is told so.
    pub(super) fn can_go(&self) -> bool {
        self.says
    }

    /// The line that tells the agent `text`, which has the numbers `says`.
    pub(super) fn line(&mut self, says: Vec<u64>, text: &str) -> Value {
        let id = uuid::Uuid::new_v4().to_string();
        let line = json!({"type":"user","uuid":id,"shouldQuery":false,
            "message":{"role":"user","content":[{"type":"text","text":text}]}});
        self.going.push(Going {
            id,
            says,
            takes: false,
        });
        line
    }

    /// Whether `line` may be of the turn that takes one on its way: told by what each such line has, for a line may
    /// be long, and each is looked at.
    pub(super) fn may_be(&self, line: &str) -> bool {
        let has = |name: &str| line.contains(name);
        let takes = || self.going.iter().any(|own| own.takes);
        !self.going.is_empty()
            && (has("\"command_lifecycle\"")
                || has("\"isReplay\"")
                || takes() && (has("\"init\"") || has("\"result\"")))
    }

    /// Takes note of a line of the CLI's.
    pub(super) fn sees(&mut self, value: &Value) -> Seen {
        let kind = value["type"].as_str().unwrap_or_default();
        let named = match kind {
            "command_lifecycle" => &value["command_uuid"],
            _ => &value["uuid"],
        };
        let Some(at) = self.going.iter().position(|own| *named == *own.id) else {
            let takes = self.going.iter().any(|own| own.takes);
            let begins = kind == "system" && value["subtype"] == "init";
            let ends = kind == "result" && empty_result(value) && !unanswered(value);
            return match takes && (begins || ends) {
                true => Seen::Own,
                false => Seen::Nothing,
            };
        };
        match (kind, value["state"].as_str()) {
            // Said again where the turn that had it was stopped before its model saw it: another takes it then.
            ("command_lifecycle", Some("queued")) => self.going[at].takes = false,
            ("command_lifecycle", Some("started")) => self.going[at].takes = true,
            // It is through with it. It lets go of one unread only where its host asks for that, which we never do.
            ("command_lifecycle", _) => return Seen::Heard(self.going.remove(at).says),
            // Its replay.
            _ => {}
        }
        Seen::Own
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INIT: &str = r#"{"type":"system","subtype":"init","capabilities":["interrupt_receipt_v1","msg_lifecycle_v1"]}"#;

    fn init() -> Value {
        serde_json::from_str(INIT).unwrap()
    }

    /// One that went, with its id.
    fn gone() -> (Notes, String) {
        let mut notes = Notes::default();
        assert!(!notes.can_go(), "nothing is known of this CLI");
        notes.begins(&init());
        assert!(notes.can_go());
        let sent = notes.line(vec![7, 9], "The user wrote to it.");
        assert_eq!(sent["shouldQuery"], false);
        let content = &sent["message"]["content"][0];
        assert_eq!(content["text"], "The user wrote to it.");
        (notes, sent["uuid"].as_str().unwrap().into())
    }

    fn state(id: &str, state: &str) -> Value {
        json!({"type":"command_lifecycle","command_uuid":id,"state":state})
    }

    fn replayed(id: &str) -> Value {
        json!({"type":"user","uuid":id,"parent_tool_use_id":null,"isReplay":true,
            "message":{"role":"user","content":[{"type":"text","text":"The user wrote to it."}]}})
    }

    fn result(turns: u64, text: &str, origin: &str) -> Value {
        json!({"type":"result","subtype":"success","is_error":false,"num_turns":turns,"result":text,
            "origin":{"kind":origin}})
    }

    /// Each line with what it is to the note, as whatever sees all lines of the process first takes them.
    #[track_caller]
    fn sees(notes: &mut Notes, lines: &[(Value, Seen)]) {
        for (line, wanted) in lines {
            let own = notes.may_be(&line.to_string());
            let seen = match own {
                true => notes.sees(line),
                false => Seen::Nothing,
            };
            assert_eq!(seen, *wanted, "{line}");
        }
    }

    /// The orders of Claude Code 2.1.358, each as it came.
    #[test]
    fn the_turn_that_takes_a_note_is_for_nobody() {
        use Seen::{Heard, Nothing, Own};
        // Its agent waits, and what sub-agents do meanwhile is what it is.
        let (mut notes, id) = gone();
        let child =
            json!({"type":"assistant","parent_tool_use_id":"call","message":{"content":[]}});
        let lines = [
            (state(&id, "queued"), Own),
            (state(&id, "started"), Own),
            (child, Nothing),
            (init(), Own),
            (replayed(&id), Own),
            (result(0, "", "human"), Own),
            (state(&id, "completed"), Heard(vec![7, 9])),
        ];
        sees(&mut notes, &lines);
        // The turn of the report that comes next is not of it, nor of one that went after it.
        notes.line(vec![10], "And this.");
        let lines = [
            (init(), Nothing),
            (result(1, "It stopped.", "task-notification"), Nothing),
        ];
        sees(&mut notes, &lines);
        // Its agent writes its answer, and the CLI takes the note once that turn is over.
        let (mut notes, id) = gone();
        let lines = [
            (state(&id, "queued"), Own),
            (result(1, "Done.", "human"), Nothing),
            (state("asked", "completed"), Nothing),
            (state(&id, "started"), Own),
            (init(), Own),
            (replayed(&id), Own),
            (result(0, "", "unclassified"), Own),
            (state(&id, "completed"), Heard(vec![7, 9])),
            (init(), Nothing),
        ];
        sees(&mut notes, &lines);
        // It goes on with a call instead, which takes it along.
        let (mut notes, id) = gone();
        let lines = [
            (state(&id, "queued"), Own),
            (replayed(&id), Own),
            (state(&id, "started"), Own),
            (state(&id, "completed"), Heard(vec![7, 9])),
            (result(1, "Done.", "human"), Nothing),
        ];
        sees(&mut notes, &lines);
        // Two that went as it wrote its answer share the turn after that.
        let (mut notes, id) = gone();
        assert!(notes.can_go(), "one more goes while one is on its way");
        let next = notes.line(vec![10], "And this.");
        let next = next["uuid"].as_str().unwrap();
        let lines = [
            (state(&id, "queued"), Own),
            (state(next, "queued"), Own),
            (result(1, "Done.", "human"), Nothing),
            (state("asked", "completed"), Nothing),
            (replayed(&id), Own),
            (state(&id, "started"), Own),
            (state(next, "started"), Own),
            (init(), Own),
            (replayed(next), Own),
            (result(0, "", "human"), Own),
            (state(&id, "completed"), Heard(vec![7, 9])),
            (state(next, "completed"), Heard(vec![10])),
            (init(), Nothing),
        ];
        sees(&mut notes, &lines);
        // A message goes out in the same moment, whose turn comes after.
        let (mut notes, id) = gone();
        let lines = [
            (state(&id, "started"), Own),
            (state("asked", "queued"), Nothing),
            (init(), Own),
            (replayed(&id), Own),
            (result(0, "", "human"), Own),
            (state(&id, "completed"), Heard(vec![7, 9])),
            (state("asked", "started"), Nothing),
            (init(), Nothing),
            (replayed("asked"), Nothing),
        ];
        sees(&mut notes, &lines);
    }

    /// Reports that share a turn end theirs just as empty, each but the last.
    #[test]
    fn a_report_that_ends_empty_is_the_reports() {
        let (mut notes, id) = gone();
        let lines = [
            (result(0, "", "task-notification"), Seen::Nothing),
            (state(&id, "started"), Seen::Own),
            (result(0, "", "task-notification"), Seen::Nothing),
        ];
        sees(&mut notes, &lines);
    }

    /// As the CLI says of a message that a stopped turn had taken and its model never saw.
    #[test]
    fn one_that_is_put_back_has_the_turn_that_takes_it_next() {
        let (mut notes, id) = gone();
        let lines = [
            (state(&id, "queued"), Seen::Own),
            (state(&id, "started"), Seen::Own),
            (state(&id, "queued"), Seen::Own),
            (init(), Seen::Nothing),
            (result(1, "", "human"), Seen::Nothing),
            (state(&id, "started"), Seen::Own),
            (init(), Seen::Own),
            (state(&id, "completed"), Seen::Heard(vec![7, 9])),
            (init(), Seen::Nothing),
        ];
        sees(&mut notes, &lines);
    }

    #[test]
    fn a_cli_that_never_says_what_it_takes_is_told_nothing_this_way() {
        let (mut notes, _) = gone();
        notes.begins(&json!({"type":"system","subtype":"init"}));
        assert!(!notes.can_go());
    }
}
