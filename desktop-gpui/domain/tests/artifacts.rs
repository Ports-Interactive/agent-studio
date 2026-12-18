use serde_json::json;
use studio_domain::{Activity, Event, Message, Properties, Settings, Update};

#[test]
fn requested_pages_track_the_original_wire_format_and_ignore_stale_opens() {
    let mut message = Message::reply(Settings::default(), 1);
    let mut activity = Activity::from_message(&message);
    let mut send = |value| {
        let event = serde_json::from_value::<Event>(value).unwrap();
        activity.apply(&mut message, event)
    };
    for revision in 1..=3 {
        let event = json!({"kind":"artifact","artifact":{"id":"atlas","revision":revision,"language":"html","title":"Atlas","source":"<p>Current</p>"}});
        assert_eq!(
            send(event.clone()),
            Update::ShowArtifact {
                id: "atlas".into(),
                published: false,
                live: false
            }
        );
        assert_eq!(send(event), Update::Ignored);
    }
    assert_eq!(
        send(json!({"kind":"artifact","artifact":{"id":"atlas","revision":1}})),
        Update::Ignored
    );
    let page = |revision| json!({"id":"hosted","revision":revision,"title":"Sample","url":"https://claude.ai/artifact/123456789ABCDEFGHJKLMN"});
    assert_eq!(
        send(json!({"kind":"publishedartifact","publishedArtifact":page(1)})),
        Update::Changed
    );
    let live =
        json!({"kind":"publishedartifact","publishedArtifact":page(2),"live":true,"open":true});
    assert_eq!(
        send(live.clone()),
        Update::ShowArtifact {
            id: "hosted".into(),
            published: true,
            live: true
        }
    );
    assert_eq!(send(live), Update::Ignored);
    assert_eq!(message.list("artifacts").len(), 1);
    assert_eq!(message.list("artifacts")[0]["revision"], 3);
    assert_eq!(message.list("publishedArtifacts"), [page(2)]);
}

#[test]
fn moving_a_group_between_format_generations_never_duplicates_or_reverts_it() {
    let mut message = Message::reply(Settings::default(), 1);
    let mut activity = Activity::from_message(&message);
    let id = message.run_id.clone().unwrap();
    let event = |revision, kind: &str| Event::SentFiles {
        sent_files: json!({"runId":id,"id":"report","toolId":"call","revision":revision,
            "files":[{"name":"proof","index":0,"bytes":40,"mediaType":kind}]}),
    };
    for (i, kind) in ["image/png", "text/markdown", "audio/ogg"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(
            activity.apply(&mut message, event(i + 1, kind)),
            Update::Changed
        );
        assert_eq!(
            activity.apply(&mut message, event(i + 1, "image/png")),
            Update::Ignored
        );
        let key = ["sentFiles", "extraSentFiles", "laterSentFiles"][i];
        assert_eq!(message.list(key)[0]["files"][0]["mediaType"], kind);
        assert_eq!(
            studio_domain::content::answer(&message, "<!-- files:report -->"),
            [studio_domain::content::Part::Record(key, 0)]
        );
    }
}
