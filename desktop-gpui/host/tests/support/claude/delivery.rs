//! Paired release comparison only. The driver releases the replies after
//! observing a partial answer in each real window and on disk.
use super::{id, json, send, Session, Value};
use std::{fs, thread, time::Duration};

impl Session {
    pub(super) fn deliver(&self, tag: &str) {
        let dir = super::super::home().parent().unwrap().join("delivery");
        assert_eq!(fs::read_to_string(dir.join(".fixture")).unwrap(), "paired");
        assert!(matches!(tag, "one" | "two"));
        let signal = |name: &str| {
            fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(dir.join(format!("{tag}-{name}")))
                .unwrap();
        };
        let wait = |name: &str| {
            let path = dir.join(format!("{tag}-{name}"));
            while !path.is_file() {
                if dir.join("cancel").is_file() {
                    return false;
                }
                thread::sleep(Duration::from_millis(4));
            }
            true
        };
        let message = id();
        let event = |inner: Value| {
            send(json!({
                "type":"stream_event","session_id":self.session,
                "parent_tool_use_id":null,"event":inner
            }));
        };
        event(json!({"type":"message_start","message":{
            "id":message, "role":"assistant", "model":self.model, "usage":{"input_tokens":30}
        }}));
        event(json!({"type":"content_block_start","index":0,
                     "content_block":{"type":"text","text":""}}));
        signal("ready");
        if !wait("start") {
            return;
        }
        let mut answer = String::new();
        let mut delta = |text: &str| {
            answer.push_str(text);
            event(json!({"type":"content_block_delta","index":0,
                "delta":{"type":"text_delta","text":text}}));
        };
        // Solid bars are distinguishable from existing prose and the caret
        // by contiguous bright pixels even on a color-managed display.
        delta(&format!("Reading project {tag}.\n\n{}", "█".repeat(15)));
        signal("sent");
        if !wait("follow") {
            return;
        }
        for n in 1..=72 {
            delta(&format!("\n\nRead **item {n}** in project {tag}. "));
            delta("It remains available.\n\n");
            delta("```rust\n");
            delta(&format!("let value = {n};\n"));
            delta("```");
            thread::sleep(Duration::from_millis(30));
        }
        signal("filled");
        if !wait("reveal") {
            return;
        }
        delta(&format!(
            "\n\nVerified {tag}.\n\n{}",
            "█".repeat(if tag == "one" { 36 } else { 27 })
        ));
        signal("tail");
        if !wait("finish") {
            return;
        }
        event(json!({"type":"content_block_stop","index":0}));
        event(json!({"type":"message_stop"}));
        send(
            json!({"type":"assistant","parent_tool_use_id":null,"session_id":self.session,
            "message":{"role":"assistant","id":message,"model":self.model,"content":[{"type":"text","text":answer}],
                "usage":{"input_tokens":30,"output_tokens":6000}}}),
        );
        send(
            json!({"type":"result","subtype":"success","session_id":self.session,
            "is_error":false,"num_turns":1,"result":answer,
            "usage":{"input_tokens":30,"output_tokens":6000},
            "modelUsage":{(self.model.clone()):{"contextWindow":400000}},"total_cost_usd":0.001}),
        );
    }
}
