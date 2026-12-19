//! User changes are typed independently of GPUI. Preserve unrecognised
//! settings and mutate only the selected part of the step.
use super::*;
use crate::workflows::catalog::highest_reasoning;
use studio_domain::iso;
use studio_workflow::{Schedule, TRIGGERS, TriggerHours, webhook_secret};

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub(in crate::workflows) enum StepEdit {
    Title,
    Key,
    OnError,
    Retries,
    RetryDelay,
    Value(String),
    Trigger,
    Active,
    Secret,
    Place(&'static str),
    Path(&'static str),
    Folder(&'static str),
    Provider,
    Account,
    Model,
    Reasoning,
    Chat,
    ScreenComputer,
    Toggle(String, String),
    Add(&'static str),
    Remove(&'static str, usize),
    PairName(&'static str, String),
    Pair(&'static str, String),
    AddPair(&'static str),
    RemovePair(&'static str, String),
}
impl StepEdit {
    pub(in crate::workflows) fn field(key: impl Into<String>) -> Self {
        Self::Value(key.into())
    }
}
fn valid_clock(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() == 5
        && b[2] == b':'
        && b[..2].iter().chain(&b[3..]).all(u8::is_ascii_digit)
        && b[..2] < b"24"[..]
        && b[3..] < b"60"[..]
}
fn add_schedule(zone: &str, now: u64) -> Value {
    json!(Schedule {
        id: editor::local_id(),
        timezone: zone.into(),
        since: Some(iso(now)),
        ..Default::default()
    })
}
fn set_trigger(
    n: &mut WorkflowNode,
    kind: &str,
    catalog: &Catalog,
    now: u64,
) -> Result<(), String> {
    let Some((_, name)) = TRIGGERS.iter().find(|p| p.0 == kind) else {
        return Err("No such trigger.".into());
    };
    let cfg = &mut n.config;
    if kind == "webhook" && string(&cfg["webhook"]["secret"]).is_empty() {
        cfg["webhook"]["secret"] = webhook_secret()?.into();
    }
    if kind == "schedule" && values(&cfg["schedules"]).is_empty() {
        cfg["schedules"] = Value::Array(vec![add_schedule(catalog.timezone(), now)]);
    }
    cfg["trigger"] = kind.into();
    if matches!(n.title.as_str(), "" | "Start" | "Trigger")
        || TRIGGERS.iter().any(|p| p.1 == n.title)
    {
        n.title = (*name).into();
    }
    Ok(())
}
fn schedule_reset(cfg: &mut Value, now: u64) {
    if let Some(schedules) = cfg.get_mut("schedules").and_then(Value::as_array_mut) {
        let stamp = iso(now);
        for slot in schedules.iter_mut().filter(|s| s.is_object()) {
            slot["since"] = stamp.clone().into()
        }
    }
}
fn number(text: &str) -> f64 {
    text.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.)
        .unwrap_or(0.)
}
fn clean(path: &str, value: Value) -> Option<Value> {
    let text = string(&value);
    let last = path.rsplit('/').next().unwrap_or_default();
    match last {
        "choices" => Some(json!(text.split('\n').collect::<Vec<_>>())),
        "name" | "version" | "id" => Some(text.trim().into()),
        "every" if path == "watch/every" => Some((number(text) as u64).max(1).into()),
        "interval" | "count" => Some((number(text) as u64).max(1).into()),
        "amount" => Some(json!(number(text))),
        "timeout" => Some((number(text) as u64).into()),
        "at" | "from" | "to" if !valid_clock(text) => None,
        _ => Some(value),
    }
}
fn location_mut<'a>(config: &'a mut Value, part: &str) -> &'a mut Value {
    if part == "watch" {
        &mut config["watch"]
    } else {
        config
    }
}
fn remove(object: &mut Value, key: &str) {
    if let Some(map) = object.as_object_mut() {
        map.remove(key);
    }
}
fn normalize_missing(config: &mut Value, defaults: &Value) {
    if !config.is_object() {
        *config = defaults.clone();
        return;
    }
    let Some(obj) = defaults.as_object() else {
        return;
    };
    for (key, value) in obj {
        if let Some(old) = config.get_mut(key) {
            if value.is_object() {
                normalize_missing(old, value);
            }
        } else {
            config[key] = value.clone();
        }
    }
}
fn apply(
    node: &mut WorkflowNode,
    key: StepEdit,
    value: Value,
    catalog: &Catalog,
    prefs: &Preferences,
    now: u64,
) -> Result<bool, String> {
    use StepEdit::*;
    let text = string(&value);
    match key {
        Title => {
            node.title = text.into();
            return Ok(false);
        }
        Key => {
            node.key = text.trim().into();
            return Ok(false);
        }
        OnError => {
            node.on_error = text.into();
            return Ok(false);
        }
        Retries => {
            node.retries = number(text) as u64;
            return Ok(false);
        }
        RetryDelay => {
            node.retry_delay = number(text);
            return Ok(false);
        }
        _ => {}
    }
    if matches!(node.kind.as_str(), "screenData" | "screenAction")
        && matches!(&key, Value(path) if path == "screenId")
        && !text.is_empty()
        && !catalog
            .screens
            .get(string(&node.config["environmentId"]))
            .is_some_and(|choices| choices.iter().any(|(id, _)| id == text))
    {
        return Err("That screen is no longer available here.".into());
    }
    let defaults = studio_workflow::node_config(&node.kind, &node.config)?;
    normalize_missing(&mut node.config, &defaults);
    let cfg = &mut node.config;
    let mut remember = false;
    match key {
        Value(path) => {
            let Some(value) = clean(&path, value) else {
                return Ok(false);
            };
            let pointer = format!("/{path}");
            if let Some(target) = cfg.pointer_mut(&pointer) {
                *target = value
            } else if !path.contains('/') {
                cfg[path.as_str()] = value
            } else {
                return Err("The step changed. Open it again.".into());
            }
            if path.starts_with("hours/") {
                schedule_reset(cfg, now)
            }
        }
        Toggle(path, choice) => {
            let day = path.ends_with("/days");
            let Some(items) = cfg
                .pointer_mut(&format!("/{path}"))
                .and_then(serde_json::Value::as_array_mut)
            else {
                return Err("The list changed.".into());
            };
            let item = if day {
                json!(choice.parse::<u8>().map_err(|_| "Invalid day.")?)
            } else {
                choice.into()
            };
            items.retain(|v| v != &item);
            if value == true {
                items.push(item)
            }
            if path.starts_with("hours/") {
                schedule_reset(cfg, now)
            }
        }
        Active => {
            if text == "always" {
                remove(cfg, "hours");
            } else if !cfg["hours"].is_object() {
                // The new-hours control starts Monday to Friday. The schema
                // fallback for older records with missing days is all week.
                cfg["hours"] = json!(TriggerHours {
                    days: vec![1, 2, 3, 4, 5],
                    timezone: catalog.timezone().into(),
                    ..Default::default()
                });
            }
            schedule_reset(cfg, now);
        }
        Trigger => set_trigger(node, text, catalog, now)?,
        Secret => {
            cfg["webhook"]["secret"] = webhook_secret()?.into();
        }
        Add(field) => {
            let Some(items) = cfg[field].as_array_mut() else {
                return Err("The list changed.".into());
            };
            let i = items.len() + 1;
            let item = match field {
                "inputs" => {
                    json!({"name":format!("input{i}"),"label":"","default":"","multiline":false})
                }
                "schedules" => add_schedule(catalog.timezone(), now),
                "values" => json!({"name":format!("value{i}"),"value":"","json":false}),
                _ => return Err("Unknown list.".into()),
            };
            items.push(item);
        }
        Remove(field, index) => {
            if let Some(items) = cfg[field].as_array_mut()
                && index < items.len()
            {
                items.remove(index);
            }
        }
        PairName(field, original) => {
            let Some(map) = cfg[field].as_object_mut() else {
                return Err("The list changed.".into());
            };
            let next = text.trim();
            if next != original {
                if next.is_empty() {
                    return Err("Enter a name.".into());
                }
                if map.contains_key(next) {
                    return Err("Another value has this name.".into());
                }
                if let Some(v) = map.remove(&original) {
                    map.insert(next.into(), v);
                }
            }
        }
        Pair(field, name) => {
            if let Some(target) = cfg[field].get_mut(&name) {
                *target = value
            }
        }
        AddPair(field) => {
            let mut name = "name".to_owned();
            let mut n = 2;
            while cfg[field].get(&name).is_some() {
                name = format!("name{n}");
                n += 1;
            }
            cfg[field][&name] = "".into();
        }
        RemovePair(field, name) => remove(&mut cfg[field], &name),
        Provider => {
            let defaults = prefs.agent(Some(text));
            cfg["provider"] = text.into();
            cfg["connectionId"] = "".into();
            cfg["model"] = defaults.model.into();
            cfg["reasoning"] = defaults.reasoning.into();
            remove(cfg, "persistent");
            remember = true;
        }
        Account => {
            cfg["connectionId"] = text.into();
            remember = true;
        }
        Model => {
            let id = string(&cfg["connectionId"]);
            let listed = if id == "workflow" { "" } else { id };
            let next = catalog
                .models_for(string(&cfg["provider"]), listed)
                .iter()
                .find(|m| m.id == text);
            let levels = next.map_or(&[][..], |m| m.levels.as_slice());
            if !levels.iter().any(|l| l == string(&cfg["reasoning"])) {
                cfg["reasoning"] = highest_reasoning(levels).into();
            }
            if !next.is_some_and(|m| m.persistent) {
                remove(cfg, "persistent");
            }
            cfg["model"] = text.into();
            remember = true;
        }
        Reasoning => {
            if text == "persistent" && node.kind == "agent" && cfg["provider"] == "codex" {
                cfg["persistent"] = true.into()
            } else {
                cfg["reasoning"] = text.into();
                remove(cfg, "persistent");
            }
            remember = true;
        }
        Place(part) => {
            let parent = location_mut(cfg, part);
            if text.is_empty() {
                remove(parent, "location");
            } else {
                let Some(mut target) = catalog.location(text) else {
                    return Err("This computer is unavailable.".into());
                };
                target.path = string(&parent["location"]["path"]).into();
                parent["location"] = json!(target);
            }
            if part == "agent" {
                parent["connectionId"] = "".into();
            }
        }
        Path(part) | Folder(part) => {
            if part == "chat" {
                cfg["chat"]["path"] = text.into();
            } else {
                let parent = location_mut(cfg, part);
                if !parent["location"].is_object() {
                    let Some(target) = catalog.location(&catalog.here) else {
                        return Err("Choose a computer for this folder.".into());
                    };
                    parent["location"] = json!(target);
                }
                parent["location"]["path"] = text.into();
            }
        }
        Chat => {
            cfg["conversationId"] = if text == "from-value" {
                "{{trigger.json.conversationId}}"
            } else {
                text
            }
            .into()
        }
        ScreenComputer => {
            cfg["environmentId"] = text.into();
            cfg["screenId"] = "".into();
        }
        _ => {}
    }
    Ok(remember)
}
impl Workflows {
    pub(in crate::workflows) fn edit_step(
        &mut self,
        key: StepEdit,
        value: Value,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Pane::Step(id) = &self.page.pane else {
            return;
        };
        let Some(draft) = self.drafts.get_mut(&self.page.id) else {
            return;
        };
        let refresh_screens = key == StepEdit::ScreenComputer;
        let mut result = Ok(false);
        if !draft.patch(id, |node| {
            result = apply(node, key, value, &self.catalog, &self.prefs, millis())
        }) {
            return;
        }
        match result {
            Ok(true) => {
                if let Some(step) = draft.node(id) {
                    let c = &step.config;
                    self.prefs.remember(
                        string(&c["provider"]),
                        c["connectionId"].as_str(),
                        string(&c["model"]),
                        string(&c["reasoning"]),
                    );
                    self.save_preferences(cx);
                }
            }
            Ok(false) => {}
            Err(error) => cx.emit(Event::Flash(error)),
        }
        if refresh_screens {
            self.need_screens(cx);
        }
        self.changed(cx);
    }
    pub(in crate::workflows) fn insert_value(
        &mut self,
        path: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((edit, value)) = self.fields.insert(path, w, cx) {
            self.edit(fields::Scope::Page, edit, value.into(), w, cx)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::super::{Catalog, Machine, Preferences, catalog::Model};
    use super::{StepEdit, apply, valid_clock};
    use serde_json::json;
    use studio_workflow::{Point, new_definition, new_node};
    #[test]
    fn trigger_changes_rotate_only_on_request_and_resume_schedules_from_now() {
        let mut node = new_definition("Example", json!({"kind":"user"}), 0)
            .unwrap()
            .graph
            .nodes
            .remove(0);
        let c = Catalog {
            timezone: "America/Sao_Paulo".into(),
            ..Default::default()
        };
        let prefs = Preferences::default();
        apply(
            &mut node,
            StepEdit::Trigger,
            json!("schedule"),
            &c,
            &prefs,
            5000,
        )
        .unwrap();
        assert_eq!(node.title, "Schedule");
        assert_eq!(node.config["schedules"][0]["timezone"], c.timezone);
        let first = node.config["schedules"][0]["since"].clone();
        apply(
            &mut node,
            StepEdit::Active,
            json!("hours"),
            &c,
            &prefs,
            8000,
        )
        .unwrap();
        assert_ne!(node.config["schedules"][0]["since"], first);
        assert_eq!(node.config["hours"]["days"], json!([1, 2, 3, 4, 5]));
        assert!(!valid_clock("24:00"));
        assert!(valid_clock("23:59"));
        node.title = "Watch branches".into();
        apply(
            &mut node,
            StepEdit::Trigger,
            json!("webhook"),
            &c,
            &prefs,
            9000,
        )
        .unwrap();
        assert_eq!(node.title, "Watch branches");
        let before = node.config["webhook"]["secret"].clone();
        assert!(before.as_str().is_some_and(|s| !s.is_empty()));
        apply(&mut node, StepEdit::Secret, json!(true), &c, &prefs, 9500).unwrap();
        assert_ne!(node.config["webhook"]["secret"], before);
    }
    #[test]
    fn screen_choices_follow_the_step_environment_and_retire_on_catalog_replacement() {
        let graph = new_definition("Steps", json!({"kind":"user"}), 0)
            .unwrap()
            .graph;
        let mut node = new_node("screenAction", Point::default(), &graph).unwrap();
        let host = studio_domain::new_id();
        let peer = studio_domain::new_id();
        let first = studio_domain::new_id();
        let second = studio_domain::new_id();
        let mut c = Catalog::default();
        c.screens
            .insert(host.clone(), vec![(first.clone(), "Report".into())]);
        c.screens
            .insert(peer.clone(), vec![(second.clone(), "Report".into())]);
        let prefs = Preferences::default();
        let change = |node: &mut _, c: &Catalog, key, text: &str| {
            apply(node, key, json!(text), c, &prefs, 0)
        };
        let pick = StepEdit::field("screenId");
        change(&mut node, &c, StepEdit::ScreenComputer, &host).unwrap();
        change(&mut node, &c, pick.clone(), &first).unwrap();
        assert_eq!(node.config["screenId"], first);
        change(&mut node, &c, StepEdit::ScreenComputer, &peer).unwrap();
        assert_eq!(node.config["screenId"], "");
        assert!(change(&mut node, &c, pick.clone(), &first).is_err());
        assert_eq!(node.config["screenId"], "");
        change(&mut node, &c, pick.clone(), &second).unwrap();
        assert_eq!(node.config["screenId"], second);
        c.screens.clear();
        assert!(change(&mut node, &c, pick, &second).is_err());
    }
    #[test]
    fn agent_model_and_computer_changes_preserve_only_valid_selections() {
        let mut def = new_definition("Example", json!({"kind":"user"}), 0).unwrap();
        let mut node = new_node("agent", Point::default(), &def.graph).unwrap();
        let host = studio_domain::new_id();
        let mut c = Catalog {
            computers: vec![Machine {
                id: host.clone(),
                computer_id: studio_domain::new_id(),
                ..Machine::default()
            }],
            ..Default::default()
        };
        c.models.insert(
            ("codex".into(), String::new()),
            vec![Model {
                id: "new".into(),
                levels: vec!["medium".into(), "xhigh".into()],
                ..Default::default()
            }],
        );
        let prefs = Preferences::default();
        apply(&mut node, StepEdit::Provider, json!("codex"), &c, &prefs, 0).unwrap();
        apply(
            &mut node,
            StepEdit::Account,
            json!("workflow"),
            &c,
            &prefs,
            0,
        )
        .unwrap();
        apply(
            &mut node,
            StepEdit::Reasoning,
            json!("persistent"),
            &c,
            &prefs,
            0,
        )
        .unwrap();
        apply(&mut node, StepEdit::Model, json!("new"), &c, &prefs, 0).unwrap();
        assert!(node.config.get("persistent").is_none());
        assert_eq!(node.config["reasoning"], "xhigh");
        assert_eq!(node.config["connectionId"], "workflow");
        apply(
            &mut node,
            StepEdit::Place("agent"),
            json!(host),
            &c,
            &prefs,
            0,
        )
        .unwrap();
        assert_eq!(node.config["connectionId"], "");
        assert_eq!(node.config["location"]["environmentId"], host);
        def.graph.nodes.push(node);
        assert!(def.validate().is_ok());
    }
    #[test]
    fn arbitrary_parameter_names_and_templates_round_trip_without_path_interpolation() {
        let mut node = new_node("screenAction", Point::default(), &Default::default()).unwrap();
        let c = Catalog::default();
        let p = Preferences::default();
        apply(
            &mut node,
            StepEdit::AddPair("params"),
            json!(true),
            &c,
            &p,
            0,
        )
        .unwrap();
        apply(
            &mut node,
            StepEdit::PairName("params", "name".into()),
            json!("group/setting"),
            &c,
            &p,
            0,
        )
        .unwrap();
        apply(
            &mut node,
            StepEdit::Pair("params", "group/setting".into()),
            json!("{{now}}"),
            &c,
            &p,
            0,
        )
        .unwrap();
        assert_eq!(node.config["params"]["group/setting"], "{{now}}");
    }
}
