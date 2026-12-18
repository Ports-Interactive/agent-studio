use super::*;

fn normalized(config: Value) -> Result<(WorkflowGraph, Vec<GraphIssue>), String> {
    let input = studio_domain::decode::<Save>(json!({
        "name":"Daily",
        "nodes":[{"key":"daily","id":"daily_step","type":"start","config":config},
                 {"key":"finish","type":"end"}],
        "edges":[{"id":"edge","source":"daily","target":"finish"}]
    }))?;
    normalize(input.nodes, input.edges)
}

#[test]
fn editing_schedules_keeps_existing_origins_and_restarts_only_on_changes_to_hours_or_resume() {
    let a = "2026-10-19T12:00:00.000Z";
    let b = "2026-10-19T13:00:00.000Z";
    let c = "2026-10-19T16:00:00.000Z";
    let d = "2026-10-19T17:00:00.000Z";
    let mut config = json!({"trigger":"schedule","schedules":[{"id":"s1","every":"days","at":"08:00"}],
        "hours":{"days":[1,2,3,4,5],"from":"08:00","to":"20:00","timezone":"America/Sao_Paulo"}});
    let (mut graph, issues) = normalized(config.clone()).unwrap();
    assert!(issues.is_empty(), "{issues:?}");
    let mut before = WorkflowDefinition::default();
    retain_clocks(&mut graph, &before, a).unwrap();
    assert_eq!(graph.nodes[0].config["hours"], config["hours"]);
    assert_eq!(graph.nodes[0].config["schedules"][0]["since"], a);
    before.graph = graph;
    config["schedules"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"s2","every":"hours","interval":2}));
    let (mut graph, _) = normalized(config.clone()).unwrap();
    retain_clocks(&mut graph, &before, b).unwrap();
    assert_eq!(graph.nodes[0].config["schedules"][0]["since"], a);
    assert_eq!(graph.nodes[0].config["schedules"][1]["since"], b);
    before.graph = graph;
    restart_schedules(&mut before, c);
    assert!(
        crate::summary::list(&before.graph.nodes[0].config["schedules"])
            .iter()
            .all(|s| s["since"] == c)
    );
    config["hours"] = json!({"from":"09:00","to":"17:00"});
    let (mut graph, _) = normalized(config.clone()).unwrap();
    retain_clocks(&mut graph, &before, d).unwrap();
    assert_eq!(
        graph.nodes[0].config["hours"]["timezone"],
        TimeZone::system().iana_name().unwrap_or("UTC")
    );
    assert!(
        crate::summary::list(&graph.nodes[0].config["schedules"])
            .iter()
            .all(|s| s["since"] == d)
    );
    before.graph = graph;
    config["hours"] = Value::Null;
    let (mut graph, _) = normalized(config).unwrap();
    retain_clocks(&mut graph, &before, "2026-10-19T18:00:00.000Z").unwrap();
    assert!(graph.nodes[0].config.get("hours").is_none());
    assert_eq!(
        graph.nodes[0].config["schedules"][0]["since"],
        "2026-10-19T18:00:00.000Z"
    );
}

#[test]
fn agent_hours_require_a_valid_clock_day_and_time_zone() {
    for value in [
        json!({"from":"8:00"}),
        json!({"days":[7]}),
        json!("weekdays"),
        json!([1, 2]),
    ] {
        assert!(
            normalized(json!({"hours":value}))
                .unwrap_err()
                .contains("hours of daily do not read")
        );
    }
    assert!(
        normalized(json!({"hours":{"timezone":"Nowhere/City"}}))
            .unwrap_err()
            .contains("time zone")
    );
    assert!(
        studio_domain::decode::<Save>(
            json!({"name":"Bad","automatic":"off","nodes":[],"edges":[]})
        )
        .is_err()
    );
}

#[test]
fn editing_webhooks_preserves_an_existing_generated_key_and_saved_node_positions() {
    let config = json!({"trigger":"webhook"});
    let (mut first, _) = normalized(config.clone()).unwrap();
    let mut before = WorkflowDefinition::default();
    let at = "2026-10-19T12:00:00.000Z";
    retain_clocks(&mut first, &before, at).unwrap();
    let size = text(&first.nodes[0].config["webhook"]["secret"]).len();
    assert!(size >= 16);
    before.graph = first;
    let (mut second, _) = normalized(config).unwrap();
    retain_clocks(&mut second, &before, at).unwrap();
    assert!(before.graph.nodes[0].config["webhook"] == second.nodes[0].config["webhook"]);
    second.nodes[0].position = Point { x: 112.0, y: -19.0 };
    let nodes = studio_domain::decode(json!(second.nodes)).unwrap();
    let edges = studio_domain::decode(json!(second.edges)).unwrap();
    let (reopened, issues) = normalize(nodes, edges).unwrap();
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(reopened.nodes[0].position, second.nodes[0].position);
    assert_eq!(reopened.edges, second.edges);
}

#[test]
fn missing_connections_are_reported_while_unique_references_still_work() {
    let input = studio_domain::decode::<Save>(json!({"name":"Test",
        "nodes":[{"key":"first","id":"valid","type":"start"},{"key":"Bad Name","type":"end"}],
        "edges":[{"source":"valid","target":"Bad Name"},{"source":"missing","target":"Bad Name"}]
    }))
    .unwrap();
    let (graph, issues) = normalize(input.nodes, input.edges).unwrap();
    assert!(node_key_valid(&graph.nodes[1].key));
    assert!(
        issues
            .iter()
            .any(|i| i.blocking && i.message.contains("missing step"))
    );
    assert_eq!(graph.edges.len(), 1);
    assert_eq!(graph.edges[0].source, graph.nodes[0].id);
    assert_eq!(graph.edges[0].target, graph.nodes[1].id);
    assert_eq!(graph.edges[0].source_port, "out");
}
