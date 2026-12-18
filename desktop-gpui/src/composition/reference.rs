use super::{
    commands::{self, Catalog, Outcome, Type},
    mentions::{self, Kind, Mention, References},
    template,
};
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};
use studio_domain::{Drafts, Location, Provider, Settings, new_id};

#[test]
fn relay_lookup_requires_explicit_nulls_outside_an_existing_project_chat() {
    let args = json!({"provider":"codex","connectionId":new_id()});
    let chat = json!({"provider":"codex","connectionId":new_id(),"conversationId":new_id()});
    let folder = json!({"provider":"claude","connectionId":new_id(),"location":{"computerId":new_id(),"environmentId":new_id(),"path":"/sample"}});
    let mut cases = vec![];
    for target in [args, chat, folder] {
        for text in ["@route", "$maps"] {
            let item = mentions::query(text, text.len())
                .unwrap()
                .request(target.clone());
            cases.push(json!({"kind":"lookup","item":item}));
        }
    }
    // Claude does not accept app mentions.
    assert_eq!(
        reference(&cases),
        json!([true, true, true, true, true, false])
            .as_array()
            .unwrap()
            .clone()
    );
}

pub(super) fn reference(cases: &[Value]) -> Vec<Value> {
    let mut process = Command::new("node")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/composition/reference.mjs"
        ))
        .env("TZ", "UTC")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Node is required for 1.x reference tests");
    process
        .stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(cases).unwrap())
        .unwrap();
    let result = process.wait_with_output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let values: Vec<Value> = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(values.len(), cases.len());
    values
}

#[test]
fn completions_agree_with_the_original_at_every_caret() {
    let mut cases = Vec::new();
    let mut actual = Vec::new();
    for sample in [
        "Read @src/my.ts, then $demo-app.",
        "Read @\"src/my file.ts\" then @next",
        "🍓@src z@y.info/@src",
        "[$demo-app] (€ @go) @go.rs. $9.84 $HOME",
        "« @one »\n@path ; @a-(more) @a? [$z] $demo-app/next",
        "Olá @música.md e 短い @短い/文.txt",
        "@go.rs-2 \"@x\" \n(@go.rs?",
        "\x60@src/my.ts\x60 or $demo-app",
        "\x60\x60\x60\n@src/my.ts\n\x60\x60\x60 @go.rs",
        "@\"file with\nnewline",
        "[@folder/] @s[@src]",
        "\u{feff}@doc",
        "/test:skill.dev example",
        "/a.b_c-d",
        "/goal exit",
        "/bad/command",
        "/new\nnext",
        "not /new",
        " /new",
        "/Réviser",
        "//$",
        "x[@src[@next",
        "$demo-app",
        "$",
        "@",
        "/",
        "",
    ] {
        for at in sample.char_indices().map(|(i, _)| i).chain([sample.len()]) {
            let token = if sample.contains("$demo-app") {
                "$demo-app"
            } else {
                "@go.rs"
            };
            cases.push(json!({"kind":"mention","text":sample,"at":sample[..at].encode_utf16().count(),"token":token}));
            let query = mentions::query(sample, at)
                .map(|m| json!([m.kind, m.term, m.range.start, m.range.end]));
            actual.push(json!([
                query,
                mentions::has(sample, token),
                commands::query(sample, at),
                commands::token(sample)
            ]));
        }
    }
    for (i, (a, b)) in actual.iter().zip(reference(&cases)).enumerate() {
        assert_eq!(*a, b, "{}", cases[i]);
    }
}
fn file() -> Mention {
    Mention {
        kind: Kind::File,
        name: "src/my file.ts".into(),
        token: "@\"src/my file.ts\"".into(),
        path: "C:\\Projects\\Studio/src/my file.ts".into(),
    }
}
fn app() -> Mention {
    Mention {
        kind: Kind::App,
        name: "Demo".into(),
        token: "$demo-app".into(),
        path: "app://demo".into(),
    }
}
#[test]
fn result_validation_and_mid_token_completion_preserve_surrounding_text() {
    let mut candidates = vec![json!(app()), json!(file())];
    for bad in [
        json!({"path":"../bad"}),
        json!({"name":"\n"}),
        json!({"token":"@bad"}),
        json!({"other":true}),
        json!({"kind":"unknown"}),
        json!({"path":"app://a/b"}),
        json!({"path":"\\\\share\\a"}),
    ] {
        for initial in [json!(file()), json!(app())] {
            let mut m = initial;
            m.as_object_mut()
                .unwrap()
                .extend(bad.as_object().unwrap().clone());
            candidates.push(m);
        }
    }
    let cases = candidates
        .iter()
        .map(|m| json!({"kind":"shape","item":m}))
        .collect::<Vec<_>>();
    for (item, valid) in candidates.iter().zip(reference(&cases)) {
        let actual = serde_json::from_value::<Mention>(item.clone()).is_ok_and(|m| m.valid());
        assert_eq!(valid, actual, "{item}");
    }
    let text = "🙂 Read @\"s t\" then $demo";
    let query = mentions::query(text, text.find(" t").unwrap()).unwrap();
    assert!(query.supported(Provider::Claude));
    assert!(!query.supported(Provider::Gemini));
    assert_eq!(query.search(), "s");
    let (replace, at) = query.write(text, &file());
    let mut result = text.to_owned();
    result.replace_range(query.range, &replace);
    assert_eq!(result, "🙂 Read @\"src/my file.ts\" then $demo");
    assert_eq!(&result[at..], "then $demo");
    let q = mentions::query(&result, result.len()).unwrap();
    assert!(app().matches(&q));
    assert!(q.search().is_empty());
    assert!(!q.supported(Provider::Claude));
    assert!(
        mentions::ResultSet::parse(
            json!({"entries":[app()],"truncated":false,"notice":""}),
            Kind::File
        )
        .is_err()
    );
}
#[test]
fn a_changed_folder_or_account_requires_reselection_even_if_the_text_still_matches() {
    let mut settings = Settings {
        connection_id: Some(new_id()),
        ..Settings::default()
    };
    let mut folder = Location {
        computer_id: new_id(),
        environment_id: new_id(),
        path: "C:/Apps/Studio".into(),
        ..Location::default()
    };
    let mut draft = Drafts::default();
    let key = format!("chat:{}", new_id());
    let text = "With $demo-app and @\"src/my file.ts\"";
    let mut picked = References::default();
    picked.choose(app(), Provider::Codex);
    picked.choose(file(), Provider::Codex);
    let scope = mentions::scope(&settings, Some(&folder), &key);
    let scratch = format!("scratch:{}", new_id());
    let cases = [
        json!({"kind":"scope","settings":settings,"key":key,"location":folder}),
        json!({"kind":"scope","settings":settings,"key":scratch}),
    ];
    assert_eq!(
        reference(&cases),
        [
            json!(scope),
            json!(mentions::scope(&settings, None, &scratch))
        ]
    );
    draft.set_with_details(&key, text.into(), None, picked.details(&scope), 1);
    settings.model = "other".into();
    assert_eq!(scope, mentions::scope(&settings, Some(&folder), &key));
    let restored = References::read(draft.get(&key), &scope, text);
    assert_eq!(
        restored.inputs(Provider::Codex).unwrap(),
        [json!(app()), json!(file())]
    );
    assert_eq!(
        restored.inputs(Provider::Claude).unwrap(),
        Vec::<Value>::new()
    );
    folder.execution_environment_id = Some(new_id());
    let changed = mentions::scope(&settings, Some(&folder), &key);
    assert_ne!(scope, changed);
    settings.connection_id = Some(new_id());
    let next = mentions::scope(&settings, Some(&folder), &key);
    assert_ne!(changed, next);
    let mut stale = References::read(draft.get(&key), &next, text);
    assert!(stale.inputs(Provider::Codex).is_err());
    stale.choose(app(), Provider::Codex);
    stale.retain("With $demo-app and @changed");
    assert_eq!(stale.inputs(Provider::Codex).unwrap(), [json!(app())]);
}

fn context(provider: Provider) -> commands::Context {
    commands::Context {
        provider,
        persistent: provider == Provider::Codex,
        available: true,
        busy: false,
        existing: true,
        compact: true,
        attached: false,
    }
}
fn snapshot(provider: Provider) -> Value {
    json!({"provider":provider,"commands":[{"name":"config"},{"name":"new"},{"name":"fixture:review","description":"Inspect","argumentHint":"[folder]"},{"name":"fixture:review","description":"Duplicate"}],
        "entries":[{"kind":"skills","name":"test-skill","path":"/a","scope":"project","status":"reported"},
            {"kind":"skills","name":"test-skill","path":"/b","scope":"global","status":"reported"},
            {"kind":"skills","name":"hidden","path":"/c","scope":"global","status":"disabled"},
            {"kind":"skills","name":"new","path":"/d","scope":"global","status":"reported"},
            {"kind":"skills","name":"invalid name","path":"/e","scope":"global","status":"reported"}]})
}
#[test]
fn app_commands_claude_profiles_and_reported_codex_skills_match_the_source() {
    let mut cases = Vec::new();
    let mut actual = Vec::new();
    for provider in Provider::ALL {
        let ctx = context(provider);
        let raw = snapshot(provider);
        let catalog = Catalog::read(provider, &raw).unwrap();
        for search in [
            "",
            "s",
            "time",
            "test",
            "review",
            "proj",
            "new",
            "persistent",
            "Hid",
            "::",
        ] {
            cases.push(json!({"kind":"catalog","snapshot":raw,"provider":provider,"persistent":ctx.persistent,"search":search}));
            actual.push(json!(
                catalog
                    .filtered(ctx, search)
                    .into_iter()
                    .map(|item| {
                        let title = if let Type::Skill(path) = &item.kind {
                            Some(path)
                        } else {
                            None
                        };
                        json!([item.id, item.title(), item.detail, title])
                    })
                    .collect::<Vec<_>>()
            ));
        }
    }
    assert_eq!(actual, reference(&cases));
}
#[test]
fn unconfirmed_missing_or_ambiguous_skill_does_not_pass_through_as_prose() {
    let ctx = context(Provider::Codex);
    let mut catalog = Catalog::read(ctx.provider, &snapshot(ctx.provider)).unwrap();
    let chosen = catalog.extra[1].clone();
    assert!(
        commands::resolve("/test-skill check", ctx, None, &catalog)
            .unwrap_err()
            .contains("Several")
    );
    let Outcome::Send(info) =
        commands::resolve("/test-skill check", ctx, Some(&chosen), &catalog).unwrap()
    else {
        panic!()
    };
    assert_eq!(info.skills, [json!({"name":"test-skill","path":"/b"})]);
    let local = commands::resolve("/new draft here", ctx, None, &catalog).unwrap();
    assert_eq!(local, Outcome::Local("new", "draft here"));
    assert!(matches!(
        commands::resolve("/new draft here", ctx, Some(&catalog.extra[2]), &catalog),
        Ok(Outcome::Send(_))
    ));
    let unreported = [
        "/unknown command",
        "/config",
        "/hidden",
        "/fast slow",
        "/compact sentence",
        "/goal",
    ];
    for item in unreported {
        assert!(
            commands::resolve(item, ctx, None, &catalog).is_err(),
            "{item}"
        );
    }
    catalog.extra.remove(1);
    assert!(commands::resolve("/test-skill check", ctx, Some(&chosen), &catalog).is_err());
    catalog.pending = true;
    assert_eq!(
        commands::resolve("/test-skill", ctx, None, &catalog),
        Ok(Outcome::Waiting)
    );
    catalog.pending = false;
    catalog.fault = Some("unavailable".into());
    assert_eq!(
        commands::resolve("/test-skill", ctx, None, &catalog),
        Err("unavailable".into())
    );
}
#[test]
fn codex_checks_and_goals_are_per_turn() {
    let ctx = context(Provider::Codex);
    let mut cases = Vec::new();
    let mut actual = Vec::new();
    for text in [
        "/goal resume",
        "/goal clear",
        "/goal  Explore\nboth options",
        "/review",
        "/review  Inspect $path",
    ] {
        let Outcome::Send(intent) =
            commands::resolve(text, ctx, None, &Catalog::default()).unwrap()
        else {
            panic!()
        };
        actual.push(json!([intent.goal, intent.review]));
        cases.push(json!({"kind":"intent","text":text}));
        assert!(
            commands::resolve(
                text,
                commands::Context { busy: true, ..ctx },
                None,
                &Catalog::default()
            )
            .is_err()
        );
    }
    assert_eq!(actual, reference(&cases));
    assert!(
        commands::resolve(
            "/goal clear",
            commands::Context {
                existing: false,
                ..ctx
            },
            None,
            &Catalog::default()
        )
        .is_err()
    );
}
#[test]
fn substitutions_and_malformed_fields_match_v1_without_reparsing_values() {
    let mut cases = Vec::new();
    let mut actual = Vec::new();
    for body in [
        "{{a}} {{constructor}} {{a}}",
        "{{ área }} \n{{行 2}}",
        "{{open",
        "}}",
        "{{}}",
        "{{a:b}}",
        "{{input 1}}",
        "{{-a}}",
        "{{{a}}}",
        "{{name}}",
        "{{a}}\n{{line}}",
        "plain",
    ] {
        let values =
            json!({"constructor":"{{a}}","a":"$1\n$2","line":"😀","name":"x".repeat(30_000)});
        for draft in ["", "A\n", "a\n\n"] {
            cases.push(json!({"kind":"template","text":body,"draft":draft,"values":values}));
            actual.push(match template::parse(body) {
                Ok(pattern) => {
                    let result = pattern.render(body, |i| {
                        values[&pattern.names[i]]
                            .as_str()
                            .unwrap_or_default()
                            .to_owned()
                    });
                    json!([pattern.names, result, template::append(draft, &result)])
                }
                Err(e) => json!(e),
            });
        }
    }
    assert_eq!(actual, reference(&cases));
}
#[test]
fn template_edits_check_the_original_and_keep_repeated_field_order() {
    use template::Template;
    let item = Template::new(None, " Example ", "{{input 1}} {{input 3}} {{input 1}}").unwrap();
    let mut data = template::edit(&[], None, Some(item.clone())).unwrap();
    data[0]["future"] = json!({"default":["Q","R"]});
    let pattern = template::parse(&item.body).unwrap();
    assert_eq!(pattern.names, ["input 1", "input 3"]);
    assert_eq!(pattern.next_name(), "input 2");
    let replacement = Template::new(Some(&item), "Next", "{{topic}}").unwrap();
    let next = template::edit(
        data.as_array().unwrap(),
        Some(&item),
        Some(replacement.clone()),
    )
    .unwrap();
    let list = next.as_array().unwrap();
    assert_eq!(list[0]["future"], data[0]["future"]);
    let second = Template::new(None, "Another", "Text").unwrap();
    let more = template::edit(list, None, Some(second.clone())).unwrap();
    assert_eq!(more[0], next[0]);
    assert_eq!(
        template::edit(more.as_array().unwrap(), Some(&second), None).unwrap(),
        next
    );
    assert!(
        template::edit(list, Some(&item), None)
            .unwrap_err()
            .contains("changed")
    );
    assert!(template::edit(list, None, Some(item.clone())).is_err());
    assert_eq!(
        template::edit(list, Some(&replacement), None).unwrap(),
        json!([])
    );
    assert!(Template::new(None, "", "ok").is_err());
    assert!(Template::new(None, "ok", " \n ").is_err());
}
