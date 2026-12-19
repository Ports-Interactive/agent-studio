//! JSON-lines bridge for qa/domain.mjs. No fixture or test branch in the app.
use serde_json::{Value, json};
use std::io::{self, BufRead};
use studio_domain::{Activity, Event, Message, Store, decode, history};
fn main() {
    for row in io::stdin().lock().lines() {
        let mut request: Value = serde_json::from_str(&row.unwrap()).unwrap();
        if let Some(probe) = request["probe"].as_array_mut() {
            let decisions = probe
                .iter_mut()
                .map(|item| Event::from_wire(item.take()).is_ok())
                .collect::<Vec<_>>();
            println!("{}", json!(decisions));
            continue;
        }
        if let Some(moves) = request["moves"].as_array() {
            let mut store = Store::default();
            if request["order"].is_object() {
                store
                    .meta_mut()
                    .extra
                    .insert("sidebarOrder".into(), request["order"].clone());
            }
            let mut result = Vec::new();
            for step in moves {
                store.sidebar_move(
                    decode(step["space"].clone()).unwrap(),
                    &decode::<Vec<String>>(step["ids"].clone()).unwrap(),
                    step["id"].as_str().unwrap(),
                    step["to"].as_u64().unwrap() as usize,
                    step["now"].as_u64().unwrap(),
                );
                result.push(store.meta.extra.get("sidebarOrder").cloned());
            }
            println!("{}", json!(result));
            continue;
        }
        if let Some(workspace) = request.get_mut("workspace") {
            let store = Store::open(workspace.take()).unwrap();
            let prompts = store
                .chats()
                .map(|c| history(&c.messages))
                .collect::<Vec<_>>();
            println!(
                "{}",
                json!({"workspace":store.export().unwrap(),"prompts":prompts})
            );
        } else {
            let mut message: Message = decode(request["message"].take()).unwrap();
            let mut activity = Activity::from_message(&message);
            let mut updates = Vec::new();
            let mixed = request["mixed"] == true;
            for item in request["events"].as_array_mut().unwrap() {
                match Event::from_wire(item.take()) {
                    Ok(event) => {
                        activity.apply(&mut message, event);
                    }
                    Err(_) if mixed => {}
                    Err(e) => panic!("Invalid reference event: {e}"),
                }
                updates.push(json!(message));
            }
            println!("{}", json!(updates));
        }
    }
}
