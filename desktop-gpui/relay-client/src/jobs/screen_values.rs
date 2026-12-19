//! The 1.x relay stores screen submissions and loaded values as ordinary
//! JSON. A deeply nested value crosses the internal GPUI and helper
//! channels as text. Normalize only those two operations here, never an
//! arbitrary tool response or job. The common polling path decodes once.
use super::{Error, Job, Result};
use crate::transport::Response;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json, value::RawValue};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Save<'a> {
    environment_id: String,
    #[serde(borrow)]
    request: Request<'a>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Request<'a> {
    op: String,
    id: String,
    key: String,
    #[serde(borrow)]
    value: &'a RawValue,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Values<'a> {
    #[serde(borrow)]
    values: &'a RawValue,
}

#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum Arguments<'a> {
    Plain(&'a Value),
    Data(Save<'a>),
}
impl<'a> Arguments<'a> {
    pub(super) fn new(method: &str, args: &'a Value) -> Result<Self> {
        let request = &args["request"];
        if method != "screens" || request["op"] != "save" || request.get("encoded").is_none() {
            return Ok(Self::Plain(args));
        }
        if request["encoded"] != true
            || args.as_object().map(|map| map.len()) != Some(2)
            || request.as_object().map(|map| map.len()) != Some(5)
        {
            return Err(Error::InvalidRequest);
        }
        let field = |item: &'a Value| item.as_str().ok_or(Error::InvalidRequest);
        let value =
            serde_json::from_str(field(&request["value"])?).map_err(|_| Error::InvalidRequest)?;
        Ok(Self::Data(Save {
            environment_id: field(&args["environmentId"])?.to_owned(),
            request: Request {
                op: "save".into(),
                id: field(&request["id"])?.to_owned(),
                key: field(&request["key"])?.to_owned(),
                value,
            },
        }))
    }
}

#[cfg(not(target_family = "wasm"))]
#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum Output<'a> {
    Plain(&'a Value),
    Data { values: &'a RawValue },
}
#[cfg(not(target_family = "wasm"))]
pub(super) fn result(job: &Job) -> Result<Option<Output<'_>>> {
    let Some(value) = job.result.as_ref() else {
        return Ok(None);
    };
    if job.method == "screens"
        && job.args["request"]["op"] == "load"
        && let Some(text) = value["values"].as_str()
    {
        let values: &RawValue = serde_json::from_str(text).map_err(|_| Error::InvalidRequest)?;
        if !values.get().starts_with('{') || value.as_object().map(|m| m.len()) != Some(1) {
            return Err(Error::InvalidRequest);
        }
        return Ok(Some(Output::Data { values }));
    }
    Ok(Some(Output::Plain(value)))
}

// The internal codec flag and pre-encoded reply cannot be supplied
// over the wire. Both may be produced below from validated JSON.
fn ordinary(job: Job) -> Result<Job> {
    if job.method == "screens"
        && (job.args["request"].get("encoded").is_some()
            || job.args["request"]["op"] == "load"
                && job.result.as_ref().is_some_and(|r| r["values"].is_string()))
    {
        Err(Error::InvalidResponse)
    } else {
        Ok(job)
    }
}

impl Job<Box<RawValue>> {
    fn unpack(self) -> Result<Job> {
        let args = self.args.get();
        let args = if self.method == "screens"
            && let Ok(save) = serde_json::from_str::<Save>(args)
            && save.request.op == "save"
        {
            json!({
                "environmentId": save.environment_id,
                "request": {
                    "op":"save", "id":save.request.id, "key":save.request.key,
                    "value":save.request.value.get(), "encoded":true,
                }
            })
        } else {
            let plain: Value = serde_json::from_str(args).map_err(|_| Error::InvalidResponse)?;
            if self.method == "screens" && plain["request"].get("encoded").is_some() {
                return Err(Error::InvalidResponse);
            }
            plain
        };
        let result = match self.result {
            Some(raw) if self.method == "screens" && args["request"]["op"] == "load" => {
                let body = serde_json::from_str::<Values>(raw.get())
                    .map_err(|_| Error::InvalidResponse)?;
                if !body.values.get().starts_with('{') {
                    return Err(Error::InvalidResponse);
                }
                Some(json!({"values": body.values.get()}))
            }
            Some(raw) => Some(serde_json::from_str(raw.get()).map_err(|_| Error::InvalidResponse)?),
            None => None,
        };
        Ok(Job {
            args,
            result,
            id: self.id,
            method: self.method,
            status: self.status,
            source: self.source,
            target: self.target,
            events: self.events,
            error: self.error,
            cancel: self.cancel,
        })
    }
}

impl Response {
    pub(super) fn one_job(&self) -> Result<Job> {
        match self.json() {
            Ok(job) => ordinary(job),
            Err(_) => self.json::<Job<Box<RawValue>>>()?.unpack(),
        }
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn jobs(&self) -> Result<Vec<Job>> {
        match self.json::<Vec<Job>>() {
            Ok(rows) => rows.into_iter().map(ordinary).collect(),
            Err(_) => self
                .json::<Vec<Job<Box<RawValue>>>>()?
                .into_iter()
                .map(Job::unpack)
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(method: &str, args: &str, result: &str) -> String {
        format!(
            r#"{{"method":"{method}","id":"job","source":"one","target":"two","args":{args},"status":"running","cancel":false,"events":[],"result":{result}}}"#
        )
    }
    fn frame(text: &str) -> Response {
        Response {
            status: 200,
            bytes: text.as_bytes().to_vec(),
        }
    }

    #[test]
    fn raw_saved_value_reenters_the_original_job_schema_with_no_private_fields() {
        let text = format!("{}42{}", "[".repeat(8192), "]".repeat(8192));
        let args = json!({"environmentId":"host","request":{"op":"save","id":"screen","key":"x\"\n","encoded":true,"value":text}});
        let wire = serde_json::to_string(&Arguments::new("screens", &args).unwrap()).unwrap();
        let expected = format!(
            r#"{{"environmentId":"host","request":{{"op":"save","id":"screen","key":"x\"\n","value":{text}}}}}"#
        );
        assert_eq!(wire, expected);
        let raw = reply("screens", &wire, "null");
        let forged = reply("screens", &args.to_string(), "null");
        assert!(frame(&forged).one_job().is_err());
        #[cfg(not(target_family = "wasm"))]
        {
            assert!(frame(&format!("[{forged}]")).jobs().is_err());
            assert!(frame(&format!("[{raw},{forged}]")).jobs().is_err());
        }
        let decoded = frame(&raw).one_job().unwrap();
        assert_eq!(decoded.args, args);
        assert!(decoded.result.is_none());
        assert!(frame(&reply("run", &wire, "null")).one_job().is_err());
        assert!(
            frame(&reply("screens", &wire.replace("save", "command"), "null"))
                .one_job()
                .is_err()
        );

        #[cfg(not(target_family = "wasm"))]
        {
            let ordinary = reply(
                "account",
                r#"{"connectionId":"agent"}"#,
                r#"{"ready":true}"#,
            );
            let list = frame(&format!("[{ordinary},{raw}]")).jobs().unwrap();
            assert_eq!(list.len(), 2);
            assert_eq!(list[0].args["connectionId"], "agent");
            assert_eq!(list[0].result.as_ref().unwrap()["ready"], true);
            assert_eq!(list[1].args, args);
        }

        for invalid in [
            Value::Null,
            json!(text.replace("42]", "42,]")),
            json!(format!("{text}[]")),
        ] {
            let mut bad = args.clone();
            bad["request"]["value"] = invalid;
            assert!(Arguments::new("screens", &bad).is_err());
        }
        let mut bad = args.clone();
        bad["request"]["unrecognized"] = json!(true);
        assert!(Arguments::new("screens", &bad).is_err());
        assert!(frame(&raw.replace("42]", "42,]")).one_job().is_err());
        let literal = json!({"environmentId":"host","request":{"op":"save","id":"screen","key":"a","value":"true"}});
        assert_eq!(
            serde_json::to_value(Arguments::new("screens", &literal).unwrap()).unwrap(),
            literal
        );
        assert_eq!(
            serde_json::to_value(Arguments::new("other", &args).unwrap()).unwrap(),
            args
        );
    }

    #[test]
    fn deep_result_is_unwrapped_only_for_load_on_this_host() {
        let text = format!("{}true{}", "[".repeat(8192), "]".repeat(8192));
        let args = r#"{"environmentId":"host","request":{"op":"load","id":"screen"}}"#;
        let object = format!(r#"{{"tree":{text},"name":"Paris"}}"#);
        let output = format!(r#"{{"values":{object}}}"#);
        let raw = reply("screens", args, &output);
        let job = frame(&raw).one_job().unwrap();
        assert_eq!(job.result.as_ref().unwrap()["values"], object);
        assert!(
            frame(&reply("screens", args, r#"{"values":"{}"}"#))
                .one_job()
                .is_err()
        );
        assert!(frame(&raw.replace("load", "mcp")).one_job().is_err());
        assert!(frame(&raw.replace("true]", "true,]")).one_job().is_err());
        assert!(frame(&raw.replace(&object, &text)).one_job().is_err());
        #[cfg(not(target_family = "wasm"))]
        {
            assert_eq!(
                serde_json::to_string(&result(&job).unwrap()).unwrap(),
                output
            );
            let mut other = job.clone();
            other.args["request"]["op"] = json!("mcp");
            assert_eq!(
                serde_json::to_value(result(&other).unwrap()).unwrap()["values"],
                object
            );
            for bad in [json!("[]"), json!(format!("{object}[]"))] {
                let mut bad_job = job.clone();
                bad_job.result = Some(json!({"values":bad}));
                assert!(result(&bad_job).is_err());
            }
        }
    }
}
