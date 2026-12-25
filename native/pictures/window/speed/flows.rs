//! The largest workflow of the copy, moved by its ground and made larger and smaller. The store answers
//! as the app's own does, and runs nothing.
use super::{Real, watching::Watching};
use agent_studio_core::workflows::store::Store;
use agent_studio_native::{model::HasModel, workflows};
use anyhow::{Context as _, Result, anyhow, ensure};
use gpui_kit::{App, AsyncApp, SharedString, Window};
use serde_json::{Value, json};
use std::{path::PathBuf, time::Instant};

fn answer(store: &Store, asked: &Value) -> Result<Value, String> {
    let request = &asked["request"];
    let mut answer = match request["op"].as_str() {
        Some("list") => store.list(request["since"].as_u64().unwrap_or_default())?,
        Some("read") => {
            let ids: Vec<String> = serde_json::from_value(request["ids"].clone())
                .map_err(|error| error.to_string())?;
            store.read(&ids, &Default::default())?
        }
        _ => return Err("This check changes no workflow.".into()),
    };
    answer["store"] = "local".into();
    Ok(answer)
}

impl Real {
    /// Shows the largest workflow, and tells how many steps it has and how long it took.
    async fn shows_flow(&self, cx: &mut AsyncApp) -> Result<(u64, f64)> {
        let folder = PathBuf::from(std::env::var("REAL_CHATS")?).join("workflows");
        let store = Store::new(folder);
        let listed = store.list(0).map_err(|error| anyhow!(error))?;
        let docs = listed["docs"].as_array().into_iter().flatten();
        let largest = docs
            .filter(|doc| doc["kind"] == "definition")
            .max_by_key(|doc| doc["steps"].as_u64());
        let largest = largest.context("the copy has no workflow")?;
        let steps = largest["steps"].as_u64().unwrap_or_default();
        let id = SharedString::from(largest["id"].as_str().unwrap_or_default().to_owned());
        self.staged
            .answers("workflow_store", move |asked| answer(&store, asked));
        let told = json!({ "mode": "local", "revision": 1 });
        cx.update(|cx| {
            let client = self.model.client.clone();
            client.tell("studio-workflows", &told, cx);
        });
        let known = id.clone();
        let listed =
            move |_: &mut Window, cx: &mut App| cx.model().flows.read(cx).summary(&known).is_some();
        self.stage.until("the workflows", cx, listed).await?;
        let began = Instant::now();
        cx.update(|cx| workflows::open(&id, cx));
        let mut shown = Err(anyhow!("its graph never showed"));
        while shown.is_err() && began.elapsed().as_secs() < 20 {
            self.stage.rest(5, cx).await;
            shown = self.stage.middle("graph/larger", cx).await;
        }
        shown?;
        let took = super::milliseconds(began.elapsed());
        self.settles(cx).await;
        Ok((steps, took))
    }

    /// Moves its graph by the ground, from side to side.
    pub(super) async fn flow(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        let (steps, opened) = self.shows_flow(cx).await?;
        let (from, to) = ([1500., 1000.], [600., 900.]);
        self.stage.point_at(from, cx).await;
        let watching = Watching::begin(&self.stage, true, cx)?;
        self.stage.button(from, true);
        self.moves(from, to, true, cx).await;
        self.moves(to, from, true, cx).await;
        self.stage.button(from, false);
        let mut told = watching.end(part);
        (told["steps"], told["shows after"]) = (steps.into(), opened.round().into());
        Ok(told)
    }

    /// Makes its graph smaller until all of it shows, and larger again.
    pub(super) async fn flow_zoom(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        let (steps, _) = self.shows_flow(cx).await?;
        let smaller = self.stage.middle("graph/smaller", cx).await?;
        let larger = self.stage.middle("graph/larger", cx).await?;
        ensure!(steps > 0, "it has no steps");
        let watching = Watching::begin(&self.stage, true, cx)?;
        for at in [smaller, larger] {
            for _ in 0..14 {
                self.stage.click_at(at, cx).await;
                self.stage.rest(120, cx).await;
            }
        }
        let mut told = watching.end(part);
        told["steps"] = steps.into();
        Ok(told)
    }
}
