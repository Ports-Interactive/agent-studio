use serde_json::json;
use std::sync::Arc;
use studio_domain::{Block, Message, Settings, Status, content::*};

#[test]
fn structured_answers_cannot_place_markers_open_artifacts_or_run_commands() {
    let mut settings = Settings::default();
    settings
        .extra
        .insert("outputSchema".into(), json!(r#"{"type":"object"}"#));
    let mut m = Message::reply(settings, 1);
    let text = "~~~html Title\n<!DOCTYPE html><html><title>Sample</title>\n~~~\n\n<!-- files:one -->\n\n~~~bash\necho unsafe\n~~~";
    m.extra.insert("sentFiles".into(), json!([{"id":"one"}]));
    m.blocks.push(Arc::new(Block::markdown(text.into())));
    let expected = vec![Part::Json(text.into()), Part::Record("sentFiles", 0)];
    assert_eq!(answer(&m, text), expected);
    m.finish(Status::Error, None, None);
    assert_eq!(answer(&m, text), expected);
    assert!(delivered(&m).is_none());
    assert_eq!(answer(&m, ""), vec![Part::Record("sentFiles", 0)]);
    m.extra.insert("compact".into(), json!(true));
    assert!(matches!(answer(&m, "Result").first(), Some(Part::Text(_))));
}

#[test]
fn place_recorded_content_once_at_standalone_markers() {
    let mut m = Message::reply(Settings::default(), 1);
    m.extra
        .insert("visualizations".into(), json!([{"id":"one"},{"id":"two"}]));
    m.extra.insert("artifacts".into(), json!([{"id":"one"}]));
    m.extra
        .insert("extraSentFiles".into(), json!([{"id":"pages"}]));
    let text = "Á🚀\n\n<!-- artifact:one -->\n\nSecond\n\n<!-- files:pages -->\n\n<!-- artifact:one -->\n\n<!-- visualize:two -->";
    let items = answer(&m, text);
    assert_eq!(
        items
            .iter()
            .filter(|p| matches!(p, Part::Record(..)))
            .cloned()
            .collect::<Vec<_>>(),
        vec![
            Part::Record("artifacts", 0),
            Part::Record("extraSentFiles", 0),
            Part::Record("visualizations", 1),
            Part::Record("visualizations", 0)
        ]
    );
    assert!(matches!(&items[0],Part::Text(t) if t.trim()=="Á🚀"));
    assert!(matches!(&items[2],Part::Text(t) if t.trim()=="Second"));
}

#[test]
fn latest_file_revision_keeps_first_placement_across_all_compatibility_fields() {
    let mut m = Message::reply(Settings::default(), 1);
    m.extra.insert(
        "sentFiles".into(),
        json!([{"id":"graph","revision":1},{"id":"tie","revision":4}]),
    );
    m.extra.insert(
        "extraSentFiles".into(),
        json!([{"id":"graph","revision":2},{"id":"other","revision":7}]),
    );
    m.extra.insert(
        "laterSentFiles".into(),
        json!([{"id":"other","revision":6},{"id":"graph","revision":3},{"id":"tie","revision":4}]),
    );
    assert_eq!(
        answer(&m, ""),
        [
            Part::Record("laterSentFiles", 1),
            Part::Record("sentFiles", 1),
            Part::Record("extraSentFiles", 1)
        ]
    );
    let mut delivery = Delivery::new(&m);
    assert_eq!(
        delivery.sent("<!-- files:graph -->"),
        [Part::Record("laterSentFiles", 1)]
    );
    assert_eq!(
        delivery.finish("<!-- files:other -->\n\n<!-- files:graph -->", false),
        [
            Part::Record("extraSentFiles", 1),
            Part::Record("sentFiles", 1)
        ]
    );
}

#[test]
fn messages_sent_during_a_reply_share_placement_with_its_answer() {
    let mut m = Message::reply(Settings::default(), 1);
    m.extra
        .insert("visualizations".into(), json!([{"id":"one"},{"id":"two"}]));
    m.extra.insert("artifacts".into(), json!([{"id":"one"}]));
    m.extra.insert("sentFiles".into(), json!([{"id":"pdf"}]));
    let mut delivery = Delivery::new(&m);
    assert_eq!(
        delivery.sent("<!-- visualize:one -->"),
        vec![Part::Record("visualizations", 0)]
    );
    assert_eq!(
        delivery.sent("<!-- visualize:one -->\n\n<!-- files:pdf -->"),
        vec![Part::Record("sentFiles", 0)]
    );
    let example = "~~~text\n<!-- artifact:one -->\n~~~";
    assert_eq!(delivery.sent(example), vec![Part::Text(example.into())]);
    assert_eq!(
        delivery.finish("<!-- files:pdf -->\n\n<!-- artifact:one -->", false),
        vec![
            Part::Record("artifacts", 0),
            Part::Record("visualizations", 1)
        ]
    );
    // A later render starts with a fresh ledger.
    assert_eq!(answer(&m, "").len(), 4);
}

#[test]
fn examples_and_unfinished_documents_never_execute() {
    let example = "~~~text\n<!-- artifact:x -->\n~~~\n\n> ~~~html Named\n> <html>\n> ~~~";
    assert_eq!(progress(example, false), vec![Part::Text(example.into())]);
    let mut m = Message::reply(Settings::default(), 1);
    let text = "~~~HTML title='Cities'\n<html>\n<title>Old</title>";
    m.blocks.push(Arc::new(Block::markdown(text.into())));
    assert!(matches!(&answer(&m,text)[0],Part::Fence(0, p) if !p.complete && p.title=="Cities"));
    assert!(delivered(&m).is_none());
    m.finish(Status::Complete, None, None);
    assert_eq!(answer(&m, text), vec![Part::Text(text.into())]);
    assert!(delivered(&m).is_none());
    let text = "~~~~html Test\n<html>\n~~~";
    assert_eq!(progress(text, false), vec![Part::Text(text.into())]);
    let text = "~~~html test\n<html>\n~~~";
    assert_eq!(
        answer(&Message::user(text.into(), 2), text),
        vec![Part::Text(text.into())]
    );
}

#[test]
fn page_names_sources_and_fallback_cards_are_preserved() {
    let mut m = Message::reply(Settings::default(), 1);
    let text = "~~~svg\n<svg/>\n~~~\n\n~~~html\n<!-- x -->\n<HTML><title>Atlas</title>\n~~~\n\n~~~html name\n<p>日本語</p>\n~~~";
    m.blocks.push(Arc::new(Block::markdown(text.into())));
    m.finish(Status::Complete, None, None);
    let items = answer(&m, text);
    assert!(matches!(&items[0],Part::Text(t) if t.contains("<svg/>")));
    assert!(matches!(&items[1],Part::Fence(1,p) if p.title=="Atlas"));
    assert!(matches!(items.last(),Some(Part::Fence(0,p)) if p.language=="svg"));
    let (key, page) = delivered(&m).unwrap();
    assert_eq!(key, "answer:2");
    assert_eq!(page.filename(), "name.html");
    assert_eq!(&*page.source, "<p>日本語</p>");
}
