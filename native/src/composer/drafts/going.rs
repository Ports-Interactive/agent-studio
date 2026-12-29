//! What a composer sent and nothing else holds yet. A message leaves its composer as it is sent, and is
//! in its chat, or in the queue behind a running reply, only once that is saved, which can take a while
//! or fail. Until then it stays the saved draft of its composer, ahead of what was written there since:
//! an app that ends in between finds it again, and one that nothing could keep comes back.
use super::{
    Drafts, Kept,
    exchange::Taken,
    merge,
    saved::{Content, Draft, Key, Place},
};
use crate::{format::Millis, model::Scratch};
use futures::{FutureExt, channel::oneshot};
use gpui_kit::Context;
use std::collections::HashMap;

/// A message on its way, by its composer.
#[derive(Debug)]
#[must_use = "it stays a draft until it is told what became of it"]
pub struct Sending {
    key: Key,
    id: u64,
}

struct Going {
    id: u64,
    content: Content,
    updated_at: Millis,
    /// The new chat it was written in, or the one it goes on in where its chat was deleted meanwhile.
    from: Option<Scratch>,
    /// It is in its chat's queue, whose last save failed: it waits for the next one.
    queued: bool,
}

/// Everything on its way, by its composer, each one's oldest first.
#[derive(Default)]
pub(super) struct All {
    by: HashMap<Key, Vec<Going>>,
    /// How many there were.
    count: u64,
    /// Whether the queue is being looked at again.
    looking: bool,
    /// Told once it is known what became of them all.
    settled: Vec<oneshot::Sender<()>>,
}

impl All {
    pub fn has(&self, key: &Key) -> bool {
        self.by.contains_key(key)
    }

    /// Whether it is yet to be known what becomes of one.
    fn is_sending(&self) -> bool {
        self.by.values().flatten().any(|going| !going.queued)
    }

    /// Takes one out, which is on its way no more.
    fn remove(&mut self, sending: &Sending) -> Option<Going> {
        let list = self.by.get_mut(&sending.key)?;
        let at = list.iter().position(|going| going.id == sending.id)?;
        let going = list.remove(at);
        if list.is_empty() {
            self.by.remove(&sending.key);
        }
        Some(going)
    }

    /// The draft of `key` as another device left it, without what is on its way ahead of the rest.
    pub fn without(&self, key: &Key, mut taken: Taken) -> Taken {
        for going in self.by.get(key).into_iter().flatten() {
            let rest = taken.text.strip_prefix(going.content.text.trim());
            let rest = rest.filter(|rest| rest.is_empty() || rest.starts_with('\n'));
            if let Some(rest) = rest.map(|rest| rest.trim_start().to_owned()) {
                taken.text = rest.into();
            }
            let own = &going.content.images;
            taken
                .images
                .retain(|image| !own.iter().any(|own| own.id == image.id));
        }
        taken
    }
}

/// `first` with `then` after it. Mentions chosen in another place than those of `first` are chosen
/// again.
fn joined(first: Content, then: Content) -> Content {
    if then.is_empty() {
        return first;
    }
    if first.is_empty() {
        return then;
    }
    let text = match first.text.trim().is_empty() {
        true => then.text.clone(),
        false => merge::follow(&first.text, &then.text).into(),
    };
    let (mut mentions, mut stale) = (first.mentions, first.stale);
    stale.extend(then.stale);
    let scope = match mentions.is_empty() {
        true => then.scope.clone(),
        false => first.scope,
    };
    match then.scope == scope {
        true => mentions.extend(then.mentions),
        false => stale.extend(then.mentions.into_iter().map(|mention| mention.token)),
    }
    let content = Content {
        text,
        images: first.images.into_iter().chain(then.images).collect(),
        mentions,
        stale,
        scope,
    };
    content.kept()
}

impl Drafts {
    /// The composers with something unsent, one each.
    pub(super) fn written(&self) -> impl Iterator<Item = &Key> {
        let going = self.going.by.keys();
        let going = going.filter(|key| !self.held.contains_key(key));
        self.held.keys().chain(going)
    }

    /// All that is unsent of the composer of `key`: what is on its way, and what was written since.
    pub(super) fn unsent(&self, key: &Key) -> Option<Draft> {
        let held = self.held.get(key).cloned();
        let going = self.going.by.get(key).into_iter().flatten();
        let going = going.map(|going| Draft {
            content: going.content.clone(),
            updated_at: going.updated_at,
        });
        going.chain(held).reduce(|first, then| Draft {
            updated_at: first.updated_at.max(then.updated_at),
            content: joined(first.content, then.content),
        })
    }

    /// Where the new chat `key` is, one on its way to being a chat as well.
    pub(super) fn place(&self, key: &Key) -> Option<Place> {
        let from = || {
            let mut going = self.going.by.get(key)?.iter();
            going.find_map(|going| going.from.as_ref()).map(Place::of)
        };
        self.places.get(key).cloned().or_else(from)
    }

    /// Something of `key` is unsent no more: what is left of it is as of `at`, or it is cleared.
    pub(super) fn left(&mut self, key: &Key, at: Millis, cx: &mut Context<Self>) {
        let going = self.going.by.get_mut(key);
        if let Some(held) = self.held.get_mut(key) {
            held.updated_at = at;
        } else if let Some(going) = going.and_then(|going| going.last_mut()) {
            going.updated_at = at;
        } else if key.is_shared() {
            self.cleared.insert(key.clone(), at);
        }
        self.mark(key, at, cx);
    }

    /// The composer of `key` sent `content`, which leaves it and stays its saved draft until it
    /// `went` or `comes_back`. `from` is the new chat it was written in, or one it can go on in.
    pub fn goes(
        &mut self,
        key: &Key,
        content: Content,
        from: Option<Scratch>,
        cx: &mut Context<Self>,
    ) -> Sending {
        let held = self.held.get(key);
        let own = held.is_some_and(|held| held.content.is_same(&content));
        let updated_at = match own {
            // It is saved as it is.
            true => self.held.remove(key).map_or(0, |held| held.updated_at),
            false => self.stamp(key),
        };
        self.going.count += 1;
        let id = self.going.count;
        let going = Going {
            id,
            content,
            updated_at,
            from,
            queued: false,
        };
        let list = self.going.by.entry(key.clone()).or_default();
        list.push(going);
        if !own {
            self.save_soon(key, updated_at, cx);
        }
        let key = key.clone();
        Sending { key, id }
    }

    /// It is saved elsewhere, and a draft no more.
    pub fn went(&mut self, sending: Sending, cx: &mut Context<Self>) {
        let at = self.stamp(&sending.key);
        if self.going.remove(&sending).is_some() {
            self.left(&sending.key, at, cx);
            self.settles(cx);
        }
    }

    /// It is in its chat's queue. Where that could not be saved it stays a draft until it is.
    pub fn waits(&mut self, sending: Sending, cx: &mut Context<Self>) {
        if !self.workspace.read(cx).has_unsaved_settings() {
            return self.went(sending, cx);
        }
        let list = self.going.by.get_mut(&sending.key).into_iter().flatten();
        for going in list.filter(|going| going.id == sending.id) {
            going.queued = true;
        }
        self.settles(cx);
    }

    /// Lets go of what waits in a queue once that is saved after all.
    pub(super) fn look_at_queues(&mut self, cx: &mut Context<Self>) {
        let mut all = self.going.by.values().flatten();
        let workspace = self.workspace.read(cx);
        if self.going.looking || workspace.trouble.is_some() || !all.any(|going| going.queued) {
            return;
        }
        self.going.looking = true;
        let saved = workspace.saved();
        cx.spawn(async move |drafts, cx| {
            saved.await;
            let _ = drafts.update(cx, |drafts, cx| {
                drafts.going.looking = false;
                if drafts.workspace.read(cx).has_unsaved_settings() {
                    return;
                }
                let all = drafts.going.by.iter();
                let queued = all.flat_map(|(key, list)| {
                    let queued = list.iter().filter(|going| going.queued);
                    queued.map(|going| (key.clone(), going.id))
                });
                let queued: Vec<Sending> = queued.map(|(key, id)| Sending { key, id }).collect();
                for sending in queued {
                    drafts.went(sending, cx);
                }
            });
        })
        .detach();
    }

    /// Nothing could keep it: it is in its composer again, ahead of what was written since, its new
    /// chat among those not sent yet. Where its chat is `gone`, a new chat has it.
    pub fn comes_back(&mut self, sending: Sending, gone: bool, cx: &mut Context<Self>) {
        let at = self.stamp(&sending.key);
        let Some(going) = self.going.remove(&sending) else {
            return;
        };
        let mut key = sending.key;
        let from = going.from.filter(|_| gone || key.scratch_id().is_some());
        if gone {
            self.left(&key, at, cx);
        }
        if let Some(from) = from {
            key = Key::scratch(&from.id);
            self.places.insert(key.clone(), Place::of(&from));
            self.next
                .update(cx, |next, cx| next.restore(vec![from], cx));
        }
        let content = joined(going.content, self.content(&key));
        self.replace(&key, content, cx);
        self.settles(cx);
    }

    /// Adds `content` after what the composer of `key` holds.
    pub fn follows(&mut self, key: &Key, content: Content, cx: &mut Context<Self>) {
        let content = joined(self.content(key), content);
        self.replace(key, content, cx);
    }

    /// Lets go of everything unsent of `key`, whose chat is not to be, for who has it already.
    pub fn leaves(&mut self, key: &Key, cx: &mut Context<Self>) {
        let at = self.stamp(key);
        let going = self.going.by.remove(key);
        if self.held.remove(key).is_some() || going.is_some() {
            self.left(key, at, cx);
        }
    }

    /// Whether what is written is in its place: the saved drafts were read, and it is known what became of all
    /// that was sent.
    fn is_settled(&self) -> bool {
        self.loaded && !self.going.is_sending()
    }

    /// What became of one is saved at once, and told to who waits for them all. So is what was written while the
    /// drafts were read.
    pub(super) fn settles(&mut self, cx: &mut Context<Self>) {
        drop(self.save(cx));
        if self.is_settled() {
            for settled in self.going.settled.drain(..) {
                let _ = settled.send(());
            }
        }
    }

    /// Ends once what is written now is saved, and it is known and saved what became of what was sent.
    pub fn all_saved(&mut self, cx: &mut Context<Self>) -> Kept {
        let saved = self.save(cx);
        if self.is_settled() {
            return saved;
        }
        let (tells, told) = oneshot::channel();
        self.going.settled.push(tells);
        let all = cx.spawn(async move |drafts, cx| {
            saved.await;
            let _ = told.await;
            if let Ok(last) = drafts.update(cx, |drafts, cx| drafts.save(cx)) {
                last.await;
            }
        });
        all.shared()
    }
}
