use super::*;

const ID: &str = "9efa20f6-f3b8-4fd4-ba8d-e10fe15a581a";
const JOB: &str = "3875c590-2a52-4c14-b929-8ff3f5c64090";
const HOST: &str = "local";
const TOOL: &str = "chat/one+9 file?%";
fn screen() -> Content {
    Content::screen(
        HOST,
        json!({"id":ID,"title":"Page","html":"<main>Here</main>","environmentId":HOST}),
        json!({}),
        "bash",
    )
    .unwrap()
}
fn files(selected: usize) -> Content {
    let files: Vec<_> = [
        "image/png",
        "text/csv",
        "text/markdown",
        "model/obj",
        "video/webm",
        "audio/mpeg",
        "unknown",
    ]
    .into_iter()
    .enumerate()
    .map(|(i, media)| json!({"name":"file","mediaType":media,"index":23+i,"bytes":9}))
    .collect();
    Content::files(
        HOST,
        json!({"runId":ID,"toolId":TOOL,"files":files}),
        selected,
    )
    .unwrap()
}
fn request(content: &Content, call: Value) -> (Request, ResultShape) {
    let (plan, shape) = plan(content, call, true, None).unwrap();
    let crate::Event::Request(request) = plan.event(7, &Key::new("chat", "surface")) else {
        panic!("Expected host request")
    };
    assert_eq!(request.id, 7);
    assert_eq!(request.environment, HOST);
    (request, shape)
}

#[test]
fn requests_use_the_recorded_identity_and_only_read_matching_file_types() {
    let content = files(0);
    for (method, slot, command) in [
        ("image", 0, "read_tool_output_image"),
        ("document", 2, "read_tool_output_document"),
        ("model", 3, "read_tool_output_model"),
        ("modelViews", 3, "read_tool_output_model_views"),
        ("file", 4, "read_tool_output_file"),
        ("file", 5, "read_tool_output_file"),
    ] {
        let (request, shape) = request(&content, json!({"method":method,"slot":slot}));
        assert_eq!(request.command(), command);
        assert!(matches!(shape, ResultShape::Plain));
        let mut args = json!({"runId":ID,"toolId":TOOL,"index":slot+23});
        if slot == 2 {
            args["head"] = Value::Null;
        }
        assert_eq!(request.into_args(), args);
    }
    let (table, _) = request(
        &content,
        json!({"method":"table","slot":1,"sheet":8,"start":1050302,"count":200}),
    );
    assert_eq!(table.command(), "read_tool_output_table");
    assert_eq!(
        table.args(),
        &json!({"runId":ID,"toolId":TOOL,"index":24,"sheet":8,"start":1050302,"count":200})
    );
    for call in [
        json!({"method":"image","slot":0,"runId":JOB}),
        json!({"method":"document","slot":1}),
        json!({"method":"file","slot":6}),
        json!({"method":"image","slot":7}),
        json!({"method":"modelViews","slot":2}),
        json!({"method":"file","slot":4,"path":"file:///example"}),
        json!({"method":"save","key":"x","value":"y"}),
    ] {
        assert!(plan(&content, call, true, Some(HOST)).is_err());
    }
}

#[test]
fn document_controls_need_a_visible_document_and_console_needs_a_local_host() {
    let content = files(2);
    for call in [
        json!({"method":"copy","text":"abc"}),
        json!({"method":"open","url":"https://example.invalid/doc"}),
        json!({"method":"run","shell":"powershell","text":"Write-Output 'test'"}),
    ] {
        assert!(plan(&content, call.clone(), false, Some(HOST)).is_err());
        assert!(plan(&files(0), call.clone(), true, Some(HOST)).is_err());
        if call["method"] == "run" {
            assert!(plan(&content, call.clone(), true, None).is_err());
            assert!(plan(&content, call.clone(), true, Some("other")).is_err());
            assert!(plan(&screen(), call.clone(), true, Some(HOST)).is_err());
            assert_eq!(
                plan(&content, call, true, Some(HOST)).is_ok(),
                cfg!(windows)
            );
        } else {
            assert!(matches!(
                plan(&content, call, true, None).unwrap().0,
                Plan::Window(_)
            ));
        }
    }
    for shell in ["", "console", "cmd /c", "shell-session", "powerShell"] {
        assert!(
            plan(
                &content,
                json!({"method":"run","shell":shell,"text":"abc"}),
                true,
                Some(HOST)
            )
            .is_err()
        );
    }
    for url in [
        "javascript:alert(0)",
        "file:///root",
        " https://example.invalid/",
        "https://test@example.invalid/",
        "https://example.invalid/\n",
    ] {
        assert!(!web_url(url));
    }
}

#[test]
fn untrusted_sources_and_from_another_place_never_get_a_host_bridge() {
    for unsafe_page in [
        Content::visual("<script></script>"),
        Content::artifact("<script></script>"),
        Content::published(ID, "https://claude.ai/artifact/123456789ABCDEFGHJKLMN"),
    ] {
        for call in [
            json!({"method":"jobs"}),
            json!({"method":"copy","text":"hello"}),
            json!({"method":"open","url":"https://example.invalid/"}),
            json!({"method":"chat","text":"abc","send":true}),
            json!({"method":"file","slot":0}),
        ] {
            assert!(plan(&unsafe_page, call, true, Some(HOST)).is_err());
        }
    }
    assert!(
        Content::screen(
            HOST,
            json!({"id":ID,"title":"Page","html":"<main>Here</main>","environmentId":"another"}),
            json!({}),
            "bash"
        )
        .is_err()
    );
    for call in [
        json!({"method":"jobs","id":JOB}),
        json!({"method":"delete","id":ID}),
        json!({"method":"open","url":"file:///home"}),
        json!({"method":"output","job":"../../","after":0,"wait":true}),
        json!({"method":"start","command":{},"action":"ignored","keep":false,"params":{}}),
        json!({"method":"start","params":{},"keep":true}),
    ] {
        assert!(
            plan(&screen(), call.clone(), true, Some(HOST)).is_err(),
            "{call}"
        );
    }
}

#[test]
fn nested_screen_fields_survive_saving_another_key_or_recreating_the_frame() {
    use crate::screen_values;
    use serde_json::value::RawValue;
    let mut page = screen();
    for depth in 121..=130 {
        let text = format!("{}42{}", "[".repeat(depth), "]".repeat(depth));
        let (save, _) = request(
            &page,
            json!({"method":"saveEncoded","key":"near","value":text}),
        );
        let args = save.into_args();
        assert_eq!(args["request"]["encoded"], true);
        assert_eq!(args["request"]["value"], text);
    }
    let text = format!("{}42{}", "[".repeat(8192), "]".repeat(8192));
    let encoded = json!({"method":"saveEncoded","key":"itinerary","value":text});
    let (save, saved) = request(&page, encoded.clone());
    assert_eq!(
        save.into_args()["request"],
        json!({
            "op":"save", "id":ID,"key":"itinerary","encoded":true,"value":text
        })
    );
    saved.finish(&mut page, json!({})).unwrap();
    let (_, ordinary) = request(
        &page,
        json!({"method":"saveEncoded","key":"temperature","value":"25"}),
    );
    ordinary.finish(&mut page, json!({})).unwrap();
    let mut bad = encoded.clone();
    bad["value"] = json!(text.replace("42]", "42,]"));
    assert!(plan(&page, bad, true, None).is_err());
    assert!(plan(&files(0), encoded, true, None).is_err());
    assert!(page.validate().is_ok());

    #[derive(serde::Deserialize)]
    struct Projection<'a> {
        #[serde(borrow)]
        values: &'a RawValue,
    }
    let atom = serde_json::to_string(&page).unwrap();
    let restored: Projection = serde_json::from_str(&atom).unwrap();
    assert_eq!(
        screen_values::load(restored.values.get(), "itinerary")
            .unwrap()
            .get(),
        text
    );
    assert_eq!(
        screen_values::load(restored.values.get(), "temperature")
            .unwrap()
            .get(),
        "25"
    );
    let (_, clear) = request(
        &page,
        json!({"method":"save","key":"itinerary","value":null}),
    );
    clear.finish(&mut page, json!({})).unwrap();
    let flat = serde_json::to_string(&page).unwrap();
    let flat: Value = serde_json::from_str(&flat).unwrap();
    assert_eq!(flat["values"], json!({"temperature":25}));
    assert!(!screen_values::valid(&json!("[]")));
    assert!(!screen_values::valid(&json!("{}[]")));
    assert!(screen_values::load("[]", "k").is_err());
}

#[test]
fn a_saved_page_has_its_own_job_mcp_and_state_protocol() {
    let mut page = screen();
    for (call, expected) in [
        (json!({"method":"jobs"}), json!({"op":"jobs"})),
        (
            json!({"method":"output","job":JOB,"after":52,"wait":true}),
            json!({"op":"output","job":JOB,"after":52,"wait":true}),
        ),
        (
            json!({"method":"start","action":"run","params":{"x":2},"keep":true}),
            json!({"op":"start","action":"run","params":{"x":2},"keep":true}),
        ),
        (
            json!({"method":"start","command":{"shell":"bash","script":"echo test"},"params":{},"keep":false}),
            json!({"op":"start","command":{"shell":"bash","script":"echo test"},"params":{},"keep":false}),
        ),
        (
            json!({"method":"stop","job":JOB}),
            json!({"op":"stop","job":JOB}),
        ),
        (
            json!({"method":"forget","job":JOB}),
            json!({"op":"forget","job":JOB}),
        ),
        (
            json!({"method":"mcp","server":"qa","tool":"read","arguments":{"x":"hi"}}),
            json!({"op":"mcp","server":"qa","tool":"read","arguments":{"x":"hi"}}),
        ),
        (
            json!({"method":"servers","where":"wsl"}),
            json!({"op":"tools","where":"wsl"}),
        ),
        (
            json!({"method":"ask","prompt":"hello"}),
            json!({"op":"ask","prompt":"hello"}),
        ),
        (
            json!({"method":"save","key":"filter","value":null}),
            json!({"op":"save","key":"filter","value":null}),
        ),
        (
            json!({"method":"load","key":"filter"}),
            json!({"op":"load"}),
        ),
    ] {
        let (request, _) = request(&page, call);
        assert_eq!(request.command(), "manage_screen");
        let mut expected = expected;
        expected["id"] = json!(ID);
        assert_eq!(request.into_args(), json!({"request":expected}));
    }
    for value in [json!({"year":2026}), Value::Null] {
        let (_, save) = request(&page, json!({"method":"save","key":"filter","value":value}));
        assert_eq!(save.finish(&mut page, json!({})).unwrap(), Value::Null);
        let Content::Screen { values, .. } = &page else {
            unreachable!()
        };
        assert_eq!(values["filter"], value);
        assert_eq!(values.get("filter").is_none(), value.is_null());
        let (_, read) = request(&page, json!({"method":"load","key":"filter"}));
        let loaded = json!({"values":values});
        assert_eq!(read.finish(&mut page, loaded).unwrap(), value);
    }
    assert!(
        ResultShape::ScreenText
            .finish(&mut page, json!({}))
            .is_err()
    );
    assert_eq!(
        ResultShape::ScreenText
            .finish(&mut page, json!({"text":"reply"}))
            .unwrap(),
        "reply"
    );
}

#[cfg(windows)]
#[test]
fn byte_requests_use_only_the_matching_computer_and_escape_tool_ids() {
    let group = files(0);
    assert!(media(&group, None, 0, None).is_err());
    assert!(media(&group, Some("other"), 0, None).is_err());
    assert!(media(&group, Some(HOST), 1, None).is_err());
    let Plan::Host {
        operation, args, ..
    } = media(&group, Some(HOST), 0, None).unwrap()
    else {
        unreachable!()
    };
    assert_eq!(operation.command(), "native_resource");
    assert_eq!(
        args,
        json!({"scheme":"studio-file","path":format!("/image/{ID}/23/chat%2Fone%2B9%20file%3F%25"),"range":null})
    );
    let Plan::Host {
        operation, args, ..
    } = media(&group, Some(HOST), 4, Some("bytes=10-20".into())).unwrap()
    else {
        unreachable!()
    };
    assert_eq!(operation, Operation::Media);
    assert_eq!(args["range"], "bytes=10-20");
    let Plan::Host {
        operation, args, ..
    } = media(&group, Some(HOST), 3, None).unwrap()
    else {
        unreachable!()
    };
    assert_eq!(operation.command(), "read_tool_output_model_file");
    assert_eq!(args, json!({"runId":ID,"toolId":TOOL,"index":26}));
}
