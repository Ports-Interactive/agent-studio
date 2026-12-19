//! A child asks only for operations authorized by its own content. It never
//! supplies a command name, filesystem path, environment or parent run ID.
use crate::{Content, Key, Kind};
use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    Screen,
    Image,
    Model,
    ModelFile,
    ModelViews,
    KeepModelViews,
    Document,
    Table,
    File,
    Media,
}
impl Operation {
    pub fn command(self) -> &'static str {
        match self {
            Self::Screen => "manage_screen",
            Self::Image => "read_tool_output_image",
            Self::Model => "read_tool_output_model",
            Self::ModelFile => "read_tool_output_model_file",
            Self::ModelViews => "read_tool_output_model_views",
            Self::KeepModelViews => "store_tool_output_model_views",
            Self::Document => "read_tool_output_document",
            Self::Table => "read_tool_output_table",
            Self::File => "read_tool_output_file",
            Self::Media => "native_resource",
        }
    }
}

#[derive(Debug)]
pub struct Request {
    pub id: u64,
    pub key: Key,
    pub environment: String,
    pub operation: Operation,
    args: Value,
}
impl Request {
    pub fn command(&self) -> &'static str {
        self.operation.command()
    }
    pub fn args(&self) -> &Value {
        &self.args
    }
    pub fn into_args(self) -> Value {
        self.args
    }
}

#[derive(Debug)]
pub enum Action {
    /// Only an active, unobscured saved screen can request a chat.
    Chat {
        text: String,
        send: bool,
    },
    Copy {
        text: String,
    },
    /// The owner resolves this chat's connection and working folder.
    Run {
        shell: String,
        text: String,
    },
    Open {
        url: String,
    },
}

#[derive(Debug)]
pub(crate) enum Plan {
    Host {
        operation: Operation,
        environment: String,
        args: Value,
    },
    Window(Action),
}

impl Plan {
    pub(crate) fn event(self, id: u64, key: &Key) -> crate::Event {
        match self {
            Self::Host {
                operation,
                environment,
                args,
            } => crate::Event::Request(Request {
                id,
                key: key.clone(),
                environment,
                operation,
                args,
            }),
            Self::Window(action) => crate::Event::Action {
                key: key.clone(),
                id,
                action,
            },
        }
    }
}

#[derive(Debug)]
pub(crate) enum ResultShape {
    Plain,
    ScreenJobs,
    ScreenText,
    ScreenValue(String),
    ScreenSaved(String, Value, bool),
    Empty,
}

impl ResultShape {
    pub fn finish(self, content: &mut Content, mut result: Value) -> Result<Value, String> {
        match self {
            Self::Plain => Ok(result),
            Self::ScreenJobs if result["jobs"].is_array() => Ok(result["jobs"].take()),
            Self::ScreenText if result["text"].is_string() => Ok(result["text"].take()),
            Self::ScreenValue(key) if result["values"].is_object() => Ok(result["values"]
                .get_mut(&key)
                .map(Value::take)
                .unwrap_or_default()),
            Self::ScreenSaved(key, value, encoded) => {
                if let Content::Screen { values, .. } = content {
                    crate::screen_values::update(values, key, value, encoded)?;
                }
                Ok(Value::Null)
            }
            Self::Empty => Ok(Value::Null),
            _ => Err("Invalid screen response".into()),
        }
    }
}

pub(crate) fn web_url(url: &str) -> bool {
    !url.chars().any(|c| c.is_control() || c.is_whitespace())
        && Url::parse(url).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.username().is_empty()
                && url.password().is_none()
                && url.host_str().is_some()
        })
}

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "camelCase", deny_unknown_fields)]
enum Call {
    Start {
        action: Option<String>,
        command: Option<Value>,
        params: serde_json::Map<String, Value>,
        keep: bool,
    },
    Jobs {},
    Output {
        job: String,
        after: u64,
        wait: bool,
    },
    Stop {
        job: String,
    },
    Forget {
        job: String,
    },
    Mcp {
        server: String,
        tool: String,
        arguments: serde_json::Map<String, Value>,
        #[serde(rename = "where")]
        place: Option<String>,
        account: Option<String>,
    },
    Servers {
        #[serde(rename = "where")]
        place: Option<String>,
        account: Option<String>,
    },
    Ask {
        prompt: String,
        model: Option<String>,
        system: Option<String>,
    },
    Load {
        key: String,
    },
    Save {
        key: String,
        value: Value,
    },
    SaveEncoded {
        key: String,
        value: String,
    },
    Chat {
        text: String,
        send: bool,
    },
    Copy {
        text: String,
    },
    Run {
        shell: String,
        text: String,
    },
    Open {
        url: String,
    },
    Image {
        slot: usize,
    },
    Model {
        slot: usize,
    },
    ModelViews {
        slot: usize,
    },
    Document {
        slot: usize,
        head: Option<u64>,
    },
    Table {
        slot: usize,
        sheet: usize,
        start: usize,
        count: usize,
    },
    File {
        slot: usize,
    },
}

const INVALID: &str = "This page cannot make that request.";

pub(crate) fn plan(
    content: &Content,
    call: Value,
    visible: bool,
    local: Option<&str>,
) -> Result<(Plan, ResultShape), String> {
    use Call::*;
    use ResultShape::*;
    let call = serde_json::from_value::<Call>(call).map_err(|_| INVALID)?;
    // The trusted frame validates the operation and encodes a JSON field.
    // Keep normal saves on the original path, preserving the request shape.
    let call = if let SaveEncoded { key, value } = call {
        // A tree that fits the Value decoder alone may not fit when
        // nested in a job and a host request. A broad document can take
        // the same lossless path. This choice never limits saved data.
        if value
            .bytes()
            .filter(|b| matches!(b, b'[' | b'{'))
            .nth(39)
            .is_none()
            && let Ok(value) = serde_json::from_str(&value)
        {
            Save { key, value }
        } else {
            serde_json::from_str::<&serde_json::value::RawValue>(&value).map_err(|_| INVALID)?;
            SaveEncoded { key, value }
        }
    } else {
        call
    };
    match content {
        Content::Screen {
            environment,
            detail,
            ..
        } => {
            let (mut request, shape) = match call {
                Start {
                    action,
                    command,
                    params,
                    keep,
                } if action.is_some() != command.is_some() => (
                    json!({"op":"start","action":action,"command":command,"params":params,"keep":keep}),
                    Plain,
                ),
                Jobs {} => (json!({"op":"jobs"}), ScreenJobs),
                Output { job, after, wait } if crate::types::uuid(&job) => (
                    json!({"op":"output","job":job,"after":after,"wait":wait}),
                    Plain,
                ),
                Stop { job } if crate::types::uuid(&job) => (json!({"op":"stop","job":job}), Plain),
                Forget { job } if crate::types::uuid(&job) => {
                    (json!({"op":"forget","job":job}), Empty)
                }
                Mcp {
                    server,
                    tool,
                    arguments,
                    place,
                    account,
                } => (
                    json!({"op":"mcp","server":server,"tool":tool,"arguments":arguments,"where":place,"account":account}),
                    Plain,
                ),
                Servers { place, account } => {
                    (json!({"op":"tools","where":place,"account":account}), Plain)
                }
                Ask {
                    prompt,
                    model,
                    system,
                } => (
                    json!({"op":"ask","prompt":prompt,"model":model,"system":system}),
                    ScreenText,
                ),
                Load { key } => (json!({"op":"load"}), ScreenValue(key)),
                Save { key, value } => (
                    json!({"op":"save","key":key,"value":value}),
                    ScreenSaved(key, value, false),
                ),
                SaveEncoded { key, value } => (
                    json!({"op":"save","key":key,"value":value,"encoded":true}),
                    ScreenSaved(key, value.into(), true),
                ),
                Chat { text, send } if visible && !text.trim().is_empty() => {
                    return Ok((Plan::Window(Action::Chat { text, send }), Empty));
                }
                Copy { text } => return Ok((Plan::Window(Action::Copy { text }), Empty)),
                Open { url } if web_url(&url) => {
                    return Ok((Plan::Window(Action::Open { url }), Empty));
                }
                _ => return Err(INVALID.into()),
            };
            if let Some(map) = request.as_object_mut() {
                map.retain(|key, value| key == "value" || !value.is_null());
            }
            request["id"] = json!(detail.id);
            let mut args = Value::Object(Default::default());
            args["request"] = request;
            Ok((
                Plan::Host {
                    operation: Operation::Screen,
                    environment: environment.clone(),
                    args,
                },
                shape,
            ))
        }
        Content::Files {
            environment,
            group,
            selected,
            ..
        } => {
            let document = visible
                && group
                    .files
                    .get(*selected)
                    .is_some_and(|file| file.kind() == Kind::Document);
            let (slot, operation, mut fields) = match call {
                Image { slot } => (slot, Operation::Image, json!({})),
                Model { slot } => (slot, Operation::Model, json!({})),
                ModelViews { slot } => (slot, Operation::ModelViews, json!({})),
                Document { slot, head } => (slot, Operation::Document, json!({"head":head})),
                Table {
                    slot,
                    sheet,
                    start,
                    count,
                } => (
                    slot,
                    Operation::Table,
                    json!({"sheet":sheet,"start":start,"count":count}),
                ),
                File { slot } => (slot, Operation::File, json!({})),
                Copy { text } if document => {
                    return Ok((Plan::Window(Action::Copy { text }), Empty));
                }
                Run { shell, text }
                    if cfg!(windows)
                        && document
                        && local == Some(environment.as_str())
                        && matches!(shell.as_str(), "posix" | "powershell" | "cmd")
                        && !text.trim().is_empty() =>
                {
                    return Ok((Plan::Window(Action::Run { shell, text }), Plain));
                }
                Open { url } if document && web_url(&url) => {
                    return Ok((Plan::Window(Action::Open { url }), Empty));
                }
                _ => return Err(INVALID.into()),
            };
            let file = group.files.get(slot).ok_or(INVALID)?;
            match (file.kind(), operation) {
                (Kind::Image, Operation::Image)
                | (Kind::Model, Operation::Model | Operation::ModelViews)
                | (Kind::Table, Operation::Table)
                | (Kind::Document, Operation::Document)
                | (Kind::Video | Kind::Audio, Operation::File) => {}
                _ => return Err(INVALID.into()),
            }
            fields["runId"] = json!(group.run_id);
            fields["toolId"] = json!(group.tool_id);
            fields["index"] = json!(file.index);
            Ok((
                Plan::Host {
                    operation,
                    environment: environment.clone(),
                    args: fields,
                },
                Plain,
            ))
        }
        _ => Err(INVALID.into()),
    }
}

#[cfg(windows)]
pub(crate) fn rendered(
    model: &crate::types::RenderModel,
    environment: &str,
    renderer: u32,
    views: Vec<Value>,
) -> Result<(Plan, Value), String> {
    if renderer != 2 || views.len() != 8 {
        return Err("Invalid model views.".into());
    }
    let mut images = Vec::with_capacity(views.len());
    for view in &views {
        if !matches!(view["mediaType"].as_str(), Some("image/webp" | "image/png"))
            || !["width", "height", "bytes"]
                .iter()
                .all(|name| view[*name].as_u64().is_some_and(|n| n > 0))
        {
            return Err("Invalid model view.".into());
        }
        images.push(
            view["data"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or("Missing model image.")?,
        );
    }
    let args = json!({"runId":model.run_id,"toolId":model.tool_id,"index":model.index,"renderer":renderer,"views":images});
    let mut result = Value::Object(Default::default());
    result["views"] = Value::Array(views);
    Ok((
        Plan::Host {
            operation: Operation::KeepModelViews,
            environment: environment.to_owned(),
            args,
        },
        result,
    ))
}

#[cfg(windows)]
pub(crate) fn media(
    content: &Content,
    local: Option<&str>,
    slot: usize,
    range: Option<String>,
) -> Result<Plan, String> {
    if let Content::Render { environment, model } = content
        && Some(environment.as_str()) == local
        && slot == 0
    {
        return Ok(Plan::Host {
            operation: Operation::ModelFile,
            environment: environment.clone(),
            args: json!({"runId":model.run_id,"toolId":model.tool_id,"index":model.index}),
        });
    }
    let Content::Files {
        group, environment, ..
    } = content
    else {
        return Err(INVALID.into());
    };
    if Some(environment.as_str()) != local {
        return Err(INVALID.into());
    }
    let file = group.files.get(slot).ok_or(INVALID)?;
    if file.kind() == Kind::Model {
        return Ok(Plan::Host {
            operation: Operation::ModelFile,
            environment: environment.clone(),
            args: json!({"runId":group.run_id,"toolId":group.tool_id,"index":file.index}),
        });
    }
    if !matches!(file.kind(), Kind::Audio | Kind::Video | Kind::Image) {
        return Err(INVALID.into());
    }
    let tool: String = url::form_urlencoded::byte_serialize(group.tool_id.as_bytes())
        .collect::<String>()
        .replace('+', "%20");
    let prefix = if file.kind() == Kind::Image {
        "image/"
    } else {
        ""
    };
    let path = format!("/{prefix}{}/{}/{}", group.run_id, file.index, tool);
    let args = json!({"scheme":"studio-file","path":path,"range":range});
    Ok(Plan::Host {
        operation: Operation::Media,
        environment: environment.to_owned(),
        args,
    })
}

#[cfg(test)]
mod tests;
