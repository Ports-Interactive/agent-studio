use serde_json::json;
use studio_alerts::*;
use studio_domain::{Chat, Meta, Settings, Store, new_id};

#[test]
fn strips_blocks_and_references_while_preserving_sentences_and_code_spans() {
    let markdown = r#"<!-- visualize:chart -->
## Summary
Notifications now show the **chat title** and the
start of the [reply](https://example.com/a_(b)).

- `src/lib/notifications.ts` builds the text
1. Run the tests:
   ```bash
   npm test
   ```
2. Check ![the toast](toast.png) on <https://example.com>

| File | Change |
| --- | :-: |
| a.ts | *new* |

---
> Quoted ~~old~~ note with an escaped \*star\* and `a*b*c`"#;
    assert_eq!(
        markdown_text(markdown),
        concat!(
            "Summary: Notifications now show the chat title and the start of the reply. ",
            "src/lib/notifications.ts builds the text · Run the tests: Check the toast on https://example.com · ",
            "File · Change · a.ts · new · Quoted old note with an escaped *star* and a*b*c"
        )
    );
}

#[test]
fn suppresses_markers_code_and_link_targets_and_decodes_character_references() {
    for (raw, wanted) in [
        (
            "Use snake_case_names, `Vec<String>` & __init__ in C#.",
            "Use snake_case_names, Vec<String> & init in C#.",
        ),
        (
            "Press <kbd>Ctrl</kbd>+<b>N</b>,<br>then &amp; 2 &lt; 3",
            "Press Ctrl+N, then & 2 < 3",
        ),
        (
            "<h2>Title</h2> text <svg><path d=\"M0\"/></svg> <script>x</script>",
            "Title text x",
        ),
        (
            "It&#8217;s done &mdash; really &#x1F600; &bogus; &#xD800;",
            "It’s done — really 😀 &bogus;",
        ),
        (
            "Use `<!--` to open a comment.",
            "Use <!-- to open a comment.",
        ),
        ("Before <!-- hidden\nstill hidden --> after", "Before after"),
        ("Intro:\n\n    const code = 1;\n\nOutro.", "Intro: Outro."),
        ("- First\n\n    more about it", "First · more about it"),
        (
            "See [the docs][1].\n\n[1]: https://example.com\n[^n]: A note",
            "See the docs.",
        ),
        ("```ts\nconst hidden = 1;\n```", ""),
        ("Before\n~~~\nstreaming code", "Before"),
        ("# Plan\n- [x] Sent\n- [ ] Pending", "Plan: Sent · Pending"),
    ] {
        assert_eq!(markdown_text(raw), wanted, "{raw}");
    }
    let long = "Some name\n\n".repeat(250_000);
    assert!(markdown_text(&long).len() < 1000);
}

#[test]
fn banner_trimming_removes_controls_and_never_splits_graphemes() {
    assert_eq!(line(&"🙂".repeat(100), 10), format!("{}…", "🙂".repeat(9)));
    assert_eq!(line(&"👨‍👩‍👧".repeat(30), 10), "👨‍👩‍👧…");
    assert_eq!(line(&"🇧🇷".repeat(10), 5), "🇧🇷🇧🇷…");
    assert_eq!(
        line(
            "a\u{202e}b\u{2066}c\u{2069}d\u{200b}e\u{200f}f\u{feff}g",
            80
        ),
        "abcdefg"
    );
    assert_eq!(line("a\0b\u{1f} c d\u{2028}e\u{ffff}f", 80), "a b c d e f");
    let long = format!("{} {}", "a".repeat(50), "word ".repeat(40));
    let text = line(&long, 80);
    assert!(text.chars().count() <= 80 && text.ends_with(" word…"));
}

#[test]
fn only_a_precise_chat_or_workflow_id_can_be_opened() {
    let id = new_id();
    let target = Target::native(&id).unwrap();
    assert_eq!(Target::from_hash(&target.hash()), Some(target));
    let target = Target::native(&format!("workflow:{id}")).unwrap();
    assert_eq!(Target::from_hash(&target.hash()), Some(target));
    for hash in [
        "#conversation=abc",
        "file:///tmp",
        "#workflow=",
        &format!("#conversation={id}&a=1"),
    ] {
        assert!(Target::from_hash(hash).is_none());
    }
    assert!(Target::native("workflow:file:///secret").is_none());
}

#[test]
fn navigation_waits_for_a_loaded_chat_and_its_draft_then_opens_the_comparison() {
    let first = Chat::new(Settings::default(), None, 1);
    let id = first.id.clone();
    let later = new_id();
    let mut store = Store::from_meta(Meta::default()).unwrap();
    let mut router = Router::default();
    router.queue(Target::Conversation(later.clone()));
    assert!(router.follow(None, None, false).is_none());
    assert!(router.follow(Some(&store), None, false).is_none());
    store.insert(first).unwrap();
    store.meta_mut().extra.insert(
        "comparisons".into(),
        json!([{"runs":[{"conversationId":id},{"conversationId":later}]}]),
    );
    assert!(router.follow(Some(&store), None, true).is_none());
    assert_eq!(
        router.follow(Some(&store), None, false),
        Some(Target::Conversation(id))
    );
    assert!(router.pending().is_none());
}

#[test]
fn relay_lease_orders_visibility_and_preserves_new_alerts_after_a_remote_read() {
    let mut view = View::default();
    let id = new_id();
    let first = view.observe(Some(&id), true, 1, false).unwrap();
    assert_eq!(first.close_here, Some(id.clone()));
    assert_eq!(first.body["revision"], 1);
    assert!(view.observe(Some(&id), true, 2, false).is_none());
    let renew = view.observe(Some(&id), true, 5001, false).unwrap();
    assert!(renew.close_here.is_none());
    assert_eq!(renew.body["revision"], 2);
    assert_eq!(first.body["viewId"], renew.body["viewId"]);
    let blur = view.observe(Some(&id), false, 5002, false).unwrap();
    assert_eq!(blur.body["revision"], 3);
    assert!(blur.body["conversationId"].is_null());
    assert!(blur.close_here.is_none());
    assert!(view.observe(None, false, 5003, true).is_some());
    let reported = Read::parse(&json!({"close":[[id,30],[id,"invalid"],["bad",20],null,[id,-1]]}));
    assert_eq!(reported.len(), 1);
    assert!(reported[0].stale(&id, None));
    assert!(reported[0].stale(&id, Some(30)));
    assert!(!reported[0].stale(&id, Some(31)));
    assert!(!reported[0].stale(&new_id(), Some(29)));
}
