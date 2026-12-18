//! The local origin serves a closed set of build-time bytes. A local media
//! request carries the random viewer nonce and a file position, never a path.
use crate::core::{Command, Feedback, Session};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;
use wry::{
    RequestAsyncResponder,
    http::{Request, Response, StatusCode},
};

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

pub(crate) struct Stream(Option<RequestAsyncResponder>);
impl Stream {
    pub(crate) fn finish(mut self, result: Result<Value, String>) {
        if let Ok(data) = result
            && let Some(response) = media_response(data)
            && let Some(responder) = self.0.take()
        {
            responder.respond(response);
        }
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        if let Some(responder) = self.0.take() {
            responder.respond(empty(StatusCode::GONE));
        }
    }
}

fn empty(status: StatusCode) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header("Cache-Control", "no-store")
        .body(vec![])
        .unwrap()
}

fn media_response(data: Value) -> Option<Response<Vec<u8>>> {
    if let Value::String(encoded) = data {
        // Local model bytes arrive from studio-host, then go directly to the
        // WebView network stack so JavaScript never sees a base64 copy.
        let bytes = STANDARD.decode(encoded).ok()?;
        return Response::builder()
            .header("Content-Type", "application/octet-stream")
            .header("Content-Length", bytes.len())
            .header("Cache-Control", "no-store")
            .header("Access-Control-Allow-Origin", "null")
            .header("X-Content-Type-Options", "nosniff")
            .header("Content-Security-Policy", "default-src 'none'; sandbox")
            .body(bytes)
            .ok();
    }
    let status: u16 = data["status"].as_u64()?.try_into().ok()?;
    if !matches!(status, 200 | 206 | 404 | 416) {
        return None;
    }
    let body = STANDARD.decode(data["body"].as_str()?).ok()?;
    let mut response = Response::builder()
        .status(status)
        .header("Cache-Control", "no-store")
        .header("Content-Security-Policy", "default-src 'none'; sandbox")
        .header("X-Content-Type-Options", "nosniff");
    if status == 200 || status == 206 {
        let mime = data["headers"]["content-type"].as_str()?;
        if !mime.starts_with("audio/")
            && !mime.starts_with("video/")
            && !matches!(
                mime,
                "image/png" | "image/webp" | "image/jpeg" | "image/gif"
            )
        {
            return None;
        }
        response = response.header("Content-Type", mime);
    }
    for name in ["accept-ranges", "content-range"] {
        if let Some(value) = data["headers"][name].as_str() {
            response = response.header(name, value);
        }
    }
    response
        .header("Content-Length", body.len())
        .body(body)
        .ok()
}

fn media_slot(path: &str, nonce: &str) -> Option<usize> {
    let (token, slot) = path.strip_prefix("/media/")?.split_once('/')?;
    if token != nonce || !slot.bytes().all(|v| v.is_ascii_digit()) {
        return None;
    }
    slot.parse().ok()
}

pub(super) fn serve(
    submit: &Feedback,
    session: &Session,
    request: Request<Vec<u8>>,
    respond: RequestAsyncResponder,
) {
    let uri = request.uri();
    if request.method() != "GET"
        || uri.scheme_str() != Some("studio-surface")
        || uri.authority().map(|a| a.as_str()) != Some("localhost")
        || uri.query().is_some()
    {
        return respond.respond(empty(StatusCode::FORBIDDEN));
    }
    if let Some((body, mime, csp)) = asset(uri.path()) {
        let mut response=Response::builder()
            .header("Content-Type",mime)
            .header("Content-Length",body.len())
            .header("Cache-Control","no-store")
            .header("Referrer-Policy","no-referrer")
            .header("X-Content-Type-Options","nosniff")
            .header("Permissions-Policy","camera=(), microphone=(), geolocation=(), payment=(), usb=(), clipboard-read=(), clipboard-write=()");
        if !csp.is_empty() {
            response = response.header("Content-Security-Policy", csp);
        }
        respond.respond(response.body(body).unwrap());
    } else if let Some(slot) = media_slot(uri.path(), &session.token) {
        let range = request
            .headers()
            .get("range")
            .and_then(|s| s.to_str().ok())
            .map(str::to_owned);
        let _ = submit.send(Command::Media(
            session.clone(),
            slot,
            range,
            Stream(Some(respond)),
        ));
    } else {
        respond.respond(empty(StatusCode::NOT_FOUND));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn assets_include_only_trusted_code_and_both_sandbox_policies() {
        for file in [
            "/surface-viewer.html",
            "/surface-page.html",
            "/surface-preview.html",
        ] {
            let (body, mime, csp) = asset(file).unwrap();
            assert!(mime.starts_with("text/html"));
            assert!(csp.contains("sandbox allow-scripts"));
            assert!(csp.contains("default-src 'none'"));
            assert!(!csp.contains("allow-same-origin"));
            assert!(
                std::str::from_utf8(body)
                    .unwrap()
                    .contains("Content-Security-Policy")
            );
        }
        assert!(asset("/../secret").is_none());
        assert!(asset("/media/0").is_none());
        assert!(media_slot("/media/abc/0", "abc") == Some(0));
        for path in [
            "/media/xyz/0",
            "/media/0",
            "/media/abc/../7",
            "/media/abc/+1",
            "/media/abc/",
        ] {
            assert!(media_slot(path, "abc").is_none());
        }
    }

    #[test]
    fn media_copies_only_range_headers_and_safe_mime_types() {
        let mut input = json!({"body":"AQID","status":206,"headers":{
            "content-range":"bytes 2-4/6","content-length":"6","content-type":"audio/mp4",
            "set-cookie":"unexpected","location":"https://example.invalid/"
        }});
        let response = media_response(input.clone()).unwrap();
        assert_eq!(response.status(), 206);
        assert_eq!(response.body(), &[1, 2, 3]);
        assert_eq!(response.headers()["content-length"], "3");
        assert_eq!(response.headers()["content-range"], "bytes 2-4/6");
        assert!(!response.headers().contains_key("set-cookie"));
        assert!(!response.headers().contains_key("location"));
        input["headers"]["content-type"] = json!("text/html");
        assert!(media_response(input.clone()).is_none());
        input["status"] = json!(302);
        assert!(media_response(input).is_none());
    }
}
