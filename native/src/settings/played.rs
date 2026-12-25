//! The window's own settings as a test or a picture plays them, with no app behind the window.
use super::{
    own::{Answer, Behavior, Own, StandIn},
};
use crate::{
    look::installed::Installed,
    updates::{Channel, Phase, Status},
    window,
};
use futures::{FutureExt, future};
use gpui_kit::{App, AppContext as _, Entity};
use serde_json::Value;
use std::{cell::RefCell, rc::Rc};

pub struct Played {
    pub behavior: RefCell<Behavior>,
    pub updates: Entity<Status>,
    pub replies_running: bool,
    pub fonts: Vec<Installed>,
    /// What it answers rather than do what it is asked.
    pub refuses: RefCell<Option<String>>,
    /// What of its updates it was asked for.
    pub asked: Rc<RefCell<Vec<&'static str>>>,
}

/// Where updates stand as 1.x's window tells of them (`app_update_status`).
fn status_of(told: &Value) -> Status {
    let phase = match told["phase"].as_str() {
        Some("unavailable") => Phase::Unavailable,
        Some("checking") => Phase::Checking,
        Some("current") => Phase::Current,
        Some("downloading") => Phase::Downloading,
        Some("ready") => Phase::Ready,
        Some("installing") => Phase::Installing,
        Some("failed") => Phase::Failed,
        _ => Phase::Idle,
    };
    let channel = match told["channel"].as_str() {
        Some("beta") => Channel::Beta,
        _ => Channel::Stable,
    };
    Status {
        phase,
        version: told["version"].as_str().and_then(|it| it.parse().ok()),
        notes: told["notes"].as_str().map(str::to_owned),
        downloaded: told["downloaded"].as_u64(),
        total: told["total"].as_u64(),
        checked_at: told["checkedAt"].as_u64(),
        ahead: told["ahead"] == true,
        ..Status::nothing(channel)
    }
}

impl Played {
    /// Stands in for the window from now on, as `answers` say: those of 1.x's own calls of its
    /// window, by their names.
    pub fn stand_in(answers: &Value, cx: &mut App) -> Rc<Self> {
        let window = &answers["window_behavior"];
        let unavailable = window["unavailable"].as_str().map(str::to_owned);
        let status = status_of(&answers["app_update_status"]);
        let fonts = serde_json::from_value(answers["installed_fonts"].clone());
        let played = Rc::new(Self {
            behavior: RefCell::new(Behavior {
                close_to_tray: window["closeToTray"] != false,
                menu_bar: window["area"] == "menuBar",
                unavailable: unavailable.map(Into::into),
                starts: window["starts"].as_bool(),
            }),
            updates: cx.new(|_| status),
            replies_running: answers["app_update_status"]["repliesRunning"] == true,
            fonts: fonts.unwrap_or_default(),
            refuses: RefCell::default(),
            asked: Rc::default(),
        });
        cx.set_global(StandIn(played.clone()));
        played
    }

    fn change(&self, change: impl FnOnce(&mut Behavior)) -> Result<(), String> {
        if let Some(refused) = &*self.refuses.borrow() {
            return Err(refused.clone());
        }
        change(&mut self.behavior.borrow_mut());
        Ok(())
    }

    fn ask(&self, what: &'static str) -> Result<(), String> {
        self.asked.borrow_mut().push(what);
        self.refuses.borrow().clone().map_or(Ok(()), Err)
    }
}

impl Own for Played {
    fn behavior(&self, _: &App) -> Behavior {
        self.behavior.borrow().clone()
    }

    fn keep_running(&self, enabled: bool, _: &mut App) -> Result<(), String> {
        self.change(|behavior| behavior.close_to_tray = enabled)
    }

    fn start_with_computer(&self, enabled: bool, _: &mut App) -> Result<(), String> {
        self.change(|behavior| behavior.starts = Some(enabled))
    }

    fn updates(&self, _: &mut App) -> Entity<Status> {
        self.updates.clone()
    }

    fn replies_running(&self, _: &App) -> bool {
        self.replies_running
    }

    fn check_updates(&self, _: &mut App) -> Answer<()> {
        future::ready(self.ask("check")).boxed()
    }

    fn follow(&self, channel: Channel, cx: &mut App) -> Answer<()> {
        let asked = self.ask(match channel {
            Channel::Stable => "stable",
            Channel::Beta => "beta",
        });
        if asked.is_ok() {
            self.updates.update(cx, |status, cx| {
                status.channel = channel;
                status.phase = Phase::Checking;
                cx.notify();
            });
        }
        future::ready(asked).boxed()
    }

    fn restart_to_update(&self, cx: &mut App) -> Answer<()> {
        let saved = window::written_and_changed(cx);
        let (asked, refuses) = (self.asked.clone(), self.refuses.borrow().clone());
        // On the window's own thread, as whatever else a test plays.
        cx.spawn(async move |_| {
            saved.await;
            asked.borrow_mut().push("restart");
            refuses.map_or(Ok(()), Err)
        })
        .boxed()
    }

    fn installed_fonts(&self, _: &App) -> Answer<Vec<Installed>> {
        future::ready(Ok(self.fonts.clone())).boxed()
    }
}
