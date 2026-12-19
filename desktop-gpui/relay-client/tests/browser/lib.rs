//! WebAssembly adapter used only by tests/browser.mjs, loaded from an ephemeral origin.
//! All session, cache, synchronization and job operations use the library under test.
#![cfg(target_family = "wasm")]
use serde_json::{Value, json};
use std::{cell::Cell, rc::Rc};
use studio_relay::{Error, Handoff, Relay, Replica, SessionListener, ViewerReview};
use wasm_bindgen::prelude::*;

fn error(e: Error) -> JsValue {
    format!("{e:?}").into()
}
type Test<T> = Result<T, JsValue>;

#[wasm_bindgen]
pub struct Viewer {
    relay: Relay,
    replica: Replica,
    lost: Rc<Cell<bool>>,
    _listener: SessionListener,
    review: Option<Box<ViewerReview>>,
}

#[wasm_bindgen]
pub async fn open(key: String) -> Test<Viewer> {
    let environment = Relay::environment_id().map_err(error)?;
    let relay = if key.is_empty() {
        Relay::restore(&environment)
            .await
            .map_err(error)?
            .ok_or_else(|| error(Error::SignedOut))?
    } else {
        Relay::pair("", &environment, &key, None)
            .await
            .map_err(error)?
    };
    let replica = Replica::load(&relay).await.map_err(error)?;
    let lost = Rc::new(Cell::new(false));
    let state = lost.clone();
    let listener = relay
        .on_session_end(move || state.set(true))
        .map_err(error)?;
    Ok(Viewer {
        relay,
        replica,
        lost,
        _listener: listener,
        review: None,
    })
}

#[wasm_bindgen]
impl Viewer {
    pub fn connected(&self) -> bool {
        self.relay.is_connected()
    }
    pub async fn notifications(&self, view: &str, chat: &str) -> Test<bool> {
        let body = json!({"viewId":view,"revision":1,"conversationId":chat});
        let response = self.relay.notification_view(&body).await.map_err(error)?;
        let status = self.relay.push_status().await.map_err(error)?;
        // An invalid body can never create a subscription. Exercise both unsuccessful
        // paths on a new, isolated session. Never contact a push service.
        let rejected = matches!(
            self.relay.push_register(&json!({})).await,
            Err(Error::Http(400))
        );
        self.relay.push_remove().await.map_err(error)?;
        Ok(response == json!({"ok":true,"close":[]})
            && status["enabled"] == false
            && rejected
            && matches!(self.relay.push_test().await, Err(Error::Http(400))))
    }
    pub fn notified(&self) -> bool {
        self.lost.get()
    }
    pub fn device(&self) -> String {
        self.relay.environment().into()
    }
    pub fn workspace(&self) -> String {
        self.relay.binding().workspace_id.clone()
    }
    pub fn light(&self) -> bool {
        self.replica.is_light()
    }
    pub fn pending(&self) -> bool {
        self.replica.pending()
    }
    pub fn count(&self) -> usize {
        self.replica.chats().count()
    }
    pub fn title(&self, id: &str) -> Option<String> {
        self.replica.chat(id)?["title"].as_str().map(str::to_owned)
    }
    pub fn find_title(&self, title: &str) -> Option<String> {
        self.replica.chats().find(|chat| chat["title"] == title)?["id"]
            .as_str()
            .map(str::to_owned)
    }
    pub fn remove(&mut self, id: &str) -> Test<()> {
        self.replica.delete_chat(id).map_err(error)
    }
    pub fn instructions(&self, claude: bool) -> Option<String> {
        self.replica.meta()[if claude {
            "claudeInstructions"
        } else {
            "codexInstructions"
        }]
        .as_str()
        .map(str::to_owned)
    }
    pub fn update_instructions(&mut self, claude: bool, text: &str) -> Test<()> {
        let mut next = self.replica.meta().clone();
        next[if claude {
            "claudeInstructions"
        } else {
            "codexInstructions"
        }] = text.into();
        self.replica.set_meta(next).map_err(error)
    }
    pub fn draft(&self, key: &str) -> Option<String> {
        self.replica.drafts().find(|v| v["key"] == key)?["text"]
            .as_str()
            .map(str::to_owned)
    }
    pub fn edit(&mut self, key: &str, text: &str) -> Test<()> {
        self.replica
            .put_draft(key, text, &json!({"images":[{"ignored":true}]}))
            .map_err(error)
    }
    pub fn put(&mut self, chat: &str) -> Test<()> {
        let value: Value = serde_json::from_str(chat).map_err(|_| error(Error::InvalidRequest))?;
        self.replica.put_chat(value).map_err(error)
    }
    pub async fn save(&mut self) -> Test<()> {
        self.replica.save(&self.relay).await.map_err(error)
    }
    pub async fn handoff(&mut self, mode: &str) -> Test<String> {
        let review = if mode == "review" {
            self.review = None;
            None
        } else {
            Some(self.review.take().ok_or_else(|| error(Error::Conflict))?)
        };
        let open = Rc::new(Cell::new(true));
        let active = open.clone();
        match self.replica.handoff(&self.relay,review,move||active.get(),|_|{
            if mode=="cancel"{open.set(false);}
            if mode=="reject"{return Err(Error::InvalidResponse);}
            Ok(())
        }).await.map_err(error)?{
            Handoff::Review(review)=>{
                let status=json!({"ready":review.ready(),"skipped":review.items().len()-review.ready()});
                self.review=Some(review);
                Ok(status.to_string())
            }
            Handoff::Imported(changed)=>Ok(json!({"chats":changed.upsert.len(),"drafts":changed.drafts.len(),"meta":changed.meta.is_some()}).to_string())
        }
    }
    pub async fn one_page(&mut self) -> Test<String> {
        let delta = self.replica.poll(&self.relay).await.map_err(error)?;
        let ids: Vec<_> = delta.upsert.iter().map(|v| &v["id"]).collect();
        Ok(json!({"upsert":ids,"remove":delta.remove,"more":delta.more}).to_string())
    }
    pub async fn poll(&mut self) -> Test<usize> {
        let mut pages = 0;
        loop {
            let delta = self.replica.poll(&self.relay).await.map_err(error)?;
            pages += 1;
            if !delta.more {
                return Ok(pages);
            }
        }
    }
    pub async fn beats(&self, target: &str, connection: &str) -> Test<bool> {
        let list = self
            .relay
            .heartbeat(&json!({"features":["server","signIn"],"connections":[{"id":"forbidden"}]}))
            .await
            .map_err(error)?;
        Ok(list
            .iter()
            .any(|p| p.environment_id == target && p.available(connection))
            && list.iter().all(|p| {
                p.environment_id != self.relay.environment()
                    || (!p.accepts_sign_in() && p.connections.is_empty())
            }))
    }
    pub async fn restored(&self, id: &str) -> Test<bool> {
        let full = self
            .replica
            .full_chat(&self.relay, id)
            .await
            .map_err(error)?;
        let light = self
            .replica
            .chat(id)
            .ok_or_else(|| error(Error::InvalidId))?;
        Ok(full["messages"][0]["blocks"][0]["type"] == "activity"
            && light["messages"][0]["blocks"][0]["type"] == "markdown")
    }
    pub async fn submit(&self, run: &str, target: &str, connection: &str) -> Test<()> {
        let args = json!({"connectionId":connection,"request":{"runId":run,"agent":{"connectionId":connection},"messages":[]}});
        self.relay
            .submit(run, target, "run", &args)
            .await
            .map_err(error)?;
        Ok(())
    }
    pub async fn start_login(&self, id: &str, target: &str, connection: &str) -> Test<()> {
        let args = json!({"connectionId":connection,"provider":"claude"});
        self.relay
            .submit(id, target, "signIn", &args)
            .await
            .map_err(error)?;
        Ok(())
    }
    pub async fn reply(&self, run: &str) -> Test<String> {
        let job = self.relay.job(run).await.map_err(error)?;
        Ok(job
            .events
            .last()
            .and_then(|v| v["text"].as_str())
            .unwrap_or_default()
            .into())
    }
    pub async fn cancel(&self, run: &str) -> Test<bool> {
        Ok(self.relay.cancel(run).await.map_err(error)?.cancel)
    }
    pub async fn picture(&self) -> Test<bool> {
        let bytes = b"\x89PNG\r\n\x1a\nfixture".to_vec();
        let reference = self
            .relay
            .attach_image("fixture.png", bytes.clone())
            .await
            .map_err(error)?;
        let hash = reference["hash"]
            .as_str()
            .ok_or_else(|| error(Error::Integrity))?;
        Ok(self.relay.download_image(hash).await.map_err(error)? == bytes)
    }
    pub async fn disconnect(&self) -> Test<()> {
        self.relay.disconnect().await.map_err(error)
    }
    pub async fn get_pref(&self, key: &str) -> Test<Option<String>> {
        self.relay.read_preference(key).await.map_err(error)
    }
    pub async fn set_pref(&self, key: &str, value: Option<String>) -> Test<()> {
        self.relay
            .write_preference(key, value.as_deref())
            .await
            .map_err(error)
    }
}
