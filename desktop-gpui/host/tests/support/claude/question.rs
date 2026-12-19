//! Interleave real user interactions and independent provider events without
//! relying on a particular IPC, relay, disk or drawing speed.
use super::*;

const SEGMENTS: [&str; 3] = [
    r#"{"questions":[{"header":"Color","question":"Which co"#,
    r#"lor?","multiSelect":false,"options":[{"label":"Red","description":"Warm"},{"label":"Blue","description":"Cool"}]}"#,
    r#",{"header":"Materials","question":"Which materials?","multiSelect":true,"options":[{"label":"Clay","description":""},{"label":"Stone","description":""}]}]}"#,
];

impl Session {
    pub(super) fn write_questions(&mut self, withdraw: bool) {
        let tool = id();
        let call = id();
        self.question = Some(call.clone());
        let root = super::super::home().parent().unwrap().join("tmp");
        let session = self.clone();
        record(CONFIG, json!({"method":"writing","call":call,"tool":tool}));
        std::thread::spawn(move || {
            let wait = |step: &str| {
                let path = root.join(format!("{call}-{step}"));
                while !path.is_file() {
                    std::thread::sleep(std::time::Duration::from_millis(40));
                }
            };
            let event = |event: Value| {
                send(json!({"type":"stream_event","parent_tool_use_id":null,
                    "session_id":session.session,"event":event}));
            };
            event(
                json!({"type":"content_block_start","index":0,"content_block":{
                    "type":"tool_use","name":"AskUserQuestion","id":tool,"input":{}
                }}),
            );
            for (phase, chunk) in ["first", "second", "third"].into_iter().zip(SEGMENTS) {
                if phase != "first" && !withdraw {
                    wait(phase);
                }
                event(json!({"type":"content_block_delta","index":0,
                    "delta":{"type":"input_json_delta","partial_json":chunk}}));
            }
            if !withdraw {
                wait("submit");
            }
            event(json!({"type":"content_block_stop","index":0}));
            let input: Value = serde_json::from_str(&SEGMENTS.concat()).unwrap();
            send(
                json!({"type":"assistant","session_id":session.session,"parent_tool_use_id":null,
                    "message":{"role":"assistant","id":id(),"model":session.model,"content":[
                    {"type":"tool_use","id":tool,"name":"AskUserQuestion","input":input}
                ]}}),
            );
            send(
                json!({"type":"control_request","request_id":call,"request":{
                    "subtype":"can_use_tool","tool_name":"AskUserQuestion","tool_use_id":tool,"input":input
                }}),
            );
            if withdraw {
                wait("withdraw");
                send(json!({"type":"control_cancel_request","request_id":call}));
                send(json!({"type":"user","parent_tool_use_id":null,
                    "message":{"role":"user","content":[{"type":"tool_result","tool_use_id":tool,
                        "is_error":true,"content":"Withdrawn"}]}}));
                session.finish("Question withdrawn.");
            }
        });
    }

    pub(super) fn answer(&mut self, value: &Value) -> bool {
        let response = &value["response"];
        if self.question.is_none() || self.question.as_deref() != response["request_id"].as_str() {
            return false;
        }
        let call = self.question.take().unwrap();
        let result = &response["response"];
        assert_eq!(response["subtype"], "success");
        record(
            CONFIG,
            json!({"method":"answer","call":call,"result":result}),
        );
        match result["behavior"].as_str() {
            Some("allow") => self.finish("Choices submitted."),
            Some("deny") => self.finish("Choices skipped."),
            _ => panic!("Unexpected response"),
        }
        true
    }
}
