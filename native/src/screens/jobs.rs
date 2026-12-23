//! The dialog of a screen's jobs (ScreenJobs.svelte): those its computer keeps, the newest first, and
//! what the chosen one prints, as it prints it. They are listed again every other second.
use super::{
    calls::{self, Job, JobState, Printed},
    output::{self, Printout, Shown},
    page::{Listing, ScreenPage},
    shelves::is_online,
};
use crate::{
    chat::column::{Handle, Lies, column},
    format,
    look::{HasLook, Tokens},
    model::HasModel,
    motion::fading,
    ui::{
        Button, Held, Hinted, TextStyles, Touchable, Width, aloud, bar_room, cut, dialog,
        dialog_error, dialog_text, icon, measured, ringed, scroll_box, spinner,
    },
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, FontWeight, IntoElement,
    ParentElement, Render, Role, SharedString, Styled, Task, WeakEntity, Window,
    base::ScrollbarHandle, div, prelude::*, px,
};
use serde_json::{Value, json};
use std::{rc::Rc, time::Duration};

/// How often they are listed again.
const LISTED: Duration = Duration::from_secs(2);

pub struct Jobs {
    page: WeakEntity<ScreenPage>,
    environment: SharedString,
    id: SharedString,
    jobs: Vec<Job>,
    /// They were listed at least once.
    listed: bool,
    error: Option<SharedString>,
    chosen: Option<SharedString>,
    /// What the chosen one printed, and where its reader is in it.
    printed: Rc<Printout>,
    column: Handle,
    /// Why what it printed could not be read.
    unread: Option<SharedString>,
    /// One is being stopped or removed.
    busy: bool,
    /// The keyboard scrolls the output from here.
    output: FocusHandle,
    _lists: Task<()>,
    /// Reads what the chosen one prints: another choice takes its place.
    follows: Option<Task<()>>,
}

/// How a job stands, in a word.
fn outcome(job: &Job) -> SharedString {
    match job.state {
        JobState::Running => "Running".into(),
        JobState::Stopped => "Stopped".into(),
        JobState::Interrupted => "Interrupted".into(),
        JobState::Failed => "Failed".into(),
        JobState::Done if job.timed_out => "Timed out".into(),
        JobState::Done => match job.exit_code {
            Some(0) => "Done".into(),
            Some(code) => format!("Exit {code}").into(),
            None => "Exit ?".into(),
        },
    }
}

/// Whether it came to nothing good, which its line says in red.
fn went_wrong(job: &Job) -> bool {
    match job.state {
        JobState::Failed => true,
        JobState::Done => job.timed_out || job.exit_code != Some(0),
        _ => false,
    }
}

/// How long it runs, or ran.
fn lasted(job: &Job, now: format::Millis) -> String {
    let took = job.duration_ms.filter(|_| job.state != JobState::Running);
    let since = || now - format::parse(&job.started_at).unwrap_or(now);
    format::elapsed(took.map_or_else(since, |took| took as format::Millis))
}

/// The values it was given, as they are written in a shell.
fn given(job: &Job) -> String {
    let values = job.params.iter().map(|(name, value)| match value {
        Value::String(text) => format!("{name}={text}"),
        value => format!("{name}={value}"),
    });
    values.collect::<Vec<_>>().join(" ")
}

impl Jobs {
    pub const ID: &'static str = "screen-jobs";

    /// What lies over the window while it shows the jobs of the screen `id`.
    pub fn over(id: &str) -> SharedString {
        format!("{}/{id}", Self::ID).into()
    }

    pub fn new(
        page: WeakEntity<ScreenPage>,
        environment: &SharedString,
        id: &SharedString,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| Self {
            page,
            environment: environment.clone(),
            id: id.clone(),
            jobs: Vec::new(),
            listed: false,
            error: None,
            chosen: None,
            printed: Rc::default(),
            column: output::column(),
            unread: None,
            busy: false,
            output: cx.focus_handle().tab_stop(true),
            _lists: Self::lists(cx),
            follows: None,
        })
    }

    /// All that the chosen one printed.
    #[cfg(test)]
    pub fn text(&self) -> String {
        self.printed.text()
    }

    fn close(id: &str, cx: &mut App) {
        let (nav, over) = (cx.model().nav.clone(), Self::over(id));
        nav.update(cx, |nav, cx| nav.close(&over, cx));
    }

    fn ask<T: serde::de::DeserializeOwned + Send + 'static>(
        &self,
        mut request: Value,
        cx: &App,
    ) -> futures::future::BoxFuture<'static, Result<T, String>> {
        request["id"] = self.id.to_string().into();
        calls::ask(&self.environment, request, cx)
    }

    /// Lists them now, and again for as long as the dialog is open and their computer is there.
    fn lists(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |jobs, cx| {
            let mut first = true;
            loop {
                let asked = jobs.update(cx, |jobs, cx| {
                    let asks = first || is_online(&jobs.environment, cx);
                    asks.then(|| jobs.ask::<Listing>(json!({ "op": "jobs" }), cx))
                });
                first = false;
                let Ok(asked) = asked else { return };
                if let Some(asked) = asked {
                    let answer = asked.await;
                    let taken = jobs.update(cx, |jobs, cx| jobs.take(answer, cx));
                    if taken.is_err() {
                        return;
                    }
                }
                cx.background_executor().timer(LISTED).await;
            }
        })
    }

    fn take(&mut self, answer: Result<Listing, String>, cx: &mut Context<Self>) {
        match answer {
            Ok(listing) => {
                self.jobs = listing.jobs;
                (self.listed, self.error) = (true, None);
                self.tell(cx);
                if self.chosen.is_none()
                    && let Some(first) = self.jobs.first()
                {
                    self.choose(first.id.clone(), cx);
                }
            }
            Err(error) => self.error = Some(error.into()),
        }
        cx.notify();
    }

    /// The screen's bar counts those that run.
    fn tell(&self, cx: &mut Context<Self>) {
        let jobs = &self.jobs;
        let _ = self
            .page
            .update(cx, |page, cx| page.note_jobs(jobs, true, cx));
    }

    fn job(&self, id: &str) -> Option<&Job> {
        self.jobs.iter().find(|job| job.id == id)
    }

    /// Puts what was answered of a job in its place.
    fn renew(&mut self, job: Job) {
        if let Some(own) = self.jobs.iter_mut().find(|own| own.id == job.id) {
            *own = job;
        }
    }

    /// Shows what the job `id` printed, from its start, and what it prints while it runs.
    fn choose(&mut self, id: SharedString, cx: &mut Context<Self>) {
        self.chosen = Some(id.clone());
        self.printed = Rc::default();
        self.column = output::column();
        self.unread = None;
        self.follows = Some(cx.spawn(async move |jobs, cx| {
            let (mut after, mut first) = (0, true);
            loop {
                let asked = jobs.update(cx, |jobs, cx| {
                    let running = jobs.job(&id).map(|job| job.state) == Some(JobState::Running);
                    // It is only looked at: its page is who it ends for.
                    let request = json!({ "op": "output", "job": id, "after": after,
                        "wait": running && !first, "peek": true });
                    jobs.ask::<Printed>(request, cx)
                });
                let Ok(asked) = asked else { return };
                let answer = asked.await;
                first = false;
                let goes_on = jobs.update(cx, |jobs, cx| {
                    cx.notify();
                    match answer {
                        Ok(more) => {
                            let printed = Rc::make_mut(&mut jobs.printed);
                            more.chunks.iter().for_each(|chunk| printed.push(chunk));
                            after = more.next;
                            let runs = more.job.state == JobState::Running;
                            jobs.renew(more.job);
                            jobs.tell(cx);
                            runs
                        }
                        Err(error) => {
                            jobs.unread = Some(error.into());
                            false
                        }
                    }
                });
                if !goes_on.unwrap_or(false) {
                    return;
                }
            }
        }));
        cx.notify();
    }

    fn stop(&mut self, id: SharedString, cx: &mut Context<Self>) {
        self.busy = true;
        let asked = self.ask::<Job>(json!({ "op": "stop", "job": id }), cx);
        cx.spawn(async move |jobs, cx| {
            let answer = asked.await;
            let _ = jobs.update(cx, |jobs, cx| {
                jobs.busy = false;
                match answer {
                    Ok(stopped) => {
                        jobs.renew(stopped);
                        jobs.tell(cx);
                    }
                    Err(error) => jobs.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Removes a job that ended, with what it printed.
    fn remove(&mut self, id: SharedString, cx: &mut Context<Self>) {
        self.busy = true;
        let asked = self.ask::<Value>(json!({ "op": "forget", "job": id }), cx);
        cx.spawn(async move |jobs, cx| {
            let answer = asked.await;
            let _ = jobs.update(cx, |jobs, cx| {
                jobs.busy = false;
                if let Err(error) = answer {
                    jobs.error = Some(error.into());
                    return cx.notify();
                }
                jobs.jobs.retain(|job| job.id != id);
                jobs.tell(cx);
                if jobs.chosen.as_ref() == Some(&id) {
                    (jobs.chosen, jobs.follows) = (None, None);
                    jobs.printed = Rc::default();
                    if let Some(first) = jobs.jobs.first() {
                        jobs.choose(first.id.clone(), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The line of a job in their list.
    fn row(&self, job: &Job, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let chosen = self.chosen.as_ref() == Some(&job.id);
        let id = SharedString::from(format!("{}/job/{}", Self::ID, job.id));
        let held = Held::new(id, None, true, window, cx);
        let ground = match (chosen, held.hovered()) {
            (true, _) => look.selected,
            (_, true) => look.hover,
            _ => look.hover.opacity(0.),
        };
        let edge = if chosen {
            look.border
        } else {
            look.border.opacity(0.)
        };
        let ground = fading(&held.id, "background", ground, window, cx);
        let edge = fading(&held.id, "border", edge, window, cx);
        let ink = match job.state {
            JobState::Running => look.accent_strong,
            _ if went_wrong(job) => look.danger,
            _ => look.text_muted,
        };
        let now = cx.clock();
        let mut stands = format!("{} · {}", outcome(job), lasted(job, now));
        if let Some(place) = &job.place {
            stands.push_str(&format!(" · {place}"));
        }
        let given = SharedString::from(given(job));
        let runs = job.state == JobState::Running;
        let said = [job.label.to_string(), given.to_string(), stands.clone()];
        let said = said.into_iter().filter(|part| !part.is_empty());
        let named = (!given.is_empty()).then(|| {
            div()
                .id("given")
                .max_w_full()
                .one_line()
                .font(look.code.font(FontWeight(400.)))
                .text_size(look.text_xs)
                .line_height(look.code.line(look.text_xs, look.scale))
                .text_color(look.text_muted)
                .hint(given.clone())
                .child(given.clone())
        });
        let chooses = {
            let id = job.id.clone();
            cx.listener(move |jobs, _, _, cx| jobs.choose(id.clone(), cx))
        };
        let row = div()
            .id(held.id.clone())
            .touches(&held.touch)
            .track_focus(&held.focus.clone().tab_stop(true))
            .role(Role::Button)
            .aria_label(said.collect::<Vec<_>>().join(" "))
            .when(chosen, |row| row.aria_selected(true))
            .on_click(chooses)
            .cursor_pointer()
            .flex()
            .flex_none()
            .flex_col()
            .items_start()
            .gap(px(2.))
            .w_full()
            .px(px(10.))
            .py(px(8.))
            .border_1()
            .border_color(edge)
            .rounded(look.radius_lg)
            .bg(ground)
            .text_color(look.text)
            .child(
                div()
                    .max_w_full()
                    .sized(look.text_md, &look)
                    .weight(500.)
                    .child(cut(job.label.clone())),
            )
            .children(named)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .sized(look.text_xs, &look)
                    .font_features(look.interface.with(&[("tnum", 1)]))
                    .text_color(ink)
                    .when(runs, |line| line.child(spinner(12., ink, cx)))
                    .child(stands),
            );
        ringed(row, &held, look.radius_lg).into_any_element()
    }

    /// When the chosen job began, and what can be done to it now.
    fn tools(&self, job: &Job, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let id = job.id.clone();
        let button = match job.state {
            JobState::Running => Button::new(format!("{}/stop", Self::ID), "Stop")
                .leading(icon("square", 13.))
                .on_click(cx.listener(move |jobs, _, _, cx| jobs.stop(id.clone(), cx))),
            _ => Button::new(format!("{}/remove", Self::ID), "Remove")
                .leading(icon("trash", 13.))
                .on_click(cx.listener(move |jobs, _, _, cx| jobs.remove(id.clone(), cx))),
        };
        let blocked = self.busy || !is_online(&self.environment, cx);
        let began = format::parse(&job.started_at);
        let began = began.map(|at| format::time(at, format::Look::Moment));
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                div()
                    .id("began")
                    .sized(look.text_sm, &look)
                    .text_color(look.text_muted)
                    .hint(job.started_at.clone())
                    .child(aloud(began.unwrap_or_default())),
            )
            .child(button.gap(px(6.)).disabled(blocked))
    }

    fn printout(&self, look: &Tokens, window: &mut Window, cx: &mut App) -> AnyElement {
        let handle = self.column.clone();
        let lies = Lies {
            // As wide as there is room for.
            widest: px(1e5),
            aside: px(12.),
            above: px(10.),
            below: px(10.),
        };
        handle.stop(&self.output, Role::Document, "Job output");
        let name = format!(
            "{}/output/{}",
            Self::ID,
            self.chosen.as_deref().unwrap_or("")
        );
        // The scrollbar takes room of its own only while there is one.
        let fits = handle.content_size().height <= handle.viewport_bounds().size.height;
        let aside = if fits { -bar_room(window) } else { px(0.) };
        let shown = Rc::new(Shown(self.printed.clone()));
        let held = Held::new(
            format!("{}/output", Self::ID),
            Some(&self.output),
            true,
            window,
            cx,
        );
        let column = column(SharedString::from(name), &handle, shown, lies, false);
        let pane = div()
            .flex_1()
            .min_h(px(0.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_lg)
            .bg(look.surface_sunken)
            .overflow_hidden()
            .child(div().h_full().mr(aside).child(column));
        ringed(pane, &held, look.radius_lg).into_any_element()
    }
}

impl Render for Jobs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let line = |text: &'static str| dialog_text(cx).child(aloud(text)).into_any_element();
        let content = if self.listed && self.jobs.is_empty() {
            line("No jobs")
        } else if !self.listed && self.error.is_none() {
            line("Loading…")
        } else {
            let jobs = self.jobs.clone();
            let rows: Vec<_> = jobs.iter().map(|job| self.row(job, window, cx)).collect();
            let chosen = self.chosen.as_ref().and_then(|id| self.job(id)).cloned();
            let output = chosen.map(|job| {
                let tools = self.tools(&job, cx);
                let troubles = [job.error.clone(), self.unread.clone()];
                let troubles = troubles.into_iter().flatten();
                let troubles = troubles.enumerate().map(|(number, error)| {
                    div().id(("trouble", number)).child(dialog_error(error, cx))
                });
                let troubles: Vec<_> = troubles.collect();
                let printed = self.printout(&look, window, cx);
                div()
                    .id("Output")
                    .role(Role::Region)
                    .aria_label("Output")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .min_h(px(0.))
                    .gap(px(8.))
                    .child(tools)
                    .children(troubles)
                    .child(printed)
            });
            // The list has a share of what a narrow window leaves it.
            let list = scroll_box(format!("{}/list", Self::ID))
                .flex_none()
                .w(look.text_px(280.).max(px(200.)))
                .h_full()
                .child(
                    div()
                        .id("list")
                        .role(Role::List)
                        .aria_label("Jobs of this screen")
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .children(rows),
                );
            let layout = div()
                .flex()
                .flex_1()
                .min_h(px(0.))
                .gap(px(14.))
                .child(measured(format!("{}/list", Self::ID), list))
                .children(output);
            layout.into_any_element()
        };
        let id = self.id.clone();
        dialog(Self::ID, "Jobs")
            .width(Width::Wide)
            .on_close(move |_, cx| Self::close(&id, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .gap(px(12.))
                    .children(self.error.clone().map(|error| dialog_error(error, cx)))
                    .child(content),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(more: Value) -> Job {
        let mut job = json!({ "id": "j", "label": "build", "state": "done",
            "startedAt": "2026-10-30T12:00:00.000Z" });
        let more = more.as_object().cloned().unwrap_or_default();
        job.as_object_mut().unwrap().extend(more);
        serde_json::from_value(job).unwrap()
    }

    #[test]
    fn a_job_says_how_it_stands() {
        for (more, says, wrong) in [
            (json!({ "exitCode": 0 }), "Done", false),
            (json!({ "exitCode": 101 }), "Exit 101", true),
            (json!({ "exitCode": null }), "Exit ?", true),
            (
                json!({ "exitCode": 1, "timedOut": true }),
                "Timed out",
                true,
            ),
            (json!({ "state": "running" }), "Running", false),
            (json!({ "state": "stopped" }), "Stopped", false),
            (json!({ "state": "interrupted" }), "Interrupted", false),
            (json!({ "state": "failed" }), "Failed", true),
        ] {
            let job = job(more);
            assert_eq!(&*outcome(&job), says);
            assert_eq!(went_wrong(&job), wrong, "{says}");
        }
    }

    #[test]
    fn a_job_says_how_long_it_took_and_with_what() {
        let now = format::parse("2026-10-30T13:02:03.000Z").unwrap();
        let runs = job(json!({ "state": "running", "durationMs": 5 }));
        assert_eq!(lasted(&runs, now), "1h 2m");
        let done = job(json!({ "durationMs": 65_400.0 }));
        assert_eq!(lasted(&done, now), "1m 5s");
        let given = given(&job(
            json!({ "params": { "count": 3, "target": "Editor" } }),
        ));
        assert_eq!(given, "count=3 target=Editor");
    }
}
