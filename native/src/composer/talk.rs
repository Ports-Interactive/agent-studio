//! The message box on the page of a sub-agent (the user's pick on 2026-12-28, 2B of three ways to write to one). One
//! at work whose CLI brings it what its user writes has it straight, and reads it once its current step is done:
//! until then the words wait over the box, from where they can be taken back. What is written for any other goes
//! to the agent of its chat, which alone can wake it or reach it, and says which one it is about
//! (`model::About`); it waits over the box until that agent passed it on.
use super::{
    assist::Carried,
    drafts::saved::Key,
    images::{Attached, Images},
    queue::{self, Returning},
    returned,
    send::{self, Post, tell},
    standing::Standing,
    view::Composer,
};
use crate::{
    chat,
    client::Host,
    kit::{El, el, ib_of, icon, print},
    look::HasLook,
    model::{About, ChatSettings, HasModel, Place, Provider, new_id},
    sidebar,
    ui::{ModelMark, account_color},
    work::{
        self,
        within::{Known, Unread},
    },
};
use agent_studio_core::{
    background_work::{HAS_READ, TAKEN_BACK},
    reply_record::is_command,
};
use gpui_kit::{App, Context, SharedString, Window};
use serde::de::IgnoredAny;
use serde_json::json;
use std::collections::{HashMap, HashSet};

/// The sub-agent on whose page the message box stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Talk {
    pub known: Known,
    /// Its chat was read and has it. Until then nothing goes to it, and what is written waits in the box.
    pub read: bool,
    /// What is written goes to it, for it is at work and hears its user. What is written for any other goes to
    /// the agent of its chat.
    pub hears: bool,
    /// Its CLI ends it alone where it is asked to.
    pub ends: bool,
    /// Whether the app that runs its chat knows sub-agents. To one that does not nothing is written: its chat's agent
    /// would read that as if it were for itself.
    pub reaches: Result<(), Behind>,
}

/// Why a computer takes nothing for a sub-agent.
#[derive(Clone, Debug, PartialEq)]
pub enum Behind {
    /// Its app, whose name for the computer this is, says that it does not know them, or a relay that does not.
    Older(SharedString),
    /// Nobody has heard of it, or not yet.
    Unheard,
}

impl Behind {
    pub fn says(&self) -> SharedString {
        let computer = match self {
            Self::Older(name) => name,
            Self::Unheard => "its computer",
        };
        format!("Update Agent Studio on {computer} to write to its sub-agents.").into()
    }
}

impl Talk {
    /// The one that shows now, of the chat `chat`.
    pub fn of(chat: &str, id: &SharedString, cx: &App) -> Self {
        let known = chat::shown_of(chat, cx).filter(|known| known.id == *id);
        let (read, known) = (known.is_some(), known.unwrap_or_default());
        Self {
            read,
            // Claude Code's hooks alone bring a sub-agent something as it works (`background_work::tells`).
            hears: known.works && known.provider == Provider::Claude,
            ends: known.works && work::can_end(chat, cx),
            reaches: reaches(chat, cx),
            known: Known {
                id: id.clone(),
                ..known
            },
        }
    }

    /// What the app that runs it knows it by.
    fn named(&self) -> &SharedString {
        self.known.agent_id.as_ref().unwrap_or(&self.known.id)
    }

    fn about(&self) -> About {
        About {
            id: self.known.id.clone(),
            name: self.known.name.clone(),
            agent_id: self.known.agent_id.clone(),
        }
    }
}

/// Whether the app that runs the chat `chat` says that it knows sub-agents.
pub(super) fn reaches(chat: &str, cx: &App) -> Result<(), Behind> {
    let model = cx.model();
    let workspace = model.workspace.read(cx);
    let row = workspace.row(chat);
    let connection = row.and_then(|row| row.settings.connection_id.clone());
    let Host::Other(host) = workspace.host_of(connection.as_deref()) else {
        return Ok(());
    };
    let mut peers = model.accounts.read(cx).presence().iter();
    match peers.find(|peer| peer.environment_id == host) {
        Some(peer) if peer.sub_agents => Ok(()),
        Some(peer) if peer.online => {
            let fleet = &workspace.settings().fleet;
            let environment = fleet.environment(&host);
            let computer = environment.and_then(|own| fleet.computer(&own.computer_id));
            Err(computer.map_or(Behind::Unheard, |own| Behind::Older(own.name.clone())))
        }
        // That one is offline its chat's own line tells.
        _ => Err(Behind::Unheard),
    }
}

/// What is back in its box while nobody knows whether the computer that had it let go of it.
#[derive(Clone)]
struct Back {
    /// What its images are called there.
    images: Vec<SharedString>,
    /// How often its text stood in the box then.
    stands: usize,
    /// That computer was asked, and may have done so.
    asked: bool,
    /// How often it was to come back.
    tries: usize,
}

/// What is on its way to sub-agents, each by the box it was written in.
#[derive(Default)]
pub(super) struct Tells {
    /// Those whose words are on their way.
    going: HashSet<Key>,
    /// What went last without an answer that it arrived: sent again it goes as the same words.
    attempts: HashMap<Key, (String, SharedString)>,
    /// What comes back now, by its id, and into which box.
    comes: HashMap<SharedString, Key>,
    back: HashMap<SharedString, Back>,
    /// That of one that was asked to end, while it shows and works on.
    ending: Option<Key>,
}

impl Tells {
    /// The box stands as `standing` says now: whoever was asked to end has, or its page was left.
    pub(super) fn follow(&mut self, standing: &Standing) {
        let works = standing.talk.as_ref().is_some_and(|talk| talk.known.works);
        self.ending
            .take_if(|ending| !works || *ending != standing.key);
    }

    /// How often what went as `id` was to come back.
    fn tries(&self, id: &SharedString) -> usize {
        self.back.get(id).map_or(0, |back| back.tries)
    }

    /// Whether what goes from the box `key` as `id` was taken back since it does, or is on its way back. That was
    /// tried `before` times until then.
    fn took_back(&self, key: &Key, id: &SharedString, before: usize) -> bool {
        let goes = self.attempts.get(key).is_some_and(|(_, own)| own == id);
        !goes || self.tries(id) > before
    }
}

impl Composer {
    pub(super) fn talk(&self) -> Option<&Talk> {
        self.standing.as_ref()?.talk.as_ref()
    }

    fn is_own(&self, key: Option<&Key>) -> bool {
        let own = self.standing.as_ref().map(|standing| &standing.key);
        own.is_some() && own == key
    }

    /// Whether its words are on their way to the sub-agent.
    pub(super) fn is_telling(&self) -> bool {
        let own = self.standing.as_ref().map(|standing| &standing.key);
        own.is_some_and(|own| self.tells.going.contains(own))
    }

    /// Whether the sub-agent was asked to end, and has yet to.
    pub(super) fn is_ending(&self) -> bool {
        self.is_own(self.tells.ending.as_ref())
    }

    /// Whether the button of the box ends the sub-agent: it works, and nothing is written.
    pub(super) fn ends_agent(&self) -> bool {
        let ends = self.talk().is_some_and(|talk| talk.ends);
        ends && !self.has_content() && !self.is_settling() && !self.is_telling()
    }

    /// Whether what is written for the sub-agent can go now.
    pub(super) fn can_tell(&self, cx: &App) -> bool {
        let Some((standing, talk)) = self
            .standing
            .as_ref()
            .and_then(|own| Some((own, own.talk.as_ref()?)))
        else {
            return false;
        };
        let reached = match &standing.running {
            _ if talk.hears => true,
            Some(running) => !running.stopping && !self.is_steering(),
            None => self.takes_one(cx) && !self.awaits_agent(),
        };
        // What comes back is in the box before it is known whether the sub-agent has read it by then.
        let returns = self.tells.comes.values().any(|of| *of == standing.key);
        let waits = self.is_settling() || self.is_telling() || returns;
        reached && talk.read && talk.reaches.is_ok() && !standing.read_only && !waits
    }

    /// Sends what is written: to the sub-agent itself, or to the agent of its chat.
    pub(super) fn tells(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(standing) = self.standing.clone() else {
            return;
        };
        let (Some(talk), Some(chat)) = (standing.talk.clone(), standing.chat.clone()) else {
            return;
        };
        if !self.has_content() || !self.can_tell(cx) {
            return;
        }
        self.trouble = None;
        let post = self.post(Carried::default(), cx);
        match talk.hears {
            true => self.tells_it(chat, talk, standing.key, post, window, cx),
            false => {
                let post = Post {
                    about: Some(talk.about()),
                    held_by: Some(standing.key.clone()),
                    ..post
                };
                self.tells_its_chat(chat, standing, post, window, cx);
            }
        }
    }

    /// The words stay in the box until the computer that runs the sub-agent has them.
    fn tells_it(
        &mut self,
        chat: SharedString,
        talk: Talk,
        key: Key,
        post: Post,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (elsewhere, of) = (self.is_elsewhere(cx), key.clone());
        self.kept(
            post,
            of,
            elsewhere,
            window,
            cx,
            move |composer, post, window, cx| {
                let ids = post.images.iter().map(|image: &Attached| image.id.as_ref());
                let said = std::iter::once(key.as_str())
                    .chain([post.text.as_str()])
                    .chain(ids);
                let said = said.collect::<Vec<_>>().join("\n");
                let known = composer.tells.attempts.get(&key);
                let known = known.filter(|(known, _)| *known == said);
                let id = known.map_or_else(new_id, |(_, id)| id.clone());
                let attempt = (said, id.clone());
                composer.tells.attempts.insert(key.clone(), attempt);
                let before = composer.tells.tries(&id);
                composer.tells.going.insert(key.clone());
                composer.watch_stop(cx);
                cx.notify();
                let mut words = json!({ "id": id, "text": post.text });
                if !post.images.is_empty() {
                    words["images"] = json!(post.images);
                }
                let asked = json!({ "agent": talk.named(), "words": words });
                let told = asks(&chat, "tell_sub_agent", asked, cx);
                cx.spawn_in(window, async move |composer, cx| {
                    let told = told.await;
                    let _ = composer.update_in(cx, |composer, window, cx| {
                        composer.tells.going.remove(&key);
                        let shown = composer.is_own(Some(&key));
                        match told {
                            // Taken back since, they are their user's again and stay in the box.
                            Ok(()) if composer.tells.took_back(&key, &id, before) => {}
                            Ok(()) => {
                                composer.tells.back.remove(&id);
                                composer.tells.attempts.remove(&key);
                                composer.told(&key, &post, window, cx);
                            }
                            // One that ended first leaves them in the box, for its chat.
                            Err(error) if shown => composer.trouble = Some(error.into()),
                            Err(error) => tell(error, cx),
                        }
                        composer.watch_stop(cx);
                        cx.notify();
                    });
                })
                .detach();
            },
        );
    }

    /// The words of the box `key` arrived, which holds them no longer, though its page may be left by then.
    fn told(&mut self, key: &Key, post: &Post, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_as_sent(key, post, cx) {
            return;
        }
        match self.is_own(Some(key)) {
            true => self.clear(window, cx),
            false => {
                let drafts = self.drafts.clone();
                drafts.update(cx, |drafts, cx| drafts.forget(key, cx));
            }
        }
        self.wrote(key, cx);
    }

    /// Something was sent from the box `key` of a sub-agent, whose tab was used by that.
    fn wrote(&self, key: &Key, cx: &mut Context<Self>) {
        let Some((chat, id)) = key.of_agent() else {
            return;
        };
        let place = Place::Agent {
            chat: chat.to_owned().into(),
            id: id.to_owned().into(),
        };
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.used_place(&place, cx));
    }

    /// Sends them in the chat: into its running reply, which can pass them on at once, or else behind that.
    fn tells_its_chat(
        &mut self,
        chat: SharedString,
        standing: Standing,
        post: Post,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = standing.key.clone();
        let elsewhere = self.is_elsewhere(cx);
        let Some(running) = standing.running else {
            // What the chat queued before this goes first.
            let behind = self.sends_next(&standing);
            if !behind && !self.goes_now(&key, cx) {
                return;
            }
            let elsewhere = elsewhere && behind;
            self.kept(
                post,
                key.clone(),
                elsewhere,
                window,
                cx,
                move |composer, post, window, cx| match behind {
                    true => composer.waits_behind(&chat, &key, post, window, cx),
                    false => {
                        send::post(&chat, post, cx);
                        composer.wrote(&key, cx);
                        composer.clear(window, cx);
                    }
                },
            );
            return;
        };
        // One that only waits gives way to what is queued at once, pictures reach a turn of Codex's alone, and a
        // reply keeps nothing it was told that begins with a slash (`steeringInputSchema`).
        let plain = !is_command(&post.text);
        let carries = plain && (post.images.is_empty() || running.carries());
        if running.waits || !running.steers() || !carries {
            self.kept(
                post,
                key.clone(),
                elsewhere,
                window,
                cx,
                move |composer, post, window, cx| {
                    composer.waits_behind(&chat, &key, post, window, cx);
                },
            );
            return;
        }
        self.kept(
            post,
            key.clone(),
            elsewhere,
            window,
            cx,
            move |composer, post, window, cx| {
                let answer = composer.steers.send(&running, &post, cx);
                cx.notify();
                cx.spawn_in(window, async move |composer, cx| {
                    let answer = answer.await;
                    let _ = composer.update_in(cx, |composer, window, cx| {
                        let run = running.run.unwrap_or_default();
                        let about = post.about.as_ref();
                        composer.steers.answered(&run, about, answer.is_ok());
                        match answer {
                            Ok(()) => composer.told(&key, &post, window, cx),
                            Err(error) if composer.is_own(Some(&key)) => {
                                composer.trouble = Some(error.into());
                            }
                            Err(error) => tell(error, cx),
                        }
                        cx.notify();
                    });
                })
                .detach();
            },
        );
    }

    fn waits_behind(
        &mut self,
        chat: &SharedString,
        key: &Key,
        post: Post,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match send::queue(chat, post, cx) {
            Ok(()) => {
                self.wrote(key, cx);
                self.clear(window, cx);
            }
            Err(why) => {
                self.trouble = Some(why.into());
                cx.notify();
            }
        }
    }

    /// Has the CLI of its chat end the sub-agent.
    pub(super) fn ends(&mut self, cx: &mut Context<Self>) {
        let Some(standing) = &self.standing else {
            return;
        };
        let (Some(talk), Some(chat)) = (&standing.talk, &standing.chat) else {
            return;
        };
        let key = standing.key.clone();
        self.tells.ending = Some(key.clone());
        let ending = chat::ends_agent(chat, &talk.known.id, cx);
        cx.spawn(async move |composer, cx| {
            let ended = ending.await;
            let _ = composer.update(cx, |composer, cx| {
                if let Err(error) = ended {
                    composer.tells.ending.take_if(|ending| *ending == key);
                    tell(error, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Takes words the sub-agent has not read back into the box, ahead of what is written there. They are saved there
    /// before the computer that has them lets go of them: neither an answer that is lost nor an app that ends
    /// meanwhile takes them along.
    pub(super) fn takes_back(
        &mut self,
        words: Unread,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(standing) = &self.standing else {
            return;
        };
        let (Some(talk), Some(chat)) = (&standing.talk, standing.chat.clone()) else {
            return;
        };
        let (words, run) = (words.told, words.run);
        let key = standing.key.clone();
        // Nothing can be saved in the box before what it held was read, a moment after the start.
        if self.tells.comes.contains_key(&words.id) || !self.drafts.read(cx).is_loaded() {
            return;
        }
        self.tells.comes.insert(words.id.clone(), key.clone());
        cx.notify();
        let asked = json!({ "runId": run, "agent": talk.named(), "id": words.id });
        let images = words.images.iter().filter_map(Attached::again).collect();
        let (store, drafts) = (Images::of(cx), self.drafts.clone());
        cx.spawn_in(window, async move |composer, cx| {
            let (images, lost) = store
                .update(cx, |store, cx| store.readable(images, cx))
                .await;
            let puts = composer.update_in(cx, |composer, window, cx| {
                // What cannot all be in the box stays where it is.
                if lost > 0 {
                    composer.tells.comes.remove(&words.id);
                    let images = if lost == 1 { "image" } else { "images" };
                    let says = format!("{lost} {images} of the message could not be read.");
                    composer.troubles(&key, says, cx);
                    return None;
                }
                let mut message = Returning {
                    text: words.text.to_string(),
                    images,
                    ..Returning::default()
                };
                // Sent or pressed before without an answer, it is there already, but for what its user took out.
                let before = composer.tells.back.get(&words.id).cloned();
                let (again, tries) = before
                    .as_ref()
                    .map_or((false, 0), |own| (own.asked, own.tries));
                let mut sent = composer.tells.attempts.values();
                let sent = sent.any(|(_, id)| *id == words.id);
                let sent = sent.then(|| words.images.iter().map(|own| own.id.clone()).collect());
                if let Some(named) = before.map(|back| back.images).or(sent) {
                    let now = composer.drafts.read(cx).content(&key);
                    let (rest, all) = returned::whole(now, message, &named);
                    message = all;
                    let drafts = composer.drafts.clone();
                    drafts.update(cx, |drafts, cx| drafts.replace(&key, rest, cx));
                }
                let images = message.images.iter().map(|own| own.id.clone()).collect();
                composer.puts_back(&chat, &key, vec![message], 0, window, cx);
                let back = Back {
                    images,
                    stands: returned::stands(
                        &composer.drafts.read(cx).content(&key).text,
                        &words.text,
                    ),
                    asked: again,
                    tries: tries + 1,
                };
                composer.tells.back.insert(words.id.clone(), back.clone());
                let kept = composer.drafts.update(cx, |drafts, cx| drafts.save(cx));
                Some((back, kept))
            });
            let Ok(Some((back, kept))) = puts else {
                return;
            };
            kept.await;
            let asks = composer.update(cx, |composer, cx| {
                // Nothing lets go of it where the box could not be saved, which was told.
                if !composer.drafts.read(cx).is_kept(&key) {
                    return None;
                }
                if let Some(back) = composer.tells.back.get_mut(&words.id) {
                    back.asked = true;
                }
                Some(asks(&chat, "take_back_told", asked, cx))
            });
            let taken = match asks {
                Ok(Some(taken)) => Some(taken.await),
                _ => None,
            };
            let _ = composer.update_in(cx, |composer, _, cx| {
                composer.tells.comes.remove(&words.id);
                cx.notify();
                let Some(taken) = taken else {
                    return;
                };
                let says = |why: &str| taken.as_ref().is_err_and(|error| error.contains(why));
                let (read, gone) = (says(HAS_READ), says(TAKEN_BACK));
                if taken.is_ok() || read || gone {
                    composer.tells.back.remove(&words.id);
                    let attempts = &mut composer.tells.attempts;
                    attempts.retain(|_, (_, id)| *id != words.id);
                }
                // What it read by now, or somebody else took back, is no draft here, unless its user went on in
                // those words: what says the same then is their own.
                let own = gone && back.asked;
                let now = drafts.read(cx).content(&key);
                let stands = returned::stands(&now.text, &words.text) >= back.stands;
                if (read || gone) && !own && stands {
                    let now = returned::without(now, &words.text, &back.images);
                    drafts.update(cx, |drafts, cx| drafts.replace(&key, now, cx));
                }
                match taken {
                    Err(error) if !own => composer.troubles(&key, error, cx),
                    _ => {}
                }
            });
        })
        .detach();
    }

    /// Says what went wrong with the box `key`: over it where that shows.
    fn troubles(&mut self, key: &Key, why: String, cx: &mut Context<Self>) {
        match self.is_own(Some(key)) {
            true => self.trouble = Some(why.into()),
            false => tell(why, cx),
        }
        cx.notify();
    }

    /// Puts what comes back into the box `key` of the chat `chat`, the first of it first, ahead of what is written
    /// there. `unread` of its images could not be read.
    pub(super) fn puts_back(
        &mut self,
        chat: &SharedString,
        key: &Key,
        back: Vec<Returning>,
        unread: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let several = back.len() > 1;
        let mut content = self.drafts.read(cx).content(key);
        // Each goes ahead of what is there, so the oldest goes last and comes first.
        for message in back.into_iter().rev() {
            content = returned::ahead(chat, content, message, cx);
        }
        let drafts = self.drafts.clone();
        drafts.update(cx, |drafts, cx| drafts.replace(key, content, cx));
        if !self.is_own(Some(key)) {
            return;
        }
        self.trouble = (unread > 0).then(|| {
            let images = if unread == 1 { "image" } else { "images" };
            let messages = if several { "messages" } else { "message" };
            format!("{unread} {images} of the {messages} could not be read.").into()
        });
        self.focus(window, cx);
    }

    // ---------- drawn ----------
    /// What waits over the text: words with the agent of its chat, and those the sub-agent has yet to read.
    pub(super) fn talk_waits(&self, talk: &Talk, cx: &mut Context<Self>) -> Option<El> {
        let standing = self.standing.as_ref()?;
        let queued = standing
            .queue
            .iter()
            .filter(|own| is_about(own.about.as_ref(), talk));
        let queued = queued.map(|own| (own.id.clone(), SharedString::from(queue::preview(own))));
        let passing = talk.known.passing.iter().cloned();
        let chat = standing.chat.clone()?;
        let with_chat = queued.chain(passing).map(|(id, text)| {
            let chat = chat.clone();
            let goes = ib_of("arrow-right", 13., "Go there")
                .key(SharedString::from(format!("with/{id}/go")))
                .press(move |_, _, cx| sidebar::open(&chat, cx));
            line(&id, "With its chat", text).child(goes)
        });
        let mut rows: Vec<El> = with_chat.collect();
        for Unread {
            told: own,
            waits,
            run,
        } in &talk.known.unread
        {
            let says = match waits {
                true => "After this step",
                false => "Not read",
            };
            let text = match own.text.trim().is_empty() {
                true => crate::kit::many(own.images.len(), "image", "images").into(),
                false => own
                    .text
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .into(),
            };
            let words = Unread {
                told: own.clone(),
                waits: *waits,
                run: run.clone(),
            };
            let back = ib_of("x", 13., "Back into the box")
                .key(SharedString::from(format!("told/{}/back", own.id)))
                .disabled(self.tells.comes.contains_key(&own.id))
                .press(self.presses(cx, move |composer, window, cx| {
                    composer.takes_back(words.clone(), window, cx);
                }));
            rows.push(line(&own.id, says, text).child(back));
        }
        (!rows.is_empty()).then(|| {
            el("ul.queue")
                .key("told")
                .role("list")
                .says("Messages that wait")
                .children(rows)
        })
    }

    /// The row of its tools: what can go to it, who reads it, and the button that sends it or ends the sub-agent.
    pub(super) fn talk_row(&self, talk: &Talk, cx: &mut Context<Self>) -> El {
        let chat = self.standing.as_ref().and_then(|own| own.chat.as_ref());
        let row = chat.and_then(|chat| cx.model().workspace.read(cx).row(chat));
        let to = row.filter(|_| talk.read && !talk.hears).map(|row| {
            el("span.whose-to")
                .child(icon("message-circle", 14.))
                .child(el("span").child(format!("To {}", row.title)))
        });
        let who = talk.read.then(|| match talk.hears {
            true => self.talk_engine(talk, cx),
            false => self.engine_of_chat(cx),
        });
        el("div.tools")
            .key("composer-row")
            .child(self.bar(cx))
            .children(to)
            .child(el("span.gap"))
            .children(who)
            .child(self.send_button(cx))
    }

    /// Who the sub-agent is: its model, how hard that thinks, and the account of its chat, none of which can be
    /// chosen here.
    fn talk_engine(&self, talk: &Talk, cx: &mut Context<Self>) -> El {
        let known = &talk.known;
        let name = known.model.clone().unwrap_or("Sub-agent".into());
        let mark = ModelMark::of(known.provider, &name);
        let color = {
            let settings = cx.model().workspace.read(cx).settings();
            let own = known.connection.as_deref();
            let account = own.and_then(|id| settings.fleet.connection(id));
            let account = account.map(|own| own.account_id.clone());
            account.map(|id| account_color(settings.account_color(&id), &cx.look()))
        };
        let settings = ChatSettings {
            provider: known.provider,
            reasoning: known.level.clone().unwrap_or_default(),
            ..ChatSettings::default()
        };
        let mut models = self.models.iter();
        let model = models.find(|model| super::engine::plain_name(&model.name) == name);
        let level = known.level.is_some();
        let level = level.then(|| super::engine::level_mark(&settings, model, false));
        let says = match &known.reasoning {
            Some(level) => format!("{name}, {level} reasoning"),
            None => name.to_string(),
        };
        el("span.engine.still")
            .key("engine")
            .role("note")
            .says(says)
            .child(print(&mark, 17., color))
            .child(el("span").child(name))
            .children(level)
    }

    /// Who answers in its chat, which reads what is written here first.
    fn engine_of_chat(&self, cx: &mut Context<Self>) -> El {
        let standing = self.standing.as_ref();
        let settings = standing.map(|own| own.settings.clone()).unwrap_or_default();
        let hint = standing.and_then(|own| own.hint.as_ref());
        let wrong = hint.and_then(super::standing::Hint::wrong);
        let (faces, says) = super::engine::faces(&settings, wrong.as_ref(), 17., cx);
        el("span.engine.still")
            .key("engine")
            .role("note")
            .says(says)
            .children(faces)
    }
}

/// Whether a message is about the sub-agent of `talk`.
pub(super) fn is_about(about: Option<&About>, talk: &Talk) -> bool {
    about.is_some_and(|about| about.id == talk.known.id)
}

/// One line of what waits.
fn line(id: &str, says: &'static str, text: SharedString) -> El {
    el("li")
        .key(SharedString::from(format!("waits/{id}")))
        .role("listitem")
        .says(format!("{says}: {text}"))
        .child(el("small").child(says))
        .child(el("span").title(text.clone()).child(text))
}

/// Asks the computer that runs the chat `chat` to do `what` with a sub-agent of it.
fn asks(
    chat: &SharedString,
    what: &'static str,
    mut asked: serde_json::Value,
    cx: &mut App,
) -> gpui_kit::Task<Result<(), String>> {
    let model = cx.model();
    let workspace = model.workspace.read(cx);
    let row = workspace.row(chat);
    let connection = row.and_then(|row| row.settings.connection_id.clone());
    let host = workspace.host_of(connection.as_deref());
    asked["conversationId"] = json!(chat);
    asked["connectionId"] = json!(connection);
    let answer = model.client.at::<IgnoredAny>(&host, what, asked);
    cx.spawn(async move |_| answer.await.map(drop))
}

/// The key of the box in which something of the chat `chat` is written that is `about` one of its sub-agents.
pub(super) fn key_of(chat: &str, about: Option<&About>) -> Key {
    match about {
        Some(about) => Key::agent(chat, &about.id),
        None => Key::chat(chat),
    }
}

/// The sub-agent that shows, where the window shows one.
pub(super) fn shown(cx: &App) -> Option<(SharedString, SharedString)> {
    match cx.model().nav.read(cx).place() {
        Place::Agent { chat, id } => Some((chat.clone(), id.clone())),
        _ => None,
    }
}
