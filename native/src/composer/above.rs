//! What stands over the message box and over its text: what keeps the next message from going, a chat
//! that was rewound, a Codex goal, the messages that wait, how the next one goes, its images, and
//! under them what goes on or went wrong.
use super::{
    commands,
    images::{Attached, Images, Small},
    queue, send,
    standing::{self, Hint},
    talk::Behind,
    view::Composer,
};
use crate::{
    chat, comparisons, history,
    kit::{Child, El, el, ib_of, icon},
    model::settings::QueuedMessage,
    pictures::covers,
    viewers, worktrees,
};
use gpui_kit::{Context, IntoElement as _, SharedString, Window};

/// A line over the box: a mark, what it says, and what can be done about it.
fn strip(key: &'static str, mark: &str, says: impl Into<SharedString>) -> El {
    let says = says.into();
    el("div.strip")
        .key(key)
        .role("status")
        .says(says.clone())
        .child(icon(mark, 15.))
        .child(el("span").child(says))
}

impl Composer {
    /// The lines over the box.
    pub(super) fn strips(&self) -> Vec<El> {
        let Some(standing) = &self.standing else {
            return Vec::new();
        };
        let mut strips = Vec::new();
        if let Some(talk) = &standing.talk {
            if let Err(why @ Behind::Older(_)) = &talk.reaches {
                strips.push(strip("behind", "laptop", why.says()).class("is-held"));
                return strips;
            }
            // Nothing of its chat keeps words from a sub-agent at work.
            if talk.hears {
                return strips;
            }
        }
        let rewound = standing.rewound && standing.talk.is_none();
        if let Some(chat) = standing.chat.clone().filter(|_| rewound) {
            let undo = el("button.quiet")
                .key("undo-rewind")
                .disabled(standing.running.is_some())
                .child("Undo")
                .press(move |_, _, cx| history::undo_rewind(&chat, cx));
            let says = "Rewound. The files stay as they are.";
            strips.push(strip("rewound", "undo-2", says).child(undo));
        }
        // An agent that is still looked for is there in a moment, and a line that comes and goes would move the
        // box: only what was sent meanwhile says what it waits for.
        let shows = !standing.looks() || self.awaits_agent();
        let Some(hint) = standing.hint.clone().filter(|_| shows) else {
            return strips;
        };
        let says = hint.says();
        let (mark, opens) = match hint {
            Hint::Offline(_) | Hint::NoEnvironment | Hint::NoComputer | Hint::Disconnected => {
                ("laptop", None)
            }
            Hint::Gone => ("plug", None),
            Hint::Checking => ("refresh-cw", None),
            Hint::SetUp(_, connection) => ("plug", Some(("Set up", connection))),
            Hint::SignIn(_, connection) => ("plug", Some(("Sign in", connection))),
            Hint::Unverified(_, connection) => ("plug", Some(("Look at it", connection))),
        };
        let action = opens.map(|(name, connection)| {
            el("button.quiet")
                .key("open-connections")
                .child(name)
                .press(move |_, _, cx| chat::open_connections(connection.clone(), cx))
        });
        strips.push(
            strip("setup-hint", mark, says)
                .class("is-held")
                .children(action),
        );
        strips
    }

    /// A Codex chat's goal, as Codex's own app shows it there.
    pub(super) fn goal(&self, cx: &mut Context<Self>) -> Option<El> {
        let goal = self.goal.clone().filter(|_| self.talk().is_none())?;
        let id = self.standing.as_ref()?.chat.clone()?;
        let idle = standing::can_send(&id, cx);
        let act = |key: &'static str, name: &'static str, action: &'static str| {
            let id = id.clone();
            el("button.quiet")
                .key(key)
                .says(key)
                .child(name)
                .press(move |_, _, cx| send::act_on_goal(&id, action, cx))
        };
        let resumes = idle && commands::goal_resumes(&goal);
        let line = el("li")
            .child(icon("target", 14.))
            .child(el("small").child(commands::goal_label(&goal.status)))
            .child(
                el("span")
                    .title(goal.objective.clone())
                    .child(goal.objective.clone()),
            )
            .child(el("small").child(commands::goal_tokens(&goal)))
            .children(resumes.then(|| act("Resume goal", "Resume", "resume")))
            .children(idle.then(|| act("Clear goal", "Clear", "clear")));
        Some(
            el("ul.queue")
                .key("goal")
                .role("group")
                .says("Goal")
                .child(line),
        )
    }

    /// The messages that wait for the chat's reply, the oldest first.
    pub(super) fn waiting(&self, cx: &mut Context<Self>) -> Option<El> {
        let standing = self.standing.as_ref()?;
        if let Some(talk) = &standing.talk {
            return self.talk_waits(talk, cx);
        }
        if standing.queue.is_empty() {
            return None;
        }
        let rows: Vec<El> = standing
            .queue
            .clone()
            .into_iter()
            .map(|item| self.queued(item, cx))
            .collect();
        let list = el("ul.queue")
            .key("queued")
            .role("list")
            .says("Messages that wait");
        Some(list.children(rows))
    }

    fn queued(&self, item: QueuedMessage, cx: &mut Context<Self>) -> El {
        let running = self
            .standing
            .as_ref()
            .is_some_and(|it| it.running.is_some());
        let says = match (item.held == Some(true), running) {
            (true, _) => "Not sent",
            (_, true) => "After this reply",
            _ => "Next",
        };
        let key = |part: &str| SharedString::from(format!("queued/{}{part}", item.id));
        let taking = self.taking.contains(&item.id);
        let steers = self.can_steer(&item).then(|| {
            let item = item.clone();
            el("button.quiet")
                .key(key("/steer"))
                .disabled(taking)
                .child("Steer")
                .press(self.presses(cx, move |composer, window, cx| {
                    composer.steer_queued(item.clone(), window, cx);
                }))
        });
        // Whom it is about, where that is one of the chat's sub-agents.
        let about = item
            .about
            .as_ref()
            .map(|about| format!("About {}", about.name));
        let sign = about.clone().map(|about| icon("bot", 14.).title(about));
        let about = about.map(|about| format!(" ({about})")).unwrap_or_default();
        let back = item.clone();
        let back = ib_of("x", 13., "Back into the box")
            .key(key("/back"))
            .disabled(taking)
            .press(self.presses(cx, move |composer, window, cx| {
                composer.take_back(vec![back.clone()], true, window, cx);
            }));
        el("li")
            .key(key(""))
            .role("listitem")
            .says(format!("{says}{about}: {}", item.text))
            .child(
                el("small")
                    .class_if(item.held == Some(true), "unsent")
                    .child(says),
            )
            .children(sign)
            .child(
                el("span")
                    .title(item.text.clone())
                    .child(queue::preview(&item)),
            )
            .children(steers)
            .child(back)
    }

    /// How the next message goes, each a press away from going otherwise.
    pub(super) fn chips(&self, cx: &mut Context<Self>) -> Option<El> {
        let standing = self.standing.as_ref()?;
        let plans = standing.settings.plans() && standing.talk.is_none();
        let plan = plans.then(|| {
            el("button.chip")
                .key("chip/plan")
                .title("No longer plan first")
                .says("Plan first")
                .child(icon("list-checks", 13.))
                .child("Plan first")
                .child(el("span").child("×"))
                .press(self.presses(cx, |composer, _, cx| composer.plan(false, cx)))
        });
        let changing = self.blocked(cx).filter(|waiting| waiting.is_changing(cx));
        let changes = changing.map(|waiting| {
            el("button.chip")
                .key("chip/changes")
                .title("Write a message instead")
                .says("Changes the plan")
                .child(icon("pencil", 13.))
                .child("Changes the plan")
                .child(el("span").child("×"))
                .press(move |_, _, cx| waiting.stop_changing(cx))
        });
        let chips: Vec<El> = plan.into_iter().chain(changes).collect();
        (!chips.is_empty()).then(|| el("div.chips").children(chips))
    }

    /// The images attached, each opened large by a press and taken out by its cross.
    pub(super) fn thumbs(&self, cx: &mut Context<Self>) -> Option<El> {
        let images = self.content.images.clone();
        if images.is_empty() {
            return None;
        }
        let tiles: Vec<El> = images
            .into_iter()
            .enumerate()
            .map(|(at, image)| self.thumb(at, image, cx))
            .collect();
        let list = el("div.thumbs")
            .key("attached")
            .role("group")
            .says("Attached images");
        Some(list.children(tiles))
    }

    fn thumb(&self, at: usize, image: Attached, cx: &mut Context<Self>) -> El {
        let store = Images::of(cx);
        let small = store.update(cx, |store, cx| store.small(&image, cx));
        let key = |part: &str| SharedString::from(format!("attached/{}{part}", image.id));
        let picture: Option<Child> = match small {
            Small::Ready(picture) => Some(Child::Any(covers(&picture).into_any_element())),
            Small::Reading => None,
            Small::Missing => Some(icon("image", 16.).into()),
        };
        let opens = self.presses(cx, move |composer, _, cx| composer.open_large(at, cx));
        let id = image.id.clone();
        let removes = self.presses(cx, move |composer, _, cx| composer.detach(&id, cx));
        el("span")
            .key(key(""))
            .child(
                el("span.drawn")
                    .key(key("/open"))
                    .role("button")
                    .title(image.name.clone())
                    .says(format!("Open {}", image.name))
                    .children(picture)
                    .press(opens),
            )
            .child(
                el("button")
                    .key(key("/remove"))
                    .title("Take out")
                    .says(format!("Take out {}", image.name))
                    .child("×")
                    .press(removes),
            )
    }

    /// Opens an attached image large, once this computer holds it.
    fn open_large(&mut self, at: usize, cx: &mut Context<Self>) {
        let images = self.content.images.clone();
        let store = Images::of(cx);
        let held = store.update(cx, |store, cx| store.keep(&images, cx));
        cx.spawn(async move |_, cx| {
            // One that could not be kept opens as far as it can be read.
            let _ = held.await;
            cx.update(|cx| {
                let store = store.read(cx);
                let sized = |image: &Attached| (image.image(), store.size(image));
                let images = images.iter().map(sized).collect();
                viewers::open_image(images, at, cx);
            });
        })
        .detach();
    }

    /// The lines under the text: what the lists say, what goes on, and what went wrong.
    pub(super) fn notices(&self, _: &mut Window, cx: &mut Context<Self>) -> Vec<El> {
        let says = |key: &'static str, words: SharedString, alert: bool| {
            let line = match alert {
                true => el("p.error").role("alert"),
                false => el("p.d-note").role("status"),
            };
            line.key(key).says(words.clone()).child(words)
        };
        let mut lines = Vec::new();
        if let Some((words, alert)) = self.assist.read(cx).notice() {
            lines.push(says("command-notice", words, alert));
        }
        if self.reading > 0 {
            lines.push(says("reading-images", "Reads the images…".into(), false));
        }
        if let Some((words, alert)) = comparisons::notice(cx) {
            lines.push(says("comparison-notice", words, alert));
        }
        if let Some(preparing) = worktrees::preparing(cx) {
            let line = says("start", preparing.status, false);
            let stop = preparing.can_stop.then(|| {
                el("button.quiet")
                    .key("stop-start")
                    .child("Cancel")
                    .press(|_, _, cx| worktrees::give_up(cx))
            });
            lines.push(line.children(stop));
        }
        if self.keeping {
            lines.push(says("saving-images", "Saves the images…".into(), false));
        }
        if let Some(trouble) = self.trouble.clone() {
            lines.push(says("composer-trouble", trouble, true));
        }
        lines
    }
}
