#![cfg(not(target_family = "wasm"))]
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    process::{Command, Stdio},
};
use studio_workflow::*;

#[test]
fn watch_versions_and_trigger_choices_match_v1() {
    let inputs = [
        (
            r#"[{"id":"a","v":1},{"id":"b","v":2},{"id":"c","v":3}]"#,
            "id",
            "v",
        ),
        (r#"{"items":[{"id":"a"}],"total":1}"#, "id", ""),
        (
            "{\"id\":\"a\",\"v\":1}\r\n\n{\"id\":\"b\",\"v\":2}\n",
            "id",
            "v",
        ),
        ("", "id", ""),
        (
            "\u{feff}[{\"id\":\"\u{feff}key \",\"v\":[1,2]}]\u{feff}",
            "\u{feff}id",
            "v.0x1",
        ),
        ("[{\"id\":\"\u{85}post\u{85}\"}]", "id", ""),
        ("{\"id\":1}\n\u{feff}\n{\"id\":2}", "id", ""),
        ("\u{85}[{\"id\":2}]\u{85}", "id", ""),
        ("not json", "id", ""),
        (r#"{"url":"a","version":"h1 "}"#, "url", "version"),
        (
            r#"{"url":"u1","labels":["bug"],"version":"h1"}"#,
            "url",
            "version",
        ),
        (r#"{"url":"","items":[{"url":"u1"}]}"#, "url", ""),
        (r#"{"total":1}"#, "url", ""),
        (
            r#"[{"pr":{"url":"u1"},"head":"h1"},{"pr":{"url":"u1"},"head":"h2"},{"head":"none"},{"pr":{"url":7},"head":{"b":2,"a":1}}]"#,
            "pr.url",
            "head",
        ),
        (
            r#"[{"id":"a","x":1,"y":2},{"id":"雪⛵","v":{"22":0,"01":1,"2":true,"🪐":0.0000001,"é":1e24,"0":0,"v":["γ",null]}}]"#,
            "id",
            "",
        ),
        (
            r#"[{"id":0,"nums":[0,7]}, {"id":" x ","nums":[1,-3.25]}]"#,
            "id",
            "nums.-1",
        ),
        (r#"["abc","def"]"#, "", ""),
        (r#"[null,0,{},false]"#, "id", ""),
        (r#"{"items":[],"other":[]}"#, "id", ""),
    ];
    let signatures = [
        json!({"script":"list","shell":"bash","id":"id","version":"v"}),
        json!({"script":"更新","shell":"powershell","id":"a.b","location":{"environmentId":"e","path":"./some folder"},"version":""}),
    ];
    let overlap = ["parallel", "queue", "skip"]
        .into_iter()
        .flat_map(|policy| {
            [false, true]
                .into_iter()
                .flat_map(move |going| [false, true].map(|waiting| (policy, going, waiting)))
        })
        .collect::<Vec<_>>();
    let mut child = Command::new("node")
        .args(["--experimental-transform-types", "tests/watch.mjs"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(
        child.stdin.take().unwrap(),
        &json!({"inputs":inputs,"signatures":signatures,"overlap":overlap}),
    )
    .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let reference: Value = serde_json::from_slice(&output.stdout).unwrap();
    let seen = BTreeMap::from([("a".into(), "1".into()), ("b".into(), "1".into())]);
    for (i, (input, id, version)) in inputs.iter().enumerate() {
        let batch = watch_items(input, id, version);
        assert_eq!(json!(batch), reference["batches"][i]["batch"], "batch {i}");
        let changes = [None, Some(&seen)]
            .into_iter()
            .flat_map(|seen| {
                [true, false].map(|initial| {
                    watch_changes(seen, &batch.items, initial)
                        .map(|(item, before)| (&item.id, before))
                        .collect::<Vec<_>>()
                })
            })
            .collect::<Vec<_>>();
        assert_eq!(json!(changes), reference["batches"][i]["changes"]);
    }
    assert_eq!(
        json!(signatures.each_ref().map(watch_signature)),
        reference["signatures"]
    );
    assert_eq!(
        json!(
            overlap
                .into_iter()
                .map(|(policy, busy, waiting)| overlap_verdict(policy, busy, waiting))
                .collect::<Vec<_>>()
        ),
        reference["overlap"]
    );
    assert_eq!(
        event_run_id("def", "node", "watch:key:>1"),
        reference["run"]
    );
    assert_eq!(track_of("def", "node", "repo:1"), reference["track"]);
}
