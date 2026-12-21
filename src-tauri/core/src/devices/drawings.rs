//! Views of a 3D model this computer keeps, for a device that could not read the model whole: the
//! one thing other devices ask for that only a window can do, since it draws them with WebGL. The
//! window hears of each (`EVENT`), says that it took it, and answers with the views it kept or drew
//! (`hostModelViews` in src/lib/transport.ts).
use crate::App;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use tokio::sync::oneshot;

/// What a window hears of a model to draw.
pub const EVENT: &str = "studio-draw-model";
/// How long a window may take to say that it draws.
const TAKES: Duration = Duration::from_secs(10);
const NO_WINDOW: &str = "Open Agent Studio on the computer that keeps this model to see its views.";
/// What a server with no window answers (server.rs): none will ever draw there.
const WINDOWLESS: &str = "The computer that keeps this model has no window to draw its views.";

type Views = Result<Value, String>;

#[derive(Default)]
pub struct Drawings(Mutex<HashMap<String, Drawing>>);

struct Drawing {
    taken: Option<oneshot::Sender<()>>,
    views: oneshot::Sender<Views>,
}

/// Forgets a drawing nobody waits for any more.
struct Asked<'a>(&'a Drawings, String);

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        self.0.lock().remove(&self.1);
    }
}

impl Drawings {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Drawing>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has a window draw the views of a model that the call `tool` of the reply `run` kept.
    pub(super) async fn draw(&self, app: &App, run: &str, tool: &str, index: usize) -> Views {
        self.draw_within(app, run, tool, index, TAKES).await
    }

    async fn draw_within(
        &self,
        app: &App,
        run: &str,
        tool: &str,
        index: usize,
        takes: Duration,
    ) -> Views {
        if crate::server::windowless(app) {
            return Err(WINDOWLESS.into());
        }
        let id = uuid::Uuid::new_v4().to_string();
        let (taken, took) = oneshot::channel();
        let (views, answer) = oneshot::channel();
        let drawing = Drawing {
            taken: Some(taken),
            views,
        };
        self.lock().insert(id.clone(), drawing);
        let asked = Asked(self, id);
        let what = json!({"id": asked.1, "runId": run, "toolId": tool, "index": index});
        let _ = app.emit(EVENT, what);
        if !matches!(tokio::time::timeout(takes, took).await, Ok(Ok(()))) {
            return Err(NO_WINDOW.into());
        }
        // A window that reloads or goes meanwhile gives every drawing up (`window_gone`).
        answer.await.unwrap_or_else(|_| Err(NO_WINDOW.into()))
    }

    /// A window took a drawing, or with `views` made it or says why not.
    pub fn answer(&self, id: &str, views: Option<Views>) {
        let mut drawings = self.lock();
        match views {
            Some(views) => {
                if let Some(drawing) = drawings.remove(id) {
                    let _ = drawing.views.send(views);
                }
            }
            None => {
                let taken = drawings.get_mut(id).and_then(|asked| asked.taken.take());
                if let Some(taken) = taken {
                    let _ = taken.send(());
                }
            }
        }
    }

    /// The window's document is gone, with what it drew.
    pub fn window_gone(&self) {
        self.lock().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_window_draws_what_it_took_until_it_goes() {
        let folder = tempfile::tempdir().unwrap();
        let app = App::headless(folder.path());
        let drawings = Drawings::default();
        let short = Duration::from_millis(40);
        // No window hears of it.
        let alone = drawings.draw_within(&app, "run", "tool", 0, short).await;
        assert_eq!(alone, Err(NO_WINDOW.into()));
        assert!(drawings.lock().is_empty());
        let next = || async {
            loop {
                if let Some(id) = drawings.lock().keys().next().cloned() {
                    return id;
                }
                tokio::task::yield_now().await;
            }
        };
        let window = async {
            let id = next().await;
            drawings.answer(&id, None);
            tokio::time::sleep(short * 2).await;
            drawings.answer(&id, Some(Ok(json!({"views": []}))));
        };
        let (views, ()) = tokio::join!(drawings.draw_within(&app, "run", "tool", 0, short), window);
        assert_eq!(views, Ok(json!({"views": []})));
        let reloads = async {
            let id = next().await;
            drawings.answer(&id, None);
            tokio::task::yield_now().await;
            drawings.window_gone();
        };
        let (views, ()) =
            tokio::join!(drawings.draw_within(&app, "run", "tool", 0, short), reloads);
        assert_eq!(views, Err(NO_WINDOW.into()));
        // An answer nobody waits for any more changes nothing.
        drawings.answer("gone", Some(Err("late".into())));
    }

    #[tokio::test]
    async fn a_server_with_no_window_says_so_at_once() {
        let folder = tempfile::tempdir().unwrap();
        let app = App::headless(folder.path());
        app.manage(crate::server::NoWindow);
        let drawings = Drawings::default();
        let asked = tokio::time::timeout(
            Duration::from_secs(1),
            drawings.draw_within(&app, "run", "tool", 0, Duration::from_secs(60)),
        )
        .await;
        assert_eq!(asked, Ok(Err(WINDOWLESS.into())));
        assert!(drawings.lock().is_empty());
    }
}
