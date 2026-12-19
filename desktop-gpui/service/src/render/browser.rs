//! Chromium's zero-delimited command stream. Generated code and all
//! function declarations are fixed at build time. Model bytes and format
//! travel exclusively as data arguments, never as script, files or URLs.
use super::{FAILED, INVALID, ResultOf, Value, json, launch};
use std::{
    io::{BufRead, BufReader, PipeReader, PipeWriter, Write},
    path::Path,
};

const MODEL: &str = include_str!(concat!(env!("OUT_DIR"), "/model.js"));
const PAGE: &str = r#"<!doctype html><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data: blob:; connect-src data: blob:; base-uri 'none'; form-action 'none'; frame-src 'none'; script-src 'none'; worker-src 'none'"><title>Model</title>"#;
const INIT: &str = "function(length) { this.bytes = new Uint8Array(length); this.at = 0; }";
const WRITE: &str = r#"function(data) {
    const chunk = atob(data);
    for (let i = 0; i < chunk.length; ++i) this.bytes[this.at++] = chunk.charCodeAt(i);
}"#;
const DRAW: &str = r#"async function(format) {
    if (this.at !== this.bytes.length) throw new Error('Incomplete model.');
    const result = await StudioModel.renderViews(this.bytes.buffer, format);
    this.views = result.views;
    return [result.renderer, result.views.length];
}"#;
const PICTURE: &str = "function(i) { return this.views[i]; }";

struct Browser {
    // Drop streams before reaping the child. The browser receives EOF on
    // every failure path, including a failed launch handshake.
    input: BufReader<PipeReader>,
    output: PipeWriter,
    _process: launch::Process,
    sequence: u64,
    session: Option<String>,
    object: String,
}

impl Browser {
    fn open(exe: &Path, directory: &Path) -> ResultOf<Self> {
        let (child, input, output) = launch::open(exe, directory)?;
        let mut browser = Self {
            input: BufReader::new(input),
            output,
            _process: child,
            sequence: 0,
            session: None,
            object: String::new(),
        };
        let target = browser.rpc("Target.createTarget", json!({"url":"about:blank"}))?;
        let session = browser.rpc(
            "Target.attachToTarget",
            json!({"targetId":target["targetId"],"flatten":true}),
        )?;
        browser.session = Some(session["sessionId"].as_str().ok_or(FAILED)?.to_owned());
        browser.rpc("Network.enable", json!({}))?;
        browser.rpc(
            "Network.setBlockedURLs",
            json!({"urls":["http:*","https:*","file:*","ftp:*","ws:*","wss:*","chrome:*"]}),
        )?;
        browser.rpc("Page.enable", json!({}))?;
        let frame = browser.rpc("Page.getFrameTree", json!({}))?;
        browser.rpc(
            "Page.setDocumentContent",
            json!({"frameId":frame["frameTree"]["frame"]["id"],"html":PAGE}),
        )?;
        browser.rpc(
            "Runtime.evaluate",
            json!({"expression":MODEL,"silent":true}),
        )?;
        let object = browser.rpc("Runtime.evaluate", json!({"expression":"({})"}))?;
        browser.object = object["result"]["objectId"]
            .as_str()
            .ok_or(FAILED)?
            .to_owned();
        Ok(browser)
    }

    fn rpc(&mut self, method: &'static str, params: Value) -> ResultOf<Value> {
        self.sequence += 1;
        let mut command = json!({"id":self.sequence,"method":method});
        command["params"] = params;
        if let Some(ref id) = self.session {
            command["sessionId"] = json!(id);
        }
        let mut message = serde_json::to_vec(&command).map_err(|_| FAILED)?;
        message.push(0);
        self.output.write_all(&message).map_err(|_| FAILED)?;
        loop {
            message.clear();
            if self.input.read_until(0, &mut message).map_err(|_| FAILED)? == 0
                || message.pop() != Some(0)
            {
                return Err(FAILED.into());
            }
            let mut reply: Value = serde_json::from_slice(&message).map_err(|_| FAILED)?;
            if reply["id"] == self.sequence {
                if reply.get("error").is_some() || reply["result"].get("exceptionDetails").is_some()
                {
                    return Err(FAILED.into());
                }
                return Ok(reply["result"].take());
            }
            match reply["method"].as_str().unwrap_or_default() {
                "Inspector.targetCrashed"
                | "Target.targetCrashed"
                | "Target.detachedFromTarget"
                | "Page.windowOpen" => return Err(FAILED.into()),
                "Page.frameNavigated" if reply["params"]["frame"]["url"] != "about:blank" => {
                    return Err(FAILED.into());
                }
                _ => {}
            }
        }
    }

    fn call(&mut self, body: &'static str, value: Value) -> ResultOf<Value> {
        let mut result = self.rpc(
            "Runtime.callFunctionOn",
            json!({
                "functionDeclaration":body,"objectId":self.object,
                "arguments":[{"value":value}],"silent":true,"returnByValue":true,"awaitPromise":true
            }),
        )?;
        Ok(result["result"]["value"].take())
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self
            .output
            .write_all(b"{\"id\":0,\"method\":\"Browser.close\"}\0");
    }
}

fn decoded_length(data: &str) -> ResultOf<usize> {
    if data.is_empty() || !data.len().is_multiple_of(4) || !data.is_ascii() {
        return Err(INVALID.into());
    }
    let padding = if data.ends_with("==") {
        2
    } else {
        usize::from(data.ends_with('='))
    };
    Ok(data.len() / 4 * 3 - padding)
}

pub(super) fn views(
    exe: &Path,
    directory: &Path,
    data: &str,
    format: Value,
) -> ResultOf<Vec<Value>> {
    let bytes = decoded_length(data)?;
    let mut browser = Browser::open(exe, directory)?;
    browser.call(INIT, json!(bytes))?;
    // Keep each pipe frame below Chromium's IPC message size. Continue
    // until the full original model has reached the typed array.
    for chunk in data.as_bytes().chunks(1024 * 1024) {
        browser.call(
            WRITE,
            json!(std::str::from_utf8(chunk).map_err(|_| INVALID)?),
        )?;
    }
    if browser.call(DRAW, format)? != json!([2, 8]) {
        return Err(FAILED.into());
    }
    let mut views = Vec::with_capacity(8);
    for i in 0..8 {
        let view = browser.call(PICTURE, json!(i))?;
        if view["width"] != 1600
            || view["height"] != 1600
            || !matches!(view["mediaType"].as_str(), Some("image/webp" | "image/png"))
            || view["bytes"].as_u64().is_none_or(|len| len == 0)
            || view["data"].as_str().is_none_or(str::is_empty)
        {
            return Err(FAILED.into());
        }
        views.push(view);
    }
    Ok(views)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Launch only with the dedicated service QA browser"]
    fn isolated_browser_accepts_complete_models_and_refuses_external_io() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        use std::net::TcpListener;
        let exe = std::env::var_os("STUDIO_RENDER_TEST").expect("explicit QA browser");
        let exe = Path::new(&exe);
        assert!(exe.is_absolute() && exe.is_file());
        let profile = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        {
            let mut browser = Browser::open(exe, profile.path()).expect("private pipe");
            let url = format!("http://{}/blocked", listener.local_addr().unwrap());
            let result=browser.call(
                "async function(url){try{await fetch(url);return 'network';}catch{return 'denied';}}",
                json!(url)).unwrap();
            assert_eq!(result, "denied");
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
            assert_eq!(
                browser
                    .call(
                        "async function(url){return (await fetch(url)).text()}",
                        json!("data:text/plain,texture")
                    )
                    .unwrap(),
                "texture"
            );
        }
        // Force multiple transport frames, including a partial final frame.
        let obj = format!(
            "{}\nv 0 0 0\nv 2 0 0\nv 0 3 0\nv 0.25 0.45 1.7\nf 1 3 2\nf 1 2 4\nf 1 4 3\nf 2 3 4\n",
            "# synthetic\n".repeat(120000)
        );
        let bytes = STANDARD.encode(obj);
        let folder = tempfile::tempdir().unwrap();
        let result = views(exe, folder.path(), &bytes, json!("obj")).expect("complete pictures");
        assert_eq!(result.len(), 8);
        let mut distinct = std::collections::HashSet::new();
        for image in result {
            let bytes = STANDARD.decode(image["data"].as_str().unwrap()).unwrap();
            assert_eq!(image["bytes"], bytes.len());
            if image["mediaType"] == "image/webp" {
                assert_eq!(&bytes[8..12], b"WEBP");
            }
            distinct.insert(bytes);
        }
        assert_eq!(distinct.len(), 8);
    }

    #[test]
    fn only_complete_base64_chunks_are_sized() {
        for (data, len) in [("YQ==", 1), ("YWI=", 2), ("YWJj", 3), ("YWJjZA==", 4)] {
            assert_eq!(decoded_length(data), Ok(len));
        }
        for item in ["", "xyz", "éé"] {
            assert!(decoded_length(item).is_err());
        }
    }
}
