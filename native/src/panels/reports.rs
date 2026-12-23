//! What the replies of each chat open beside it by themselves (`applyReported`, `openReported` and
//! `openDelivered` in src/routes/+page.svelte): an artifact its reply makes, changes or opens shows
//! beside its own chat, on screen or not, without taking the keyboard, and never lies over what the
//! reader does.
use super::{
    artifact::{self, ArtifactViewer},
    found::{Found, delivered},
    opens::{Version, newest_page, page_before},
    page::{self, PageViewer},
    side_panels::{SidePanels, Viewer, whole},
    sides::{Artifact, Mode, Sides},
};
use crate::{
    chat, composer,
    model::{Event, HasModel, Message, PublishedArtifact, Replies, ReplyTold, Status},
    ui::others_open,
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
                let id = found.artifact.id.clone();
                if self.is_news(chat, &reply, &id, record.revision) {
                    self.open_reported(chat, &id, cx, |chat, cx| {
                        Viewer::Artifact(ArtifactViewer::new(chat, found, cx))
                    });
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
            let shown = self.chats.get(chat).and_then(Sides::artifact);
            if let Some(shown) = shown
                && let Viewer::Page(viewer) = &shown.what
                && viewer.read(cx).page.id == page.id
                && viewer.read(cx).version == before
            {
                let version = Version {
                    message: reply.clone(),
                    revision: page.revision,
                };
                viewer.update(cx, |viewer, cx| {
                    viewer.follow_live(page.clone(), version, cx);
                });
            }
        }
        if !open || !self.is_news(chat, &reply, &page.id, page.revision) {
            return;
        }
        match self.account(chat, &reply, cx) {
            Some(account) => {
                let newest = newest_page(&held.read(cx).messages, &page.id);
                let Some((newest, version)) = newest else {
                    return;
                };
                let newest = newest.clone();
                self.open_reported(chat, &page.id, cx, |chat, cx| {
                    let version = Some(version);
                    Viewer::Page(PageViewer::new(chat, newest, version, account, cx))
                });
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

    /// Shows an artifact a chat's reply made, changed or opened, wherever the reader is: beside its
    /// own chat, which has it there when it is shown again. A window without that room shows it over
    /// the chat, as its card does, only while the reader follows the reply there and does nothing
    /// else.
    fn open_reported(
        &mut self,
        chat: &SharedString,
        id: &SharedString,
        cx: &mut Context<Self>,
        make: impl FnOnce(&SharedString, &mut App) -> Viewer,
    ) {
        // A workflow's agents open nothing for a reader.
        if workflows::owns(chat, cx) {
            return;
        }
        let stays = self.on_screen.as_ref() == Some(chat) && !self.has_room();
        if stays && self.has_subagent(chat, cx) {
            return;
        }
        let over = stays
            && !self.filled
            && chat::follows_end(cx)
            && composer::is_empty(cx)
            && cx.model().nav.read(cx).over().next().is_none()
            && !others_open(&[artifact::ID, page::ID], cx);
        let what = make(chat, cx);
        let has_room = self.has_room();
        let sides = self.sides(chat);
        let stays = stays && sides.shown_artifact(has_room).is_some();
        let opened = Artifact {
            id: id.clone(),
            mode: Mode::Panel,
            focus: false,
            beside: !over,
            what,
        };
        sides.open_by_itself(opened, stays);
        if self.on_screen.as_ref() == Some(chat) {
            self.keep_one_page(chat, cx);
        }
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
        let id = found.artifact.id.clone();
        if self.opens.opens(chat, &reply, &id, 1, 0) {
            self.open_reported(chat, &id, cx, |chat, cx| {
                Viewer::Artifact(ArtifactViewer::new(chat, found, cx))
            });
        }
    }
}
