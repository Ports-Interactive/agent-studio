//! Pictures of a 3D model, a turn apart, that the computer which has it drew: what a window shows of
//! one that could not come whole.
use super::{
    model::Model,
    picture::{self, Need, Showing, Source},
    shelf::Kept,
};
use crate::model::HasModel;
use gpui_kit::{AppContext as _, Context, Entity, SharedString};
use serde::Deserialize;
use serde_json::{Value, json};

/// `modelViewCount` in src/lib/tool-output.ts.
const VIEWS: usize = agent_studio_core::tool_output::MODEL_VIEWS;

#[derive(Default)]
pub struct Turntable {
    views: Vec<View>,
    turn: usize,
    pub error: Option<SharedString>,
}

/// One of the pictures, read ahead of being turned to.
struct View {
    source: Source,
    showing: Entity<Showing>,
}

#[derive(Deserialize)]
struct Read {
    views: Vec<Value>,
}

impl Turntable {
    pub fn count(&self) -> usize {
        VIEWS
    }

    /// Which picture shows, from none.
    pub fn turn(&self) -> usize {
        self.turn
    }

    /// Turns to a picture, going round past either end.
    pub fn turn_to(&mut self, turn: i64) {
        self.turn = turn.rem_euclid(VIEWS as i64) as usize;
    }

    pub fn is_ready(&self) -> bool {
        !self.views.is_empty()
    }

    /// The picture that shows, once they came.
    pub fn shown(&self) -> Option<&Source> {
        self.views.get(self.turn).map(|view| &view.source)
    }

    /// Reads the pictures as large as they show, so that each is there as it is turned to.
    pub fn need(&self, need: Need, cx: &mut Context<Model>) {
        for view in &self.views {
            view.showing
                .update(cx, |showing, cx| showing.needs(need, cx));
        }
    }

    pub fn read(&mut self, kept: &Kept, cx: &mut Context<Model>) {
        self.error = None;
        let client = cx.model().client.clone();
        let (host, arguments) = (kept.host(cx), kept.arguments(json!({})));
        let read = client.at::<Read>(&host, "read_tool_output_model_views", arguments);
        cx.spawn(async move |model, cx| {
            let read = read.await.map(|read| read.views);
            let _ = model.update(cx, |model, cx| model.drawn(read, cx));
        })
        .detach();
    }

    pub fn take(
        &mut self,
        views: Result<Vec<Value>, String>,
        kept: &Kept,
        cx: &mut Context<Model>,
    ) {
        match views {
            Ok(views) => {
                let views = views.into_iter().enumerate().filter_map(|(at, view)| {
                    let source = Source::Carried {
                        id: format!("{}/view {at}", kept.key()).into(),
                        data: view["data"].as_str()?.to_owned().into(),
                    };
                    let picture = picture::kept(&source, cx);
                    let showing = cx.new(|cx| Showing::new(picture, cx));
                    Some(View { source, showing })
                });
                self.views = views.collect();
            }
            Err(error) => self.error = Some(error.into()),
        }
    }
}
