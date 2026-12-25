//! The jobs of a screen, as the menu at its head holds them (`MENUS.jobs` of the design's page): those its
//! computer keeps, the newest first, each with how it stands and the end of what it prints, as it
//! prints it. One that is pressed shows all it printed. They are listed again every other second.
use super::{
    calls::{self, Job, JobState, Printed},
    output::{self, Printout, Whole},
    over,
    page::{Listing, ScreenPage},
    quiet,
    shelves::is_online,
};
use crate::{
    chat::column::Handle,
    format,
    kit::{self, El, Press, el, ib_of, icon, soft, time},
    model::HasModel,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Role, SharedString, Task, WeakEntity,
    Window,
};
use serde_json::{Value, json};
use std::{
    cell::OnceCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    time::Duration,
};

/// How often they are listed again.
const LISTED: Duration = Duration::from_secs(2);
/// How long it is before more of a job is asked for where its computer had nothing new, which holds such
/// a request until there is some: one that answers at once is not asked without end.
const RESTS: Duration = Duration::from_millis(500);
/// How many lines of what a job printed show, and how many once it is pressed.
const LINES: usize = 3;
const MOST: usize = 18;
/// How much of its end is read for those, in bytes of what is kept of it.
const TAIL: u64 = 16 << 10;

/// What was read of what a job printed.
struct Log {
    printed: Rc<Printout>,
    /// It begins where the job did.
    whole: bool,
    /// Where its reader is in it, and what has the keyboard as they scroll it by that.
    column: Handle,
    focus: FocusHandle,
    /// Why it could not be read.
    unread: Option<SharedString>,
    _reads: Task<()>,
}

pub struct Jobs {
    page: WeakEntity<ScreenPage>,
    environment: SharedString,
    id: SharedString,
    jobs: Vec<Job>,
    /// They were listed at least once.
    listed: bool,
    error: Option<SharedString>,
    logs: HashMap<SharedString, Log>,
    /// Those that show all they printed.
    open: HashSet<SharedString>,
    /// One is being stopped or removed.
    busy: bool,
    _lists: Task<()>,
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

/// Whether it came to nothing good, which it says in red.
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
    let since = || (now - format::parse(&job.started_at).unwrap_or(now)) as f64;
    time(took.unwrap_or_else(since) / 1000.)
}

/// The values it was given, as they are written in a shell, and where it runs if not in the screen's place.
fn given(job: &Job) -> String {
    let values = job.params.iter().map(|(name, value)| match value {
        Value::String(text) => format!("{name}={text}"),
        value => format!("{name}={value}"),
    });
    let place = job.place.iter().map(ToString::to_string);
    values.chain(place).collect::<Vec<_>>().join(" ")
}

/// How a line of what is printed is colored: as one that says that something went well, or did not.
fn tone(line: &str) -> Option<&'static str> {
    let low = line.to_lowercase();
    let wrong = ["✗", "error", "fail"].iter().any(|word| low.contains(word));
    let none = ["0 errors", "0 failed"].iter().any(|word| {
        low.match_indices(word)
            .any(|(at, _)| !low[..at].ends_with(char::is_alphanumeric))
    });
    let well = low.contains('✓') || low.contains("ready") || low.ends_with("ok");
    match () {
        () if wrong && !none => Some("no"),
        () if well => Some("ok"),
        () => None,
    }
}

/// Opens the jobs of the screen `page` shows under the button that was pressed, or puts them away.
pub(super) fn open(page: &Entity<ScreenPage>, press: &Press, window: &mut Window, cx: &mut App) {
    let menu = kit::menu("jobs", press).label("Jobs").ends();
    // The keyboard goes there with a press of its own alone.
    let menu = if press.by_keys() { menu } else { menu.calm() };
    let (page, jobs) = (page.downgrade(), OnceCell::<Entity<Jobs>>::new());
    menu.open(
        move |window, cx| {
            let Some(page) = page.upgrade().filter(|page| page.read(cx).is_shown(cx)) else {
                // They go with their screen.
                window.defer(cx, kit::close_menu);
                return Vec::new();
            };
            let jobs = jobs.get_or_init(|| Jobs::new(&page, cx));
            vec![jobs.update(cx, |jobs, cx| jobs.draw(cx)).into()]
        },
        window,
        cx,
    );
}

impl Jobs {
    fn new(page: &Entity<ScreenPage>, cx: &mut App) -> Entity<Self> {
        let (own, page) = (page.downgrade(), page.read(cx));
        let (environment, id) = (page.environment.clone(), page.id.clone());
        cx.new(|cx: &mut Context<Self>| Self {
            page: own,
            environment,
            id,
            jobs: Vec::new(),
            listed: false,
            error: None,
            logs: HashMap::new(),
            open: HashSet::new(),
            busy: false,
            _lists: Self::lists(cx),
        })
    }

    fn ask<T: serde::de::DeserializeOwned + Send + 'static>(
        &self,
        mut request: Value,
        cx: &App,
    ) -> futures::future::BoxFuture<'static, Result<T, String>> {
        request["id"] = self.id.to_string().into();
        calls::ask(&self.environment, request, cx)
    }

    /// Lists them now, and again for as long as the menu is open and their computer is there.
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
                let jobs = &self.jobs;
                self.logs
                    .retain(|id, _| jobs.iter().any(|job| job.id == *id));
                self.tell(cx);
            }
            Err(error) => self.error = Some(error.into()),
        }
        cx.notify();
    }

    /// The screen's head counts them, and those that run.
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

    /// Reads the end of what the job `id` printed, or the `whole` of it, and what it prints while it runs.
    fn read(&mut self, id: &SharedString, whole: bool, cx: &mut Context<Self>) {
        let Some(job) = self.job(id) else { return };
        let from = match whole {
            true => 0,
            false => job.bytes.saturating_sub(TAIL),
        };
        let own = id.clone();
        let reads = cx.spawn(async move |jobs, cx| {
            let (mut after, mut first) = (from, true);
            let mut nothing = false;
            loop {
                if nothing {
                    cx.background_executor().timer(RESTS).await;
                }
                let asked = jobs.update(cx, |jobs, cx| {
                    let running = jobs.job(&own).map(|job| job.state) == Some(JobState::Running);
                    // It is only looked at: its page is who it ends for.
                    let request = json!({ "op": "output", "job": own, "after": after,
                        "wait": running && !first, "peek": true });
                    jobs.ask::<Printed>(request, cx)
                });
                let Ok(asked) = asked else { return };
                let answer = asked.await;
                let goes_on = jobs.update(cx, |jobs, cx| {
                    cx.notify();
                    let Some(log) = jobs.logs.get_mut(&own) else {
                        return false;
                    };
                    let more = match answer {
                        Ok(more) => more,
                        Err(error) => {
                            log.unread = Some(error.into());
                            return false;
                        }
                    };
                    let printed = Rc::make_mut(&mut log.printed);
                    nothing = more.chunks.is_empty();
                    more.chunks.iter().for_each(|chunk| printed.push(chunk));
                    // So much of its end may be less than there is room for, as of one long line.
                    let short = first && !log.whole && printed.last_lines(LINES).len() < LINES;
                    after = more.next;
                    let runs = more.job.state == JobState::Running;
                    jobs.renew(more.job);
                    jobs.tell(cx);
                    if short {
                        jobs.read(&own, true, cx);
                    }
                    runs && !short
                });
                first = false;
                if !goes_on.unwrap_or(false) {
                    return;
                }
            }
        });
        let log = Log {
            printed: Rc::default(),
            whole: from == 0,
            column: output::column(),
            focus: cx.focus_handle().tab_stop(true),
            unread: None,
            _reads: reads,
        };
        self.logs.insert(id.clone(), log);
        cx.notify();
    }

    /// Shows all that the job `id` printed, or its end alone again.
    fn toggle(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        if !self.open.remove(id) {
            self.open.insert(id.clone());
            if self.logs.get(id).is_none_or(|log| !log.whole) {
                self.read(id, true, cx);
            }
        }
        cx.notify();
    }

    fn stop(&mut self, id: &SharedString, cx: &mut Context<Self>) {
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
                match answer {
                    Ok(_) => {
                        jobs.jobs.retain(|job| job.id != id);
                        jobs.logs.remove(&id);
                        jobs.open.remove(&id);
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

    fn draw(&mut self, cx: &mut Context<Self>) -> El {
        let none = match (self.listed, &self.error) {
            (true, _) if self.jobs.is_empty() => Some("No jobs."),
            (false, None) => Some("Reading jobs…"),
            _ => None,
        };
        let jobs = self.jobs.clone();
        let jobs: Vec<El> = jobs.iter().map(|job| self.row(job, cx)).collect();
        el("div.jobs")
            .class_if(!self.open.is_empty(), "whole")
            .child(over("Jobs"))
            .children(self.error.clone().map(trouble))
            .children(jobs)
            .children(none.map(|none| quiet("status", none)))
    }

    fn row(&mut self, job: &Job, cx: &mut Context<Self>) -> El {
        let (own, id) = (cx.entity(), job.id.clone());
        let open = self.open.contains(&id);
        let named = |part: &str| SharedString::from(format!("job:{id}{part}"));
        let (stands, wrong) = (outcome(job), went_wrong(job));
        let mark = match job.state {
            JobState::Running => el("i.light.work"),
            _ if wrong => icon("circle-alert", 14.).class("bad"),
            JobState::Done => icon("check", 14.),
            _ => icon("circle-stop", 14.),
        };
        let now = cx.clock();
        let (took, given) = (lasted(job, now), given(job));
        let began = format::parse(&job.started_at);
        let began = began.map(|at| format::time(at, format::Look::Moment));
        let about = [Some(stands.to_string()), began];
        let about: Vec<_> = about.into_iter().flatten().collect();
        let says = [
            job.label.to_string(),
            given.clone(),
            stands.to_string(),
            took.clone(),
        ];
        let says: Vec<_> = says.into_iter().filter(|part| !part.is_empty()).collect();
        let (opens, toggled) = (own.clone(), id.clone());
        let name = el("b")
            .key(named(""))
            .title(about.join(", "))
            .says(says.join(", "))
            .expanded(open)
            .child(job.label.clone())
            .children((!given.is_empty()).then(|| el("small").child(format!(" {given}"))))
            .press(move |_, _, cx| opens.update(cx, |jobs, cx| jobs.toggle(&toggled, cx)));
        let blocked = self.busy || !is_online(&self.environment, cx);
        let (ends, ended) = (own.clone(), id.clone());
        let does = match job.state {
            JobState::Running => soft("Stop")
                .class("small")
                .key(named("/stop"))
                .press(move |_, _, cx| ends.update(cx, |jobs, cx| jobs.stop(&ended, cx))),
            _ => ib_of("x", 13., "Remove")
                .key(named("/remove"))
                .press(move |_, _, cx| ends.update(cx, |jobs, cx| jobs.remove(ended.clone(), cx))),
        };
        let header = el("header")
            .child(mark)
            .child(name)
            .children(wrong.then(|| el("span.error").child(stands)))
            .child(el("time").child(took))
            .child(does.disabled(blocked));
        let unread = self.logs.get(&id).and_then(|log| log.unread.clone());
        let troubles = [job.error.clone(), unread].into_iter().flatten();
        let printed = match open {
            true => self.whole(&id),
            false => self.end(&id, cx),
        };
        el("div.job")
            .key(named("/row"))
            .child(header)
            .children(troubles.map(trouble))
            .child(printed)
    }

    /// The end of what the job `id` printed, which is read as it comes into sight.
    fn end(&self, id: &SharedString, cx: &mut Context<Self>) -> El {
        let log = self.logs.get(id);
        let lines = log.map(|log| log.printed.last_lines(LINES));
        let mut lines = lines.unwrap_or_default();
        if lines.is_empty() {
            lines.push("…".into());
        }
        let own = cx.entity();
        let (seen, asks, opens) = (id.clone(), log.is_none(), id.clone());
        let reads = own.clone();
        let says = lines.iter().map(ToString::to_string).collect::<Vec<_>>();
        el("pre.k-log")
            .key(SharedString::from(format!("job:{id}/end")))
            .own("--rows", LINES)
            .role("log")
            .says(says.join("\n"))
            .children(lines.into_iter().map(|line| {
                let own = el("span");
                let own = match tone(&line) {
                    Some(tone) => own.class(tone),
                    None => own,
                };
                own.child(line)
            }))
            .lies(move |bounds, window, cx| {
                if asks && bounds.intersects(&window.content_mask().bounds) {
                    let (reads, seen) = (reads.clone(), seen.clone());
                    cx.defer(move |cx| {
                        reads.update(cx, |jobs, cx| {
                            if !jobs.logs.contains_key(&seen) {
                                jobs.read(&seen, false, cx);
                            }
                        });
                    });
                }
            })
            .pointed(Some(move |_: &Press, _: &mut Window, cx: &mut App| {
                own.update(cx, |jobs, cx| jobs.toggle(&opens, cx));
            }))
    }

    /// All that the job `id` printed: a column that follows its end, whose text can be chosen.
    fn whole(&self, id: &SharedString) -> El {
        let own = el("pre.k-log")
            .key(SharedString::from(format!("job:{id}/printed")))
            .own("--rows", MOST);
        let Some(log) = self.logs.get(id) else {
            return own;
        };
        log.column.stop(&log.focus, Role::Document, "Job output");
        own.put(Whole {
            name: format!("job:{id}/column").into(),
            printed: log.printed.clone(),
            column: log.column.clone(),
        })
    }
}

fn trouble(error: SharedString) -> El {
    el("p.error").role("alert").says(error.clone()).child(error)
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
        assert_eq!(lasted(&done, now), "1m 05s");
        let given = given(&job(
            json!({ "params": { "count": 3, "target": "Editor" }, "where": "Ubuntu" }),
        ));
        assert_eq!(given, "count=3 target=Editor Ubuntu");
    }

    #[test]
    fn a_line_says_by_its_color_how_that_went() {
        for (line, says) in [
            ("✗ Two tests", Some("no")),
            ("error[E0308]: mismatched types", Some("no")),
            ("Found 0 errors", None),
            ("12 passed, 0 failed, ok", Some("ok")),
            ("10 errors", Some("no")),
            ("Ready on port 4173", Some("ok")),
            ("Compiling 2/2", None),
        ] {
            assert_eq!(tone(line), says, "{line}");
        }
    }
}
