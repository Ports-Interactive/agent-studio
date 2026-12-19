#![cfg(not(target_family = "wasm"))]
use serde_json::{Value, json};
use std::process::{Command, Stdio};
use studio_capacity::{
    History, Names, Snapshot,
    resources::{self, Column, Engine, Tile, Usage},
    short_label,
    shutdown::{State, Waiting},
};

fn names() -> Names {
    let ids = "bench app ui phone agent game map land review data seed bridge engine stats small free kit workflow:w1:j1 screen:s1:j1 train:team/site docs design tests models solo";
    Names {
        chats: ids
            .split_whitespace()
            .map(|id| (id.into(), format!("Chat {id}")))
            .collect(),
        screens: [("s1".into(), "Screen one".into())].into(),
        workflows: [("w1".into(), "Workflow one".into())].into(),
    }
}
fn compare(path: &str, actual: &Value, expected: &Value) {
    match (actual, expected) {
        (Value::Number(a), Value::Number(e)) => assert_eq!(a.as_f64(), e.as_f64(), "{path}"),
        (Value::Object(a), Value::Object(e)) => {
            assert_eq!(
                a.len(),
                e.len(),
                "{path}: actual {:?}, expected {:?}",
                a.keys().collect::<Vec<_>>(),
                e.keys().collect::<Vec<_>>()
            );
            for (key, value) in a {
                compare(
                    &format!("{path}.{key}"),
                    value,
                    e.get(key)
                        .unwrap_or_else(|| panic!("unexpected key {path}.{key}")),
                )
            }
        }
        (Value::Array(a), Value::Array(e)) => {
            assert_eq!(a.len(), e.len(), "{path}");
            for (i, (x, y)) in a.iter().zip(e).enumerate() {
                compare(&format!("{path}[{i}]"), x, y)
            }
        }
        _ => assert_eq!(actual, expected, "{path}"),
    }
}
fn verify(cases: Vec<(Value, Value)>) {
    let mut node = Command::new("node")
        .arg("tests/v1.mjs")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("Node.js with TypeScript support");
    serde_json::to_writer(
        node.stdin.take().unwrap(),
        &cases.iter().map(|(raw, _)| raw).collect::<Vec<_>>(),
    )
    .unwrap();
    let output = node.wait_with_output().unwrap();
    assert!(output.status.success());
    let reference: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(cases.len(), reference.len());
    for (index, ((case, value), expected)) in cases.iter().zip(&reference).enumerate() {
        compare(&format!("{}[{index}]", case["case"]), value, expected);
    }
}
#[test]
fn one_activity_glyph_preserves_status_precedence() {
    use studio_capacity::{Mark, MarkKind::*, RowState};
    let states = (0..64)
        .map(|bits| RowState {
            asking: bits & 1 != 0,
            compacting: bits & 2 != 0,
            snoozed: bits & 4 != 0,
            limited: bits & 8 != 0,
            monitored: bits & 16 != 0,
            resting: bits & 32 != 0,
        })
        .collect::<Vec<_>>();
    let mut cases = vec![];
    for kinds in [
        vec![],
        vec![Waiting],
        vec![Turn],
        vec![Reserving],
        vec![Reserving, Game],
        vec![Turn, Tests, Train],
        vec![Waiting, Build, Turn],
    ] {
        for measuring in [false, true] {
            let marks = kinds
                .iter()
                .map(|&kind| Mark {
                    kind,
                    measuring: (kind == Reserving).then_some(measuring),
                    title: format!("{kind:?}"),
                })
                .collect::<Vec<_>>();
            let expected = states
                .iter()
                .map(|row| row.broker_mark(&marks))
                .collect::<Vec<_>>();
            cases.push((
                json!({"case":"glyph","rows":states,"marks":marks}),
                json!(expected),
            ));
        }
    }
    verify(cases)
}
fn snapshot_case(raw: Value, now: u64) -> (Value, Value) {
    let names = names();
    let mut ids = names.chats.keys().map(String::as_str).collect::<Vec<_>>();
    ids.sort();
    let actual=Snapshot::parse(raw.clone()).ok().map(|src|{
        let s=src.visible_at(now);
        json!({
            "snapshot":&*s,"busy":s.busy(),"reservations":s.reservation_title(&names),"queue":s.queue_title(),
            "holds":ids.iter().map(|id|s.hold(id,&names)).collect::<Vec<_>>(),
            "active":ids.iter().map(|id|s.active(id)).collect::<Vec<_>>(),
            "marks":s.marks(&ids,&names),"groups":s.turn_groups(),
            "notes":s.turns.iter().map(|t|t.note(now)).collect::<Vec<_>>(),
            "reasons":(0..s.slots.len()).map(|i|s.slot_reason(i)).collect::<Vec<_>>(),
        })
    });
    (
        json!({"case":"snapshot","raw":raw,"ids":ids,"now":now}),
        actual.unwrap_or_default(),
    )
}
#[test]
fn sidebar_delivery_matches_the_original_wire_in_both_directions_and_for_clipped_rows() {
    use studio_capacity::flight::{End, Flight};
    let mut cases = vec![];
    let send = Some(End::row(31.2, 25.2, 87.5, 32., 80., 720.));
    let read = Some(End::row(10.4, 10.4, 530., 32., 80., 720.));
    let above = Some(End::row(18., 12., 20., 32., 80., 720.));
    let below = Some(End::row(38., 31., 900., 32., 80., 720.));
    let end = |e: Option<End>| {
        e.map(|e| json!({"x":e.point.x,"y":e.point.y,"shown":e.shown,"left":e.left}))
    };
    let fine = |x: f64| (x * 1_000. + 0.5).floor() / 1_000.;
    for ratio in [0., 1., 1.25, 1.5, 2., 3.] {
        for (a, b) in [
            (send, read),
            (read, send),
            (send, above),
            (below, read),
            (send, send),
            (above, below),
            (None, read),
            (send, None),
            (None, None),
        ] {
            let actual=Flight::new(a,b,ratio,2.).map(|f|{
                let mut head=vec![];
                for ms in (0..f.arrives).step_by(4).chain([f.arrives,f.arrives+180]){
                    let p=f.frame(ms as f64);
                    head.push([fine(p.head.x),fine(p.head.y),fine(p.opacity)])
                }
                assert!(f.frame(0.).points.is_empty());
                let path=f.frame(f.arrives as f64).points;
                assert!(path.len()>=2);
                assert_eq!(f.frame(f.arrives as f64+240.).points.len(),path.len());
                assert!(f.frame(f.total as f64).points.is_empty());
                json!({"arrives":f.arrives,"line":f.line,"total":f.total,"lands":f.lands,"head":head})
            });
            cases.push((
                json!({"case":"flight","from":end(a),"to":end(b),"ratio":ratio}),
                actual.unwrap_or_default(),
            ));
        }
    }
    verify(cases)
}
#[test]
fn live_projection_across_phases_tasks_train_slots_and_broken_extensions() {
    let now = 1_770_000_000_000;
    let mut snapshot: Value = serde_json::from_str(include_str!("fixtures/snapshot.json")).unwrap();
    let mut cases = vec![
        snapshot_case(snapshot.clone(), now),
        snapshot_case(snapshot.clone(), now + 5000),
    ];
    for phase in ["lull", "queued", "open"] {
        snapshot["reservations"][0]["phase"] = phase.into();
        cases.push(snapshot_case(snapshot.clone(), now));
    }
    snapshot["reservations"][0]["conversationId"] = "app".into();
    snapshot["reservations"][0]["openedAt"] = (now - 60000).into();
    snapshot["reservations"][0]["scope"] = "computer".into();
    cases.push(snapshot_case(snapshot.clone(), now + 60000));
    snapshot["reservations"] = json!([]);
    snapshot["trains"][0]
        .as_object_mut()
        .unwrap()
        .remove("startedAt");
    for why in [
        "slots",
        "memory",
        "room",
        "line",
        "ramp",
        "compilers",
        "unknown",
    ] {
        snapshot["slots"][0]["why"] = why.into();
        cases.push(snapshot_case(snapshot.clone(), now));
    }
    snapshot["slots"][0]["granted"] = true.into();
    snapshot["works"][2]["run"] = "unknown".into();
    snapshot["works"][1]["weight"] = "unknown".into();
    snapshot["grants"][0]["weight"] = "unknown".into();
    cases.push(snapshot_case(snapshot.clone(), now));
    snapshot["turns"][1]["name"] = "other".into();
    snapshot["turns"][0]["grantedAt"] = "invalid".into();
    snapshot["builds"] = json!({"slots":true});
    snapshot["trains"][0]["cars"] = json!([null]);
    snapshot["messages"] = json!([{}]);
    cases.push(snapshot_case(snapshot, now));
    cases.push(snapshot_case(json!({"reservations":[]}), now));
    cases.push(snapshot_case(json!({"reservations":[{}]}), now));
    verify(cases)
}
fn history_case(raw: Value) -> (Value, Value) {
    let records = History::parse(raw.clone());
    let names = names();
    let turns = records
        .turns
        .iter()
        .map(|t| json!([t.id, t.waited_ms, t.waiting, t.ended()]))
        .collect::<Vec<_>>();
    let lines = records
        .reservations
        .iter()
        .map(|r| {
            json!([
                r.id,
                r.waited(),
                r.ended(),
                r.ran_beside
                    .iter()
                    .map(|b| b.title(&names))
                    .collect::<Vec<_>>(),
                r.frozen.iter().map(|f| f.processes).collect::<Vec<_>>(),
                r.stopped
                    .iter()
                    .flat_map(|s| s.programs.iter().map(|p| p.outcome()))
                    .collect::<Vec<_>>(),
                r.machine
                    .iter()
                    .flat_map(|m| m.programs.iter().map(|p| p.owner.title(&names)))
                    .collect::<Vec<_>>()
            ])
        })
        .collect::<Vec<_>>();
    (
        json!({"case":"history","raw":raw}),
        json!({"totals":records.totals,"turns":turns,"records":lines}),
    )
}

#[test]
fn reservation_history_does_not_mix_turns_unknown_kinds_or_damaged_rows() {
    let mut history: Value = serde_json::from_str(include_str!("fixtures/history.json")).unwrap();
    let mut cases = vec![history_case(history.clone()), history_case(Value::Null)];
    let mut later = history[0].clone();
    later["kind"] = "slot".into();
    let items = history.as_array_mut().unwrap();
    items.extend([later, Value::Null, json!({"id":1})]);
    history[0]["held"] = json!("broken");
    history[0]["frozen"][0]["processes"] = "unknown".into();
    history[0]["machine"]["samples"] = "unknown".into();
    history[0]["endedBy"] = "reply".into();
    history[0]["others"] = json!([null]);
    history[2]["endedBy"] = "closed".into();
    history[2]["waiting"] = "broken".into();
    cases.push(history_case(history));
    verify(cases)
}

fn svg(tile: &Tile) -> Value {
    let path = |area: bool, studio: bool| {
        tile.runs
            .iter()
            .map(|run| {
                let mut points = vec![];
                if area {
                    points.push(format!("M{:.1},100", run[0].x * 600.))
                }
                for (i, p) in run.iter().enumerate() {
                    points.push(format!(
                        "{}{:.1},{:.1}",
                        if i == 0 && !area { "M" } else { "L" },
                        p.x * 600.,
                        100. - 100. * if studio { p.studio } else { p.total }
                    ));
                }
                if area {
                    points.push(format!("L{:.1},100 Z", run.last().unwrap().x * 600.))
                }
                points.join(" ")
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    json!({"total":path(true,false),"studio":path(true,true),"line":path(false,false)})
}
fn resources_case(raw: Value) -> (Value, Value) {
    let data=Usage::parse(raw.clone()).map(|u|{
        let names=names();
        let owners=u.details.as_ref().map(|d|&d.owners[..]).unwrap_or_default();
        let ids=owners.iter().map(|o|json!([o.owner.id(),o.owner.resource_name(&names),o.owner.chat()])).collect::<Vec<_>>();
        let orders=[Column::Cpu,Column::Memory,Column::Gpu,Column::GpuMemory].map(|c|resources::sorted(owners.iter(),c,&names).iter().map(|o|o.owner.id()).collect::<Vec<_>>());
        let profiles=u.tiles(u.history.as_deref().unwrap_or_default()).iter().map(svg).collect::<Vec<_>>();
        json!({"meters":u.meters(),"point":u.point(),"owners":ids,"orders":orders,"profiles":profiles})
    });
    (
        json!({"case":"resources","raw":raw}),
        data.unwrap_or_default(),
    )
}
#[test]
fn cpu_memory_gpu_shares_history_and_columns() {
    let mut raw: Value = serde_json::from_str(include_str!("fixtures/resources.json")).unwrap();
    let mut cases = vec![resources_case(raw.clone())];
    raw["details"]["owners"][0]["owner"]["chat"] = "workflow:w1:j2".into();
    raw["cpu"]["studio"] = 90.0.into();
    raw["history"][0][0] = 1_769_999_000_000_u64.into();
    raw["history"][2][6] = Value::Null;
    cases.push(resources_case(raw.clone()));
    raw.as_object_mut().unwrap().remove("gpu");
    cases.push(resources_case(raw.clone()));
    raw["details"]["owners"][0]["owner"] = "robot".into();
    cases.push(resources_case(raw));
    verify(cases)
}

#[test]
fn statuses_labels_charts_and_shutdown_steps() {
    let percent = [0., 0.04, 0.25, 2.55, 2.44, 4.25, 9.96, 10.5, 90.];
    let bytes = [
        0.,
        12.,
        512. * 1048576.,
        4.24 * 1073741824.,
        128. * 1073741824.,
    ];
    let labels = [
        "`cd /project && cargo build`",
        "Open `PUSHD 'with spaces'; test`",
        "X `Set-Location \"folder\"; cargo`",
        "`cd not-alone`",
        "`cd a; `",
        "plain",
    ];
    let engines = [
        "3D",
        "LegacyOverlay",
        "VideoProcessing",
        "Cuda",
        "VideoEncode",
        "Security",
    ];
    let waiting = [
        Waiting::default(),
        Waiting {
            chats: 1,
            workflows: 2,
        },
        Waiting {
            chats: 0,
            workflows: 1,
        },
        Waiting {
            chats: 3,
            workflows: 0,
        },
    ];
    let display = (
        json!({"case":"display","percent":percent,"bytes":bytes,"labels":labels,"engines":engines,"waiting":waiting}),
        json!({
            "percent":percent.map(resources::percent),"bytes":bytes.map(resources::memory),"labels":labels.map(short_label),
            "engines":engines.map(|kind|Engine{kind:kind.into(),utilization:0.}.name()),"waiting":waiting.map(|w|w.text())
        }),
    );
    let mut inputs = vec![];
    let mut actual = vec![];
    for state in [
        State::Off,
        State::Watching,
        State::Counting { until: 120000 },
        State::Shutting { asked: false },
        State::Shutting { asked: true },
    ] {
        for armed in [true, false] {
            for busy in [true, false] {
                let now = 100000;
                inputs.push(json!({"state":state,"armed":armed,"busy":busy,"now":now}));
                actual.push(state.next(armed, busy, now))
            }
        }
    }
    verify(vec![
        display,
        (json!({"case":"states","inputs":inputs}), json!(actual)),
    ])
}
