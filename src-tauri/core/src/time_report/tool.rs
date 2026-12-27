//! What agents read of `time_report`. The tool reaches the app as the workflow tools do
//! (`providers::workflow_calls`), and every saved Claude and Codex chat with tools has it, a dynamic
//! workflow's orchestrator too.
use serde_json::{json, Value};

pub const NAME: &str = "time_report";

/// How many rows each list has unless the call says otherwise, as Copy report has them.
pub(super) const ROWS: usize = 20;

const DESCRIPTION: &str = "Read a Time report, the one the user opens in a chat's toolbar: how long a chat's replies took and where that time went. It holds what they waited on (the model, reading, commands, tools, sub-agents, the user, background work, the computer or a build slot), the steps of their plans, the stretches between their progress comments, their sub-agents, what they read and their commands by kind, the calls that ran longest and those the model took longest to write, and each reply with its number. Without arguments it covers this chat, with the reply you are writing as far as it got. Read it when the user asks where time went or how to take less of it. It changes nothing.";

/// The tool of Claude's agent_studio server.
pub fn definition() -> Value {
    json!({"name":NAME,"description":DESCRIPTION,"inputSchema":{
        "type":"object","properties":{
            "chat":{"type":"string","description":"Another chat, by its id or title. This chat when omitted."},
            "reply":{"type":"integer","description":"One reply alone, by its number in the report's Replies. -1 is the last one, in this chat the one you are writing, and -2 the one before it. Every reply when omitted."},
            "find":{"type":"string","description":"List chats instead of a report: those with this text in their title or folder, the last used first, each with its id, its folder and where its time went. Empty for every chat."},
            "rows":{"type":"integer","minimum":1,"description":"How many rows each list has at most, 20 when omitted. It says how many it leaves out."}
        },"required":[],"additionalProperties":false
    },
    // Claude Code runs it beside other calls, and in Plan mode.
    "annotations":{"readOnlyHint":true}})
}

/// What a call asks for.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Input {
    pub chat: Option<String>,
    pub reply: Option<i64>,
    pub find: Option<String>,
    pub rows: usize,
}

impl Input {
    pub fn read(input: &Value) -> Result<Self, String> {
        let said = |name: &str| match &input[name] {
            Value::Null => Ok(None),
            Value::String(text) => Ok(Some(text.trim().to_owned())),
            _ => Err(format!("{name} is a text.")),
        };
        // A model may write a number as a text.
        let number = |name: &str| match &input[name] {
            Value::Null => Ok(None),
            Value::String(text) if text.trim().is_empty() => Ok(None),
            Value::String(text) => text.trim().parse().map(Some),
            other => other.to_string().parse().map(Some),
        };
        let whole = |name: &str| number(name).map_err(|_| format!("{name} is a whole number."));
        let rows = match whole("rows")? {
            Some(rows) => usize::try_from(rows).unwrap_or(0),
            None => ROWS,
        };
        if rows == 0 {
            return Err("rows is 1 or more.".into());
        }
        // Empty it finds every chat, but where the call names a chat or a reply too, as one of a
        // model that fills in every field it could: that one asks for no list.
        let alone = input["chat"].is_null() && input["reply"].is_null();
        Ok(Self {
            chat: said("chat")?.filter(|chat| !chat.is_empty()),
            reply: whole("reply")?,
            find: said("find")?.filter(|find| alone || !find.is_empty()),
            rows,
        })
    }
}

/// Whether a call lists chats rather than read a report, as its record in Work history says.
pub fn lists(input: &Value) -> bool {
    Input::read(input).is_ok_and(|input| input.find.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_says_what_it_reads_and_needs_nothing() {
        let read = |input: Value| Input::read(&input);
        let default = Input {
            rows: ROWS,
            ..Input::default()
        };
        assert_eq!(read(Value::Null).unwrap(), default);
        assert_eq!(
            read(json!({"chat": " ", "reply": null})).unwrap(),
            Input {
                rows: ROWS,
                ..Input::default()
            }
        );
        let asked = json!({"chat": " Fix it ", "reply": "-1", "rows": 5});
        let asked = read(asked).unwrap();
        assert_eq!(asked.chat.as_deref(), Some("Fix it"));
        assert_eq!((asked.reply, asked.rows), (Some(-1), 5));
        // An empty text finds every chat, but in a call whose every field a model filled in.
        assert_eq!(read(json!({"find": ""})).unwrap().find, Some("".into()));
        let filled = json!({"chat": "", "reply": null, "find": "", "rows": 20});
        assert_eq!(read(filled.clone()).unwrap(), default);
        assert!(lists(&json!({"find": ""})) && !lists(&filled) && !lists(&Value::Null));
        let both = read(json!({"reply": 2, "find": "login"})).unwrap();
        assert_eq!(both.find.as_deref(), Some("login"));
        for (wrong, says) in [
            (json!({"rows": 0}), "rows is 1 or more."),
            (json!({"rows": -3}), "rows is 1 or more."),
            (json!({"reply": 1.5}), "reply is a whole number."),
            (json!({"reply": "last"}), "reply is a whole number."),
            (json!({"chat": 7}), "chat is a text."),
        ] {
            assert_eq!(read(wrong), Err(says.into()));
        }
    }

    #[test]
    fn the_tool_only_reads_and_asks_for_nothing() {
        let tool = definition();
        assert_eq!(tool["name"], NAME);
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        assert_eq!(tool["inputSchema"]["required"], json!([]));
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
        let rows = tool["inputSchema"]["properties"]["rows"]["description"].as_str();
        assert!(rows.unwrap().contains(&format!("{ROWS} when omitted")));
    }
}
