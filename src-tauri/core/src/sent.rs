//! Arguments a call sends as the bytes of their JSON.
//!
//! Tauri writes a call's arguments as text in the page, with a function that visits every value,
//! and this process then parses that text on its window thread before the command runs. A call
//! that carries a conversation carries megabytes: sending one 9.8 MB chat to the relay took the
//! page 70 ms and the window thread about as long, with every poll while its reply ran. The page
//! keeps each unchanged part of a conversation as bytes already written
//! (`src/lib/chat-bytes.ts`), so such a call sends the same arguments as one buffer, which
//! arrives here untouched and is read off the window thread. The desktop window's crate takes
//! them out of Tauri's request (src-tauri/src/sent.rs).
use serde::de::DeserializeOwned;
use serde_json::Value;

/// What a call sent as its arguments.
pub enum Sent {
    /// Plain arguments, as Tauri parsed them.
    Plain(Value),
    /// The bytes of the arguments' JSON.
    Bytes(Vec<u8>),
}

impl Sent {
    /// The arguments as `T`. Run it where megabytes may be parsed: off the window thread.
    pub fn read<T: DeserializeOwned>(self) -> Result<T, String> {
        match self {
            Self::Plain(value) => serde_json::from_value(value),
            Self::Bytes(bytes) => serde_json::from_slice(&bytes),
        }
        .map_err(|_| "Invalid request".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::json;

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
        let plain = Sent::Plain(json!({"name": "a", "count": 2}));
        assert_eq!(plain.read::<Arguments>().unwrap(), expected);
        let bytes = Sent::Bytes(br#"{"name":"a","count":2}"#.to_vec());
        assert_eq!(bytes.read::<Arguments>().unwrap(), expected);
    }

    #[test]
    fn refuses_what_is_not_the_arguments() {
        for sent in [
            Sent::Bytes(b"{\"name\":\"a\"".to_vec()),
            Sent::Bytes(vec![0xff, 0xfe]),
            Sent::Plain(json!({"name": "a"})),
            Sent::Plain(json!(["a"])),
        ] {
            assert_eq!(sent.read::<Arguments>().unwrap_err(), "Invalid request");
        }
    }
}
