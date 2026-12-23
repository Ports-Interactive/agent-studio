//! A page nobody sees, for what only a browser can make: pictures of a 3D model, which another device
//! is shown in the model's place.
use super::{
    browser::{Opening, Told},
    page::{Content, Source, look_of},
    pool::Pool,
};
use crate::look::HasLook;
use futures::{
    FutureExt, StreamExt,
    channel::{mpsc, oneshot},
    select_biased,
};
use gpui_kit::AsyncApp;
use serde_json::{Value, json};
use std::cell::Cell;

/// Why a page made nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unmade {
    /// The window it ran in closed, or there is none yet: another can make it.
    NoWindow,
    Failed(String),
}

/// Has a page make something of `content`, and answers the first thing it says of the kind `says`.
/// It needs a window of the app, hidden or not, which it never shows in.
pub async fn made_unseen(content: Content, says: &str, cx: &mut AsyncApp) -> Result<Value, Unmade> {
    let source = Source::App(content);
    let (told, mut heard) = mpsc::unbounded();
    let (closing, closed) = oneshot::channel();
    let opened = cx.update(|cx| {
        let window = cx.windows().into_iter().next()?;
        let surface = cx.look().bg.into();
        let opening = Opening {
            source: &source,
            scale: 1.,
            surface,
            told,
        };
        let live = window
            .update(cx, |_, window, cx| {
                Pool::browser(cx).open(opening, window, cx)
            })
            .ok()?;
        // Its page goes with its window, and says nothing of it.
        let closing = Cell::new(Some(closing));
        let watch = cx.on_window_closed(move |_, gone| {
            if gone == window.window_id()
                && let Some(closing) = closing.take()
            {
                let _ = closing.send(());
            }
        });
        Some((live, watch))
    });
    let (live, _watch) = opened.ok_or(Unmade::NoWindow)?;
    let live = live.map_err(|error| Unmade::Failed(format!("{error:#}")))?;
    let mut closed = closed.fuse();
    loop {
        let told = select_biased! {
            told = heard.next().fuse() => told,
            _ = closed => return Err(Unmade::NoWindow),
        };
        match told {
            Some(Told::Ready) => {
                let look = cx.update(|cx| look_of(cx.look().bg, cx));
                let Source::App(content) = &source else {
                    return Err(Unmade::NoWindow);
                };
                live.send(&json!({ "type": "show", "page": content, "look": look }));
            }
            Some(Told::Said(said)) if said["type"] == says => return Ok(said),
            Some(Told::Failed(reason)) => return Err(Unmade::Failed(reason)),
            Some(Told::Ended) | None => return Err(Unmade::Failed("This page stopped.".into())),
            Some(_) => {}
        }
    }
}
