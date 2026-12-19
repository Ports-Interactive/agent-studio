//! Portable v3 workspace data and a read-only conversation projection.
//! No execution handles, paths, sessions or persistence APIs are exposed by the reader.
pub mod archive;
mod transcript;
pub use transcript::{Conversation, Message, Picture, Role, Status, parse, parse_text};

fn image_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        None
    }
}
