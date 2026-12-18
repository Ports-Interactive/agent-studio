//! The replicated portion of v3. Never serialize a host installation, preferences, drafts,
//! connection diagnostics or profile details as a side effect of syncing a chat.
use crate::{Error, Result, transport::verify_id};
use serde_json::{Value, json};
use std::collections::HashSet;

pub(crate) fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub(crate) fn id(v: &Value) -> Result<&str> {
    let id = v["id"].as_str().ok_or(Error::InvalidId)?;
    verify_id(id)?;
    Ok(id)
}

fn required(v: &Value, names: &[&str]) -> Result<()> {
    if names.iter().all(|k| v[k].is_string()) {
        Ok(())
    } else {
        Err(Error::InvalidRequest)
    }
}

pub(crate) fn fields(v: &mut Value, names: &[&str]) -> Result<()> {
    let map = v.as_object_mut().ok_or(Error::InvalidRequest)?;
    map.retain(|k, _| names.contains(&k.as_str()));
    Ok(())
}

pub(crate) fn location(v: &mut Value) -> Result<()> {
    fields(
        v,
        &[
            "computerId",
            "environmentId",
            "executionEnvironmentId",
            "path",
        ],
    )?;
    required(v, &["computerId", "environmentId", "path"])?;
    for k in ["computerId", "environmentId", "executionEnvironmentId"] {
        if let Some(id) = v.get(k) {
            verify_id(id.as_str().ok_or(Error::InvalidId)?)?;
        }
    }
    Ok(())
}

pub(crate) fn settings(v: &mut Value) -> Result<()> {
    fields(
        v,
        &[
            "fastMode",
            "fallbackModel",
            "maxThinkingTokens",
            "outputSchema",
            "planMode",
            "autoCompactTokens",
            "persistent",
            "connectionId",
            "provider",
            "model",
            "reasoning",
            "instructions",
        ],
    )?;
    required(v, &["provider", "model", "reasoning", "instructions"])?;
    if !matches!(v["provider"].as_str(), Some("claude" | "codex" | "gemini"))
        || !matches!(
            v["reasoning"].as_str(),
            Some("" | "none" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max" | "ultra")
        )
    {
        return Err(Error::InvalidRequest);
    }
    if let Some(id) = v.get("connectionId") {
        verify_id(id.as_str().ok_or(Error::InvalidId)?)?;
    }
    Ok(())
}

fn messages(list: &mut Value) -> Result<()> {
    let mut ids = HashSet::new();
    for message in list.as_array_mut().ok_or(Error::InvalidRequest)? {
        fields(
            message,
            &[
                "id",
                "role",
                "blocks",
                "images",
                "skills",
                "mentions",
                "status",
                "createdAt",
                "error",
                "usage",
                "rerouted",
                "goal",
                "accountUsage",
                "promptTokensEstimate",
                "durationMs",
                "timeSpent",
                "settings",
                "modelName",
                "authorName",
                "executionLabel",
                "runId",
                "plan",
                "proposedPlans",
                "visualizations",
                "artifacts",
                "publishedArtifacts",
                "sentFiles",
                "extraSentFiles",
                "laterSentFiles",
                "screens",
                "questions",
                "elicitations",
                "steering",
                "steeringPlaces",
                "compact",
                "compactions",
                "fileChanges",
                "filesUndone",
                "workflow",
                "workflowDefinition",
                "nativeWorkflows",
                "backgroundWait",
                "interim",
                "resting",
                "tookOver",
                "usageLimit",
                "autoContinue",
                "sentBy",
                "idleCompact",
                "fromChat",
                "fromWork",
            ],
        )?;
        if !ids.insert(id(message)?.to_owned())
            || !message["createdAt"].is_string()
            || !matches!(message["role"].as_str(), Some("assistant" | "user"))
            || !matches!(
                message["status"].as_str(),
                Some("running" | "complete" | "error" | "cancelled")
            )
        {
            return Err(Error::InvalidRequest);
        }
        if let Some(s) = message.get_mut("settings") {
            settings(s)?;
        }
        if let Some(run) = message.get("runId") {
            verify_id(run.as_str().ok_or(Error::InvalidId)?)?;
        }
        for k in [
            "steering",
            "elicitations",
            "sentFiles",
            "extraSentFiles",
            "laterSentFiles",
        ] {
            if array(&message[k])
                .iter()
                .any(|a| message["role"] != "assistant" || a["runId"] != message["runId"])
            {
                return Err(Error::InvalidRequest);
            }
        }
        if let Some(u) = message.get("accountUsage")
            && (message["role"] != "assistant" || u["runId"] != message["runId"])
        {
            return Err(Error::InvalidRequest);
        }
        for block in message["blocks"]
            .as_array_mut()
            .ok_or(Error::InvalidRequest)?
        {
            match block["type"].as_str() {
                Some("markdown") => {
                    required(block, &["text"])?;
                    fields(block, &["type", "text"])?;
                }
                Some("activity") => {
                    required(block, &["text"])?;
                    fields(block, &["type", "text", "tool", "progress", "order"])?;
                }
                Some("reasoning") => {}
                _ => return Err(Error::InvalidRequest),
            }
        }
    }
    Ok(())
}

pub(crate) fn chat(mut chat: Value) -> Result<Value> {
    fields(
        &mut chat,
        &[
            "id",
            "forked",
            "forkedFrom",
            "location",
            "worktree",
            "archived",
            "settings",
            "title",
            "titleStatus",
            "titleSource",
            "createdAt",
            "updatedAt",
            "messages",
            "historyRevision",
            "rewind",
        ],
    )?;
    id(&chat)?;
    required(&chat, &["title", "createdAt", "updatedAt"])?;
    settings(&mut chat["settings"])?;
    if let Some(v) = chat.get_mut("location") {
        location(v)?;
    }
    messages(&mut chat["messages"])?;
    if let Some(v) = chat.get_mut("rewind") {
        fields(v, &["removed", "createdAt"])?;
        required(v, &["createdAt"])?;
        messages(&mut v["removed"])?;
    }
    Ok(chat)
}

pub(crate) const FLEET: [&str; 4] = ["computers", "environments", "accounts", "connections"];
pub(crate) const META: [&str; 14] = [
    "fleet",
    "workflows",
    "inputTemplates",
    "claudeInstructions",
    "codexInstructions",
    "autoCompactDefaults",
    "appSessions",
    "folderIcons",
    "accountColors",
    "snoozes",
    "pins",
    "sidebarOrder",
    "comparisons",
    "queuedMessages",
];

pub(crate) fn empty() -> Value {
    json!({"fleet":{"computers":[],"environments":[],"accounts":[],"connections":[]}})
}

pub(crate) fn meta(mut meta: Value) -> Result<Value> {
    fields(&mut meta, &META)?;
    let fleet = &mut meta["fleet"];
    fields(fleet, &FLEET)?;
    for (k, allow) in [
        ("computers", &["id", "name"][..]),
        (
            "environments",
            &[
                "id",
                "computerId",
                "name",
                "platform",
                "distribution",
                "discoveredOn",
            ][..],
        ),
        ("accounts", &["id", "name", "provider", "purpose"][..]),
        (
            "connections",
            &[
                "id",
                "environmentId",
                "accountId",
                "profile",
                "sharedContextConnectionId",
                "sharedContext",
                "fromTerminalLogin",
            ][..],
        ),
    ] {
        let mut ids = HashSet::new();
        for row in fleet[k].as_array_mut().ok_or(Error::InvalidRequest)? {
            fields(row, allow)?;
            if !ids.insert(id(row)?.to_owned()) {
                return Err(Error::InvalidRequest);
            }
            for key in [
                "computerId",
                "accountId",
                "environmentId",
                "sharedContextConnectionId",
                "discoveredOn",
            ] {
                if let Some(value) = row.get(key) {
                    verify_id(value.as_str().ok_or(Error::InvalidId)?)?;
                }
            }
            match k {
                "computers" => required(row, &["name"])?,
                "environments" => required(row, &["name", "computerId", "platform"])?,
                "accounts" => required(row, &["name", "provider", "purpose"])?,
                "connections" => required(row, &["environmentId", "accountId", "profile"])?,
                _ => unreachable!(),
            }
        }
    }
    for k in [
        "workflows",
        "inputTemplates",
        "appSessions",
        "folderIcons",
        "accountColors",
        "snoozes",
        "pins",
        "comparisons",
        "queuedMessages",
    ] {
        if meta.get(k).is_some_and(|list| !list.is_array()) {
            return Err(Error::InvalidRequest);
        }
    }
    if let Some(queue) = meta.get_mut("queuedMessages").and_then(Value::as_array_mut) {
        for row in queue {
            fields(
                row,
                &[
                    "id",
                    "conversationId",
                    "text",
                    "images",
                    "skills",
                    "mentions",
                    "mentionConnectionId",
                    "from",
                    "at",
                    "held",
                ],
            )?;
            id(row)?;
        }
    }
    Ok(meta)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sync_only_carries_private_workspace_fields() {
        let id = uuid::Uuid::new_v4().to_string();
        let mut v = empty();
        v["fleet"]["computers"] = json!([{"id":id,"name":"Host","profileDetails":{}}]);
        v["fleet"]["accounts"] =
            json!([{"id":id,"name":"Studio","provider":"codex","purpose":"work","diagnostics":{}}]);
        v["preferences"] = json!({});
        v["installation"] = json!({});
        v["drafts"] = json!([]);
        v["conversations"] = json!([]);
        let v = meta(v).unwrap();
        assert_eq!(v.as_object().unwrap().len(), 1);
        assert_eq!(v["fleet"]["computers"][0], json!({"id":id,"name":"Host"}));
        assert_eq!(v["fleet"]["accounts"][0].as_object().unwrap().len(), 4);
    }
}
