//! Antigravity's tool calls over the Agent Client Protocol (`providers::gemini_acp`): each
//! `tool_call` and `tool_call_update` of a Gemini chat's session, by its `kind` and tool name.
use super::*;

/// The name an eagerly loaded tool of Agent Studio's own MCP server carries in Antigravity's
/// updates, before the tool's own name.
const OWN_EAGER: &str = "mcp_agent_studio_";

impl ToolDecoder {
    /// A `session/update` whose `sessionUpdate` is `tool_call` or `tool_call_update`. Updates
    /// carry the call's fields again, so each one replaces what it reports; a call that ended
    /// never runs again (`record`).
    pub fn acp(&mut self, update: &Value) -> Vec<ToolActivity> {
        let mut out = vec![];
        let Some(call) = field(update, "toolCallId") else {
            return out;
        };
        let id = format!("gemini:{call}");
        let name = field(update, "name").unwrap_or_default();
        let kind = update["kind"].as_str().unwrap_or_default();
        let mut args = if update["args"].is_object() {
            update["args"].clone()
        } else {
            update["rawInput"].clone()
        };
        // Antigravity's own description of the call, which it adds to every tool's arguments.
        let summary = args
            .as_object_mut()
            .and_then(|fields| fields.remove("toolSummary"))
            .and_then(|summary| summary.as_str().map(clean))
            .filter(|summary| !summary.is_empty());
        let previous = self.existing(&id);
        let mut tool = previous
            .clone()
            .unwrap_or_else(|| fresh(id.clone(), "tool", "Tool"));
        if let Some(reported) = update["status"].as_str() {
            tool.status = match reported {
                // Waiting to run, as a call Antigravity reviews before running it.
                "pending" => "running",
                other => status(other),
            }
            .into();
        }
        let finished = matches!(tool.status.as_str(), "complete" | "error");
        // A call of Agent Studio's own server: eager, or through Antigravity's MCP tool.
        let own = name.strip_prefix(OWN_EAGER).map(String::from).or_else(|| {
            (name == "call_mcp_tool" && args["ServerName"] == "agent_studio")
                .then(|| field(&args, "ToolName"))
                .flatten()
        });
        if let Some(own) = own {
            // Its arguments and results show in other panels, as Claude's calls of the server.
            tool.name = own;
            tool.detail = Some("Application tool call reported by Antigravity.".into());
            self.publish(tool, &mut out);
            return out;
        }
        if name == "call_mcp_tool" {
            let (server, called) = (field(&args, "ServerName"), field(&args, "ToolName"));
            if let Some(called) = &called {
                tool.name = format!("Connected tool: {called}");
            }
            if let Some(server) = &server {
                fact(&mut tool, "Connection", server);
            }
            if let (Some(server), Some(called)) = (server, called) {
                tool.connected = Some((server, called));
            }
            self.set_input(&mut tool, &args["Arguments"]);
        } else {
            match kind {
                "execute" => {
                    tool.name = "Run command".into();
                    tool.command_run = true;
                    tool.operation = Some("command".into());
                    if let Some(command) = args["CommandLine"].as_str() {
                        let (shell, script) = unwrap_shell(command);
                        self.set_command(&mut tool, &script, shell);
                    }
                    if let Some(cwd) = field(&args, "Cwd") {
                        fact(&mut tool, "Folder", cwd);
                    }
                }
                "read" => {
                    tool.name = "Read file".into();
                    tool.operation = Some("read".into());
                    tool.path = path(&args, update).or(tool.path);
                    if tool.path.as_deref().is_some_and(is_image_path) {
                        tool.name = "View image".into();
                        tool.operation = Some("viewImage".into());
                    }
                }
                // File bodies (`Content`, replacements) are never recorded as input.
                "edit" | "delete" | "move" => {
                    tool.name = if name == "write_file" {
                        "Write file"
                    } else {
                        "Edit file"
                    }
                    .into();
                    tool.operation = Some("edit".into());
                    tool.path = path(&args, update).or(tool.path);
                }
                "search" => {
                    tool.name = "Search files".into();
                    tool.operation = Some("grep".into());
                    tool.query = ["Query", "Pattern", "SearchPattern", "query", "pattern"]
                        .iter()
                        .find_map(|key| field(&args, key))
                        .or(tool.query);
                    tool.path = path(&args, update).or(tool.path);
                }
                "fetch" => {
                    tool.category = "search".into();
                    tool.name = "Open web page".into();
                    if let Some(link) = ["Url", "url", "URL"]
                        .iter()
                        .find_map(|key| args[key].as_str())
                        .and_then(|url| source(url, url))
                    {
                        tool.sources = vec![link];
                    }
                }
                // Other and unrecognized tools show the arguments they were sent.
                _ => {
                    if !name.is_empty() {
                        tool.name = name.clone();
                    } else if let Some(title) = field(update, "title") {
                        tool.name = title;
                    }
                    self.set_input(&mut tool, &args);
                }
            }
        }
        if let Some(summary) = summary {
            tool.detail = Some(summary);
        }
        if finished && previous.as_ref().is_none_or(|p| p.status == "running") {
            let mut output = CapturedOutput::new(&tool.id);
            let raw = &update["rawOutput"];
            let text = match raw.as_str() {
                Some(text) => text.to_string(),
                None if raw["output"].is_string() => raw["output"].as_str().unwrap().to_string(),
                None => update["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|block| block["content"]["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
            };
            output.exit_code = raw["exit_code"].as_i64();
            if tool.status == "error" {
                output.stderr = text;
            } else {
                output.stdout = text;
            }
            if tool.operation.as_deref() == Some("viewImage") {
                if let Some(path) = tool.path.clone() {
                    output.images = vec![ImageSource::File { path }];
                }
            }
            self.capture(&mut tool, output);
        }
        self.publish(tool, &mut out);
        out
    }
}

/// The file a call acts on: its own argument, else the first location Antigravity reports.
fn path(args: &Value, update: &Value) -> Option<String> {
    [
        "Path",
        "TargetFile",
        "AbsolutePath",
        "File",
        "SearchPath",
        "Directory",
    ]
    .iter()
    .find_map(|key| field(args, key))
    .or_else(|| field(&update["locations"][0], "path"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn commands_reads_writes_and_connected_tools_read_as_what_they_do() {
        let mut d = ToolDecoder::default();
        let running = d.acp(&json!({"sessionUpdate":"tool_call","toolCallId":"c1","name":"run_command","args":{"CommandLine":"powershell -ExecutionPolicy Bypass -File .\\make.ps1","WaitMsBeforeAsync":5000,"toolSummary":"Run the script"},"status":"in_progress","kind":"execute","title":"powershell"}));
        assert_eq!(running[0].status, "running");
        assert_eq!(running[0].name, "Run command");
        assert!(running[0].runs_command());
        assert_eq!(
            running[0].command(),
            Some("powershell -ExecutionPolicy Bypass -File .\\make.ps1")
        );
        assert_eq!(running[0].detail(), Some("Run the script"));
        let done = d.acp(&json!({"sessionUpdate":"tool_call_update","toolCallId":"c1","name":"run_command","args":{"CommandLine":"powershell -ExecutionPolicy Bypass -File .\\make.ps1"},"status":"completed","kind":"execute","rawOutput":{"output":"Command exited with code 0.\n\nCommand output:\nCreated\r\n","exit_code":0}}));
        assert_eq!(done[0].status, "complete");
        let outputs = d.take_outputs();
        assert_eq!(outputs.len(), 1);
        assert!(outputs[0].stdout.contains("Created"));
        assert_eq!(outputs[0].exit_code, Some(0));
        // An ended call never runs again.
        assert!(d
            .acp(
                &json!({"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"in_progress","kind":"execute"})
            )
            .is_empty());

        let read = d.acp(&json!({"sessionUpdate":"tool_call","toolCallId":"r1","name":"read_file","args":{"Path":"C:\\work\\notes.md"},"status":"in_progress","kind":"read","locations":[{"path":"C:\\work\\notes.md"}]}));
        assert_eq!(read[0].name, "Read file");
        assert_eq!(read[0].path.as_deref(), Some("C:\\work\\notes.md"));
        let image = d.acp(&json!({"sessionUpdate":"tool_call_update","toolCallId":"r2","name":"read_file","status":"completed","kind":"read","locations":[{"path":"C:\\work\\blue.png"}],"rawOutput":"Showing binary file of type image/png"}));
        assert_eq!(image[0].name, "View image");
        let outputs = d.take_outputs();
        assert_eq!(
            outputs[0].images,
            vec![ImageSource::File {
                path: "C:\\work\\blue.png".into()
            }]
        );

        // A file body is never recorded.
        let write = d.acp(&json!({"sessionUpdate":"tool_call","toolCallId":"w1","name":"write_file","args":{"Content":"SECRET BODY","Overwrite":true,"Path":"C:\\work\\a.py"},"status":"in_progress","kind":"edit"}));
        assert_eq!(write[0].name, "Write file");
        assert_eq!(write[0].path.as_deref(), Some("C:\\work\\a.py"));
        assert!(write[0].input.is_none());
        assert!(!serde_json::to_string(&write[0])
            .unwrap()
            .contains("SECRET BODY"));

        let connected = d.acp(&json!({"sessionUpdate":"tool_call","toolCallId":"m1","name":"call_mcp_tool","args":{"ServerName":"linear","ToolName":"list_issues","Arguments":{"team":"APO"}},"status":"in_progress","kind":"execute"}));
        assert_eq!(connected[0].name, "Connected tool: list_issues");
        assert_eq!(connected[0].connected(), Some(("linear", "list_issues")));
        assert!(connected[0].input.as_deref().unwrap().contains("APO"));
        assert!(!connected[0].runs_command());
    }

    #[test]
    fn calls_of_agent_studios_own_server_keep_their_arguments_out() {
        let mut d = ToolDecoder::default();
        for (call, value) in [
            (
                "e1",
                json!({"sessionUpdate":"tool_call","toolCallId":"e1","name":"mcp_agent_studio_send_files","args":{"files":["C:\\a.png"],"id":"red","toolSummary":"Show it"},"status":"in_progress","kind":"other"}),
            ),
            (
                "l1",
                json!({"sessionUpdate":"tool_call","toolCallId":"l1","name":"call_mcp_tool","args":{"ServerName":"agent_studio","ToolName":"send_files","Arguments":{"files":["C:\\a.png"],"id":"red"}},"status":"in_progress","kind":"execute"}),
            ),
        ] {
            let tools = d.acp(&value);
            assert_eq!(tools[0].id, format!("gemini:{call}"));
            assert_eq!(tools[0].name, "send_files");
            assert!(tools[0].input.is_none());
            assert!(tools[0].connected().is_none());
            let done = d.acp(&json!({"sessionUpdate":"tool_call_update","toolCallId":call,"name":value["name"],"args":value["args"],"status":"completed","kind":value["kind"],"rawOutput":"1 file is shown"}));
            assert_eq!(done[0].status, "complete");
        }
        assert!(d.take_outputs().is_empty());
    }
}
