//! The window while the replies of other chats go on, as its user mostly has it: what those report, and
//! how they stand, is told all the time, of which what is on screen shows a few lines. And the wheel over any
//! chat, by its id, and while something listens.
use super::{
    Real, left, moved,
    says::{calls, sub_agents, words},
    watching::{Watching, milliseconds},
};
use agent_studio_native::model::{HasModel, Place};
use anyhow::{Context as _, Result};
use gpui_kit::{AsyncApp, SharedString};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_GETOBJECT};

/// How many other chats reply meanwhile.
const OTHERS: usize = 14;
/// How often one of them reports something, in milliseconds.
const REPORTS: u64 = 25;
/// Of so many reports one tells how the chat stands, which its line in the lists shows: three a second.
const TELLS: usize = 13;
/// What of a window UI Automation asks for, by which it reads all of it (`UiaRootObjectId`).
const READS: isize = -25;

/// What the report `at` of them all says.
fn says(at: usize) -> Vec<Value> {
    match at % TELLS {
        0 => sub_agents(at / TELLS * 4),
        1..4 => words(at),
        _ => calls(at),
    }
}

/// Replies of other chats that go on until they are told to end.
struct Others {
    running: Vec<(SharedString, String)>,
    on: Rc<Cell<bool>>,
}

impl Real {
    async fn begins_others(&self, cx: &mut AsyncApp) -> Result<Others> {
        let mut others = Others {
            running: Vec::new(),
            on: Rc::new(Cell::new(true)),
        };
        for chat in &self.usual[..OTHERS] {
            match self.begins_reply(chat, cx).await {
                Ok(run) => others.running.push((chat.clone(), run)),
                Err(error) => {
                    // What is measured next is not to have those that began.
                    let _ = self.end_others(others, cx).await;
                    return Err(error);
                }
            }
        }
        let (goes, staged) = (others.on.clone(), self.staged.clone());
        let runs = others.running.iter().map(|(_, run)| run.clone());
        let runs: Vec<String> = runs.collect();
        cx.spawn(async move |cx| {
            let mut at = 0;
            while goes.get() {
                staged.says(&runs[at % runs.len()], says(at));
                cx.background_executor()
                    .timer(Duration::from_millis(REPORTS))
                    .await;
                at += 1;
            }
        })
        .detach();
        Ok(others)
    }

    async fn end_others(&self, others: Others, cx: &mut AsyncApp) -> Result<()> {
        others.on.set(false);
        self.stage.rest(100, cx).await;
        let mut ended = Ok(());
        for (chat, run) in others.running {
            // One that does not end keeps none of the others.
            ended = ended.and(self.ends_reply(&chat, run, cx).await);
        }
        self.settles(cx).await;
        ended
    }

    /// The wheel over a chat while others reply, or the window at rest beside them.
    pub(super) async fn beside_others(
        &self,
        part: &str,
        wheel: bool,
        cx: &mut AsyncApp,
    ) -> Result<Value> {
        let others = self.begins_others(cx).await?;
        let told = match wheel {
            true => self.wheel(part, &self.long, cx).await,
            false => self.rests_beside(part, cx).await,
        };
        self.end_others(others, cx).await?;
        let mut told = told?;
        told["others"] = json!(OTHERS);
        Ok(told)
    }
}

impl Real {
    async fn rests_beside(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        self.shows(&self.long, cx).await?;
        self.settles(cx).await;
        let watching = Watching::begin(&self.stage, true, cx)?;
        self.stage.rest(4000, cx).await;
        Ok(watching.end(part))
    }
}

/// Notifies one thing the window's parts are drawn from, as news of it does.
macro_rules! tells {
    ($($name:literal => $of:expr),* $(,)?) => {
        [$(($name, {
            let own = $of.clone();
            Box::new(move |cx: &mut gpui_kit::App| own.update(cx, |_, cx| cx.notify()))
                as Box<dyn Fn(&mut gpui_kit::App)>
        })),*]
    };
}

impl Real {
    /// What the window draws, and for how long, as each thing it is drawn from changes somehow, with the
    /// place it stands at and beside replies of other chats that say nothing.
    pub(super) async fn hears_of_each(&self, part: &str, cx: &mut AsyncApp) -> Result<Vec<Value>> {
        let others = self.begins_others(cx).await?;
        others.on.set(false);
        let told = self.tells_of_each(part, cx).await;
        self.end_others(others, cx).await?;
        told
    }

    async fn tells_of_each(&self, part: &str, cx: &mut AsyncApp) -> Result<Vec<Value>> {
        let mut all = Vec::new();
        for (place, shows) in [
            ("chat", Place::Chat(self.long.clone())),
            ("now", Place::Now),
        ] {
            let nav = self.model.nav.clone();
            cx.update(|cx| nav.update(cx, |nav, cx| nav.go(shows, cx)));
            self.settles(cx).await;
            self.settles(cx).await;
            let model = self.model.clone();
            let tells = tells!(
                "workspace" => model.workspace, "replies" => model.replies, "accounts" => model.accounts,
                "background" => model.background, "reservations" => model.reservations,
                "resources" => model.resources, "clock" => model.clock, "link" => model.link,
                "flows" => model.flows, "next" => model.next, "device" => model.device,
                "nav" => model.nav, "clis" => model.clis, "sources" => model.sources,
            );
            for (name, tell) in tells {
                let watching = Watching::begin(&self.stage, true, cx)?;
                for _ in 0..12 {
                    cx.update(|cx| tell(cx));
                    self.stage.rest(130, cx).await;
                }
                let mut told = watching.end(part);
                told["news of"] = json!(format!("{name} at {place}"));
                all.push(told);
            }
        }
        Ok(all)
    }

    /// The wheel over the chat whose id begins so, from its end up as fast as a hand turns it, and down again.
    pub(super) async fn wheels_over(
        &self,
        part: &str,
        named: &str,
        cx: &mut AsyncApp,
    ) -> Result<Value> {
        let chat = cx.update(|cx| {
            let workspace = cx.model().workspace.read(cx);
            let mut rows = workspace.rows();
            let row = rows.find(|row| row.id.starts_with(named))?;
            Some(row.id.clone())
        });
        let chat = chat.context("no chat is called so")?;
        let began = Instant::now();
        self.shows_end(&chat, cx).await?;
        let opened = milliseconds(began.elapsed());
        self.settles(cx).await;
        let at = [1200., 600.];
        self.stage.point_at(at, cx).await;
        let watching = Watching::begin(&self.stage, true, cx)?;
        let (from, mut went) = (left(cx), 0_f64);
        for way in [1, -1] {
            for _ in 0..60 {
                self.stage.wheel(at, way);
                self.stage.rest(25, cx).await;
            }
            went = went.max((left(cx) - from).abs());
        }
        let mut told = moved(watching.end(part), went)?;
        told["opened in ms"] = json!(opened.round());
        Ok(told)
    }

    /// The wheel over a chat once a program asked the window for what assistive technology reads, as any may that
    /// looks at windows: from then on it is told of the window for as long as that is there. So nothing is measured
    /// after this that is not to be heard too.
    pub(super) async fn wheels_heard(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        let window = self.stage.native() as _;
        // SAFETY: asks a window of this thread's own, which answers with a number.
        unsafe { SendMessageW(window, WM_GETOBJECT, 0, READS) };
        self.settles(cx).await;
        self.wheel(part, &self.long, cx).await
    }
}
