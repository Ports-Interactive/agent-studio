use super::*;

pub fn plugin(lab: &Lab, args: &[String]) {
    let action = &args[1];
    lab.note(&format!("plugin/{action}"));
    if action == "list" {
        send(json!([
            {"id":"notes@builtin","displayName":"Quick notes","version":"1.0.0","scope":"user",
                "defaultEnabled":true,"enabled":!lab.has("builtin-off")},
            {"id":PLUGIN,"version":"2.4.1","enabled":!lab.has("disabled"),"scope":"user"}
        ]));
        return;
    }
    if args[2] == "notes@builtin" {
        match action.as_str() {
            "details" => println!("Skills (1)"),
            "disable" | "enable" => {
                assert!(args.windows(2).any(|pair| pair == ["--scope", "user"]));
                lab.set("builtin-off", action == "disable");
                send(json!({}));
            }
            _ => std::process::exit(2),
        }
        return;
    }
    assert_eq!(args[2], PLUGIN);
    match action.as_str() {
        "details" => println!("Skills (2)\nHooks (1)\nAgents (1)"),
        "enable" | "disable" => {
            lab.set("disabled", action == "disable");
            send(json!({}))
        }
        "eval" => {
            assert!(args.iter().any(|v| v == "--no-publish"));
            assert!(args.iter().any(|v| v == "--trust-plugin"));
            assert!(
                args.windows(2).any(|pair| pair[0] == "--max-cost-usd"
                    && pair[1].parse::<f64>().is_ok_and(|v| v > 0.0))
            );
            send(json!({"passed":true}));
        }
        _ => std::process::exit(2),
    }
}

pub fn serve(lab: &Lab) {
    let guidance = lab.seed("CLAUDE.md", "Follow project release guidelines.\n");
    let memory = lab.seed("memory/MEMORY.md", "- Release preferences\n");
    for value in incoming() {
        let r = &value["request"];
        let Some(method) = r["subtype"].as_str() else {
            continue;
        };
        lab.note(method);
        let mut failed = false;
        let result = match method {
            "initialize" => {
                json!({"models":[{"value":"default","resolvedModel":"claude-opus-5"},{"value":"opus","resolvedModel":"claude-opus-5"}],"commands":[{"name":"review","description":"Review changes","argumentHint":"path"}]})
            }
            "get_context_usage" => {
                json!({"model":"claude-opus-5","rawMaxTokens":400000,"maxTokens":400000,"memoryFiles":[{"path":guidance,"type":"User"},{"path":memory,"type":"AutoMem"}]})
            }
            "get_usage" => {
                json!({"rate_limits":{"five_hour":{"utilization":14.5,"resets_at":"2030-01-01T00:00:00Z"}}})
            }
            "mcp_status" => {
                json!({"mcpServers":[{"name":DOCS,"scope":"user","status":if lab.has("connected"){"connected"}else{"needs-auth"}}]})
            }
            "mcp_authenticate" => {
                assert_eq!(r["serverName"], DOCS);
                json!({"authUrl":START,"callbackExpected":true})
            }
            "mcp_oauth_callback_url" => {
                if r["callbackUrl"] == "http://localhost:1234/callback?code=fixture" {
                    lab.set("connected", true)
                } else {
                    failed = true
                }
                json!({})
            }
            "mcp_reconnect" | "set_model" => json!({}),
            _ => {
                failed = true;
                json!({})
            }
        };
        send(
            json!({"type":"control_response","response":{"subtype":if failed{"error"}else{"success"},"request_id":value["request_id"],"response":result}}),
        );
    }
}
