//! Local Playwright driver for the real Rust/WASM surface controller.
//! Not linked into the PWA or any library consumer.
#![cfg(target_family = "wasm")]
use serde_json::{Value, json};
use studio_surfaces::{Action, Bounds, Content, Event, Key, Look, Surfaces};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct Browser(Surfaces);

fn decode(input: &str) -> Result<Value, String> {
    serde_json::from_str(input).map_err(|_| "Invalid browser fixture".into())
}
fn key(id: &str) -> Key {
    Key::new("qa", id)
}

#[wasm_bindgen]
impl Browser {
    #[wasm_bindgen(constructor)]
    pub fn start() -> Result<Browser, String> {
        Surfaces::browser().map(Browser)
    }
    pub fn open(&self, id: &str, kind: &str, input: &str) -> Result<(), String> {
        let content = match kind {
            "artifact" => Content::artifact(input),
            "visual" => Content::visual(input),
            "inline" => Content::card(
                "desk",
                serde_json::from_value(decode(input)?).map_err(|_| "Invalid group")?,
            )?,
            "files" => Content::files("desk", decode(input)?, 0)?,
            "compare" => Content::compare("desk", decode(input)?)?,
            "screen" => Content::screen("desk", decode(input)?, json!({"count":1}), "powershell")?,
            "published" => Content::published("a8060af3-e868-4378-98f8-22c110e93280", input),
            _ => return Err("Unknown test page".into()),
        };
        self.0.open(key(id), content)
    }
    pub fn position(&self, id: &str, x: i32, y: i32, w: i32, h: i32) {
        self.0.place(
            &key(id),
            Bounds::new(x, y, w, h).clipped_to(Bounds::new(0, 0, 1200, 800)),
        );
    }
    pub fn hide(&self, id: &str) {
        self.0.hide(&key(id))
    }
    pub fn close(&self, id: &str) {
        self.0.close(&key(id))
    }
    pub fn reload(&self, id: &str) {
        self.0.reload(&key(id))
    }
    pub fn retain(&self, chat: &str) {
        self.0.retain_chat(chat)
    }
    pub fn clear(&self) {
        self.0.clear()
    }
    pub fn light(&self, id: &str) -> Result<(), String> {
        self.0.set_look(&key(id), Look::light())
    }
    pub fn answer(&self, id: u32, success: bool, text: &str) -> Result<(), String> {
        let result = if success {
            Ok(decode(text)?)
        } else {
            Err(text.into())
        };
        self.0.complete(id as u64, result);
        Ok(())
    }
    pub async fn next(&self) -> Result<String, String> {
        let event = self.0.events().recv().await.map_err(|_| "Closed")?;
        let value = match event {
            Event::Ready { key } => json!({"kind":"ready","surface":key.id}),
            Event::Height { key, height } => {
                json!({"kind":"height","surface":key.id,"height":height})
            }
            Event::Focus { key, focused } => {
                json!({"kind":"focus","surface":key.id,"focused":focused})
            }
            Event::Scroll { key, places } => {
                json!({"kind":"scroll","surface":key.id,"places":places})
            }
            Event::Lighting { mode } => json!({"kind":"lighting","mode":mode}),
            Event::Playback { key, playing } => {
                json!({"kind":"playback","surface":key.id,"playing":playing})
            }
            Event::Duration { key, seconds } => {
                json!({"kind":"duration","surface":key.id,"seconds":seconds})
            }
            Event::Expand { key } => json!({"kind":"expand","surface":key.id}),
            Event::ReadPast { key, pixels, wheel } => {
                json!({"kind":"readPast","surface":key.id,"pixels":pixels,"wheel":wheel})
            }
            Event::AdjacentGroup { key, forward } => {
                json!({"kind":"adjacent","surface":key.id,"forward":forward})
            }
            Event::Selected { key, index } => {
                json!({"kind":"selected","surface":key.id,"index":index})
            }
            Event::Close { key } => json!({"kind":"close","surface":key.id}),
            Event::External { key, url } => json!({"kind":"external","surface":key.id,"url":url}),
            Event::Failure { message, .. } => json!({"kind":"failure","message":message}),
            Event::Request(request) => {
                json!({"kind":"request","surface":request.key.id,"id":request.id,"command":request.command(),"args":request.args(),"environment":request.environment})
            }
            Event::Action { key, id, action } => {
                let action = match action {
                    Action::Copy { text } => json!({"kind":"copy","text":text}),
                    Action::Run { shell, text } => json!({"kind":"run","shell":shell,"text":text}),
                    Action::Chat { text, send } => json!({"kind":"chat","text":text,"send":send}),
                    Action::Open { url } => json!({"kind":"open","url":url}),
                };
                json!({"kind":"action","surface":key.id,"id":id,"action":action})
            }
            Event::Views { .. } => return Err("Unexpected native renderer event".into()),
        };
        Ok(value.to_string())
    }
}
