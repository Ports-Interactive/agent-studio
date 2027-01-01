//! A pull request: beside the work and in the lists with how it stands, and all of it inside the panel,
//! with its checks, what it changes, its commits and what was written on it, and what can be done to it.
use super::{
    Of, changes,
    pulls::{Check, How, Pull, Pulls, Standing, Stands},
    say,
};
use crate::{
    format::{self, Millis},
    kit::{
        self, Child, El, Press, cancel, dialog, el, go, ib, icon, item, menu, nums, shut_dialog,
        switch, tabs, time,
    },
    latest::Now,
    model::HasModel,
    text::markdown,
    work::changes::{ChangeKind, Changed},
};
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, FocusHandle, IntoElement, Render, SharedString,
    Window,
};
use std::rc::Rc;

/// The icon everyone knows from GitHub, open, merged or closed, each in its own color.
pub fn mark(pull: &Pull, size: f32) -> El {
    el("span.pr-icon")
        .class(pull.state.word())
        .title(pull.state.name())
        .child(icon(pull.state.icon(), size))
}

/// How the checks of an open one stand, beside its number.
pub fn checks(pull: &Pull) -> Option<El> {
    let checks = pull.checks();
    if !pull.is_open() || checks.all == 0 {
        return None;
    }
    Some(match () {
        () if checks.failed => el("span.pr-ck.bad")
            .title("A check failed")
            .child(icon("x", 13.)),
        () if checks.going => el("small.pr-ck")
            .title(format!("{} of {} checks passed", checks.passed, checks.all))
            .child(format!("{}/{}", checks.passed, checks.all)),
        () => el("span.pr-ck.ok")
            .title("Every check passed")
            .child(icon("check", 13.)),
    })
}

fn word(standing: Standing) -> (&'static str, &'static str) {
    match standing {
        Standing::Passed => ("ok", "Passed"),
        Standing::Failed => ("bad", "Failed"),
        Standing::Runs => ("run", "Runs"),
        Standing::Waits => ("wait", "Waits"),
        Standing::Skipped => ("wait", "Skipped"),
    }
}

/// One beside the work: how its checks stand, and how much it changes.
pub fn mini(of: &Of, pull: &Rc<Pull>, now: Millis) -> El {
    let (id, url) = (of.id.clone(), pull.url.clone());
    let bar = (pull.is_open() && !pull.checks.is_empty()).then(|| {
        el("span.ck-bar").children(pull.checks.iter().map(|check| {
            let (class, name) = word(check.standing);
            el("i").class(&format!("ck-{class}")).title(format!(
                "{}: {}",
                check.name,
                name.to_lowercase()
            ))
        }))
    });
    let says = format!("#{}, {}", pull.number, pull.says(now));
    el("button.pr-mini")
        .class(pull.state.word())
        .key(SharedString::from(format!("pull/{}", pull.number)))
        .leads(&pull.url)
        .says(format!("Pull request {}, {says}", pull.title))
        .child(mark(pull, 15.))
        .child(el("span.name").child(el("span").child(pull.title.clone())))
        .child(nums(pull.added as usize, pull.removed as usize))
        .child(el("small.pr-says").child(says))
        .children(bar)
        .press(move |_, _, cx| super::open_pull(&id, &url, cx))
}

/// One in the list of what the chat made.
pub fn row(of: &Of, pull: &Rc<Pull>, now: Millis) -> El {
    let (id, url) = (of.id.clone(), pull.url.clone());
    let says = match pull.is_open() {
        true => pull.says(now),
        false => pull.state.name().to_owned(),
    };
    let says = format!("#{}, {}", pull.number, says.to_lowercase());
    el("button.line.pr-row")
        .key(SharedString::from(format!("pull/{}", pull.number)))
        .child(mark(pull, 15.))
        .child(
            el("span.name")
                .child(el("span").child(pull.title.clone()))
                .child(el("small").child(says)),
        )
        .child(nums(pull.added as usize, pull.removed as usize))
        .press(move |_, _, cx| super::open_pull(&id, &url, cx))
}

fn check(own: &Check, now: Millis) -> El {
    let (class, name) = word(own.standing);
    let sign: Option<Child> = match own.standing {
        Standing::Passed => Some(icon("check", 12.).into()),
        Standing::Failed => Some(icon("x", 12.).into()),
        Standing::Runs => Some(el("i.light.work").into()),
        Standing::Waits | Standing::Skipped => None,
    };
    let says = match own.standing {
        Standing::Waits | Standing::Skipped => name.to_owned(),
        _ => own.took(now).map_or(name.to_owned(), time),
    };
    let url = own.url.clone();
    let title = match &url {
        Some(url) => {
            let url = url.clone();
            let open = el("button.link").child(own.name.clone());
            el("span").child(open.press(move |_, _, cx| cx.open_url(&url)))
        }
        None => el("span").child(own.name.clone()),
    };
    el("li")
        .class(class)
        .says(match says == name {
            true => format!("{}: {}", own.name, name.to_lowercase()),
            false => format!("{}: {}, {says}", own.name, name.to_lowercase()),
        })
        .child(el("span.ck").children(sign))
        .child(title)
        .child(el("small").child(says))
}

/// What can be done to it beside what its buttons do.
fn more(of: &Of, pull: &Rc<Pull>, press: &Press, window: &mut Window, cx: &mut App) {
    let (of, pull) = (of.clone(), pull.clone());
    menu("pr", press).ends().label("This pull request").open(
        move |_, cx| {
            let mut all: Vec<Child> = Vec::new();
            if pull.is_open() && of.is_users(cx) {
                let (id, own) = (of.id.clone(), pull.clone());
                all.push(
                    item("Ask for a review")
                        .icon("message-square")
                        .press(move |_, cx| {
                            let says = format!(
                                "Have another agent review #{}: {}. {}",
                                own.number, own.title, own.url
                            );
                            say(&id, &says, cx);
                        })
                        .into(),
                );
            }
            if pull.is_open() {
                let (id, own) = (of.id.clone(), pull.clone());
                let name = if pull.draft {
                    "Ready for review"
                } else {
                    "Make it a draft"
                };
                all.push(
                    item(name)
                        .icon("file-pen")
                        .press(move |_, cx| {
                            let pulls = Pulls::of(cx);
                            pulls.update(cx, |pulls, cx| pulls.draft(&id, &own, !own.draft, cx));
                        })
                        .into(),
                );
            }
            let url = pull.url.clone();
            all.push(
                item("Copy the link")
                    .icon("copy")
                    .press(move |_, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(url.to_string()));
                        kit::tell("Copied.", cx);
                    })
                    .into(),
            );
            let (id, own) = (of.id.clone(), pull.clone());
            let close = move |open: bool| {
                let (id, own) = (id.clone(), own.clone());
                move |_: &mut Window, cx: &mut App| {
                    let pulls = Pulls::of(cx);
                    pulls.update(cx, |pulls, cx| pulls.close(&id, &own, open, cx));
                }
            };
            match pull.state {
                super::PullState::Open => {
                    all.push(el("hr").into());
                    all.push(
                        item("Close it")
                            .icon("x")
                            .danger()
                            .press(close(false))
                            .into(),
                    );
                }
                super::PullState::Closed => {
                    all.push(el("hr").into());
                    all.push(
                        item("Open it again")
                            .icon("undo-2")
                            .press(close(true))
                            .into(),
                    );
                }
                super::PullState::Merged => {}
            }
            all
        },
        window,
        cx,
    );
}

/// What it changes, as the files of a reply show.
fn files(of: &Of, pull: &Rc<Pull>, window: &mut Window, cx: &mut App) -> Vec<Child> {
    let pulls = Pulls::of(cx);
    let known = pulls.update(cx, |pulls, cx| pulls.files(&of.id, pull, cx));
    let count = el("small").child(pull.files.to_string());
    let mut all: Vec<Child> = vec![el("h4").child("Files").child(count).into()];
    match known {
        None => all.push(el("p.none").child("Reading…").into()),
        Some(Err(error)) => all.push(el("p.none").child(error).into()),
        Some(Ok(files)) => {
            for (at, own) in files.iter().enumerate() {
                let patch = &own.patch;
                let file = Changed {
                    path: patch.path.clone(),
                    previous: patch.previous_path.clone(),
                    kind: ChangeKind::of(&patch.kind),
                    hunks: patch.hunks.clone().unwrap_or_default().into(),
                    counts: Some((own.added, own.removed)),
                    around: Default::default(),
                    unavailable: patch
                        .hunks
                        .is_none()
                        .then_some("GitHub shows no lines of it."),
                    undone: false,
                };
                let shown = changes::Shown {
                    file: &file,
                    version: (Rc::as_ptr(&files).addr(), at),
                    first: false,
                    whole: None,
                    called: None,
                };
                all.push(changes::file(of, shown, window, cx).into());
            }
        }
    }
    all
}

/// All of it, as it stands inside the side panel.
pub fn draw(of: &Of, pull: &Rc<Pull>, window: &mut Window, cx: &mut App) -> Vec<Child> {
    let checks = pull.checks();
    let busy = Pulls::of(cx).read(cx).is_busy(&pull.url);
    let now = match checks.going {
        true => cx.clock(),
        false => cx.now(),
    };
    let title = el("h3")
        .child(pull.title.clone())
        .child(el("small").child(format!("#{}", pull.number)));
    let state = match (pull.is_open(), pull.draft) {
        (true, true) => "Draft",
        _ => pull.state.name(),
    };
    let line = el("p.pr-line")
        .child(el("span.pr-state").class(pull.state.word()).child(state))
        .child(el("code").child(pull.branch.clone()))
        .child(" into ")
        .child(el("code").child(pull.into.clone()))
        .child(nums(pull.added as usize, pull.removed as usize));
    let mut all: Vec<Child> = vec![title.into(), line.into()];
    if !pull.body.trim().is_empty() {
        let key = SharedString::from(format!("pull/{}/body", pull.url));
        let body = markdown(key, pull.body.clone()).plain();
        all.push(el("div").put(body).into());
    }
    let url = pull.url.clone();
    let github = el("button.soft")
        .key("pull/github")
        .child(icon("external-link", 14.))
        .child("GitHub")
        .press(move |_, _, cx| cx.open_url(&url));
    let (menu_of, menu_pull) = (of.clone(), pull.clone());
    let more = ib("ellipsis", "More")
        .key("pull/more")
        .press(move |press, window, cx| more(&menu_of, &menu_pull, press, window, cx));
    let mut acts = el("div.acts");
    if pull.is_open() {
        if pull.draft {
            let (id, own) = (of.id.clone(), pull.clone());
            acts = acts.child(
                go("Ready for review")
                    .key("pull/ready")
                    .disabled(busy)
                    .press(move |_, _, cx| {
                        let pulls = Pulls::of(cx);
                        pulls.update(cx, |pulls, cx| pulls.draft(&id, &own, false, cx));
                    }),
            );
        } else {
            let (id, own) = (of.id.clone(), pull.clone());
            let off = busy || checks.going || checks.failed || pull.conflicts;
            let merge = el("button.go")
                .key("pull/merge")
                .disabled(off)
                .child(icon("git-merge", 15.))
                .child("Merge")
                .press(move |_, window, cx| Merge::open(&id, &own, window, cx));
            acts = acts.child(match pull.conflicts {
                true => merge.title(format!("Conflicts with {}", pull.into)),
                false => merge,
            });
        }
        let failed = pull
            .checks
            .iter()
            .find(|check| check.standing == Standing::Failed);
        // What GitHub does with it is the user's in any chat, and what its agent does in theirs alone.
        let asks = of.is_users(cx);
        if let Some(failed) = failed.filter(|_| asks) {
            let says = format!(
                "The check “{}” of #{} failed. Mend it.",
                failed.name, pull.number
            );
            let id = of.id.clone();
            acts = acts.child(
                go("Mend the check")
                    .key("pull/mend")
                    .press(move |_, _, cx| say(&id, &says, cx)),
            );
        } else if pull.conflicts && asks {
            let says = format!(
                "#{} conflicts with {}. Bring {} into it and settle the conflicts.",
                pull.number, pull.into, pull.into
            );
            let id = of.id.clone();
            acts = acts.child(
                go("Settle the conflicts")
                    .key("pull/settle")
                    .press(move |_, _, cx| say(&id, &says, cx)),
            );
        }
        all.push(acts.child(github).child(more).into());
    }
    if checks.all > 0 {
        let count = el("small").child(format!("{} of {}", checks.passed, checks.all));
        all.push(el("h4").child("Checks").child(count).into());
        let rows = pull.checks.iter().map(|own| check(own, now));
        all.push(el("ul.checks").children(rows.collect::<Vec<_>>()).into());
    }
    all.extend(files(of, pull, window, cx));
    if !pull.commits.is_empty() {
        let count = el("small").child(pull.commits.len().to_string());
        all.push(el("h4").child("Commits").child(count).into());
        let rows = pull.commits.iter().map(|own| {
            el("li")
                .child(el("code").child(own.id.chars().take(7).collect::<String>()))
                .child(el("span").child(own.title.clone()))
        });
        all.push(el("ul.commits").children(rows.collect::<Vec<_>>()).into());
    }
    if !pull.notes.is_empty() {
        let count = el("small").child(pull.notes.len().to_string());
        all.push(el("h4").child("Comments").child(count).into());
        for (at, own) in pull.notes.iter().enumerate() {
            let when = format::parse(&own.at).map(|at| super::ago(at, now));
            let key = SharedString::from(format!("pull/{}/note/{at}", pull.url));
            let text = markdown(key, own.text.clone()).plain();
            let by = el("b").child(own.by.clone());
            let by = match when {
                Some(when) => by.title(when),
                None => by,
            };
            all.push(el("div.pr-note").child(by).put(text).into());
        }
    }
    vec![el("div.pr-view").children(all).into()]
}

/// Asks how it is merged, and whether its branch goes with it. What shows of it was read some time ago, and to merge it
/// cannot be taken back: the question waits for how it stands now, says what is another than it was, and merges just that.
struct Merge {
    chat: SharedString,
    /// As it showed as this was asked.
    pull: Rc<Pull>,
    how: How,
    delete: bool,
    first: FocusHandle,
}

const MERGE: &str = "merge";

impl Merge {
    fn open(chat: &SharedString, pull: &Rc<Pull>, window: &mut Window, cx: &mut App) {
        let pulls = Pulls::of(cx);
        let view = cx.new(|cx| {
            cx.observe(&pulls, |_, _, cx| cx.notify()).detach();
            cx.on_release(|_, cx| Pulls::of(cx).update(cx, |pulls, _| pulls.asks_no_more()))
                .detach();
            let mut own = Self {
                chat: chat.clone(),
                pull: pull.clone(),
                how: How::Squash,
                delete: true,
                first: cx.focus_handle().tab_stop(true),
            };
            own.reads(cx);
            own
        });
        kit::open_dialog(MERGE, view, window, cx);
    }

    fn reads(&mut self, cx: &mut Context<Self>) {
        let (chat, url) = (self.chat.clone(), self.pull.url.clone());
        let pulls = Pulls::of(cx);
        pulls.update(cx, |pulls, cx| pulls.asks_of(&chat, &url, cx));
        cx.notify();
    }

    /// What is to be known of it before it is merged: what is another than it showed, and how it stands.
    fn says(&self, stands: &Stands, now: Millis) -> String {
        let pull = match stands {
            Stands::Asked => return "Reading how it stands now…".into(),
            Stands::Unknown(why) => return why.to_string(),
            Stands::So(pull) => pull,
        };
        let mut says = Vec::new();
        if pull.into != self.pull.into {
            says.push(format!("It goes into {} now.", pull.into));
        }
        if !self.pull.head.is_empty() && pull.head != self.pull.head {
            says.push("It has another last commit now.".into());
        }
        says.push(match pull.head.is_empty() {
            true => "Update Agent Studio on the computer of this chat to merge it here.".into(),
            false => pull.says(now),
        });
        says.join(" ")
    }
}

/// What can be merged, as it stands now.
fn to_merge(stands: &Stands) -> Option<Now<Rc<Pull>>> {
    let Stands::So(pull) = stands else {
        return None;
    };
    let checks = pull.checks();
    let ready = pull.is_open() && !pull.draft && !pull.conflicts;
    let ready = ready && !checks.failed && !checks.going && !pull.head.is_empty();
    ready.then(|| pull.clone())
}

impl Render for Merge {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let own = cx.entity();
        let list = How::ALL
            .map(|(how, name)| (how, name.into(), None))
            .to_vec();
        let ways = tabs("How", &self.how, list, move |how, _, cx| {
            own.update(cx, |own, cx| {
                own.how = how;
                cx.notify();
            });
        });
        let pulls = Pulls::of(cx).read(cx);
        let stands = pulls.stands();
        let says = self.says(&stands, cx.now());
        let pull = match &stands {
            Stands::So(pull) => Rc::clone(pull),
            _ => self.pull.clone(),
        };
        let last = pull.commits.last().map(|own| own.title.clone());
        let commit = el("p.pr-at")
            .child(el("code").child(pull.head.chars().take(7).collect::<String>()))
            .child(el("span").child(last.unwrap_or_default()));
        let now = el("div.pr-now")
            .child(commit)
            .child(el("p.d-note").role("status").child(says));
        let own = cx.entity();
        let branch = format!("Delete {} after", pull.branch);
        let drops = switch(branch, None, self.delete, true, move |on, _, cx| {
            own.update(cx, |own, cx| {
                own.delete = on;
                cx.notify();
            });
        });
        let close = |_: &mut Window, cx: &mut App| shut_dialog(MERGE, cx);
        let title = format!("Merge #{} into {}?", pull.number, pull.into);
        let name = el("p").child(pull.title.clone());
        let (chat, how, delete) = (self.chat.clone(), self.how, self.delete);
        let merges = to_merge(&stands);
        let act = match stands {
            Stands::Unknown(_) => {
                let own = cx.entity();
                go("Try again")
                    .key("merge/again")
                    .press(move |_, _, cx| own.update(cx, |own, cx| own.reads(cx)))
            }
            _ => el("button.go")
                .key("merge/yes")
                .disabled(merges.is_none())
                .child(icon("git-merge", 15.))
                .child("Merge")
                .press_if(merges.map(|pull| {
                    move |_: &Press, _: &mut Window, cx: &mut App| {
                        shut_dialog(MERGE, cx);
                        let pulls = Pulls::of(cx);
                        pulls.update(cx, |pulls, cx| pulls.merge(&chat, &pull, how, delete, cx));
                    }
                })),
        };
        dialog(MERGE, title)
            .size("small")
            .first(&self.first)
            .on_close(close)
            .child(name)
            .child(now)
            .child(ways)
            .child(drops)
            .foot(cancel("Cancel", close))
            .foot(act.focused_by(&self.first))
            .draw(window, cx)
    }
}
