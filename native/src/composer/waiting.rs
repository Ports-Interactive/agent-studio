//! The messages that wait for the running reply, as the composer handles them (queue.rs is their
//! list): what is written goes behind that reply, one comes back to be written on, and the app says
//! why one waits (`queueMessage` and `takeBackQueued` in src/routes/+page.svelte).
use super::{
    drafts::saved::Key,
    images::Images,
    queue::{self, Returning},
    returned,
    send::{self, Post, tell},
    standing::Standing,
    talk, unshared,
    view::Composer,
};
use crate::{
    chat,
    client::Told,
    model::{HasModel, settings::QueuedMessage, settings::list_of},
};
use agent_studio_core::reply_record::is_command;
use gpui_kit::{AppContext as _, Context, SharedString, Window};
use serde::Deserialize;
use serde_json::json;

impl Composer {
    /// Whether the app is about to send a message the chat queued.
    pub(super) fn sends_next(&self, standing: &Standing) -> bool {
        let mut queue = standing.queue.iter();
        queue.any(|queued| queued.held != Some(true) && !self.taking.contains(&queued.id))
    }

    pub(super) fn queue(
        &mut self,
        chat: SharedString,
        key: Key,
        post: Post,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if post.text.is_empty() && post.images.is_empty() {
            self.trouble = Some("Enter a message first.".into());
            return cx.notify();
        }
        let elsewhere = self.is_elsewhere(cx);
        self.kept(
            post,
            key,
            elsewhere,
            window,
            cx,
            move |composer, post, window, cx| {
                if let Err(why) = send::queue(&chat, post, cx) {
                    composer.trouble = Some(why.into());
                    return cx.notify();
                }
                composer.went(&chat, cx);
                composer.clear(window, cx);
                composer.focus(window, cx);
            },
        );
    }

    /// Messages this device queued that go no longer by themselves come back into the composer of
    /// their chat while it is open here.
    pub(super) fn take_held(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let here = cx.model().workspace.read(cx).installation();
        let here = here.map(|here| here.id.clone());
        let Some(standing) = &self.standing else {
            return;
        };
        // What is about a sub-agent comes back on that one's page.
        let is_of = |queued: &QueuedMessage| match &standing.talk {
            Some(talk) => talk::is_about(queued.about.as_ref(), talk),
            None => queued.about.is_none(),
        };
        let held = standing.queue.iter().filter(|queued| {
            is_of(queued)
                && queued.held == Some(true)
                && Some(&queued.from) == here.as_ref()
                && !self.taking.contains(&queued.id)
                && !unshared::is_going(&queued.id, cx)
        });
        let held: Vec<QueuedMessage> = held.cloned().collect();
        if !held.is_empty() {
            self.take_back(held, false, window, cx);
        }
    }

    /// Whether the running reply can take the queued message `item` as it runs.
    pub(super) fn can_steer(&self, item: &QueuedMessage) -> bool {
        let running = self.standing.as_ref().and_then(|it| it.running.as_ref());
        let Some(running) = running.filter(|running| running.steers()) else {
            return false;
        };
        let plain = item.images.is_empty() && item.mentions.is_empty();
        item.held != Some(true)
            && item.skills.is_empty()
            && !self.is_steering()
            && !is_command(&item.text)
            && (plain || running.carries())
    }

    /// Has the queued message `item` go to the running reply rather than after it. One that reply does
    /// not take comes back into the box.
    pub(super) fn steer_queued(
        &mut self,
        item: QueuedMessage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.steering_queued = Some(item.id.clone());
        self.take_back(vec![item], true, window, cx);
    }

    /// Sends the message `back`, which left its queue, to the running reply of `chat`. Answers whether
    /// there is one that takes it.
    fn steer_returned(
        &mut self,
        chat: &SharedString,
        back: &Returning,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let standing = self
            .standing
            .as_ref()
            .filter(|it| it.chat.as_ref() == Some(chat));
        let running = standing.and_then(|it| it.running.clone());
        let Some(running) = running.filter(|running| running.steers()) else {
            return false;
        };
        let post = Post {
            text: back.text.clone(),
            images: back.images.clone(),
            mentions: back.mentions.clone(),
            about: back.about.clone(),
            ..Post::default()
        };
        let answer = self.steers.send(&running, &post, cx);
        self.watch_stop(cx);
        let (chat, back) = (chat.clone(), back.clone());
        cx.spawn_in(window, async move |composer, cx| {
            let answer = answer.await;
            let _ = composer.update_in(cx, |composer, _, cx| {
                let run = running.run.unwrap_or_default();
                let about = back.about.as_ref();
                composer.steers.answered(&run, about, answer.is_ok());
                if let Err(error) = answer {
                    // What the reply did not take is written on, where that was.
                    let key = talk::key_of(&chat, back.about.as_ref());
                    let content = composer.drafts.read(cx).content(&key);
                    let content = returned::ahead(&chat, content, back, cx);
                    let drafts = composer.drafts.clone();
                    drafts.update(cx, |drafts, cx| drafts.replace(&key, content, cx));
                    match composer.standing.as_ref().is_some_and(|it| it.key == key) {
                        true => composer.trouble = Some(error.into()),
                        false => tell(error, cx),
                    }
                }
                composer.watch_stop(cx);
                cx.notify();
            });
        })
        .detach();
        true
    }

    /// Takes queued messages back into the box they were written in, ahead of its draft: their chat's, or that of
    /// the sub-agent they are about, which shows then where one asked for it (`by_hand`). Each is held
    /// first, so that no computer sends it meanwhile; one sent before its hold arrived stays sent.
    pub(super) fn take_back(
        &mut self,
        items: Vec<QueuedMessage>,
        by_hand: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let taken = |item: &QueuedMessage| {
            self.taking.contains(&item.id) || unshared::is_going(&item.id, cx)
        };
        let items: Vec<QueuedMessage> = items.into_iter().filter(|item| !taken(item)).collect();
        let Some(chat) = items.first().map(|item| item.conversation_id.clone()) else {
            return;
        };
        let ids: Vec<SharedString> = items.iter().map(|item| item.id.clone()).collect();
        self.taking.extend(ids.iter().cloned());
        cx.notify();
        let model = cx.model().clone();
        let goes = items.iter().any(|item| item.held != Some(true));
        let here = !self.is_elsewhere(cx);
        // One written a moment ago reaches the app first.
        let saved = model.workspace.read(cx).saved();
        if goes && !here {
            let hold = ids.clone();
            model.workspace.update(cx, |workspace, cx| {
                workspace
                    .change_settings(|raw| queue::hold(list_of(raw, "queuedMessages"), &hold), cx);
            });
            send::sync_now(cx);
        }
        let holding = (goes && here).then(|| {
            let (client, ids) = (model.client.clone(), ids.clone());
            cx.background_spawn(async move {
                saved.await;
                let held = client.call::<Vec<SharedString>>("hold_queued", json!({ "ids": ids }));
                held.await.unwrap_or_default()
            })
        });
        let store = Images::of(cx);
        cx.spawn_in(window, async move |composer, cx| {
            let held = match holding {
                Some(holding) => holding.await,
                None => ids.clone(),
            };
            let mut returning = Vec::new();
            let mut unread = 0;
            for item in items.iter().filter(|item| held.contains(&item.id)) {
                let message = Returning::queued(item);
                let images = message.images.clone();
                let read = store.update(cx, |store, cx| store.readable(images, cx));
                let (images, lost) = read.await;
                unread += lost;
                returning.push((item.id.clone(), Returning { images, ..message }));
            }
            let _ = composer.update_in(cx, |composer, window, cx| {
                composer.taking.retain(|id| !ids.contains(id));
                composer.put_back(&chat, returning, unread, by_hand, window, cx);
            });
        })
        .detach();
    }

    fn put_back(
        &mut self,
        chat: &SharedString,
        returning: Vec<(SharedString, Returning)>,
        unread: usize,
        by_hand: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        let model = cx.model().clone();
        let queued = queue::of(model.workspace.read(cx).settings(), chat);
        let still = |id: &SharedString| queued.iter().any(|queued| queued.id == *id);
        let back: Vec<_> = returning.into_iter().filter(|(id, _)| still(id)).collect();
        if back.is_empty() {
            return;
        }
        let ids: Vec<SharedString> = back.iter().map(|(id, _)| id.clone()).collect();
        let steers = self.steering_queued.take().filter(|id| ids == [id.clone()]);
        if steers.is_some() && unread == 0 && self.steer_returned(chat, &back[0].1, window, cx) {
            model.workspace.update(cx, |workspace, cx| {
                workspace.change_settings(
                    |raw| queue::remove(list_of(raw, "queuedMessages"), &ids),
                    cx,
                );
            });
            return send::sync_now(cx);
        }
        let about = back[0].1.about.clone();
        let key = talk::key_of(chat, about.as_ref());
        let shows = self.standing.as_ref().is_some_and(|it| it.key == key);
        let back = back.into_iter().map(|(_, message)| message).collect();
        self.puts_back(chat, &key, back, unread, window, cx);
        if let Some(about) = about.filter(|_| by_hand && !shows) {
            chat::open_agent(chat, &about.id, false, cx);
            self.focus(window, cx);
        }
        model.workspace.update(cx, |workspace, cx| {
            workspace.change_settings(
                |raw| queue::remove(list_of(raw, "queuedMessages"), &ids),
                cx,
            );
        });
        send::sync_now(cx);
    }

    /// The app says why a queued message waits although the reply before it is idle.
    pub(super) fn hear_wait(&mut self, told: &Told, cx: &mut Context<Self>) {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Waits {
            conversation_id: SharedString,
            reason: SharedString,
        }
        let shown = self.standing.as_ref().and_then(|it| it.chat.clone());
        if let Some(waits) = told.read::<Waits>()
            && Some(&waits.conversation_id) == shown.as_ref()
        {
            tell(waits.reason, cx);
        }
    }
}
