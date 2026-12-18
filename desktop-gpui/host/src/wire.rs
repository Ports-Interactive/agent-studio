//! One serialized writer in either direction. No network listener or shared file is
//! involved, and all frame assembly and parsing happens away from the window thread.
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::io::{self, BufRead, Write};

#[derive(Serialize, Deserialize)]
pub(crate) struct Request {
    pub id: u64,
    pub command: String,
    pub args: Value,
}

#[derive(Serialize, Deserialize)]
pub(crate) enum Frame {
    Started(Result<(), String>),
    Event {
        id: u64,
        event: Value,
    },
    Broadcast {
        name: String,
        value: Value,
    },
    Done {
        id: u64,
        result: Result<Value, String>,
    },
    Closed,
}

pub(crate) fn write<W: Write>(out: &mut W, message: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *out, message)?;
    out.write_all(b"\n")?;
    out.flush()
}

pub(crate) fn read<T: DeserializeOwned>(input: &mut impl BufRead) -> io::Result<Option<T>> {
    let mut bytes = Vec::new();
    if input.read_until(b'\n', &mut bytes)? == 0 {
        return Ok(None);
    }
    Ok(Some(serde_json::from_slice(&bytes)?))
}
