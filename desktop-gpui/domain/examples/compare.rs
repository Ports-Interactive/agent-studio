//! JSON-lines bridge for qa/domain.mjs. No fixture or test branch in the app.
use serde_json::{Value, json};
use std::io::{self, BufRead};
use studio_domain::{Activity, Message, Store, decode, history};
fn main() {
    for row in io::stdin().lock().lines() {
        let mut request: Value = serde_json::from_str(&row.unwrap()).unwrap();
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
            for item in request["events"].as_array_mut().unwrap() {
                activity.apply(&mut message, decode(item.take()).unwrap());
                updates.push(json!(message));
            }
            println!("{}", json!(updates));
        }
    }
}
