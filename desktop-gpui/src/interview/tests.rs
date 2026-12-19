use super::{model::*, schema};
use serde_json::{Value, json};

const ID: &str = "a691312f-9874-4288-9c10-f15d048c9ca7";
const RUN: &str = "4bb5e196-5271-4c3d-af02-901315a69515";
impl Response {
    fn payload(&self) -> (&'static str, Value) {
        let Destination::Request(method, input) = self.destination() else {
            panic!("A local page cannot be a provider request");
        };
        (method, input)
    }
}

fn target() -> Target {
    Target::chat("chat", RUN, Some("connection"))
}
fn request() -> Value {
    json!({"id":ID,"status":"pending","revision":1,"questions":[
        {"id":"a","header":"Task","question":"Choose one","multiSelect":false,"options":[{"label":"A"},{"label":"B"}]},
        {"id":"b","header":"Places","question":"Choose any","multiSelect":true,"options":[{"label":"C"},{"label":"D"}]},
        {"id":"c","question":"Your answer","options":[],"multiSelect":false}
    ]})
}
fn receipt(mode: &str) -> Value {
    json!({"id":ID,"status":"pending","runId":RUN,"revision":1,"mode":mode,"serverName":"Example"})
}
fn layout() -> Value {
    json!({"type":"object","properties":{
        "title":{"type":"string","minLength":1,"maxLength":3,"pattern":"^[^0-9]+$"},
        "visitors":{"type":"integer","minimum":1,"maximum":6,"default":2},
        "clock":{"type":"number","maximum":10.5},
        "confirmed":{"type":"boolean"},
        "meal":{"type":"string","oneOf":[{"const":"veg","title":"Vegetarian"},{"const":"standard","title":"Standard"}]},
        "extras":{"type":"array","items":{"type":"string","anyOf":[{"const":"tea","title":"Tea"},{"const":"water","title":"Water"}]},"minItems":1},
        "date":{"type":"string","format":"date"},
        "mail":{"type":"string","format":"email"}
    },"required":["title","visitors","confirmed","meal"]})
}
fn private() -> Value {
    let mut v = receipt("form");
    v["message"] = "Choose your options.".into();
    v["fields"] = json!(schema::parse(&layout()).unwrap());
    v
}
fn form() -> Session {
    let mut s = Session::new(target(), receipt("form"));
    let response = s.issue(Action::Fetch).unwrap();
    assert!(s.settle(response.ticket(), Ok(private())));
    s
}
fn input(s: &mut Session) -> &mut Private {
    let Body::Mcp(_, Some(body)) = &mut s.body else {
        panic!("missing private input")
    };
    body
}
fn questions(s: &mut Session) -> &mut Questions {
    let Body::Questions(items) = &mut s.body else {
        panic!("missing questions")
    };
    items
}
#[test]
fn paging_allows_gaps_until_final_submission_and_preserves_answers() {
    let mut s = Session::new(target(), request());
    assert!(s.issue(Action::Submit).is_none());
    let q = questions(&mut s);
    q.page = 2;
    q.answers[2].enter(&q.items[2], "  custom  ".into());
    assert!(s.issue(Action::Submit).is_none());
    let q = questions(&mut s);
    q.page = 0;
    q.answers[0].choose(&q.items[0], 0);
    q.answers[0].enter(&q.items[0], " Different ".into());
    assert!(q.answers[0].selected.is_empty());
    q.answers[0].choose(&q.items[0], 1);
    assert!(q.answers[0].custom.is_empty());
    q.page = 1;
    q.answers[1].choose(&q.items[1], 0);
    q.answers[1].choose(&q.items[1], 1);
    q.answers[1].enter(&q.items[1], " C ".into());
    assert!(q.complete());
    assert!(s.issue(Action::Submit).is_none());
    assert!(!s.replace(target(), request()));
    let mut newer = request();
    newer["revision"] = 2.into();
    assert!(s.replace(target(), newer));
    let q = questions(&mut s);
    assert_eq!(q.page, 1);
    q.page = 2;
    let sent = s.issue(Action::Submit).unwrap();
    let (method, payload) = sent.payload();
    assert_eq!(method, "answer_question");
    assert_eq!(
        payload,
        json!({"runId":RUN,"connectionId":"connection","answer":{"requestId":ID,"skipped":false,"answers":[
            {"id":"a","values":["B"]},{"id":"b","values":["C","D"]},{"id":"c","values":["custom"]}
        ]}})
    );
    assert!(s.issue(Action::Skip).is_none());
    s.settle(sent.ticket(), Err("offline".into()));
    assert_eq!(s.error, "offline");
    let retry = s.issue(Action::Submit).unwrap();
    assert!(!s.settle(sent.ticket(), Ok(Value::Null)));
    assert!(s.settle(retry.ticket(), Ok(Value::Null)));
    assert!(s.hidden() && questions(&mut s).answers.is_empty());
    assert!(s.issue(Action::Submit).is_none());
}
#[test]
fn skip_applies_to_the_entire_call_and_agent_drafts_are_inert() {
    let mut s = Session::new(
        Target::Writing,
        json!({"id":"toolId","revision":5,"questions":[{"question":"Partial"}]}),
    );
    assert!(s.issue(Action::Skip).is_none());
    assert!(s.replace(target(), request()));
    let issued = s.issue(Action::Skip).unwrap();
    assert_eq!(
        issued.payload().1["answer"],
        json!({"requestId":ID,"answers":[],"skipped":true})
    );
    s.close();
    assert!(!s.settle(issued.ticket(), Ok(Value::Null)));
    assert!(!s.replace(target(), request()));
    assert!(!s.active());
}
#[test]
fn foreign_stale_malformed_or_secret_requests_never_emit_an_answer() {
    for (field, value) in [
        ("isSecret", Value::Bool(true)),
        ("question", " \t".into()),
        ("id", "c".into()),
        ("options", json!([{"label":"A"},{"label":"A"}])),
    ] {
        let mut q = request();
        q["questions"][0][field] = value;
        assert!(Session::new(target(), q).issue(Action::Skip).is_none());
    }
    let mut s = Session::new(target(), receipt("form"));
    assert!(s.replace(Target::chat("chat", RUN, Some("another")), receipt("form")));
    assert!(s.issue(Action::Fetch).is_none());
    let mut s = Session::new(target(), request());
    let sent = s.issue(Action::Skip).unwrap();
    let mut closed = request();
    closed["status"] = "cancelled".into();
    closed["revision"] = 3.into();
    assert!(s.replace(target(), closed));
    assert!(!s.replace(target(), request()));
    assert!(!s.settle(sent.ticket(), Ok(Value::Null)));
    assert!(s.issue(Action::Skip).is_none());
    assert!(
        Session::new(Target::History, request())
            .issue(Action::Submit)
            .is_none()
    );
    assert!(!Session::new(Target::chat("chat", "elsewhere", None), receipt("url")).active());
}
#[test]
fn approval_has_exactly_two_explicit_run_bound_actions() {
    let mut plan = json!({"id":ID,"revision":1,"status":"pending","planApproval":{"action":"exit","text":"A full plan"},"questions":[
        {"id":"approval","header":"Plan mode","question":"Approve?","multiSelect":false,"options":[{"label":"Approve"},{"label":"Decline"}]}
    ]});
    for approve in [false, true] {
        let mut s = Session::new(target(), plan.clone());
        assert!(s.issue(Action::Submit).is_none());
        assert!(s.issue(Action::Skip).is_none());
        let sent = s.issue(Action::Plan(approve)).unwrap();
        assert_eq!(
            sent.payload().1["answer"]["answers"],
            json!([{"id":"approval","values":[if approve{"Approve"}else{"Decline"}]}])
        );
        s.settle(sent.ticket(), Ok(Value::Null));
        let Body::Approval(p) = &s.body else { panic!() };
        assert_eq!(p.decision, Some(approve));
        assert!(s.issue(Action::Plan(true)).is_none());
    }
    plan["planApproval"]["text"] = Value::Null;
    assert!(!Session::new(target(), plan.clone()).active());
    plan["planApproval"]["action"] = "enter".into();
    assert!(Session::new(target(), plan.clone()).active());
    assert!(!Session::new(Target::History, plan.clone()).active());
    assert!(!Session::new(Target::workflow(RUN), plan).active());
}
#[test]
fn mcp_validates_types_formats_unicode_defaults_and_nested_enums_against_host_rules() {
    let mut s = form();
    assert!(s.issue(Action::Accept).is_none());
    let f = input(&mut s);
    assert_eq!(f.values["visitors"], 2);
    f.values.insert("confirmed".into(), false.into());
    f.values.insert("title".into(), "愛🌿".into());
    f.values.insert("meal".into(), "veg".into());
    f.values.insert("clock".into(), "4.125".into());
    let extras = f
        .fields
        .iter()
        .position(|field| field.key == "extras")
        .unwrap();
    f.toggle(extras, 1);
    f.toggle(extras, 0);
    f.toggle(extras, 0);
    for (key, value) in [
        ("visitors", "2.5"),
        ("visitors", "0"),
        ("visitors", "7"),
        ("clock", "nan"),
        ("meal", "Vegetarian"),
        ("mail", "na"),
        ("date", "2026-02-30"),
        ("title", "123"),
        ("title", "四文字以上"),
    ] {
        let prior = f.values.insert(key.into(), value.into());
        assert!(f.content().is_err());
        if let Some(old) = prior {
            f.values.insert(key.into(), old);
        } else {
            f.values.remove(key);
        }
    }
    assert_eq!(
        f.content().unwrap(),
        json!({"title":"愛🌿","meal":"veg","visitors":2,"confirmed":false,"clock":4.125,"extras":["water"]})
    );
    f.values.remove("extras");
    let event = s.issue(Action::Accept).unwrap();
    let (method, output) = event.payload();
    assert_eq!(method, "manage_elicitation");
    let content = &output["input"]["content"];
    assert!(schema::valid_content(
        &schema::parse(&layout()).unwrap(),
        content
    ));
    assert!(content.get("extras").is_none());
    assert!(s.settle(event.ticket(), Ok(Value::Null)));
    assert!(matches!(s.body, Body::Mcp(_, None)));
}
#[test]
fn mcp_retry_keeps_typed_fields_and_never_reuses_a_foreign_private_body() {
    let mut s = Session::new(target(), receipt("form"));
    let fetch = s.issue(Action::Fetch).unwrap();
    assert_eq!(fetch.payload().1["input"], json!({"requestId":ID}));
    let mut wrong = private();
    wrong["serverName"] = "Other".into();
    s.settle(fetch.ticket(), Ok(wrong));
    assert!(matches!(s.body, Body::Mcp(_, None)));
    let retry = s.issue(Action::Fetch).unwrap();
    s.settle(retry.ticket(), Ok(private()));
    input(&mut s).values.insert("title".into(), "AB".into());
    assert!(!s.replace(target(), receipt("form")));
    let decline = s.issue(Action::Decline).unwrap();
    assert_eq!(
        decline.payload().1["input"],
        json!({"requestId":ID,"action":"decline"})
    );
    s.settle(decline.ticket(), Err("retry".into()));
    assert_eq!(input(&mut s).values["title"], "AB");
    let cancel = s.issue(Action::Cancel).unwrap();
    let mut closed = receipt("form");
    closed["status"] = "cancelled".into();
    closed["revision"] = 2.into();
    s.replace(target(), closed);
    assert!(!s.settle(cancel.ticket(), Ok(Value::Null)));
    assert!(matches!(s.body, Body::Mcp(_, None)));
}
#[test]
fn receipt_identity_is_stable_even_if_the_revision_number_is_reused() {
    for (field, value) in [
        ("runId", "7ce22009-a29f-4748-baf7-684359367372"),
        ("serverName", "Elsewhere"),
        ("mode", "url"),
    ] {
        let mut s = form();
        input(&mut s).values.insert("title".into(), "A".into());
        assert!(!s.replace(target(), receipt("form")));
        assert_eq!(input(&mut s).values["title"], "A");
        let mut other = receipt("form");
        other[field] = value.into();
        assert!(s.replace(target(), other));
        assert!(matches!(s.body, Body::Mcp(_, None)));
        assert!(s.issue(Action::Accept).is_none());
    }
}
#[test]
fn unsupported_objects_and_urls_are_rejected_and_continuing_is_a_separate_choice() {
    assert!(
        schema::parse(
            &json!({"type":"object","properties":{"nested":{"type":"object","properties":{}}}})
        )
        .is_err()
    );
    let mut s = Session::new(target(), receipt("url"));
    for url in [
        "file:///tmp/test",
        "data:text/plain,no",
        "http://example.invalid",
        "https://name@example.invalid",
        "javascript:alert(1)",
        "https://example.invalid/page",
    ] {
        let fetch = s.issue(Action::Fetch).unwrap();
        let mut body = receipt("url");
        body["fields"] = json!([]);
        body["url"] = url.into();
        body["message"] = "Visit".into();
        s.settle(fetch.ticket(), Ok(body));
        assert!(s.issue(Action::Accept).is_none());
        if !url.ends_with("/page") {
            assert!(s.issue(Action::Open).is_none())
        }
    }
    let refused = s.issue(Action::Open).unwrap();
    assert!(matches!(
        refused.destination(),
        Destination::Page("https://example.invalid/page")
    ));
    assert!(s.settle(refused.ticket(), Err("Page unavailable".into())));
    assert!(s.issue(Action::Accept).is_none());
    let open = s.issue(Action::Open).unwrap();
    assert!(!s.settle(refused.ticket(), Ok(Value::Null)));
    let stale = Session::new(target(), receipt("url"))
        .issue(Action::Fetch)
        .unwrap();
    assert!(!s.settle(stale.ticket(), Ok(Value::Null)));
    assert!(s.settle(open.ticket(), Ok(Value::Null)));
    assert!(s.active());
    let accept = s.issue(Action::Accept).unwrap();
    assert_eq!(
        accept.payload().1["input"],
        json!({"requestId":ID,"action":"accept"})
    );
}
