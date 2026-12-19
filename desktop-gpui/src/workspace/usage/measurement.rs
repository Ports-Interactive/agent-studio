//! Context comes from the latest compatible reply, the selected model and
//! the provider's capacity reading. Imported histories can lack a prior
//! prompt estimate, so finding that reply can traverse the entire chat.
//! Cache just one projection and no Arc or Weak to the editable history.
use super::{Settings, UsageSnapshot, Value, Workspace, quota};
use quota::{ContextPace, ContextReading};
use studio_domain::Store;

#[derive(Default)]
pub(super) struct Measurements {
    selected: Option<Selected>,
    #[cfg(test)]
    computations: usize,
}
struct Selected {
    chat: String,
    navigation: u64,
    context_revision: u64,
    light: bool,
    offered: Capacity,
    model: Capacity,
    reading: ContextReading,
    pace: ContextPace,
}

#[derive(Default)]
struct Capacity {
    tokens: Option<u64>,
    source: Option<String>,
}

impl Capacity {
    fn matches(&self, tokens: Option<u64>, source: Option<&str>) -> bool {
        self.tokens == tokens && self.source.as_deref() == source
    }
    fn capture(tokens: Option<u64>, source: Option<&str>) -> Self {
        Self {
            tokens,
            source: source.map(str::to_owned),
        }
    }
}

impl Measurements {
    fn read(
        &mut self,
        store: &Store,
        id: &str,
        settings: &Settings,
        model: &Value,
        snapshot: Option<&UsageSnapshot>,
    ) -> (ContextReading, ContextPace) {
        let chat = store.get(id);
        let on = snapshot
            .and_then(|s| s.context.as_ref())
            .unwrap_or(&Value::Null);
        let tokens = on["tokens"].as_u64();
        let source = on["source"].as_str();
        let window = model["contextWindow"].as_u64();
        let origin = model["contextSource"].as_str();
        // Every edit, remote replacement, metadata change and start or
        // finish advances navigation. During a streamed reply, observing
        // just its usage and compaction avoids rescanning a long import
        // on every text fragment or measurement from a concurrent reply.
        if chat.is_some()
            && let Some(item) = &self.selected
            && item.chat == id
            && item.navigation == store.navigation_revision()
            && item.light == store.is_light(id)
            && (!item.reading.streaming || item.context_revision == store.context_revision(id))
            && item.offered.matches(tokens, source)
            && item.model.matches(window, origin)
        {
            return (item.reading.clone(), item.pace.clone());
        }
        #[cfg(test)]
        {
            self.computations += 1;
        }
        let reading = quota::measured_context(chat, settings, model, snapshot);
        let pace = quota::context_pace(chat, settings, &reading);
        self.selected = chat.map(|_| Selected {
            chat: id.to_owned(),
            navigation: store.navigation_revision(),
            context_revision: store.context_revision(id),
            light: store.is_light(id),
            offered: Capacity::capture(tokens, source),
            model: Capacity::capture(window, origin),
            reading: reading.clone(),
            pace: pace.clone(),
        });
        (reading, pace)
    }
}
impl Workspace {
    pub(super) fn measured(&self, snap: Option<&UsageSnapshot>) -> (ContextReading, ContextPace) {
        self.usage.context.borrow_mut().read(
            &self.store,
            &self.active,
            self.settings(),
            self.model().unwrap_or(&Value::Null),
            snap,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Measurements, UsageSnapshot};
    use serde_json::{Value, json};
    use std::{collections::HashMap, sync::Arc};
    use studio_domain::{Chat, Event, Message, Provider, Settings, Status, Store, Update, new_id};

    fn measurement(
        store: &Store,
        id: &str,
        cache: &mut Measurements,
        model: &Value,
        snap: Option<&UsageSnapshot>,
    ) -> super::ContextReading {
        cache
            .read(store, id, &store.get(id).unwrap().settings, model, snap)
            .0
    }
    fn saved(input: u64) -> Chat {
        let settings = Settings::default();
        let mut chat = Chat::new(settings.clone(), None, 1);
        let mut reply = Message::reply(settings, 2);
        reply.status = Status::Complete;
        reply
            .extra
            .insert("usage".into(), json!({"contextInput":input}));
        reply
            .extra
            .insert("fileChanges".into(), json!({"revision":1,"edits":[]}));
        chat.messages.push(Arc::new(reply));
        chat
    }
    #[test]
    fn repeated_readings_are_constant_work_and_release_no_chat_leases() {
        let mut cache = Measurements::default();
        let mut store = Store::default();
        let whole = saved(50);
        let id = whole.id.clone();
        store.load(whole.clone(), vec![]).unwrap();
        let model = json!({"contextWindow":1000,"contextSource":"catalog"});
        for _ in 0..50 {
            let value = measurement(&store, &id, &mut cache, &model, None);
            assert_eq!(value.percent, Some(5.));
        }
        assert_eq!(cache.computations, 1);
        let snapshot = store.snapshot(&id).unwrap();
        assert_eq!(Arc::strong_count(&snapshot), 2);
        assert_eq!(Arc::weak_count(&snapshot), 0);
        drop(snapshot);
        assert!(store.release_work(&id));
        measurement(&store, &id, &mut cache, &model, None);
        assert_eq!(cache.computations, 2);
        store.hydrate(whole.clone()).unwrap();
        measurement(&store, &id, &mut cache, &model, None);
        assert_eq!(cache.computations, 3);

        let mut next = whole;
        Arc::make_mut(&mut next.messages[0])
            .extra
            .insert("usage".into(), json!({"contextInput":150}));
        let previous = store.revision();
        store
            .receive(None, vec![Arc::new(next)], &[], HashMap::new(), false)
            .unwrap();
        assert_eq!(store.revision(), previous);
        assert_eq!(
            measurement(&store, &id, &mut cache, &model, None).percent,
            Some(15.)
        );
        let mut reported = UsageSnapshot {
            context: Some(json!({"tokens":1500,"source":"provider"})),
            ..Default::default()
        };
        assert_eq!(
            measurement(&store, &id, &mut cache, &model, Some(&reported)).percent,
            Some(10.)
        );
        reported.context = Some(json!({"tokens":1500,"source":"new owner"}));
        assert_eq!(
            measurement(&store, &id, &mut cache, &model, Some(&reported)).source,
            "new owner"
        );
        let changed = json!({"contextWindow":3000,"contextSource":"profile"});
        assert_eq!(
            measurement(&store, &id, &mut cache, &changed, None).percent,
            Some(5.)
        );
        let other = saved(300);
        let peer = other.id.clone();
        store.load(other, vec![]).unwrap();
        assert_eq!(
            measurement(&store, &peer, &mut cache, &changed, None).percent,
            Some(10.)
        );
        assert_eq!(
            measurement(&store, &id, &mut cache, &changed, None).percent,
            Some(5.)
        );
    }

    #[test]
    fn stream_observation_invalidates_the_running_chat_without_rescanning_idle_ones() {
        let mut store = Store::default();
        let computer = new_id();
        let env = new_id();
        let account = new_id();
        let conn = new_id();
        store.meta_mut().fleet=serde_json::from_value(json!({
            "computers":[{"id":computer,"name":"Fixture"}],
            "environments":[{"id":env,"computerId":computer,"name":"Local","platform":"windows"}],
            "accounts":[{"id":account,"name":"Local","provider":"codex","purpose":"personal"}],
            "connections":[{"id":conn,"environmentId":env,"accountId":account,"profile":"isolated"}],
        })).unwrap();
        let chat = Chat::new(
            Settings {
                provider: Provider::Codex,
                connection_id: Some(conn),
                ..Default::default()
            },
            None,
            1,
        );
        let id = chat.id.clone();
        store.insert(chat).unwrap();
        let idle = saved(20);
        let peer = idle.id.clone();
        store.load(idle, vec![]).unwrap();
        let run = store
            .start(&id, Some("Continue".into()), Default::default(), 2)
            .unwrap();
        let nav = store.navigation_revision();
        let mut cache = Measurements::default();
        let mut other = Measurements::default();
        let model = json!({"contextWindow":100});
        assert!(measurement(&store, &id, &mut cache, &model, None).streaming);
        assert_eq!(
            measurement(&store, &peer, &mut other, &model, None).reported,
            Some(20)
        );
        for n in [1, 2] {
            let event =
                Event::from_wire(json!({"kind":"usage","revision":n,"contextInput":n*10})).unwrap();
            assert_eq!(store.apply(&run.run_id, event), Update::Changed);
            assert_eq!(store.navigation_revision(), nav);
            assert_eq!(
                measurement(&store, &id, &mut cache, &model, None).reported,
                Some(n * 10)
            );
            assert_eq!(
                measurement(&store, &peer, &mut other, &model, None).reported,
                Some(20)
            );
        }
        let observed = store.context_revision(&id);
        let start = store.revision();
        // Provider text carries the entire answer at that point. Repeating
        // an unchanged string would be deduplicated by the reducer.
        for n in 1..=64 {
            let delta = Event::Text {
                text: "x".repeat(n),
            };
            assert_eq!(store.apply(&run.run_id, delta), Update::Changed);
            assert_eq!(
                measurement(&store, &id, &mut cache, &model, None).reported,
                Some(20)
            );
        }
        let duplicate = Event::Text {
            text: "x".repeat(64),
        };
        assert_eq!(store.apply(&run.run_id, duplicate), Update::Ignored);
        assert_eq!(store.revision(), start + 64);
        assert_eq!(store.context_revision(&id), observed);
        let old = Event::from_wire(json!({"kind":"usage","revision":1,"contextInput":80})).unwrap();
        assert_eq!(store.apply(&run.run_id, old), Update::Ignored);
        assert_eq!(store.context_revision(&id), observed);
        assert_eq!(cache.computations, 3);
        assert_eq!(other.computations, 1);

        let compact = Event::Compaction {
            compaction: json!({"id":new_id(),"revision":1,"usageRevision":2,"status":"complete"}),
        };
        assert_eq!(store.apply(&run.run_id, compact), Update::Changed);
        assert!(store.context_revision(&id) > observed);
        assert!(
            measurement(&store, &id, &mut cache, &model, None)
                .reported
                .is_none()
        );
        let latest =
            Event::from_wire(json!({"kind":"usage","revision":3,"contextInput":15})).unwrap();
        assert_eq!(store.apply(&run.run_id, latest), Update::Changed);
        assert_eq!(
            measurement(&store, &id, &mut cache, &model, None).reported,
            Some(15)
        );
        assert_eq!(cache.computations, 5);
        assert_eq!(store.navigation_revision(), nav);
        let last = store.edit(&id).unwrap().messages.last_mut().unwrap();
        Arc::make_mut(last)
            .extra
            .insert("promptTokensEstimate".into(), json!(12));
        assert!(measurement(&store, &id, &mut cache, &model, None).calibrated);
        store.edit(&id).unwrap().settings.model = "another".into();
        assert!(
            measurement(&store, &id, &mut cache, &model, None)
                .reported
                .is_none()
        );
        assert_eq!(cache.computations, 7);
        store
            .finish(&run.run_id, Status::Complete, None, Some(20), 22)
            .unwrap();
        assert!(!measurement(&store, &id, &mut cache, &model, None).streaming);
    }
}
