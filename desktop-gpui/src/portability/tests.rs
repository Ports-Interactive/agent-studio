use super::{Location, Status, json, read};
use base64::{Engine, engine::general_purpose::STANDARD};

#[test]
fn only_inline_pictures_are_bound_and_history_has_its_own_row_space() {
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII=";
    let bytes = STANDARD.decode(png).unwrap();
    let data = json!({"mediaType":"image/png","name":"embedded","data":png});
    let missing =
        json!({"mediaType":"image/png","name":"reference","hash":studio_relay::image_hash(&bytes)});
    let source = json!({"title":"Local","messages":[{"role":"user","images":[missing,data]}],
        "rewind":{"removed":[{"role":"user","images":[data,missing]}]}})
    .to_string();
    let parsed = read(source.as_bytes()).unwrap();
    let current = Location::default();
    let previous = Location {
        removed: true,
        ..current
    };
    assert_eq!(parsed.pictures.len(), 2);
    assert_eq!(parsed.pictures[&(current, 0, 1)].bytes, bytes);
    assert!(!parsed.pictures.contains_key(&(current, 0, 0)));
    assert_eq!(parsed.pictures[&(previous, 0, 0)].bytes, bytes);
    assert!(!parsed.pictures.contains_key(&(previous, 0, 1)));
    // Once staged, no duplicate embedded image bytes remain in the display model.
    assert!(
        parsed.docs[0].messages[0]
            .pictures
            .iter()
            .all(|p| p.bytes.is_none())
    );
}

#[test]
fn empty_current_history_can_still_be_read_without_replacing_it() {
    let doc=read(&br#"{"messages":[],"rewind":{"removed":[{"role":"assistant","status":"cancelled","blocks":[{"type":"markdown","text":"Stopped"}]}]}}"#[..]).unwrap();
    assert!(doc.docs[0].messages.is_empty());
    assert_eq!(doc.docs[0].removed[0].text, "Stopped");
    assert_eq!(doc.docs[0].removed[0].status, Status::Cancelled);
}
