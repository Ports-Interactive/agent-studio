//! What the composer's buttons and keys do: a message goes to its chat, to the queue behind a
//! running reply (waiting.rs), into that reply, or makes a new chat (`send` and `steer` in
//! src/routes/+page.svelte).
use super::{
    assist::{Carried, Submission},
    drafts::saved::Key,
    images::{Attached, Images},
    queue::Choice,
    send::{self, Post, Starts, tell},
    standing::Standing,
    view::Composer,
};
use crate::{
    client::Host,
    comparisons,
    model::{HasModel, Place, Scratch},
    sidebar,
    worktrees::{self, Prepared},
};
use gpui_kit::{App, Context, SharedString, Window};

impl Composer {
    pub(super) fn post(&self, carried: Carried, cx: &App) -> Post {
        let chat = self.standing.as_ref().and_then(|it| it.chat.as_ref());
        let row = chat.and_then(|chat| cx.model().workspace.read(cx).row(chat));
        Post {
            text: self.content.text.trim().to_owned(),
            images: self.content.images.clone(),
            skills: carried.skills,
            mentions: carried.mentions,
            compact: carried.compact,
            goal: carried.goal,
            review: carried.review,
            written: self.content.clone(),
            choice: row.map(Choice::of),
            ..Post::default()
        }
    }

    /// Whether the draft of `key` is still what `post` was made of.
    pub(super) fn is_as_sent(&self, key: &Key, post: &Post, cx: &App) -> bool {
        let written = self.drafts.read(cx).content(key);
        written.text.trim() == post.text && written.images == post.images
    }

    /// Whether it still holds what `post` was made of, in the chat it was made for.
    fn holds(&self, key: &Key, post: &Post, cx: &App) -> bool {
        self.standing.as_ref().is_some_and(|it| it.key == *key) && self.is_as_sent(key, post, cx)
    }

    /// Whether what is written is on its way to the running reply.
    pub(super) fn is_steering(&self) -> bool {
        let running = self.standing.as_ref().and_then(|it| it.running.as_ref());
        running.is_some_and(|running| self.steers.going(running.run.as_ref()).is_some())
    }

    /// Whether images are being read or kept, which a message waits for.
    pub(super) fn is_settling(&self) -> bool {
        self.reading > 0 || self.keeping
    }

    pub(super) fn has_content(&self) -> bool {
        !self.content.text.trim().is_empty() || !self.content.images.is_empty()
    }

    /// Whether the next message can go now.
    pub(super) fn can_send(&self, cx: &App) -> bool {
        self.standing.as_ref().is_some_and(|it| it.ready) && self.is_free(cx)
    }

    fn is_free(&self, cx: &App) -> bool {
        !self.is_settling() && !Self::is_preparing(cx)
    }

    /// Whether the next message can be sent: now, or while its agent is still looked for, which it waits
    /// for then.
    pub(super) fn takes_one(&self, cx: &App) -> bool {
        let looks = self.standing.as_ref().is_some_and(Standing::looks);
        self.can_send(cx) || looks && self.is_free(cx)
    }

    /// Whether what is written was sent, and waits for its agent to be found.
    pub(super) fn awaits_agent(&self) -> bool {
        let standing = self.standing.as_ref().filter(|it| it.looks());
        self.awaits.as_ref().is_some_and(|(key, sent)| {
            standing.is_some_and(|it| it.key == *key) && self.content.is_same(sent)
        })
    }

    /// Whether what is written goes now. Sent while its agent is still looked for, it waits for that.
    pub(super) fn goes_now(&mut self, key: &Key, cx: &mut Context<Self>) -> bool {
        let now = self.can_send(cx);
        if !now && self.takes_one(cx) {
            self.awaits = Some((key.clone(), self.content.clone()));
            cx.notify();
        }
        now
    }

    /// Its agent was found: what waited for that goes, or stays under what keeps it from going.
    pub(super) fn goes_as_found(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(standing) = self.standing.as_ref().filter(|it| !it.looks()) else {
            return;
        };
        let sent = self.awaits.take();
        if sent.is_some_and(|(key, sent)| standing.key == key && self.content.is_same(&sent)) {
            self.send(window, cx);
        }
    }

    /// Whether where the new chat it writes starts, or the runs of its comparison, are being
    /// prepared.
    pub(super) fn is_preparing(cx: &App) -> bool {
        worktrees::preparing(cx).is_some() || comparisons::preparing(cx)
    }

    /// Whether what is written is on its way into a chat that is yet to begin, which nothing
    /// written meanwhile would reach.
    pub(super) fn is_leaving(&self, cx: &App) -> bool {
        self.is_starting() || Self::is_preparing(cx)
    }

    /// Whether a message may wait for the running reply.
    pub(super) fn can_queue(&self) -> bool {
        let running = self.standing.as_ref().and_then(|it| it.running.as_ref());
        running.is_some_and(|running| !running.stopping)
            && !self.is_steering()
            && !self.is_settling()
    }

    /// Whether a message can reach the running reply.
    pub(super) fn can_reach(&self) -> bool {
        let running = self.standing.as_ref().and_then(|it| it.running.as_ref());
        running.is_some_and(|running| running.steers())
            && !self.is_steering()
            && !self.is_settling()
    }

    /// Whether the running reply cannot take what is written, such as what was chosen for another
    /// account, which answers the next message.
    pub(super) fn is_held(&self) -> bool {
        let Some(standing) = &self.standing else {
            return false;
        };
        let carries = standing.running.as_ref().is_some_and(|it| it.carries());
        let named = !self.content.mentions.is_empty() || !self.content.stale.is_empty();
        self.content.text.trim_start().starts_with('/')
            || named && (!carries || standing.switched)
            || !carries && !self.content.images.is_empty()
    }

    /// Sends what is written as its button does, or with `other` the other way while a reply runs:
    /// after that, or into it. What a reply cannot take waits for the next one either way.
    pub(super) fn submit(&mut self, other: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.talk().is_some() {
            return self.tells(window, cx);
        }
        if self.answers(cx) {
            return self.answer(cx);
        }
        let runs = self
            .standing
            .as_ref()
            .is_some_and(|it| it.running.is_some());
        let steers = self.steers_first(cx) != other;
        if runs && steers && self.can_reach() && !self.is_held() && self.has_content() {
            return self.steer(window, cx);
        }
        self.send(window, cx);
    }

    /// Sends what is written, wherever that is.
    pub fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(standing) = self.standing.clone() else {
            return;
        };
        if standing.talk.is_some() {
            return self.tells(window, cx);
        }
        // A new chat that is being prepared waits for that, and no other chat does.
        let waits = self.submitting || self.is_starting();
        if waits || standing.read_only || self.is_steering() {
            return;
        }
        if standing.chat.is_none() && comparisons::comparing(cx) {
            return self.compare(standing.key, window, cx);
        }
        let content = self.content.clone();
        let submitted = self
            .assist
            .update(cx, |assist, cx| assist.submit(&content, cx));
        match submitted {
            Submission::Stays => {}
            Submission::Does(chosen) => self.does(chosen, window, cx),
            Submission::Goes(carried) => self.goes(standing, carried, window, cx),
            Submission::Waits(read) => {
                self.submitting = true;
                cx.spawn_in(window, async move |composer, cx| {
                    read.await;
                    let _ = composer.update_in(cx, |composer, window, cx| {
                        composer.submitting = false;
                        let same = composer.standing.as_ref();
                        let same = same.is_some_and(|it| it.key == standing.key);
                        if same && composer.content.text == content.text {
                            composer.send(window, cx);
                        }
                    });
                })
                .detach();
            }
        }
    }

    /// Sends the task of a new chat that compares to its runs, each a chat of its own.
    fn compare(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_content() || !self.goes_now(&key, cx) {
            return;
        }
        let post = self.post(Carried::default(), cx);
        // Its runs take the new chat along as they begin.
        let scratch = cx.model().next.read(cx).scratch().cloned();
        self.kept(
            post,
            key.clone(),
            false,
            window,
            cx,
            move |_, post, _, cx| {
                let images = post.images.iter().map(Attached::image).collect();
                let began = comparisons::send_with(post.text.clone().into(), images, cx);
                cx.spawn(async move |composer, cx| {
                    if !began.await {
                        return;
                    }
                    let _ = composer.update(cx, |composer, cx| {
                        let Some(scratch) = scratch else { return };
                        let drafts = composer.drafts.clone();
                        if composer.is_as_sent(&key, &post, cx) {
                            drafts.update(cx, |drafts, cx| drafts.drop_scratch(&scratch.id, cx));
                            return;
                        }
                        // What another device wrote in it meanwhile stays a new chat's.
                        let later = drafts.read(cx).content(&key);
                        let next = cx.model().next.clone();
                        next.update(cx, |next, cx| next.restore(vec![scratch], cx));
                        drafts.update(cx, |drafts, cx| drafts.keep(&key, later, cx));
                    });
                })
                .detach();
            },
        );
    }

    fn goes(
        &mut self,
        standing: Standing,
        carried: Carried,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let post = self.post(carried, cx);
        if let Some(chat) = standing.chat.as_ref().filter(|_| post.compact) {
            if send::compact_as(chat, post, cx) {
                self.went(chat, cx);
                self.clear(window, cx);
            }
            return;
        }
        if let (Some(chat), Some(running)) = (&standing.chat, &standing.running) {
            // What was chosen for another account waits for the reply that account gives.
            let names = !post.skills.is_empty() || !post.mentions.is_empty();
            if running.persistent && self.can_reach() && !(standing.switched && names) {
                return self.steer_with(post, window, cx);
            }
            if self.can_queue() {
                self.queue(chat.clone(), standing.key.clone(), post, window, cx);
            }
            return;
        }
        // The app sends what the chat queued before this as it ends a reply, so a message written
        // in that moment goes behind it.
        if let Some(chat) = standing
            .chat
            .as_ref()
            .filter(|_| self.sends_next(&standing))
        {
            return self.queue(chat.clone(), standing.key.clone(), post, window, cx);
        }
        let nothing = post.text.is_empty() && post.images.is_empty();
        if nothing || !self.goes_now(&standing.key, cx) {
            return;
        }
        let key = standing.key.clone();
        self.kept(
            post,
            key,
            false,
            window,
            cx,
            move |composer, post, window, cx| match standing.chat {
                Some(chat) => {
                    send::post(&chat, post, cx);
                    composer.went(&chat, cx);
                    composer.clear(window, cx);
                }
                None => composer.start(post, window, cx),
            },
        );
    }

    /// Something was sent in `chat`, whose tab was used by that: the one shown, or its own where its reader
    /// went on meanwhile.
    pub(super) fn went(&self, chat: &SharedString, cx: &mut Context<Self>) {
        let shown = self
            .standing
            .as_ref()
            .and_then(|standing| standing.chat.as_ref());
        let shown = shown == Some(chat) && cx.model().nav.read(cx).shows_chat();
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| match shown {
            true => nav.used(cx),
            false => nav.used_place(&Place::Chat(chat.clone()), cx),
        });
    }

    /// Goes on with `post` once this computer, and for a reply `elsewhere` the relay, holds its
    /// images: a message names only images that can be read. A draft edited meanwhile goes as it is
    /// sent again, and one whose images could not be kept stays as it was.
    pub(super) fn kept(
        &mut self,
        post: Post,
        key: Key,
        elsewhere: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        goes: impl FnOnce(&mut Self, Post, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if post.images.is_empty() {
            return goes(self, post, window, cx);
        }
        let store = Images::of(cx);
        let images = post.images.clone();
        let holding = store.update(cx, |store, cx| store.hold(&images, elsewhere, cx));
        self.keeping = true;
        self.watch_stop(cx);
        cx.notify();
        cx.spawn_in(window, async move |composer, cx| {
            let held = holding.await;
            let _ = composer.update_in(cx, |composer, window, cx| {
                composer.keeping = false;
                composer.watch_stop(cx);
                cx.notify();
                if !composer.holds(&key, &post, cx) {
                    return;
                }
                match held {
                    Ok(()) => goes(composer, post, window, cx),
                    Err(error) => {
                        let why = format!("The images could not be kept: {error}");
                        composer.trouble = Some(why.into());
                    }
                }
            });
        })
        .detach();
    }

    /// Whether another computer runs the replies of the composer's chat.
    pub(super) fn is_elsewhere(&self, cx: &App) -> bool {
        let settings = self.standing.as_ref().map(|it| &it.settings);
        let connection = settings.and_then(|settings| settings.connection_id.as_deref());
        let workspace = cx.model().workspace.read(cx);
        workspace.host_of(connection) != Host::Here
    }

    /// What is written goes to the running reply.
    pub(super) fn steer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_reach() || self.is_held() || !self.has_content() {
            return;
        }
        let named = !self.content.mentions.is_empty() || !self.content.stale.is_empty();
        if !named {
            let post = self.post(Carried::default(), cx);
            return self.steer_with(post, window, cx);
        }
        // Codex takes what it names, once each is still chosen.
        let content = self.content.clone();
        let submitted = self
            .assist
            .update(cx, |assist, cx| assist.submit(&content, cx));
        if let Submission::Goes(carried) = submitted {
            let post = self.post(carried, cx);
            self.steer_with(post, window, cx);
        }
    }

    fn steer_with(&mut self, post: Post, window: &mut Window, cx: &mut Context<Self>) {
        let Some(standing) = &self.standing else {
            return;
        };
        let Some(running) = standing.running.clone() else {
            return;
        };
        if post.text.is_empty() && post.images.is_empty() {
            self.trouble = Some("Enter a message first.".into());
            return cx.notify();
        }
        self.trouble = None;
        let (key, elsewhere) = (standing.key.clone(), self.is_elsewhere(cx));
        let (of, chat) = (key.clone(), standing.chat.clone());
        self.kept(
            post,
            key,
            elsewhere,
            window,
            cx,
            move |composer, post, window, cx| {
                let answer = composer.steers.send(&running, &post, cx);
                composer.watch_stop(cx);
                cx.notify();
                cx.spawn_in(window, async move |composer, cx| {
                    let answer = answer.await;
                    let _ = composer.update_in(cx, |composer, window, cx| {
                        let run = running.run.unwrap_or_default();
                        composer.steers.answered(&run, None, answer.is_ok());
                        if let (Ok(()), Some(chat)) = (&answer, &chat) {
                            composer.went(chat, cx);
                        }
                        let shown = composer.standing.as_ref().is_some_and(|it| it.key == of);
                        match answer {
                            // A draft written meanwhile is the next message.
                            Ok(()) if composer.holds(&of, &post, cx) => {
                                composer.clear(window, cx);
                            }
                            Err(error) if shown => composer.trouble = Some(error.into()),
                            _ => {}
                        }
                        composer.watch_stop(cx);
                        cx.notify();
                    });
                })
                .detach();
            },
        );
    }

    /// Makes the new chat a chat of the workspace with its first message, once where it starts is
    /// prepared. One left meanwhile begins out of sight.
    fn start(&mut self, post: Post, window: &mut Window, cx: &mut Context<Self>) {
        let model = cx.model().clone();
        let Some(scratch) = model.next.read(cx).scratch().cloned() else {
            return;
        };
        let id = scratch.id.clone();
        self.starting.insert(id.clone());
        cx.notify();
        if scratch.flow.is_some() {
            let opens = send::open_flow(&scratch, &post, cx);
            cx.spawn_in(window, async move |composer, cx| {
                let opened = opens.await;
                let _ = composer.update_in(cx, |composer, window, cx| {
                    composer.starting.remove(&id);
                    cx.notify();
                    match opened {
                        Ok(opened) => {
                            let place = opened.place.clone();
                            composer.begins(&scratch, &post, |_| place, window, cx);
                            send::go_on(opened, cx);
                        }
                        // The message stays, to be sent again.
                        Err(error) => tell(error, cx),
                    }
                });
            })
            .detach();
            return;
        }
        let prepared = worktrees::prepare(&post.text, cx);
        cx.spawn_in(window, async move |composer, cx| {
            let prepared = prepared.await;
            let _ = composer.update_in(cx, |composer, window, cx| {
                composer.starting.remove(&id);
                cx.notify();
                let shown = composer.standing.as_ref();
                let shown = shown.is_some_and(|it| it.scratch.as_ref() == Some(&id));
                let prepared = match prepared {
                    Ok(Some(prepared)) => prepared,
                    // Turned back: what is written stays.
                    Ok(None) => return,
                    Err(error) if shown => {
                        composer.trouble = Some(error.into());
                        return;
                    }
                    Err(error) => {
                        return tell(format!("A new chat could not start: {error}"), cx);
                    }
                };
                // As it stands now: its settings may have moved while it was left.
                let next = cx.model().next.clone();
                let mut scratches = next.read(cx).scratches().iter();
                let Some(scratch) = scratches.find(|scratch| scratch.id == id).cloned() else {
                    return;
                };
                let Prepared {
                    id,
                    location,
                    worktree,
                } = prepared;
                // Files named in the folder are the ones of the worktree the chat works in.
                let mentions = match &worktree {
                    Some(made) => {
                        worktrees::moved_mentions(&post.mentions, &made.folder, &location.path)
                    }
                    None => post.mentions,
                };
                let post = Post { mentions, ..post };
                let starts = Starts {
                    id,
                    location: Some(location),
                    worktree,
                };
                let first = post.clone();
                let begins = |cx: &mut App| {
                    let chat = send::begin(&scratch, starts, first, cx);
                    Place::Chat(chat)
                };
                composer.begins(&scratch, &post, begins, window, cx);
            });
        })
        .detach();
    }

    /// The new chat `scratch` goes on where `begins` says, its message `post` gone.
    fn begins(
        &mut self,
        scratch: &Scratch,
        post: &Post,
        begins: impl FnOnce(&mut App) -> Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = self.standing.as_ref();
        let shown = shown.is_some_and(|it| it.scratch.as_ref() == Some(&scratch.id));
        let nav = cx.model().nav.clone();
        let drafts = self.drafts.clone();
        // What another device wrote in it meanwhile is not in the message that goes.
        let key = Key::scratch(&scratch.id);
        let later = !self.is_as_sent(&key, post, cx);
        let later = later.then(|| drafts.read(cx).content(&key));
        let place = begins(cx);
        let stays = match (&place, later) {
            (Place::Chat(chat), Some(later)) => {
                drafts.update(cx, |drafts, cx| drafts.keep(&Key::chat(chat), later, cx));
                false
            }
            (_, later) => later.is_some(),
        };
        if shown && !stays {
            self.clear(window, cx);
        }
        if shown {
            // Its tab is that one's from now on.
            nav.update(cx, |nav, cx| nav.becomes(place, cx));
        }
        if !stays {
            drafts.update(cx, |drafts, cx| drafts.drop_scratch(&scratch.id, cx));
        }
    }

    /// Stops the running reply.
    pub(super) fn stop(&mut self, cx: &mut Context<Self>) {
        if self.talk().is_some() {
            return self.ends(cx);
        }
        let chat = self.standing.as_ref().and_then(|it| it.chat.clone());
        let Some(chat) = chat else { return };
        sidebar::stops(&chat, cx);
        let replies = cx.model().replies.clone();
        let stopping = replies.update(cx, |replies, cx| replies.stop(&chat, cx));
        cx.spawn(async move |_, cx| {
            if let Err(error) = stopping.await {
                cx.update(|cx| tell(error, cx));
            }
        })
        .detach();
        cx.notify();
    }
}
