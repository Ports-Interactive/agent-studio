//! The relay's drafts store as this window reaches it: through the app, which is paired with the
//! relay (model/link.rs). Each poll's answer names the store and how far it moved.
use super::{
    Drafts,
    exchange::{Answer, Device, Failure, Store, Taken},
    saved::{Entry, Key},
};
use crate::{
    client::Client,
    composer::images::{Attached, Images},
    format::{self, Millis},
    model::Link,
};
use gpui_kit::{App, Context, Entity, SharedString, Task, WeakEntity};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::collections::HashSet;

/// What the relay says of its drafts store as it answers how far it moved.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Probe {
    drafts: Named,
    /// 1 where its drafts may name images.
    #[serde(default)]
    draft_images: Value,
}

#[derive(Deserialize)]
struct Named {
    id: SharedString,
    revision: u64,
}

/// The relay's drafts store as its last poll named it, while this computer is paired with one.
pub fn store(link: &Link) -> Option<Store> {
    let probe = link.probe.as_ref().filter(|_| link.is_paired())?;
    let probe = Probe::deserialize(probe).ok()?;
    Some(Store {
        id: probe.drafts.id,
        revision: probe.drafts.revision,
        images: probe.draft_images == 1,
    })
}

/// What the relay answered to a request.
#[derive(Deserialize)]
struct Answered {
    status: u16,
    #[serde(default)]
    body: Value,
}

/// This window's drafts, as the exchange reads and changes them.
pub struct Window {
    drafts: WeakEntity<Drafts>,
    client: Client,
}

impl Window {
    pub fn of(drafts: &Entity<Drafts>, client: &Client) -> Self {
        Self {
            drafts: drafts.downgrade(),
            client: client.clone(),
        }
    }

    fn see<T: Default>(&self, cx: &App, see: impl FnOnce(&Drafts, &App) -> T) -> T {
        let drafts = self.drafts.upgrade();
        drafts.map_or_else(T::default, |drafts| see(drafts.read(cx), cx))
    }

    fn change(&self, cx: &mut App, change: impl FnOnce(&mut Drafts, &mut Context<Drafts>)) {
        // One that has gone has nothing to show.
        let _ = self.drafts.update(cx, change);
    }

    /// Asks the relay for `path`.
    fn ask<T: DeserializeOwned + 'static>(
        &self,
        path: &str,
        body: Value,
        cx: &mut App,
    ) -> Task<Result<T, String>> {
        let asked = json!({ "method": "POST", "path": path, "body": body });
        let answer = self.client.call::<Answered>("relay_request", asked);
        cx.spawn(async move |_| {
            let Answered { status, body } = answer.await?;
            if !(200..300).contains(&status) {
                let error = body["error"].as_str();
                return Err(error.unwrap_or("The relay refused the drafts.").to_owned());
            }
            serde_json::from_value(body).map_err(|error| error.to_string())
        })
    }

    /// Asks the store, and tells where it then stands, which the next look has nothing to tell of.
    fn ask_store(&self, path: &str, body: Value, cx: &mut App) -> Task<Result<Answer, String>> {
        let answer = self.ask::<Answer>(path, body, cx);
        let drafts = self.drafts.clone();
        cx.spawn(async move |cx| {
            let answer = answer.await?;
            let _ = drafts.update(cx, |drafts, _| {
                if let Some(store) = &mut drafts.store {
                    store.id = answer.id.clone();
                    store.revision = answer.revision;
                }
            });
            Ok(answer)
        })
    }
}

impl Device for Window {
    fn now(&self, _: &App) -> Millis {
        format::now()
    }

    fn store(&self, cx: &App) -> Option<Store> {
        // Nothing goes before this device knows what it has.
        self.see(cx, |drafts, _| {
            drafts.store.clone().filter(|_| drafts.loaded)
        })
    }

    fn read(&self, since: u64, cx: &mut App) -> Task<Result<Answer, String>> {
        self.ask_store("v1/drafts/read", json!({ "since": since }), cx)
    }

    fn write(&self, since: u64, drafts: Vec<Value>, cx: &mut App) -> Task<Result<Answer, String>> {
        let body = json!({ "since": since, "drafts": drafts });
        self.ask_store("v1/drafts/write", body, cx)
    }

    fn keys(&self, cx: &App) -> Vec<Key> {
        self.see(cx, |drafts, _| {
            let keys = drafts.written().chain(drafts.cleared.keys());
            keys.cloned().collect()
        })
    }

    fn entry(&self, key: &Key, cx: &App) -> Option<Entry> {
        self.see(cx, |drafts, _| drafts.entry(key))
    }

    fn take(&self, entry: Entry, now: Taken, cx: &mut App) {
        self.change(cx, |drafts, cx| drafts.take(entry, now, cx));
    }

    fn agreed(&self, key: &Key, cx: &mut App) {
        self.change(cx, |drafts, cx| drafts.agrees(key, cx));
    }

    fn pictured(&self, cx: &App) -> Vec<Key> {
        self.see(cx, |drafts, _| {
            let pictured = |key: &&Key| {
                let draft = drafts.unsent(key);
                draft.is_some_and(|draft| !draft.content.images.is_empty())
            };
            drafts.written().filter(pictured).cloned().collect()
        })
    }

    fn restamp(&self, key: &Key, updated_at: Millis, cx: &mut App) {
        self.change(cx, |drafts, cx| drafts.restamp(key, updated_at, cx));
    }

    fn lacking(
        &self,
        hashes: Vec<SharedString>,
        cx: &mut App,
    ) -> Task<Result<HashSet<SharedString>, String>> {
        #[derive(Deserialize)]
        struct Missing {
            missing: HashSet<SharedString>,
        }
        let asked = json!({ "hashes": hashes });
        let missing = self.ask::<Missing>("v1/images/missing", asked, cx);
        cx.spawn(async move |_| Ok(missing.await?.missing))
    }

    /// The app sends it from this computer's image store, where it is kept first.
    fn upload(&self, image: Attached, cx: &mut App) -> Task<Result<(), Failure>> {
        let hashes = json!({ "hashes": [image.hash.clone()] });
        let kept = Images::of(cx).update(cx, |images, cx| images.keep(&[image], cx));
        let client = self.client.clone();
        cx.spawn(async move |_| {
            kept.await.map_err(|_| Failure::Lost)?;
            let lacking = client.call::<Vec<SharedString>>("upload_chat_images", hashes);
            match lacking.await {
                Ok(lacking) if lacking.is_empty() => Ok(()),
                // This device does not have it either.
                Ok(_) => Err(Failure::Refused),
                Err(_) => Err(Failure::Lost),
            }
        })
    }
}
