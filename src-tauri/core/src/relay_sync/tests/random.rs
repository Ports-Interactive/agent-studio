//! Syncs at random: the user and another device act before, between and during a sync's requests, and
//! each upload the relay takes is held against what is promised of queued messages. A sync sends what it
//! read at its start, so what its user did since is held against the next one. Who chose which model, by
//! which clock, and what the writer of each message saw is written down here as it happens, and once all
//! is at rest each message still queued goes with the last choice. The network loses uploads and answers,
//! or brings an upload late, the relay or what stands before it fails, and the app ends and starts again. The
//! page has the same but for that last,
//! "random syncs" in src/lib/transport.test.ts. After a change there or here run more of them:
//! `RANDOM_SYNCS=1000 cargo test --manifest-path src-tauri/Cargo.toml -p agent-studio-core random_syncs`.
use super::*;
use crate::sends::{
    limits::iso,
    queue::{choice, choice_time, goes_with},
};

/// When the first act of a run happened, by the clock of this computer.
const BEGAN: i64 = 1_798_000_000_000;

/// Chances that come the same for one seed (splitmix64).
pub(super) struct Chances(pub u64);
impl Chances {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn below(&mut self, count: usize) -> usize {
        (self.next() * count as f64) as usize
    }
}

/// A model chosen for a chat, and when, by the clock of the device it was chosen on.
type Choice = (String, String);

/// A message queued here: its chat, what its writer saw, and when it was taken back.
struct Own {
    id: String,
    chat: usize,
    saw: Choice,
    back: Option<u64>,
    sent_on: bool,
}
/// One queued there, by an app that says what its writer saw or by an older one.
struct Theirs {
    id: String,
    chat: usize,
    saw: Option<Choice>,
}

/// What the user and the other device did, each act with its moment.
struct World {
    app: App,
    chances: Chances,
    busy: f64,
    acting: bool,
    moment: u64,
    chats: Vec<Value>,
    /// The seconds the clock there is ahead of this one.
    ahead: i64,
    /// The choices made in each chat one after the other, here and there, and whether one was made
    /// without knowing of the last.
    choices: Vec<Vec<Choice>>,
    apart: Vec<bool>,
    own: Vec<Own>,
    theirs: Vec<Theirs>,
    /// When the sync began, how many uploads it made, and what stood there as the last one came.
    begun: u64,
    uploads: usize,
    queue: Vec<String>,
    models: Vec<String>,
    story: Vec<String>,
    broken: Vec<String>,
    refused: usize,
    later: usize,
    published: usize,
    /// How often a message was there before the choice its writer saw, and how many go in the end with
    /// a later one.
    early: usize,
    outdone: usize,
    /// The uploads whose answer never came: lost, or the upload itself held back until the next one.
    unheard: usize,
}

fn messages_of(chat: &Value) -> &[Value] {
    chat["messages"].as_array().unwrap()
}
fn with_message(chat: &Value, message: Value) -> Value {
    let mut chat = chat.clone();
    chat["messages"].as_array_mut().unwrap().push(message);
    chat
}
fn model(chat: &Value) -> String {
    chat["settings"]["model"].as_str().unwrap().into()
}
/// What was chosen last for this copy of a chat.
fn made(chat: &Value) -> Choice {
    (choice(chat).to_owned(), model(chat))
}
fn ids(queue: Option<&Value>) -> Vec<String> {
    let id = |message: &Value| message["id"].as_str().unwrap().to_owned();
    list_of(queue).iter().map(id).collect()
}

impl World {
    fn chat_id(&self, chat: usize) -> &str {
        self.chats[chat]["id"].as_str().unwrap()
    }
    fn there(&self, held: &Held) -> Vec<String> {
        let chats = (0..self.chats.len()).map(|n| model(&held.chats[self.chat_id(n)].1));
        chats.collect()
    }
    /// The next moment, by a clock that is so many seconds ahead of this computer's.
    fn now(&mut self, ahead: i64) -> i64 {
        self.moment += 1;
        BEGAN + (self.moment as i64 + ahead) * 1000
    }
    /// A message queued in this copy of a chat, with what its writer sees unless an older app does it.
    fn message(&mut self, on: &Value, ahead: i64, older: bool) -> Value {
        let at = iso(self.now(ahead));
        let mut message = json!({
            "id": uuid::Uuid::new_v4().to_string(), "conversationId": on["id"], "text": "Next",
            "from": uuid::Uuid::new_v4().to_string(), "at": at,
        });
        for name in ["settings", "chosenAt"] {
            if let Some(value) = on.get(name).filter(|_| !older) {
                message[name] = value.clone();
            }
        }
        message
    }
    /// The chats as the app has them saved: the three, and the conflict copies that came about.
    fn saved(&self) -> (Vec<Value>, Vec<Value>) {
        let saved = crate::with_workspace(&self.app, workspace_file::read_whole);
        let mut copies = saved.unwrap().unwrap()["conversations"]
            .as_array()
            .unwrap()
            .clone();
        let mut own = |chat: &Value| {
            let at = copies.iter().position(|own| own["id"] == chat["id"]);
            copies.remove(at.unwrap())
        };
        let chats = self.chats.iter().map(&mut own).collect();
        (chats, copies)
    }
    /// A model chosen for a chat, on a device that has it so, with these messages queued, and whose
    /// clock is so many seconds ahead.
    fn chooses(
        &mut self,
        chat: usize,
        on: &mut Value,
        queue: &[Value],
        ahead: i64,
    ) -> &'static str {
        self.apart[chat] |= self.choices[chat].last() != Some(&made(on));
        let model = ["opus", "sonnet", "haiku"][self.chances.below(3)];
        let now = self.now(ahead);
        let waiting = queue
            .iter()
            .filter(|message| message["conversationId"] == on["id"]);
        let at = choice_time(std::iter::once(&*on).chain(waiting).map(choice), now);
        on["settings"]["model"] = model.into();
        on["chosenAt"] = at.clone().into();
        self.choices[chat].push((at, model.into()));
        model
    }
    fn user(&mut self) {
        let mut index = index_of(&self.app);
        let mut queue = list_of(index.get("queuedMessages")).to_vec();
        let (chats, copies) = self.saved();
        self.chats = chats;
        let chat = self.chances.below(self.chats.len());
        let name = ["A", "B", "C"][chat];
        self.moment += 1;
        match self.chances.below(5) {
            0 => {
                let mut chosen = self.chats[chat].clone();
                let told = format!("{name} gets {}", self.chooses(chat, &mut chosen, &queue, 0));
                self.chats[chat] = chosen;
                self.story.push(told);
            }
            1 => {
                let on = self.chats[chat].clone();
                let message = self.message(&on, 0, false);
                self.story
                    .push(format!("q{} queued in {name}", self.own.len()));
                self.own.push(Own {
                    id: message["id"].as_str().unwrap().into(),
                    chat,
                    saw: made(&on),
                    back: None,
                    sent_on: false,
                });
                queue.push(message);
                index["queuedMessages"] = queue.into();
            }
            2 => {
                let mine =
                    |message: &Value| self.own.iter().position(|own| message["id"] == own.id);
                let open: Vec<usize> = queue.iter().filter_map(mine).collect();
                if open.is_empty() {
                    return;
                }
                let taken = open[self.chances.below(open.len())];
                self.own[taken].back = Some(self.moment);
                queue.retain(|message| message["id"] != self.own[taken].id);
                index["queuedMessages"] = queue.into();
                self.story.push(format!("q{taken} taken back"));
            }
            3 => {
                self.chats[chat]["title"] = format!("Title {}", self.moment).into();
                self.story.push(format!("{name} renamed"));
            }
            _ => {
                index["claudeInstructions"] = format!("Words {}", self.moment).into();
                self.story.push("a setting changed".into());
            }
        }
        saves(&self.app, index, &[self.chats.clone(), copies].concat());
    }
    fn other(&mut self, held: &mut Held) {
        let mut queue = list_of(held.meta.get("queuedMessages")).to_vec();
        let chat = self.chances.below(self.chats.len());
        let name = ["A", "B", "C"][chat];
        let mut on = held.chats[self.chat_id(chat)].1.clone();
        let ahead = self.ahead;
        match self.chances.below(4) {
            3 => {
                let model = self.chooses(chat, &mut on, &queue, ahead);
                let told = format!("({name} gets {model} there)");
                held.publish(on);
                self.story.push(told);
            }
            0 => {
                if !messages_of(&on).is_empty() {
                    let step = format!("Step {:05}", held.revision);
                    on["messages"][1]["blocks"][0]["text"] = step.into();
                }
                held.publish(on);
                self.story.push(format!("({name} goes on there)"));
            }
            1 => {
                let older = self.chances.next() < 0.5;
                let message = self.message(&on, ahead, older);
                self.theirs.push(Theirs {
                    id: message["id"].as_str().unwrap().into(),
                    chat,
                    saw: (!older).then(|| made(&on)),
                });
                queue.push(message);
                held.queue(queue.into());
                self.story.push(format!("(one queued in {name} there)"));
            }
            _ if queue.is_empty() => {}
            _ => {
                let gone = queue.remove(self.chances.below(queue.len()));
                self.theirs.retain(|other| gone["id"] != other.id);
                let own = self.own.iter_mut().find(|own| gone["id"] == own.id);
                if let Some(own) = own {
                    own.sent_on = true;
                }
                let on = held.chats[gone["conversationId"].as_str().unwrap()]
                    .1
                    .clone();
                if !messages_of(&on).is_empty() {
                    let id = gone["id"].as_str().unwrap();
                    held.publish(with_message(&on, message(id, "user", "Next", "complete")));
                }
                held.queue(queue.into());
                self.story.push("(one sent on there)".into());
            }
        }
    }
    fn acts(&mut self, share: f64, mut held: Option<&mut Held>) {
        while self.acting && self.chances.next() < share {
            match &mut held {
                Some(held) if self.chances.next() < 0.25 => self.other(held),
                _ => self.user(),
            }
        }
    }
    /// A request came.
    fn before(&mut self, held: &mut Held, upload: bool) {
        let (share, held_too) = if upload {
            (self.busy, Some(&mut *held))
        } else {
            (self.busy / 2.0, None)
        };
        self.acts(share, held_too);
        self.queue = ids(held.meta.get("queuedMessages"));
        self.models = self.there(held);
        if !upload || !self.acting {
            return;
        }
        let chance = self.chances.next();
        if chance < 0.06 && held.held_back.is_none() {
            held.holds_back = Some(1);
        } else if chance < 0.18 {
            held.loses_answer = true;
        } else if chance < 0.23 {
            held.ends_sender = true;
        } else if chance < 0.28 {
            let status = [400, 502][self.chances.below(2)];
            (held.fails_after, held.fails_with) = (Some(0), Some(status));
        }
    }
    /// It was answered.
    fn after(&mut self, held: &mut Held, upload: bool, status: u16) {
        if upload && status == 200 {
            self.took(held);
        }
        self.refused += usize::from(upload && status == 409);
        let fails = upload && ![200, 409].contains(&status);
        if held.unanswered || held.ends || fails {
            self.unheard += 1;
            let what = if held.ends {
                "THE APP ends"
            } else if held.unanswered {
                "ITS ANSWER lost, or held back"
            } else {
                "UPLOAD fails"
            };
            self.story.push(what.into());
        }
        self.uploads += usize::from(upload);
        self.acts(if upload { self.busy } else { self.busy / 2.0 }, None);
    }
    /// The relay took an upload.
    fn took(&mut self, held: &Held) {
        let first = self.uploads == 0;
        self.later += usize::from(!first);
        let queue = ids(held.meta.get("queuedMessages"));
        let models = self.there(held);
        let named = queue.iter().map(|id| {
            let own = self.own.iter().position(|own| own.id == *id);
            own.map_or("theirs".into(), |n| format!("q{n}"))
        });
        let named: Vec<String> = named.collect();
        let upload = self.uploads + 1;
        self.story.push(format!(
            "UPLOAD {upload}: models {models:?}, queued {named:?}"
        ));
        for (n, own) in self.own.iter().enumerate() {
            let is_there = queue.contains(&own.id);
            let came = is_there && !self.queue.contains(&own.id);
            let model = &models[own.chat];
            let changed = *model != self.models[own.chat];
            // Whether a model was chosen for its chat before the one its writer saw: the one the chat has
            // there, and the one the computer that runs the chat would send it with.
            let there = list_of(held.meta.get("queuedMessages"));
            let there = there.iter().find(|message| message["id"] == own.id);
            let saw = self.choice_of(own.chat, &own.saw).unwrap();
            let older = |model: &str| {
                let made = self.choices[own.chat].iter();
                let mut since = made.filter(|(at, _)| *at >= saw.0);
                !since.any(|(_, chosen)| chosen == model)
            };
            let copy = &held.chats[self.chat_id(own.chat)].1;
            let late = is_there && older(model);
            // Of two choices made apart, the one that stands over one of a clock ahead of its own has a
            // time after both. What is chosen here before that time came passes for the earlier until the
            // chat itself is there, which is left so (docs/plan.md).
            let mut times = self.choices[own.chat].iter().map(|(at, _)| at.as_str());
            let moved = self.ahead > 0 && !times.any(|at| at == choice(copy));
            let wrong = there.filter(|_| !moved).is_some_and(|message| {
                let goes = goes_with(message, &copy["settings"], choice(copy));
                older(goes["model"].as_str().unwrap())
            });
            self.early += usize::from(late);
            let taken_back = own.back.is_some_and(|back| back <= self.begun);
            let mut broke = |what: &str| self.broken.push(format!("q{n} {what}"));
            self.published += usize::from(came);
            if wrong {
                broke("goes with an older model than its writer saw");
            }
            if came && taken_back {
                broke("came though taken back");
            }
            if came && own.sent_on {
                broke("came back after it was sent on");
            }
            if is_there && changed && taken_back {
                broke("got another model after it was taken back");
            }
            if !is_there && self.queue.contains(&own.id) && own.back.is_none() {
                broke("was withdrawn though nobody took it back");
            }
        }
        if self.theirs.iter().any(|other| !queue.contains(&other.id)) {
            self.broken.push("one of theirs was lost".into());
        }
        for n in 0..self.chats.len() {
            self.chosen_so(n, &held.chats[self.chat_id(n)].1);
        }
    }
    /// The choice a copy of a chat has, whose time a merge may have moved past that of one it replaced.
    fn choice_of(&self, chat: usize, has: &Choice) -> Option<&Choice> {
        let made = self.choices[chat].iter();
        made.filter(|(at, model)| *at <= has.0 && *model == has.1)
            .max()
    }
    /// A copy of a chat has a choice made before, and never names the time of another one.
    fn chosen_so(&mut self, chat: usize, copy: &Value) {
        let has = made(copy);
        let made = self.choices[chat].iter();
        let then: Vec<&Choice> = made.filter(|(at, _)| *at == has.0).collect();
        let another = !then.is_empty() && !then.contains(&&has);
        if another || self.choice_of(chat, &has).is_none() {
            self.broken.push(format!("{has:?} was not chosen then"));
        }
    }
    /// What both sides hold once nobody acts any more.
    fn settled(&mut self, held: &Held) {
        let due = self
            .own
            .iter()
            .filter(|own| own.back.is_none() && !own.sent_on);
        let mut due: Vec<String> = due
            .map(|own| own.id.clone())
            .chain(self.theirs.iter().map(|other| other.id.clone()))
            .collect();
        due.sort();
        let index = index_of(&self.app);
        for (side, settings) in [("there", &held.meta), ("here", index.as_object().unwrap())] {
            let mut queue = ids(settings.get("queuedMessages"));
            queue.sort();
            if queue != due {
                self.broken.push(format!("another queue {side} in the end"));
            }
        }
        // Both hold the same choice of each chat, which is the last one where each was made knowing of the
        // one before. Of two made apart one stands, and the other in a conflict copy.
        for (n, here) in self.saved().0.iter().enumerate() {
            let there = held.chats[self.chat_id(n)].1.clone();
            self.chosen_so(n, &there);
            let last = self.choices[n].last();
            if made(here) != made(&there) || !self.apart[n] && last != Some(&made(here)) {
                let both = [made(here), made(&there)];
                self.broken
                    .push(format!("{both:?} here and there, chosen {last:?}"));
            }
        }
        // Each message goes with that one, or with what its writer saw if that was chosen later.
        let own = self
            .own
            .iter()
            .map(|own| (&own.id, own.chat, Some(&own.saw)));
        let theirs = self.theirs.iter();
        let theirs = theirs.map(|other| (&other.id, other.chat, other.saw.as_ref()));
        let queued: Vec<_> = own.chain(theirs).collect();
        for message in list_of(held.meta.get("queuedMessages")) {
            let known = queued.iter().find(|(id, ..)| message["id"] == **id);
            let Some((id, chat, saw)) = known else {
                continue;
            };
            let copy = &held.chats[self.chat_id(*chat)].1;
            let stands = made(copy);
            let due = saw.filter(|saw| saw.0 >= stands.0).unwrap_or(&stands);
            let goes = goes_with(message, &copy["settings"], choice(copy));
            if goes["model"] != due.1 {
                self.broken
                    .push(format!("{id} goes with {goes}, chosen {due:?}"));
            }
            self.outdone += usize::from(saw.is_some_and(|saw| *saw != *due));
        }
        if held.meta.get("claudeInstructions") != index.get("claudeInstructions") {
            self.broken.push("another setting there in the end".into());
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn random_syncs_keep_what_is_promised_of_queued_messages() {
    let named = |name: &str| {
        std::env::var(name)
            .ok()
            .and_then(|text| text.parse::<u64>().ok())
    };
    let (runs, from) = (
        named("RANDOM_SYNCS").unwrap_or(12),
        // The first of twelve that reach all of what is asked below.
        named("RANDOM_FROM").unwrap_or(225),
    );
    let mut reached = [0; 6];
    for seed in from..from + runs {
        let mut chances = Chances(seed);
        let relay = Relay::start().await;
        // In half of them each chat has a reply at work elsewhere, and a message sent there joins it.
        let mut chats = numbered(3);
        if chances.next() < 0.5 {
            chats = chats.iter().map(|chat| replied(chat, "running")).collect();
        }
        let desktop = Computer::new(&relay, &chats).await;
        desktop.sync_all().await;
        let little = (chances.next() < 0.7).then_some(500);
        let mut app = desktop.app.clone();
        let busy = 0.15 + chances.next() * 0.45;
        let ahead = chances.below(81) as i64 - 40;
        let world = Arc::new(StdMutex::new(World {
            app: app.clone(),
            chances,
            busy,
            acting: true,
            moment: 0,
            ahead,
            choices: chats.iter().map(|chat| vec![made(chat)]).collect(),
            apart: vec![false; chats.len()],
            chats,
            own: Vec::new(),
            theirs: Vec::new(),
            begun: 0,
            uploads: 0,
            queue: Vec::new(),
            models: Vec::new(),
            story: Vec::new(),
            broken: Vec::new(),
            refused: 0,
            later: 0,
            published: 0,
            early: 0,
            outdone: 0,
            unheard: 0,
        }));
        let acting = world.clone();
        let acts = move |held: &mut Held, path: &str, status: Option<u16>| {
            let mut world = acting.lock().unwrap();
            let upload = path == "/v1/state/patch";
            match status {
                None => world.before(held, upload),
                Some(status) => world.after(held, upload, status),
            }
        };
        relay.held.lock().unwrap().acts = Some(Arc::new(StdMutex::new(acts)));
        for sync in 0..13 {
            let urgent = {
                let mut held = relay.held.lock().unwrap();
                let mut world = world.lock().unwrap();
                world.acting = sync < 8;
                world.acts(0.6, Some(&mut held));
                world.begun = world.moment;
                world.uploads = 0;
                world.story.push("SYNC".into());
                world.chances.next() < 0.7
            };
            let unheard = world.lock().unwrap().unheard;
            let polled = relay.polled(&app, urgent).await;
            // The first poll of an app makes its poller.
            app.state::<Sync>().poller.lock().await.budget = little;
            let ended = polled.is_none();
            let ends = {
                let mut world = world.lock().unwrap();
                let heard = world.unheard == unheard;
                if let Some(Err(error)) = polled.filter(|_| heard) {
                    world.broken.push(error);
                }
                if !world.broken.is_empty() {
                    break;
                }
                ended || world.acting && world.chances.next() < 0.15
            };
            if ends {
                app = started_again(&app, &relay).await;
                let mut world = world.lock().unwrap();
                world.app = app.clone();
                world.story.push("THE APP starts again".into());
            }
        }
        let held = relay.held.lock().unwrap();
        let mut world = world.lock().unwrap();
        if world.broken.is_empty() {
            world.settled(&held);
        }
        let told = format!(
            "seed {seed}: {:?}\n{}",
            world.broken,
            world.story.join("\n")
        );
        assert!(world.broken.is_empty(), "{told}");
        let uploads = [world.refused, world.later, world.published];
        for (n, count) in uploads
            .into_iter()
            .chain([world.outdone, world.unheard, world.early])
            .enumerate()
        {
            reached[n] += count;
        }
    }
    // They reach what they are for: uploads refused, later ones of a sync, messages that went, those a
    // later choice outdid, uploads nobody heard of, and, more seldom, messages there before the choice
    // their writer saw.
    eprintln!("{runs} runs with {reached:?} refused, later, published, outdone, unheard and early");
    let often = |count: &usize| *count as u64 > runs / 4;
    assert!(
        reached[..5].iter().all(often) && reached[5] > 0,
        "{reached:?}"
    );
}
