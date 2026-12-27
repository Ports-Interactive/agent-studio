//! What the replies of each chat open beside it by themselves (`applyReported`, `openReported` and
//! `openDelivered` in src/routes/+page.svelte): an artifact its reply makes, changes or opens stands in
//! the side panel of its own chat, on screen or not, unless its reader closed that panel or has
//! something open in it. It never lies over what they do: in a narrow window it waits in the panel.
use super::{
    Beside,
    found::{Found, delivered},
    opens::{Version, page_before},
    side_panels::{SidePanels, Viewer, whole},
};
use crate::{
    frame::{At, Panel},
    look::{self, arranged::Tab},
    model::{Event, HasModel, Message, PublishedArtifact, Replies, ReplyTold, Status},
    workflows,
};
use gpui_kit::{App, Context, Entity, SharedString};

/// What `read` finds in the reply of `run`.
fn in_reply<R>(
    chat: &SharedString,
    run: &str,
    cx: &mut App,
    read: impl FnOnce(&Message) -> Option<R>,
) -> Option<R> {
    let held = whole(chat, cx)?;
    let mut messages = held.read(cx).messages.iter().rev();
    let own = |message: &&Message| message.is_reply() && message.run_id.as_deref() == Some(run);
    read(messages.find(own)?)
}

/// Whether the chat still has the message `at` shows something of: a rewind can have taken it back.
fn is_there(chat: &str, at: &At, cx: &App) -> bool {
    let held = cx.model().workspace.read(cx).held(chat);
    let of = held.zip(Beside::of(at));
    of.is_none_or(|(held, what)| held.read(cx).message(what.message()).is_some())
}

impl SidePanels {
    pub(super) fn hear(&mut self, _: Entity<Replies>, told: &ReplyTold, cx: &mut Context<Self>) {
        match told {
            ReplyTold::Began { chat } => self.note_held(chat, cx),
            ReplyTold::Heard { chat, run, events } => {
                for event in events.iter() {
                    self.report(chat, run, event, cx);
                }
                let shows = |event: &Event| {
                    matches!(
                        event,
                        Event::Artifact(_)
                            | Event::PublishedArtifact { .. }
                            | Event::Visualization(_)
                    )
                };
                if events.iter().any(shows) {
                    self.follow(chat, cx);
                }
            }
            ReplyTold::Ended { chat, run, status } => {
                if *status == Status::Complete {
                    self.deliver(chat, run, cx);
                }
                let reply = in_reply(chat, run, cx, |reply| Some(reply.id.clone()));
                if let Some(reply) = reply {
                    self.held.remove(&reply);
                }
            }
        }
    }

    /// Shows what the reply to a message sent here made on another computer, which tells this window of
    /// it with the chat alone.
    pub(super) fn catch_up(&mut self, chat: &SharedString, cx: &mut Context<Self>) {
        let model = cx.model().clone();
        let replies = model.replies.read(cx);
        if replies.running(chat, cx).is_some() {
            return;
        }
        let Some(held) = model.workspace.read(cx).held(chat) else {
            return;
        };
        let mut messages = held.read(cx).messages.iter().rev();
        let reply = messages.find(|message| message.is_reply());
        let sent = reply.and_then(|reply| Some((reply, reply.run_id.clone()?)));
        let Some((reply, run)) = sent.filter(|(_, run)| replies.was_sent_here(run)) else {
            return;
        };
        let made = reply.artifacts.iter().cloned().map(Event::Artifact);
        let published = reply.published_artifacts.iter().cloned();
        let published = published.map(|artifact| Event::PublishedArtifact {
            artifact,
            open: true,
            live: false,
        });
        let (events, is_done) = (made.chain(published), reply.status == Status::Complete);
        for event in events.collect::<Vec<_>>() {
            self.report(chat, &run, &event, cx);
        }
        if is_done {
            self.deliver(chat, &run, cx);
        }
    }

    /// Notes what the reply that runs in `chat` held before the window heard of it: it reports all of
    /// it again.
    fn note_held(&mut self, chat: &SharedString, cx: &mut App) {
        let Some(held) = whole(chat, cx) else { return };
        let Some(reply) = held.read(cx).running() else {
            return;
        };
        let shown = reply.artifacts.iter();
        let shown = shown.map(|own| (format!("{}:artifact:{}", reply.id, own.id), own.revision));
        let published = reply.published_artifacts.iter();
        let published = published.map(|page| (page.id.to_string(), page.revision));
        let revisions = shown.chain(published);
        let revisions = revisions.map(|(id, revision)| (id.into(), revision));
        self.held.insert(reply.id.clone(), revisions.collect());
    }

    /// Shows the artifact an event of a reply asks for.
    fn report(
        &mut self,
        chat: &SharedString,
        run: &SharedString,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        match event {
            // The reader wrote to the reply, which may show them again what they closed.
            Event::Steering { .. } => self.opens.wrote(chat),
            Event::Question { question, .. } if question.status == "answered" => {
                self.opens.wrote(chat);
            }
            Event::Artifact(record) => {
                let found = in_reply(chat, run, cx, |reply| {
                    Some((reply.id.clone(), Found::shown(reply, &record.id)?))
                });
                let Some((reply, found)) = found else { return };
                if self.is_news(chat, &reply, &found.artifact.id, record.revision) {
                    let (message, id) = (reply, record.id.clone());
                    self.open_reported(chat, Beside::Artifact { message, id }, cx);
                }
            }
            Event::PublishedArtifact {
                artifact,
                open,
                live,
            } => self.report_page(chat, run, artifact, [*open, *live], cx),
            _ => {}
        }
    }

    fn report_page(
        &mut self,
        chat: &SharedString,
        run: &SharedString,
        page: &PublishedArtifact,
        [open, live]: [bool; 2],
        cx: &mut Context<Self>,
    ) {
        let Some(held) = whole(chat, cx) else { return };
        let Some(reply) = in_reply(chat, run, cx, |reply| Some(reply.id.clone())) else {
            return;
        };
        if live {
            // One that follows what is written to it stays loaded, if it showed all there was before.
            let messages = &held.read(cx).messages;
            let before = page_before(messages, &reply, &page.id, page.revision);
            let own = |viewer: &&Viewer| match viewer {
                Viewer::Page(viewer) => {
                    let viewer = viewer.read(cx);
                    viewer.page.id == page.id && viewer.version == before
                }
                _ => false,
            };
            if let Some(Viewer::Page(viewer)) = self.all_of(chat).find(own).cloned() {
                let version = Version {
                    message: reply.clone(),
                    revision: page.revision,
                };
                viewer.update(cx, |viewer, cx| {
                    viewer.follow_live(page.clone(), version, cx);
                });
            }
        }
        // Heard of once, it is no news either where the chat is read again.
        let is_news = self.is_news(chat, &reply, &page.id, page.revision);
        if !open || !is_news {
            return;
        }
        match self.account(chat, &reply, cx) {
            Some(_) => {
                let (message, id) = (reply, page.id.clone());
                self.open_reported(chat, Beside::Page { message, id }, cx);
            }
            None => self.open_in_browser(chat, run, page, cx),
        }
    }

    fn is_news(
        &mut self,
        chat: &SharedString,
        reply: &SharedString,
        id: &SharedString,
        revision: u64,
    ) -> bool {
        let held = self.held.get(reply).and_then(|held| held.get(id));
        let held = held.copied().unwrap_or_default();
        self.opens.opens(chat, reply, id, revision, held)
    }

    /// Shows something a chat's reply made, changed or opened in the panel of its own chat, which has it
    /// there when it is shown again. What its reader has open there of the chat stays, and a panel they
    /// closed stays closed.
    fn open_reported(&mut self, chat: &SharedString, what: Beside, cx: &mut Context<Self>) {
        // A workflow's agents open nothing for a reader.
        if workflows::owns(chat, cx) || !look::acts(cx).pages {
            return;
        }
        let (_, at) = what.at();
        let frame = cx.model().frame.clone();
        let shown = frame.read(cx).panel(chat, cx);
        let is_theirs = |at: &At| !at.itself && is_there(chat, at, cx);
        if shown.shut || shown.at.as_ref().is_some_and(is_theirs) {
            return;
        }
        // It opens where its last version was read.
        let panel = Panel {
            open: true,
            shut: false,
            tab: Tab::Results,
            at: Some(at.by_itself()),
        };
        frame.update(cx, |frame, cx| {
            frame.change_panel(chat, |own| *own = panel, cx)
        });
        self.keep_one_page(cx);
        cx.notify();
    }

    /// Where the window shows no claude.ai pages one opens in the browser, once: each time is
    /// another tab. Only for a reply to a message sent here, whose chat the reader looks at.
    fn open_in_browser(
        &mut self,
        chat: &SharedString,
        run: &str,
        page: &PublishedArtifact,
        cx: &mut Context<Self>,
    ) {
        let looks = self.on_screen.as_ref() == Some(chat) && cx.active_window().is_some();
        let sent = cx.model().replies.read(cx).was_sent_here(run);
        if looks && sent && self.in_browser.insert(page.id.clone()) {
            cx.open_url(&page.url);
        }
    }

    /// Shows the page a finished reply delivered as a card of its text, as one its tools made.
    fn deliver(&mut self, chat: &SharedString, run: &str, cx: &mut Context<Self>) {
        let found = in_reply(chat, run, cx, |reply| {
            Some((reply.id.clone(), delivered(reply)?))
        });
        let Some((reply, found)) = found else { return };
        let id = found.artifact.id;
        if self.opens.opens(chat, &reply, &id, 1, 0) {
            self.open_reported(chat, Beside::Artifact { message: reply, id }, cx);
        }
    }
}
