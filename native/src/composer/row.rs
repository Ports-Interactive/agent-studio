//! The message box's last row: the bar of its tools, made of the pieces its reader chose, who answers,
//! a running reply's Steer, and the button that sends or stops.
use super::view::Composer;
use crate::{
    comparisons,
    customize::{self, Bar},
    frame::keys::{self, Does},
    kit::{Child, El, Press, el, ib, icon},
    look::{self, HasLook, arranged::Working},
    model::Provider,
    workflows, worktrees,
};
use gpui_kit::{Context, Window};

/// The tools of a bar by the names the look keeps them by, each with what it is called and its icon.
/// Those of them that are for a sub-agent as well, which takes words and pictures alone.
const FOR_ONE: [&str; 3] = ["plus", "attach", "templates"];
const PIECES: [(&str, &str, &str); 7] = [
    ("plus", "Add", "plus"),
    ("mode", "Plan first", "list-checks"),
    ("fast", "Fast", "zap"),
    ("attach", "Images", "paperclip"),
    ("templates", "Templates", "file-text"),
    ("compare", "Compare models", "columns-3"),
    ("branch", "Branch", "git-branch"),
];

impl Composer {
    pub(super) fn offers_fast(&self) -> bool {
        let provider = self.standing.as_ref().map(|it| it.settings.provider);
        matches!(provider, Some(Provider::Claude | Provider::Codex))
            && self.model().is_some_and(|model| model.fast_mode)
    }

    /// Whether several models can be asked the same: in a new chat that makes no workflow.
    pub(super) fn can_compare(&self) -> bool {
        let standing = self.standing.as_ref();
        standing.is_some_and(|it| it.chat.is_none() && it.flow.is_none())
    }

    pub(super) fn row(&self, window: &mut Window, cx: &mut Context<Self>) -> El {
        if let Some(talk) = self.talk() {
            return self.talk_row(talk, cx);
        }
        let bar = self.bar(cx);
        let begins = self
            .standing
            .as_ref()
            .is_some_and(|standing| standing.begins_flow());
        let driver = begins.then(|| workflows::driver(window, cx)).flatten();
        el("div.tools")
            .key("composer-row")
            .child(bar)
            .children(driver.map(Child::Any))
            .child(el("span.gap"))
            .children(self.ring(cx))
            .children(self.engine(cx))
            .children(self.steer_button(cx))
            .child(self.send_button(cx))
    }

    /// The tools its reader has there.
    pub(super) fn bar(&self, cx: &mut Context<Self>) -> El {
        let pieces = cx.own().tools.clone();
        let tools = pieces
            .iter()
            .map(|piece| (piece.clone(), self.piece(piece, cx)))
            .collect();
        customize::bar(Bar::Tools, tools, cx)
    }

    /// One of the tools, none where there is nothing for it to do.
    fn piece(&self, piece: &str, cx: &mut Context<Self>) -> Option<El> {
        let (own, name, glyph) = *PIECES.iter().find(|own| own.0 == piece)?;
        if self.talk().is_some() && !FOR_ONE.contains(&own) {
            return None;
        }
        let ready = self.standing.is_some() && !self.is_leaving(cx);
        let settings = self.standing.as_ref().map(|standing| &standing.settings);
        let title = match own {
            "mode" => format!("{name} ({})", keys::of(Does::Plan, cx)),
            _ => name.to_owned(),
        };
        let button = ib(glyph, title).key(own).disabled(!ready);
        let state = |button: El, on: bool| button.class_if(on, "is-on").pressed(on);
        Some(match own {
            "plus" => {
                let composer = cx.entity();
                button
                    .attr("aria-haspopup", "menu")
                    .press(move |press, window, cx| {
                        super::plus::open(&composer, press, window, cx);
                    })
            }
            "mode" => {
                let on = settings.is_some_and(|settings| settings.plans());
                state(button, on).press(self.presses(cx, move |it, _, cx| it.plan(!on, cx)))
            }
            "fast" => {
                if !self.offers_fast() {
                    return None;
                }
                let on = settings.is_some_and(|settings| settings.fast());
                let hint = self
                    .model()
                    .map(super::commands::fast_hint)
                    .unwrap_or_default();
                state(button.title(hint).says(name), on).press(self.presses(
                    cx,
                    move |it, _, cx| {
                        it.change(|settings| settings.fast_mode = Some(!on), cx);
                    },
                ))
            }
            "attach" => button.press(|_, window, cx| super::pictures::open(window, cx)),
            "templates" => button.press(|_, window, cx| super::templates::open(window, cx)),
            "compare" => {
                if !self.can_compare() {
                    return None;
                }
                state(button, comparisons::comparing(cx)).press(|_, _, cx| comparisons::toggle(cx))
            }
            "branch" => {
                if !worktrees::has_branches(cx) {
                    return None;
                }
                button.press(worktrees::branches)
            }
            _ => return None,
        })
    }

    /// Whether what is written goes into a running reply with a plain press, rather than after it.
    pub(super) fn steers_first(&self, cx: &gpui_kit::App) -> bool {
        look::acts(cx).working == Working::Steer
    }

    /// Sends what is written the other way than a plain press does while a reply runs: into that, or
    /// after it. What is sent to a reply in Persistent mode reaches it either way.
    fn steer_button(&self, cx: &mut Context<Self>) -> Option<El> {
        let running = self.standing.as_ref()?.running.as_ref()?;
        let writes = self.has_content() || self.is_steering();
        // What is written answers a reply that waits for its user.
        if running.persistent || !writes || self.answers(cx) {
            return None;
        }
        let steering = self.is_steering();
        let after = self.steers_first(cx) && !self.is_held();
        let (name, glyph) = match after {
            true => ("After it", "hourglass"),
            false => ("Steer", "ship-wheel"),
        };
        let usable = match after {
            true => self.can_queue(),
            false => self.can_reach() && !self.is_held(),
        };
        let key = keys::of(Does::Steer, cx);
        let title = match () {
            () if steering => "On its way…".to_owned(),
            () if after => format!("Waits for the end of this reply ({key})"),
            () if !self.is_held() => format!("Into the running reply ({key})"),
            () if running.carries() => "Commands wait for the next reply".to_owned(),
            () => "Images, files and commands wait for the next reply".to_owned(),
        };
        Some(
            el("button.steer")
                .key("steer")
                .title(title)
                .says(name)
                .disabled(!usable)
                .child(icon(glyph, 15.))
                .child(name)
                .press(self.presses(cx, |composer, window, cx| {
                    composer.submit(true, window, cx);
                })),
        )
    }

    /// What the button that sends says, and whether it answers: it stops the reply while there is
    /// nothing to send.
    pub(super) fn sending(&self, cx: &gpui_kit::App) -> (&'static str, &'static str, bool) {
        if self.talk().is_some() {
            return match self.stops_reply() {
                true if self.is_ending() => ("Stop", "Stops…", false),
                true => ("Stop", "Stop", self.stops.answers),
                false => ("Send", "Send", self.has_content() && self.can_tell(cx)),
            };
        }
        let running = self.standing.as_ref().and_then(|it| it.running.as_ref());
        let Some(running) = running else {
            let waits = self.submitting || self.is_starting() || self.awaits_agent();
            let usable = self.takes_one(cx) && self.has_content() && !waits;
            return ("Send", "Send", usable);
        };
        if !running.stopping && self.answers(cx) {
            return ("Send", "Send", !self.is_answering());
        }
        if self.stops_reply() {
            return match running.stopping {
                true => ("Stop", "Stops…", false),
                false => ("Stop", "Stop", self.stops.answers),
            };
        }
        let usable = self.can_queue() && self.has_content();
        ("Send", self.goes_where(cx), usable)
    }

    /// Where a message goes that is sent while a reply runs.
    pub(super) fn goes_where(&self, cx: &gpui_kit::App) -> &'static str {
        let running = self.standing.as_ref().and_then(|it| it.running.as_ref());
        match running {
            None => "Send",
            Some(running) if running.waits => "Goes out now",
            Some(running) if running.persistent && running.rests => "Wakes it",
            Some(running) if running.persistent => "Steers the reply",
            Some(_) if self.steers_first(cx) && !self.is_held() => "Steers the reply",
            Some(_) => "Goes out after this reply",
        }
    }

    pub(super) fn send_button(&self, cx: &mut Context<Self>) -> El {
        let running = self.standing.as_ref().and_then(|it| it.running.as_ref());
        let stopping = match self.talk() {
            Some(_) => self.is_ending(),
            None => running.is_some_and(|running| running.stopping),
        };
        let stops = self.stops_reply();
        let (name, title, usable) = self.sending(cx);
        // It looks as it will while the second half of a double click may still come.
        let waits = stops && !stopping;
        let own = cx.weak_entity();
        el("button.send")
            .key("send")
            .class_if(stops, "stop")
            .class_if(stopping, "stopping")
            .title(title)
            .says(name)
            .disabled(!usable && !waits)
            .child(icon(if stops { "circle-stop" } else { "arrow-up" }, 16.))
            .press(move |press: &Press, window, cx| {
                let again = press.event.click_count() > 1;
                let _ = own.update(cx, |composer, cx| match stops {
                    true if !composer.stops.answers => {}
                    true => composer.stop(cx),
                    // A stopped reply hands a queued message back, which turns Stop into the arrow: the
                    // second half of a double click on Stop does not send it.
                    false if again => {}
                    false => composer.submit(false, window, cx),
                });
            })
    }
}
