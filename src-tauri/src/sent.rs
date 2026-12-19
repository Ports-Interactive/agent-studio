//! What a window's call sent, taken out of Tauri's request: its arguments as the core reads them
//! (core/src/sent.rs), and the bytes of an image.
pub use agent_studio_core::sent::Sent;
use serde_json::Value;
use tauri::ipc::InvokeBody;

/// Takes the arguments out of a request, before its command first waits. Once Tauri has moved
/// the page's calls to `postMessage`, which carries only JSON, bytes arrive as an array of
/// numbers (calls.rs).
pub fn of(body: &InvokeBody) -> Sent {
    match body {
        InvokeBody::Raw(bytes) => Sent::Bytes(bytes.clone()),
        InvokeBody::Json(Value::Array(numbers)) => numbers
            .iter()
            .map(|number| number.as_u64().and_then(|n| u8::try_from(n).ok()))
            .collect::<Option<Vec<u8>>>()
            .map_or_else(|| Sent::Plain(Value::Array(numbers.clone())), Sent::Bytes),
        InvokeBody::Json(value) => Sent::Plain(value.clone()),
    }
}

/// The bytes of an image a window sent: the raw body, or the same bytes as a JSON array of
/// numbers once Tauri has moved the page's calls to `postMessage`, which carries only JSON
/// (calls.rs). The image bytes failed to arrive on 2026-10-11 because only the raw body counted.
pub fn sent_bytes(body: &InvokeBody) -> Result<Vec<u8>, String> {
    match body {
        InvokeBody::Raw(bytes) => Ok(bytes.clone()),
        InvokeBody::Json(Value::Array(numbers)) => numbers
            .iter()
            .map(|number| number.as_u64().and_then(|n| u8::try_from(n).ok()))
            .collect::<Option<Vec<u8>>>()
            .ok_or_else(|| "Send the image bytes".into()),
        _ => Err("Send the image bytes".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::json;

    const PNG: &[u8] = &[
        0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0,
        0, 0, 1, 0, 0, 0, 1, 8, 0, 0, 0, 0,
    ];

    #[test]
    fn takes_the_bytes_raw_or_as_the_numbers_post_message_sends() {
        assert_eq!(sent_bytes(&InvokeBody::Raw(PNG.to_vec())), Ok(PNG.to_vec()));
        let numbers = Value::Array(PNG.iter().map(|&b| json!(b)).collect());
        assert_eq!(sent_bytes(&InvokeBody::Json(numbers)), Ok(PNG.to_vec()));
        for refused in [
            json!([1, 256]),
            json!([1, -1]),
            json!([1.5]),
            json!({"data": [1]}),
        ] {
            assert_eq!(
                sent_bytes(&InvokeBody::Json(refused)),
                Err("Send the image bytes".into())
            );
        }
    }

    #[derive(Deserialize, PartialEq, Debug)]
    struct Arguments {
        name: String,
        count: u32,
    }

    #[test]
    fn reads_plain_arguments_and_the_bytes_of_their_json_alike() {
        let expected = Arguments {
            name: "a".into(),
            count: 2,
        };
        let plain = InvokeBody::Json(json!({"name": "a", "count": 2}));
        assert_eq!(of(&plain).read::<Arguments>().unwrap(), expected);
        let bytes = br#"{"name":"a","count":2}"#.to_vec();
        let raw = InvokeBody::Raw(bytes.clone());
        assert_eq!(of(&raw).read::<Arguments>().unwrap(), expected);
        // What `postMessage` makes of the same bytes.
        let numbers = InvokeBody::Json(Value::Array(bytes.iter().map(|b| json!(b)).collect()));
        assert_eq!(of(&numbers).read::<Arguments>().unwrap(), expected);
    }

    #[test]
    fn refuses_what_is_not_the_arguments() {
        for body in [
            InvokeBody::Raw(b"{\"name\":\"a\"".to_vec()),
            InvokeBody::Raw(vec![0xff, 0xfe]),
            InvokeBody::Json(json!({"name": "a"})),
            // An array that is no list of bytes stays what it is.
            InvokeBody::Json(json!([1, 2, 300])),
            InvokeBody::Json(json!(["a"])),
        ] {
            assert_eq!(
                of(&body).read::<Arguments>().unwrap_err(),
                "Invalid request"
            );
        }
    }
}
