//! One serialized writer in either direction. No network listener or shared file is
//! involved, and all frame assembly and parsing happens away from the window thread.
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{value::RawValue, Value};
use std::io::{self, BufRead, Write};

#[derive(Serialize, Deserialize)]
pub(crate) struct Request<T = Box<RawValue>> {
    pub id: u64,
    pub command: String,
    pub args: T,
}

/// A storage response already contains valid JSON. Preserve those bytes through
/// the host, without expanding a conversation into another intermediate tree.
#[derive(Serialize)]
#[serde(untagged)]
pub(crate) enum Payload {
    Json(Value),
    Raw(Box<RawValue>),
}

#[derive(Serialize, Deserialize)]
pub(crate) enum Frame<T = Payload> {
    Started(Result<(), String>),
    Event { id: u64, event: T },
    Broadcast { name: String, value: T },
    Done { id: u64, result: Result<T, String> },
    Closed,
}

pub(crate) fn write<W: Write>(out: &mut W, message: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *out, message)?;
    // Raw JSON from a file may contain whitespace and line breaks. Unescaped
    // U+0000 is never a valid JSON byte, including inside a quoted string.
    out.write_all(b"\0")?;
    out.flush()
}

fn record(input: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    if input.read_until(0, &mut bytes)? == 0 {
        return Ok(None);
    }
    if bytes.pop() != Some(0) {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(Some(bytes))
}

pub(crate) fn read<T: DeserializeOwned>(input: &mut impl BufRead) -> io::Result<Option<T>> {
    record(input)?
        .map(|bytes| serde_json::from_slice(&bytes).map_err(io::Error::from))
        .transpose()
}

pub(crate) fn response(input: &mut impl BufRead) -> io::Result<Option<Frame<Value>>> {
    let Some(bytes) = record(input)? else {
        return Ok(None);
    };
    match serde_json::from_slice(&bytes) {
        Ok(frame) => Ok(Some(frame)),
        Err(error) => {
            // A document accepted by the store can exceed the JSON parser's
            // stack guard only because of our envelope. Retry without it. An
            // invalid document is a call failure, not a pipe failure.
            let decode = |value: Box<RawValue>| {
                serde_json::from_str(value.get()).map_err(|_| "Invalid native response".to_owned())
            };
            let frame = match serde_json::from_slice::<Frame<Box<RawValue>>>(&bytes) {
                Ok(Frame::Done { id, result }) => Frame::Done {
                    id,
                    result: result.and_then(decode),
                },
                Ok(Frame::Event { id, event }) => match decode(event) {
                    Ok(event) => Frame::Event { id, event },
                    Err(error) => Frame::Done {
                        id,
                        result: Err(error),
                    },
                },
                Ok(Frame::Broadcast { name, value }) => Frame::Broadcast {
                    name,
                    value: serde_json::from_str(value.get())?,
                },
                _ => return Err(error.into()),
            };
            Ok(Some(frame))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::BufReader;

    #[test]
    fn pretty_printed_unicode_payloads_cross_partial_reads_and_multiple_records() {
        let large = json!({"text":"Résumé 🚀\n\0".repeat(100_000),"other":[1,2]});
        let supplied = serde_json::to_string_pretty(&large).unwrap();
        let mut stream = vec![];
        let request = Request {
            id: 1,
            command: "stage_workspace_chats".into(),
            args: RawValue::from_string(supplied.clone()).unwrap(),
        };
        write(&mut stream, &request).unwrap();
        let reply = Frame::Done {
            id: 1,
            result: Ok(Payload::Raw(request.args)),
        };
        write(&mut stream, &reply).unwrap();
        write(&mut stream, &Frame::<Payload>::Closed).unwrap();
        let mut input = BufReader::with_capacity(197, stream.as_slice());
        let read = read::<Request>(&mut input).unwrap().unwrap();
        assert_eq!(read.args.get(), supplied);
        let Some(Frame::Done { id, result }) = response(&mut input).unwrap() else {
            panic!("missing response")
        };
        assert_eq!(id, 1);
        assert_eq!(result.unwrap(), large);
        assert!(matches!(response(&mut input), Ok(Some(Frame::Closed))));
        assert!(matches!(response(&mut input), Ok(None)));
    }

    #[test]
    fn incomplete_frames_and_bad_payloads_are_distinct_failures() {
        let mut truncated = &b"\"Closed\""[..];
        assert_eq!(
            read::<Frame<Value>>(&mut truncated).err().unwrap().kind(),
            io::ErrorKind::UnexpectedEof
        );
        let valid = format!("{}0{}", "[".repeat(127), "]".repeat(127));
        let expected: Value = serde_json::from_str(&valid).unwrap();
        let mut stream = vec![];
        let frame = Frame::Done {
            id: 6,
            result: Ok(Payload::Raw(RawValue::from_string(valid).unwrap())),
        };
        write(&mut stream, &frame).unwrap();
        let frame = Frame::Done {
            id: 7,
            result: Ok(Payload::Raw(
                RawValue::from_string("1e9999".into()).unwrap(),
            )),
        };
        write(&mut stream, &frame).unwrap();
        write(&mut stream, &Frame::<Payload>::Closed).unwrap();
        let mut input = stream.as_slice();
        let Some(Frame::Done { id: 6, result }) = response(&mut input).unwrap() else {
            panic!("the frame must not restrict nesting")
        };
        assert_eq!(result.unwrap(), expected);
        assert!(matches!(
            response(&mut input),
            Ok(Some(Frame::Done {
                id: 7,
                result: Err(_)
            }))
        ));
        assert!(matches!(response(&mut input), Ok(Some(Frame::Closed))));
    }
}
