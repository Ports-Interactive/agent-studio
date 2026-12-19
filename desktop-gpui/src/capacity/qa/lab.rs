//! Private integration-test module, deliberately outside the product module tree.
//! For a sealed QA profile only. See ../README.md for the harness hooks.
//! Private test harness. No real shutdown, alerts, hardware sampling or reservation.
use super::*;
use crate::capacity::Event;
use std::cell::Cell;
thread_local! {
 static ARMED:Cell<bool>=const{Cell::new(false)};
 static SUBMITTED:Cell<u32>=const{Cell::new(0)};
 static MOCKED:Cell<u32>=const{Cell::new(0)};
 static INJECT:Cell<u64>=const{Cell::new(32)};
}
fn chat(n: u64) -> String {
    format!("e3a5be10-2b03-48d5-8057-{n:012}")
}
fn fixture(value: &mut Value, now: u64) {
    let roster = [
        "ui", "app", "bench", "game", "land", "bridge", "design", "data", "review", "docs",
        "engine", "map", "stats", "tests", "phone", "agent", "seed", "small", "free", "kit",
        "models",
    ];
    let map = |v: &mut Value| {
        if let Some(i) = roster.iter().position(|key| v == key) {
            *v = Value::String(chat((i + 1) as u64));
        }
    };
    match value {
        Value::Object(entries) => {
            for (k, v) in entries {
                if matches!(k.as_str(), "conversationId" | "chat" | "from" | "to") {
                    map(v)
                } else if k == "waiting" && v.is_array() {
                    for id in v.as_array_mut().unwrap() {
                        map(id)
                    }
                } else {
                    fixture(v, now)
                }
            }
        }
        Value::Array(entries) => {
            for v in entries {
                fixture(v, now)
            }
        }
        Value::Number(n) => {
            if let Some(t) = n
                .as_u64()
                .filter(|t| *t > 1_700_000_000_000 && *t < 1_800_000_000_000)
            {
                *value = Value::from(now + t - 1_770_000_000_000);
            }
        }
        _ => {}
    }
}
impl Studio {
    pub(super) fn lab_report(&self) -> Value {
        json!({"mocked":MOCKED.get(),"submitted":SUBMITTED.get(),"armed":ARMED.get()})
    }
    pub(super) fn lab_snapshot(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut snapshot: Value = serde_json::from_str(include_str!(
            "../../../capacity/tests/fixtures/snapshot.json"
        ))
        .unwrap();
        let index = INJECT.get();
        INJECT.set(index + 1);
        snapshot["revision"] = json!(index);
        if !index.is_multiple_of(2) {
            snapshot["messages"] = json!([])
        }
        fixture(&mut snapshot, millis());
        self.host_event("studio-pc", snapshot, w, cx);
    }
    pub(super) fn lab_event(
        &mut self,
        event: &Event,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Event::Request {
            id,
            method,
            ref args,
        } = *event
        else {
            return false;
        };
        assert!(self.ws().inspect.is_some());
        let value = match method {
            "resource_usage" => {
                let now = millis();
                let mut state: Value = serde_json::from_str(include_str!(
                    "../../../capacity/tests/fixtures/resources.json"
                ))
                .unwrap();
                fixture(&mut state, now);
                let gib = 1024. * 1024. * 1024.;
                state["history"] = Value::Array(
                    (0..181)
                        .map(|i| {
                            let x = i as f64;
                            json!([
                                now - (180 - i) * 2500,
                                50. + 12. * (x / 7.).sin()
                                    + 11. * (x / 3.5).sin()
                                    + 6. * (x / 0.7).sin(),
                                17. + 6. * (x / 7.).sin() + 7. * (x / 2.2).sin(),
                                (gib * (22. + (x / 13.).sin() + x / 60.)).round() as u64,
                                (gib * (6. + (x / 7.).sin() + x / 80.)).round() as u64,
                                35. + 14. * (x / 5.).sin()
                                    + 11. * (x / 2.).sin()
                                    + 4. * (x / 0.73).sin(),
                                10. + 4. * (x / 5.).sin() + 2. * (x / 2.).sin()
                            ])
                        })
                        .collect(),
                );
                state
            }
            "desktop_notification" => Value::Null,
            "set_shutdown_watch" => {
                ARMED.set(args["armed"] == true);
                json!({"armed":ARMED.get(),"running":[]})
            }
            "shutdown_watch" if ARMED.get() => json!({"armed":true,"running":[]}),
            "shut_down_computer" => {
                SUBMITTED.set(SUBMITTED.get() + 1);
                json!("running")
            }
            _ => return false,
        };
        MOCKED.set(MOCKED.get() + 1);
        self.ws()
            .capacity
            .view
            .update(cx, |view, cx| view.accept(id, Ok(value), w, cx));
        true
    }
}
