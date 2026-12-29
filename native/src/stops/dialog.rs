//! The restart of the computer as it waits for its chats: how far each is, with what it does until its
//! agent hears of it. Closing it only hides it.
use super::restart::{Restart, State, counted, hide, rows};
use crate::{
    kit::{El, dialog, el, go, icon, print, soft, time},
    model::{
        HasModel,
        computer::{self, Step},
    },
    sidebar, work,
};
use gpui_kit::{App, Context, Entity, FocusHandle, IntoElement, Render, SharedString, Window};

/// How long one step of a chat goes on before its user may leave it behind, in milliseconds.
const LONG: i64 = 10 * 60_000;

pub struct Restarting {
    restart: Entity<Restart>,
    now: FocusHandle,
}

impl Restarting {
    /// What it lies over the window as.
    pub const NAME: &str = "restart";

    pub fn new(restart: &Entity<Restart>, cx: &mut Context<Self>) -> Self {
        cx.observe(restart, |_, _, cx| cx.notify()).detach();
        let computer = cx.model().computer.clone();
        cx.observe(&computer, |_, _, cx| cx.notify()).detach();
        Self {
            restart: restart.clone(),
            now: cx.focus_handle().tab_stop(true),
        }
    }

    /// The chat `top`, which is ready once `chats` are: itself, and those that work for it.
    fn row(
        &self,
        top: &SharedString,
        chats: &[SharedString],
        going: &computer::Restart,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let row = cx.model().workspace.read(cx).row(top).cloned();
        // One whose reply a phone asked for may run here before the chat itself came.
        let title = row.as_ref().map(|row| row.title.clone());
        let title = title.unwrap_or_else(|| "A chat".into());
        let step = |id: &SharedString| going.chats.get(id).copied();
        let waits = |id: &&SharedString| step(id).is_some_and(|step| !step.is_ready());
        // What itself still does comes before what the chats it started do.
        let own = chats.iter().find(|id| *id == top).filter(waits);
        let left = own.or_else(|| chats.iter().find(waits)).cloned();
        let titled = |id: &SharedString, says: String, cx: &App| {
            let other = cx.model().workspace.read(cx).row(id);
            match other.filter(|_| id != top) {
                Some(other) => format!("{}: {says}", other.title),
                None => says,
            }
        };
        let (says, since, is_cut) = match &left {
            Some(id) => {
                let does = work::doing_since(id, window, cx);
                let (does, began) = does.unwrap_or(("Ends its reply".into(), None));
                let (says, since) = match step(id) {
                    Some(Step::Saves) => {
                        let since = self.restart.read(cx).since(id);
                        ("Saves where it stands".to_owned(), since)
                    }
                    Some(Step::Unsaved) => {
                        let since = self.restart.read(cx).since(id);
                        ("Its reply cannot be saved".to_owned(), since)
                    }
                    // What tells nothing of when it began has been so since it was waited for.
                    _ => {
                        let since = || self.restart.read(cx).since(id);
                        (does.to_string(), began.or_else(since))
                    }
                };
                (titled(id, says, cx), since, false)
            }
            None => {
                let cut = chats.iter().find(|id| step(id).is_some_and(Step::is_cut));
                let told = cut.or(chats.iter().find(|id| *id == top)).or(chats.first());
                let says = match told.and_then(step) {
                    Some(Step::Hangs) => "Cannot hear it: its command hangs",
                    Some(Step::Skipped) => "Is cut off",
                    Some(Step::Asks) => "Waits for you",
                    Some(Step::Ended) => "Finished",
                    _ => "Saved",
                };
                let says = match told {
                    Some(id) => titled(id, says.to_owned(), cx),
                    None => says.to_owned(),
                };
                (says, None, cut.is_some())
            }
        };
        let is_ready = left.is_none();
        let now = cx.clock();
        let passed = since.map(|since| (now - since).max(0));
        // Nothing its user could wait for would have it ready.
        let stuck = matches!(
            left.as_ref().and_then(step),
            Some(Step::Deaf | Step::Unsaved)
        );
        let skips = stuck || passed.is_some_and(|own| own >= LONG);
        // The one that the row tells of, and then the next.
        let left = left.and_then(|left| Some((step(&left)?, left)));
        let skips = left.filter(|_| skips && !going.now).map(|(step, left)| {
            let named = cx.model().workspace.read(cx).row(&left);
            let named = named.map_or(title.clone(), |own| own.title.clone());
            let (restart, run) = (self.restart.clone(), going.runs.get(&left).cloned());
            soft("Don’t wait")
                .class("small")
                .key(SharedString::from(format!("restart/skip/{left}")))
                .says(format!("Don’t wait for {named}"))
                .press(move |_, _, cx| {
                    restart.update(cx, |own, cx| own.skip(&left, run.as_ref(), step, cx));
                })
        });
        let used = row.as_ref().map(|row| sidebar::used(row, row, cx));
        let end = match (is_ready, is_cut) {
            (true, true) => icon("unplug", 15.),
            (true, false) => icon("check", 15.),
            _ => el("time").children(passed.map(|passed| time(passed as f64 / 1000.))),
        };
        let mark = match used {
            Some(used) => print(&used.mark, 17., used.account),
            None => icon("message-square", 17.),
        };
        el("div.ready")
            .key(SharedString::from(format!("restart/{top}")))
            .role("listitem")
            .says(format!("{title}, {says}"))
            .class_if(is_ready, "is-ready")
            .class_if(is_cut, "is-cut")
            .child(mark)
            .child(
                el("span.name")
                    .child(el("span").child(title.clone()))
                    .child(el("small").child(says)),
            )
            .children(skips)
            .child(end)
    }
}

impl Render for Restarting {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let going = cx.model().computer.read(cx).restart().cloned();
        let state = self.restart.read(cx).state();
        let going = going.unwrap_or_default();
        let restarts = going.now || state == State::Restarting;
        let mut drawn: Vec<El> = Vec::new();
        for (top, chats) in self.restart.read(cx).ordered(rows(&going, cx)) {
            drawn.push(self.row(&top, &chats, &going, window, cx));
        }
        let (left, all) = counted(&going, cx);
        let foot = match state {
            _ if restarts => "Restarting".to_owned(),
            State::Counting { until } => {
                let left = until.saturating_duration_since(cx.background_executor().now());
                format!("In {}", left.as_millis().div_ceil(1000).max(1))
            }
            State::Saving => "Saving".to_owned(),
            State::Waiting => format!("{} of {all} ready", all - left),
            // How many there are is not known yet, or no longer.
            State::Off | State::Opening(_) | State::Ending { .. } | State::Restarting => {
                String::new()
            }
        };
        let (cancels, starts) = (self.restart.clone(), self.restart.clone());
        let list = (!drawn.is_empty()).then(|| el("div.ready-list").role("list").children(drawn));
        dialog(Self::NAME, "Restarting the computer")
            .busy(restarts)
            .first(&self.now)
            .on_close(|_, cx| hide(cx))
            .child(el("p").child(
                "Each chat saves where it stands and ends its reply. Then the computer restarts. You continue them after it.",
            ))
            .children(list)
            .foot(el("span.d-left").role("status").child(foot))
            .foot(
                soft("Cancel")
                    .key("restart/cancel")
                    .disabled(restarts)
                    .press(move |_, _, cx| cancels.update(cx, |own, cx| own.cancel(cx))),
            )
            .foot(
                go("Restart now")
                    .key("restart/now")
                    .focused_by(&self.now)
                    .disabled(restarts || state == State::Saving)
                    .press(move |_, _, cx| starts.update(cx, |own, cx| own.now(cx))),
            )
            .draw(window, cx)
    }
}
