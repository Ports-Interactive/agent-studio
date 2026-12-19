//! Isolated stream-json process. No commands or workflow scripts are run.
use super::{id, json, record, send, Session, CONFIG};

impl Session {
    pub(super) fn watch_review(self) {
        let workflow = id();
        let agent = id();
        let activity = id();
        let task = id();
        let monitor = id();
        let mailbox = id();
        let root = super::super::home().parent().unwrap().join("tmp");
        record(
            CONFIG,
            json!({"method":"review","mailbox":mailbox,"session":self.session}),
        );
        send(
            json!({"type":"assistant","uuid":id(),"parent_tool_use_id":null,"session_id":self.session,
            "message":{"role":"assistant","id":id(),"model":self.model,"content":[{
                "type":"tool_use","id":workflow,"name":"Workflow","input":{"name":"Inspect delivery"}
            }]}}),
        );
        send(
            json!({"type":"system","subtype":"task_started","task_id":activity,
            "task_type":"local_workflow","tool_use_id":workflow,"workflow_name":"Inspect delivery",
            "description":"Review the dispatch records."}),
        );
        send(
            json!({"type":"user","uuid":id(),"parent_tool_use_id":null,"session_id":self.session,
            "message":{"role":"user","content":[{"type":"tool_result","tool_use_id":workflow,"content":"Started"}]},
            "tool_use_result":{"status":"async_launched","workflowName":"Inspect delivery",
                "taskId":activity,"runId":id(),"summary":"Review the dispatch records.","scriptPath":"reviews/check.js"}}),
        );
        for (state, preview) in [
            ("running", "Pending inspection"),
            ("done", "Three records verified."),
        ] {
            send(
                json!({"type":"system","subtype":"task_progress","task_id":activity,
                "usage":{"total_tokens":55,"duration_ms":3100},
                "workflow_progress":[
                    {"type":"workflow_phase","index":1,"title":"Dispatch"},
                    {"type":"workflow_agent","agentId":agent,"index":1,"label":"Parcel check","model":"Sonnet",
                        "phaseIndex":1,"state":state,"tokens":51,"durationMs":2200,"resultPreview":preview}
                ]}),
            );
        }
        send(
            json!({"type":"system","subtype":"task_updated","task_id":activity,
            "patch":{"status":"completed"}}),
        );
        send(
            json!({"type":"assistant","uuid":id(),"parent_tool_use_id":null,"session_id":self.session,
            "message":{"role":"assistant","id":id(),"model":self.model,"content":[{
                "type":"tool_use","id":monitor,"name":"Monitor",
                "input":{"description":"Dispatch log","command":"tail -f dispatch.log"}
            }]}}),
        );
        send(
            json!({"type":"system","subtype":"task_started","task_id":task,"tool_use_id":monitor,
            "task_type":"local_bash","description":"Dispatch log"}),
        );
        send(
            json!({"type":"user","uuid":id(),"parent_tool_use_id":null,"session_id":self.session,
            "message":{"role":"user","content":[{"type":"tool_result","tool_use_id":monitor,
                "content":"Monitor started"}]},"tool_use_result":{"taskId":task,"persistent":false}}),
        );

        std::thread::spawn(move || {
            let wait = |step: &str| {
                let path = root.join(format!("{mailbox}-{step}"));
                while !path.is_file() {
                    std::thread::sleep(std::time::Duration::from_millis(60));
                }
            };
            wait("park");
            self.finish("The dispatch monitor is running.");
            wait("expiry");
            send(
                json!({"type":"system","subtype":"task_notification","task_id":task,
                "tool_use_id":monitor,"status":"stopped","summary":"Dispatch log"}),
            );
            send(json!({"type":"system","subtype":"background_tasks_changed","tasks":[]}));
            send(
                json!({"type":"system","subtype":"init","session_id":self.session,
                "permissionMode":self.mode,"model":self.model,"parent_tool_use_id":null,"tools":["Bash","Monitor"]}),
            );
            // The first assistant UUID identifies a turn the parked process
            // begins by itself. A nameless event cannot be adopted.
            let report = id();
            record(
                CONFIG,
                json!({"method":"expiry","id":report,"session":self.session}),
            );
            send(
                json!({"type":"assistant","uuid":report,"parent_tool_use_id":null,"session_id":self.session,
                "message":{"role":"assistant","id":id(),"model":self.model,"content":[
                    {"type":"text","text":"Checking the final dispatch."}
                ],"usage":{"input_tokens":15,"output_tokens":3}}}),
            );
            wait("finish");
            self.finish("All deliveries arrived.");
        });
    }
}
