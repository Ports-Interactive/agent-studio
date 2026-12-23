//! Pictures of the 3D models this computer keeps, for a device that could not read one whole: the one
//! thing other devices ask of this computer that takes a window, since a browser draws them
//! (`hostModelViews` in src/lib/transport.ts). The app tells of each and waits for its answer: at once
//! that this window draws it, and then the pictures kept beside the model, or drawn now and kept for
//! the next device, or why there are none.
use crate::{
    client::Client,
    model::HasModel,
    web::{Content, Unmade, made_unseen, model_address},
};
use agent_studio_core::{devices::drawings::EVENT, tool_output::MODEL_VIEWS};
use gpui_kit::{App, AppContext as _, AsyncApp, Context, Entity, Global, SharedString};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashMap, time::Duration};

/// The version of the pictures drawn here, `modelViewsRenderer` in src/lib/tool-output.ts: those an
/// earlier one drew are drawn again.
const RENDERER: u64 = 2;
/// Square, so that a model fills the chat's stage and keeps its height in the wider viewer, and sharp
/// there on a dense display.
const SIDE: u32 = 1600;
/// How long a window that is being built again is waited for before it is looked for once more.
const BUILDS: Duration = Duration::from_millis(500);

/// A model of a call on this computer.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
struct Model {
    run_id: SharedString,
    tool_id: SharedString,
    index: usize,
}

#[derive(Deserialize)]
struct Asked {
    id: SharedString,
    #[serde(flatten)]
    model: Model,
}

/// What the computer keeps of a model's pictures, and what drawing them takes.
#[derive(Deserialize)]
struct Held {
    format: String,
    #[serde(default)]
    renderer: Option<u64>,
    #[serde(default)]
    views: Vec<Value>,
}

pub struct Drawings {
    client: Client,
    /// Who waits for which model: two devices that ask for one share its pictures.
    asked: HashMap<Model, Vec<SharedString>>,
    /// Models to draw, one after another, since each is loaded whole.
    waiting: Vec<(Model, String)>,
    draws: bool,
}

struct Kept(#[allow(dead_code, reason = "it lives as long as the app")] Entity<Drawings>);

impl Global for Kept {}

/// Answers the devices from now on, whatever the window shows.
pub fn answer_devices(cx: &mut App) {
    let client = cx.model().client.clone();
    let drawings = cx.new(|cx: &mut Context<Drawings>| {
        cx.subscribe(client.events(), |drawings, _, told, cx| {
            if &*told.event == EVENT
                && let Some(asked) = told.read::<Asked>()
            {
                drawings.hear(asked, cx);
            }
        })
        .detach();
        Drawings {
            client,
            asked: HashMap::new(),
            waiting: Vec::new(),
            draws: false,
        }
    });
    cx.set_global(Kept(drawings));
}

impl Drawings {
    fn hear(&mut self, Asked { id, model }: Asked, cx: &mut Context<Self>) {
        // Said at once, since drawing takes as long as the model is large.
        self.answer(&id, json!({}), cx);
        let waiting = self.asked.entry(model.clone()).or_default();
        waiting.push(id);
        if waiting.len() > 1 {
            return;
        }
        let kept = json!(model_arguments(&model));
        let kept = self
            .client
            .call::<Held>("read_tool_output_model_views", kept);
        cx.spawn(async move |drawings, cx| {
            let kept = kept.await;
            let _ = drawings.update(cx, |drawings, cx| match kept {
                Ok(kept) if kept.renderer == Some(RENDERER) && kept.views.len() == MODEL_VIEWS => {
                    drawings.made(&model, Ok(kept.views), cx);
                }
                Ok(kept) => {
                    drawings.waiting.push((model, kept.format));
                    drawings.draw_next(cx);
                }
                Err(error) => drawings.made(&model, Err(error), cx),
            });
        })
        .detach();
    }

    fn answer(&self, id: &str, answer: Value, cx: &Context<Self>) {
        let mut answer = answer;
        answer["id"] = id.into();
        let answered = self.client.call::<()>("answer_drawing", answer);
        cx.background_spawn(async move {
            // One the app no longer waits for needs no answer.
            let _ = answered.await;
        })
        .detach();
    }

    /// Tells everyone who asked for a model what came of it.
    fn made(&mut self, model: &Model, views: Result<Vec<Value>, String>, cx: &Context<Self>) {
        let answer = match views {
            Ok(views) => json!({ "views": { "views": views } }),
            Err(error) => json!({ "error": error }),
        };
        for id in self.asked.remove(model).unwrap_or_default() {
            self.answer(&id, answer.clone(), cx);
        }
    }

    fn draw_next(&mut self, cx: &mut Context<Self>) {
        if self.draws || self.waiting.is_empty() {
            return;
        }
        self.draws = true;
        let (model, format) = self.waiting.remove(0);
        cx.spawn(async move |drawings, cx| {
            let drawn = draw(&model, format, cx).await;
            let _ = drawings.update(cx, |drawings, cx| {
                if let Ok(views) = &drawn {
                    drawings.keep(&model, views, cx);
                }
                drawings.made(&model, drawn, cx);
                drawings.draws = false;
                drawings.draw_next(cx);
            });
        })
        .detach();
    }

    /// Keeps the pictures beside the model, for the next device that asks. Those that cannot be are
    /// still sent.
    fn keep(&self, model: &Model, views: &[Value], cx: &Context<Self>) {
        let mut kept = model_arguments(model);
        kept["renderer"] = RENDERER.into();
        kept["views"] = views.iter().map(|view| view["data"].clone()).collect();
        let kept = self
            .client
            .call::<()>("store_tool_output_model_views", kept);
        cx.background_spawn(async move {
            let _ = kept.await;
        })
        .detach();
    }
}

fn model_arguments(model: &Model) -> Value {
    json!({ "runId": model.run_id, "toolId": model.tool_id, "index": model.index })
}

/// Draws a model from around it, in a page nobody sees.
async fn draw(model: &Model, format: String, cx: &mut AsyncApp) -> Result<Vec<Value>, String> {
    loop {
        let content = Content::Views {
            format: format.clone(),
            url: model_address(&model.run_id, model.index, &model.tool_id),
            count: MODEL_VIEWS,
            side: SIDE,
        };
        match made_unseen(content, "views", cx).await {
            Ok(mut said) => {
                return match said["views"].take() {
                    Value::Array(views) => Ok(views),
                    _ => Err(said["error"].as_str().unwrap_or_default().to_owned()),
                };
            }
            Err(Unmade::Failed(error)) => return Err(error),
            // The window is being built, or was built again meanwhile: the new one draws.
            Err(Unmade::NoWindow) => cx.background_executor().timer(BUILDS).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        model::staged::Staged,
        testing::{settle, stage},
        web::{Told, tests::Browsing},
    };
    use gpui_kit::{IntoElement, TestAppContext, VisualTestContext, div};

    const ADDRESS: &str = "http://studio-app.localhost/model/run/0/tool";

    fn start(cx: &mut TestAppContext) -> (Staged, Browsing, &mut VisualTestContext) {
        let (staged, browsing) = cx.update(|cx| {
            let staged = crate::model::Model::stage(json!({}), 0, cx);
            for name in ["answer_drawing", "store_tool_output_model_views"] {
                staged.answers(name, |_| Ok(Value::Null));
            }
            answer_devices(cx);
            (staged, Browsing::stand_in(cx))
        });
        let (_, cx) = stage(cx, |_, _| div().into_any_element());
        (staged, browsing, cx)
    }

    fn ask(id: &str, cx: &mut VisualTestContext) {
        let asked = json!({ "id": id, "runId": "run", "toolId": "tool", "index": 0 });
        cx.update(|_, cx| cx.model().client.clone().tell(EVENT, &asked, cx));
        settle(cx);
    }

    fn views() -> Vec<Value> {
        let view = |at| json!({ "mediaType": "image/webp", "data": format!("view{at}") });
        (0..MODEL_VIEWS).map(view).collect()
    }

    #[test]
    fn pictures_of_1_x_and_of_2_0_are_each_others() {
        let source = include_str!("../../../src/lib/tool-output.ts");
        assert!(source.contains(&format!("export const modelViewsRenderer = {RENDERER};")));
        assert!(source.contains(&format!("export const modelViewCount = {MODEL_VIEWS};")));
    }

    #[gpui_kit::test]
    fn a_model_is_drawn_once_for_all_who_ask_and_kept(cx: &mut TestAppContext) {
        let (staged, browsing, cx) = start(cx);
        staged.answers("read_tool_output_model_views", |_| {
            Ok(json!({ "format": "glb", "bytes": 10, "renderer": 1, "views": views() }))
        });
        ask("first", cx);
        // Taken at once, and drawn, since the pictures kept are an earlier version's.
        assert_eq!(staged.asked("answer_drawing"), [json!({ "id": "first" })]);
        let page = browsing.of(ADDRESS);
        page.say(Told::Ready, cx);
        let shown = &page.heard("show")[0]["page"];
        assert_eq!(shown["kind"], "views");
        assert_eq!((&shown["count"], &shown["side"]), (&json!(8), &json!(1600)));
        ask("second", cx);
        assert_eq!(browsing.count(), 1, "one page draws for both");
        page.say(Told::Said(json!({ "type": "views", "views": views() })), cx);
        let answered = staged.asked("answer_drawing").split_off(2);
        let drawn = |id| json!({ "id": id, "views": { "views": views() } });
        assert_eq!(answered, [drawn("first"), drawn("second")]);
        let kept = staged.asked("store_tool_output_model_views");
        assert_eq!(kept.len(), 1);
        assert_eq!(
            (&kept[0]["renderer"], &kept[0]["views"][7]),
            (&json!(2), &json!("view7"))
        );
        // Once they are kept, they are sent as they are.
        staged.answers("read_tool_output_model_views", |_| {
            Ok(json!({ "format": "glb", "bytes": 10, "renderer": 2, "views": views() }))
        });
        ask("third", cx);
        assert_eq!(
            *staged.asked("answer_drawing").last().unwrap(),
            drawn("third")
        );
        assert_eq!(browsing.count(), 1);
    }

    #[gpui_kit::test]
    fn a_device_hears_why_there_are_no_pictures(cx: &mut TestAppContext) {
        let (staged, browsing, cx) = start(cx);
        staged.answers(
            "read_tool_output_model_views",
            |_| Err("It is gone.".into()),
        );
        ask("gone", cx);
        let last = |staged: &Staged| staged.asked("answer_drawing").pop().unwrap();
        assert_eq!(
            last(&staged),
            json!({ "id": "gone", "error": "It is gone." })
        );
        staged.answers("read_tool_output_model_views", |_| {
            Ok(json!({ "format": "obj", "bytes": 10, "views": [] }))
        });
        ask("broken", cx);
        let page = browsing.of(ADDRESS);
        page.say(Told::Ready, cx);
        let failed = json!({ "type": "views", "error": "This device cannot draw." });
        page.say(Told::Said(failed), cx);
        assert_eq!(
            last(&staged),
            json!({ "id": "broken", "error": "This device cannot draw." })
        );
        // Another asks after that, and is drawn for.
        ask("again", cx);
        browsing.of(ADDRESS).say(Told::Ended, cx);
        assert_eq!(
            last(&staged),
            json!({ "id": "again", "error": "This page stopped." })
        );
    }
}
