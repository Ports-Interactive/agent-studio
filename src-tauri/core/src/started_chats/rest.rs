//! What an agent writes to another chat of its user's, which it need not have started. One that replies here
//! reads it as it does (reservations/asked.rs). One at rest is started by it, so it goes there only where its
//! agent says that something is needed of that chat (`Answer`): an answer or work for that agent, or what the
//! user had it write there. A mere note goes nowhere, and nothing is kept for later in a chat at rest: it would
//! come beside the user's next words there, and be old by then
//! (docs/decisions/a-chat-at-rest-goes-on-where-needed.md).
//!
//! What the user had it write tells them of its end, as if they had written there. What an agent needs
//! itself goes back to it alone (`ANSWER_TO`), and ends nothing that waits there for the user
//! (`left_to_its_user`). What a chat has another one do for such an answer is part of it (follow.rs).
use super::{
    apart, asked_before, at_work,
    follow::{field, goes_on_now, held, lock, Hearer, Look, Purpose},
    from_starter, listed, never_woken,
    requests::{self, message_in, reply_in, Asker, Request},
    room::{self, barred, Barred},
    standing, starter_of, MessageInput, StartedChats, ANSWER_TO, ASKED_FOR, ASKED_THROUGH,
    NEEDED_FOR,
};
use crate::{
    cut_off,
    providers::workflow_calls::Call,
    relay_sync::json::{list, text, truthy},
    reservations::{tools::ITS_OWN, Answer, Broker, Letter, ReadBy, Unread, Why},
    sends::{limits, queue, Still},
    workflows::{chat, js, studio::Studio},
    App,
};
use serde_json::{json, Value};
use std::{borrow::Cow, sync::Arc};

const PLANS: &str = "This chat is in Plan mode, which changes nothing yet: have another chat go on once its plan is approved.";

/// Whether its user went back in a chat, which they can still undo.
pub(super) fn is_rewound(chat: &Value) -> bool {
    chat.get("rewind").is_some_and(|rewind| !rewind.is_null())
}

/// What waits in a chat for its user, which a message there would end: an agent that needs something
/// itself leaves it alone. In a few words after its title, or none where nothing does.
pub(super) fn left_to_its_user(chat: &Value) -> Option<&'static str> {
    let messages = list(chat, "messages");
    let last = messages.last()?;
    if is_rewound(chat) {
        return Some("was just rewound by the user, who can still undo that");
    }
    if cut_off::waits(messages) {
        return Some("was cut off as the computer or Agent Studio stopped, and waits for the user to have it go on");
    }
    if limits::plan(last).is_some_and(|plan| !limits::held(plan)) {
        return Some("stopped at a usage limit, and goes on by itself once that resets");
    }
    if limits::limited(last) {
        return Some("stopped at a usage limit, and waits for the user to have it go on");
    }
    // What became of a compaction that the app ran by itself is nobody's to see to.
    if !chat::assistant(last) || last["idleCompact"] == true {
        return None;
    }
    if chat::status(last) == "error" {
        return Some("failed, which the user has yet to see to");
    }
    plans(last).then_some("has a plan that waits for the user to approve it")
}

/// Whether a reply is a plan Codex proposed in Plan mode, which its user can have carried out for as long
/// as nothing follows it (`is_plan` in native/src/composer/standing.rs).
fn plans(reply: &Value) -> bool {
    let settings = &reply["settings"];
    let proposed = |plan: &Value| {
        truthy(plan.get("complete"))
            && text(plan, "text").is_some_and(|text| !js::trim(text).is_empty())
    };
    text(settings, "provider") == Some("codex")
        && truthy(settings.get("planMode"))
        && chat::status(reply) == "complete"
        && list(reply, "proposedPlans").iter().any(proposed)
}

/// What an agent reads whose message went nowhere, since nobody needs anything for it.
pub(super) fn not_sent(title: &str, answer_goes: Option<Answer>) -> String {
    let places = "\"here\" where you need an answer or work from it, be it to tell the user in this chat, or \"there\" where the user told you to write to it and reads the answer there";
    match answer_goes {
        None => format!("\"{title}\" is at rest, so it reads nothing now, and your message was not sent. Where something is needed of it, send it again and say in answer_goes where its answer goes: {places}. Either starts it, on its own account. What you only want it to know needs no message: it finds that in the code once it goes on."),
        Some(_) => format!("\"{title}\" is at rest, and a note would start it for nothing: yours was not sent. It finds what you changed in the code once it goes on. Only where something is needed of it, send it again with answer_goes: {places}."),
    }
}

pub(super) fn broker(app: &App) -> Option<Arc<Broker>> {
    app.try_state::<Arc<Broker>>()
        .map(|broker| broker.inner().clone())
}

/// That a chat is still as it was read, with nothing of its user's on the way there: its user, or another
/// agent, may have written there since, or have it go on otherwise.
pub(super) fn as_read(chat: &Value) -> Still {
    let id = field(chat, "id").to_owned();
    let last = list(chat, "messages").last();
    let last = last.and_then(|last| text(last, "id")).map(str::to_owned);
    let settings = chat["settings"].clone();
    let away = truthy(chat.get("archived"));
    let rewound = is_rewound(chat);
    Box::new(move |now, index| {
        let queued = queue::by_chat(index).remove(&id).unwrap_or_default();
        !now.running
            && text(&now.last, "id") == last.as_deref()
            && now.settings == settings
            && (now.archived, now.rewound) == (away, rewound)
            && queued.iter().all(queue::is_held)
    })
}

/// What a chat would have done with a message, for the agent that wrote it, or for the user who told that one to.
fn did(mine: bool) -> &'static str {
    match mine {
        true => "answered",
        false => "read",
    }
}

/// Why a chat did not go on with a message.
enum Unsent {
    /// Something keeps it, as this says.
    Kept(String),
    /// It changed as it was written to.
    Changed(String),
}
impl Unsent {
    fn why(self) -> String {
        match self {
            Self::Kept(why) | Self::Changed(why) => why,
        }
    }
}

/// A reply at work that is to read something.
struct Reads {
    run: String,
    /// Its agent, and what that is at work on.
    by: Asker,
}
impl Reads {
    /// The reply of this run in a chat. The run is found before the chat is read, which has the reply by then, or
    /// the reply itself says what it answers (coming.rs).
    fn of(chats: &StartedChats, chat: &Value, run: String) -> Self {
        let by = chats.asker(chat, &run);
        Self { run, by }
    }
    fn reader(&self) -> ReadBy<'_> {
        ReadBy {
            run: &self.run,
            answers: self.by.needed_for(),
        }
    }
    /// What it answers another agent the chat's user hears nothing of, so what they want of the chat is no part of
    /// that. Of a chat that the `writer` started every reply to it is its own to hear. Where that cannot be told
    /// just now it may be so.
    fn is_private(&self, look: &Look, chat: &Value, writer: &str) -> bool {
        match look.purpose(&self.by) {
            Purpose::User | Purpose::Nobody => false,
            Purpose::Unknown => true,
            Purpose::Agent(_) => {
                let is_its = look.asked_by(&self.by).as_deref() == Some(writer);
                !(is_its && starts_it(writer, chat))
            }
        }
    }
}

/// Whether a chat started this one, whose every reply to it is its own to hear.
fn starts_it(writer: &str, chat: &Value) -> bool {
    starter_of(chat) == Some(writer) && !apart(chat)
}

/// What a message says of the agent of a chat that writes it: whose it is, what for, and through whose agents that
/// had come to it.
pub(super) fn marks_of(chats: &StartedChats, from: &Value, by: &Asker) -> Value {
    let sender = json!({"chatId": by.chat, "name": field(from, "title")});
    let mut marks = json!({"senders": [sender], ASKED_THROUGH: chats.through(from, by)});
    if let Some(message) = &by.message {
        marks[NEEDED_FOR] = message.as_str().into();
    }
    marks
}

/// What an agent writes to another chat than its own, as that is saved.
struct Written<'a> {
    app: &'a App,
    studio: &'a Studio,
    /// The agent that writes it, and what for.
    by: Asker,
    /// What its message says of that where it has the chat go on (`marks_of`).
    marks: Value,
    /// It writes it in Plan mode.
    plans: bool,
    to: &'a Value,
    /// The reply that chat has at work.
    reader: Option<Reads>,
    said: &'a str,
}

impl<'a> Written<'a> {
    /// What an agent writes by this call in a reply of the chat `from`.
    fn by(
        app: &'a App,
        studio: &'a Studio,
        call: &Call,
        from: &Value,
        to: &'a Value,
        said: &'a str,
    ) -> Self {
        let chats = app.state::<StartedChats>();
        let by = chats.asker(from, &call.run_id);
        Self {
            app,
            studio,
            marks: marks_of(&chats, from, &by),
            plans: chats.plans(from, &call.run_id),
            by,
            to,
            reader: None,
            said,
        }
    }
    /// The ids of the chat that writes and of the one it writes to.
    fn ids(&self) -> (&str, &str) {
        (&self.by.chat, field(self.to, "id"))
    }
    fn title(&self) -> &str {
        field(self.to, "title")
    }
    fn letter(&self, answer_goes: Option<Answer>, answers: Option<u64>) -> Letter<'_> {
        let (from, to) = self.ids();
        let reader = self.reader.as_ref().map(Reads::reader);
        Letter {
            from,
            needed_for: self.by.needed_for(),
            to,
            text: self.said,
            reader: reader.unwrap_or_default(),
            answer_goes,
            answers,
            comes_back: false,
            marks: &self.marks,
            plans: self.plans,
        }
    }

    /// Says why the chat it goes to cannot go on now, with these `settings` where it is given any, if anything
    /// keeps it.
    fn may_start(&self, settings: Option<&Value>) -> Result<(), String> {
        let mut to = Cow::Borrowed(self.to);
        if let Some(settings) = settings {
            to.to_mut()["settings"] = settings.clone();
        }
        let title = self.title();
        // As one of a comparison's later runs, which begins once those before it have ended.
        let last = list(self.to, "messages").last();
        if last.is_some_and(|last| text(last, "role") == Some("user")) {
            return Err(format!("\"{title}\" has yet to answer what its user wrote there, which goes first. Your message was not sent: write to it again once it has."));
        }
        match barred(self.studio, &to) {
            Some(Barred::NotReady(why)) => {
                return Err(format!(
                    "\"{title}\" cannot go on now: {why}. Your message was not sent."
                ))
            }
            Some(Barred::Full(until)) => {
                let account = text(&to["settings"], "connectionId");
                let account = super::account_name(self.studio, account);
                let account = account.map_or_else(String::new, |name| format!(" {name}"));
                return Err(format!("\"{title}\" runs on the account{account}, which is at its usage limit until {}. Your message was not sent: write to it then, or tell the user.", js::iso(until)));
            }
            None => {}
        }
        if self.studio.queued(field(self.to, "id")) {
            return Err(format!("The user has a message waiting to go to \"{title}\", which goes first. Yours was not sent: write to it again once it replies."));
        }
        Ok(())
    }

    /// Has that chat at rest go on with it, for whom something is needed of it: `mine`, for the agent that
    /// writes, or else for the user, who told it to. `settings` are those the chat has from then on, where the
    /// agent that started it chose others. `StartedChats::one` is held meanwhile, so that nobody looks at that
    /// chat before what comes of it is noted.
    fn starts(&self, mine: bool, settings: Option<Value>) -> Result<(), Unsent> {
        self.may_start(settings.as_ref()).map_err(Unsent::Kept)?;
        let (own, id) = self.ids();
        let title = self.title();
        // One it started itself answers it anyway.
        let ours = starts_it(own, self.to);
        let asks = mine && !ours;
        if let Some(waits) = left_to_its_user(self.to).filter(|_| asks) {
            return Err(Unsent::Kept(format!("\"{title}\" {waits}, which a message would end. Yours was not sent: write to it once it went on. Where the user told you to have it go on, send it again with answer_goes: \"there\".")));
        }
        let mut marks = self.marks.clone();
        if asks {
            marks[ANSWER_TO] = own.into();
        }
        let sent = self
            .studio
            .send_marked(id, self.said, marks, settings, as_read(self.to));
        let (message, run) = sent.map_err(|why| {
            Unsent::Changed(format!("\"{title}\" did not take your message. {why} Write to it again where you still need to."))
        })?;
        carried(self.app, own, id);
        if mine || ours {
            let request = Request {
                chat: id.into(),
                message,
            };
            let chats = self.app.state::<StartedChats>();
            chats.owe(self.studio, request, self.by.clone(), ours, run);
        }
        Ok(())
    }

    /// Has that chat go on with what the reply it came for left, as if it were written to it at rest: whoever
    /// has it do so asks whether it is. Whether it did, which it does not yet while its account's use is asked.
    fn goes_on(&self, mine: bool) -> Result<bool, Unsent> {
        let ended = |how: &str| {
            let (_, id) = self.ids();
            let kept = format!("The chat \"{}\" (id {id}) ended its reply before it {} your message, and {how}, so it does not go on with that.", self.title(), did(mine));
            Err(Unsent::Kept(kept))
        };
        let messages = list(self.to, "messages");
        // Nothing goes on by itself where its user stopped it, or where it failed.
        match standing(messages) {
            "complete" => {}
            "cancelled" if cut_off::waits(messages) => return ended("was cut off"),
            "cancelled" => return ended("was stopped"),
            "limited" => return ended("stopped at a usage limit"),
            _ => return ended("failed"),
        }
        if listed::is_a_workflow_s(self.app, self.studio, field(self.to, "id")) {
            return ended("belongs to a workflow");
        }
        if self.plans {
            return ended("this chat was in Plan mode as it wrote that");
        }
        if room::is_asked(self.app, self.studio, self.to, room::COUNTS) {
            return Ok(false);
        }
        self.starts(mine, None).map(|()| true)
    }

    /// How the agent that writes hears what it asked for, which `comes` back to it so.
    fn comes_back(&self, comes: &str) -> String {
        let (own, _) = self.ids();
        let elsewhere = || {
            let chats = self.app.state::<StartedChats>();
            let look = Look::now(self.app, self.studio, &chats);
            let above = look.asked_by(&self.by);
            above.is_some_and(|above| look.runs_here(&above) == Some(false))
        };
        if never_woken(self.app, own) {
            "Nothing tells you of its answer once your reply has ended: call chat_wait for it first.".into()
        } else if elsewhere() {
            // Another computer tells that agent what this reply ends with, before the rest came.
            "Call chat_wait for its answer before you end this reply, whose final answer goes back to the agent that asked you.".into()
        } else {
            format!("What it answers comes back to you as a message{comes}, so you may simply end your turn; to go on with it in this reply, call chat_wait once nothing else is left to do.")
        }
    }

    /// A chat that replies here reads it with its next tool call. One that does so on another computer, or
    /// whose reply is just ending, goes on with what is needed of it after that (`unread`), and so does one that
    /// answers another chat's agent with what its own user wants of it, which would never hear of that.
    fn beside_its_reply(&self, answer_goes: Option<Answer>) -> Result<String, String> {
        let (own, id) = self.ids();
        let title = self.title();
        let broker = broker(self.app).ok_or_else(|| not_sent(title, answer_goes))?;
        let chats = self.app.state::<StartedChats>();
        let look = Look::now(self.app, self.studio, &chats);
        // The account it is to go on with next may be another computer's.
        let here = broker.replies(id) || look.is_here(id);
        let needed = matches!(answer_goes, Some(Answer::Here | Answer::There));
        if !here && !needed {
            return Err(format!("\"{title}\" is replying on another computer, where it reads a message only once its reply has ended, and a note would start it for nothing then: yours was not sent."));
        }
        if !here && self.plans {
            return Err(PLANS.into());
        }
        let mine = answer_goes == Some(Answer::Here);
        if !here && mine && look.asked_by(&self.by).as_deref() == Some(id) {
            return Err(format!("\"{title}\" is replying on another computer, where it reads nothing before that reply has ended, and it may wait for yours. Put what you need of it into your final answer, which goes back to it: it can write to you again. Your message was not sent."));
        }
        let reads = self.reader.as_ref();
        let letter = Letter {
            comes_back: reads.is_some_and(|its| look.comes_back(&its.by, &self.by)),
            ..self.letter(answer_goes, None)
        };
        let private = |its: &Reads| its.is_private(&look, self.to, own);
        let waits = !mine && needed && reads.is_some_and(private);
        let sent = match waits {
            true => Err(String::new()),
            false => broker.write(letter),
        };
        let sent = match sent {
            Err(_) if needed => {
                broker.keeps(letter, letter.reader.run);
                match here {
                    true if waits => format!("Sent: \"{title}\" answers another chat's agent now, and goes on with this once that reply has ended."),
                    true => format!("Sent: \"{title}\" goes on with it as its reply ends."),
                    false => format!("Sent: \"{title}\" is replying on another computer, and goes on with it once that reply has ended."),
                }
            }
            sent => sent?,
        };
        Ok(match mine {
            true if letter.comes_back => {
                format!("{sent} It answers with its reply, which comes back to you as before.")
            }
            true => {
                let comes = self.comes_back(", also once your reply has ended");
                format!("{sent} {comes}")
            }
            false => sent,
        })
    }

    /// Brings that chat the answer to the question of its agent's with this number: with the next tool call of
    /// the reply it needs that for, or by having it go on (`unread`).
    fn answers(&self, number: u64, answer_goes: Option<Answer>) -> Result<String, String> {
        if answer_goes == Some(Answer::Here) {
            return Err(format!("This answers message {number} of that chat, so send it again with answers: {number} alone, without answer_goes. What you need of that chat yourself goes in a message of its own after that, with answer_goes: \"here\" and without answers. Your message was not sent."));
        }
        let (own, id) = self.ids();
        let title = self.title();
        let asked =
            broker(self.app).and_then(|broker| Some((broker.question(number, id, own)?, broker)));
        let Some((question, broker)) = asked else {
            return Err(self.not_asked(number));
        };
        let chats = self.app.state::<StartedChats>();
        let letter = self.letter(None, Some(number));
        let look = Look::now(self.app, self.studio, &chats);
        let asked = Asker::named(id, question.needed_for());
        let same = |its: &Reads| look.is_for_same(&asked, &its.by);
        if self.reader.as_ref().is_some_and(same) {
            if let Ok(sent) = broker.write(letter) {
                return Ok(sent);
            }
        }
        broker.keeps(letter, "");
        let waits = match self.studio.queued(id) {
            true => Some("has a message of its user's waiting, which goes first".into()),
            false => held(self.app, self.studio, self.to),
        };
        Ok(match waits {
            Some(waits) => format!("\"{title}\" asked you for this, but {waits}. It reads your message once it goes on."),
            None => format!("Sent: \"{title}\" goes on with it now."),
        })
    }

    /// Has that chat at rest go on with it at once (`starts`).
    fn is_sent(&self, mine: bool, settings: Option<Value>) -> Result<(), String> {
        if self.plans {
            return Err(PLANS.into());
        }
        let on = settings.as_ref().unwrap_or(&self.to["settings"]);
        if let Some((account, provider)) = room::account_of(on) {
            room::asks(self.app, self.studio, account, provider);
        }
        let chats = self.app.state::<StartedChats>();
        let _one = lock(&chats.one);
        self.starts(mine, settings).map_err(Unsent::why)
    }

    /// That this reply's final answer goes to that chat anyway, where it does.
    fn goes_with_its_reply(&self) -> Option<String> {
        let (_, id) = self.ids();
        let chats = self.app.state::<StartedChats>();
        let look = Look::now(self.app, self.studio, &chats);
        look.asked_by(&self.by).filter(|above| above == id)?;
        Some(format!("\"{}\" goes on with your final answer once this reply ends, so your message was not sent: put it in that answer.", self.title()))
    }

    /// Why an answer goes nowhere whose `number` is that of no question of that chat's.
    fn not_asked(&self, number: u64) -> String {
        if let Some(goes) = self.goes_with_its_reply() {
            return goes;
        }
        let (own, id) = self.ids();
        let title = self.title();
        let open = broker(self.app).and_then(|broker| broker.waits_for_answer(id, own));
        let open = open.map_or_else(String::new, |open| {
            format!(" What waits for your answer is its message {open}.")
        });
        format!("\"{title}\" asked you nothing with the number {number} that you can still answer, so your message was not sent.{open}")
    }
}

/// Answers a chat_message to a chat that replies, or that its agent did not start. `runs` is the reply that chat
/// ran on this computer before it was read.
pub(super) fn send(
    app: &App,
    studio: &Studio,
    call: &Call,
    from: &Value,
    (to, runs): (&Value, Option<String>),
    said: &str,
    input: &MessageInput,
) -> Result<String, String> {
    let there = || requests::running(to).map(str::to_owned);
    let reads = |run| Reads::of(&app.state::<StartedChats>(), to, run);
    let written = Written {
        reader: runs.or_else(there).map(reads),
        ..Written::by(app, studio, call, from, to, said)
    };
    let (own, id) = written.ids();
    let title = field(to, "title");
    let answer_goes = input.answer_goes;
    if let Some(number) = input.answers {
        return written.answers(number, answer_goes);
    }
    let broker = broker(app);
    let replies =
        at_work(list(to, "messages")) || broker.as_ref().is_some_and(|broker| broker.replies(id));
    let changes = [&input.account, &input.model, &input.reasoning];
    if changes
        .into_iter()
        .any(|field| super::given(field.as_ref()).is_some())
    {
        return Err(match starter_of(to) == Some(own) {
            true => ITS_OWN.into(),
            false => format!("You did not start \"{title}\", so it goes on with its own account, model and reasoning: leave those out."),
        });
    }
    // Only its agent knows whether this is what that one waits for.
    let open = broker.and_then(|broker| broker.waits_for_answer(id, own));
    let mine = answer_goes == Some(Answer::Here);
    let is_note = !mine && answer_goes != Some(Answer::There);
    let still = match open {
        Some(open) if answer_goes.is_none() || (is_note && !replies) => {
            let or = match replies {
                true => ", and where it is not, with answer_goes",
                false => ": it then goes on with that. A mere note is not sent to a chat at rest",
            };
            return Err(format!("\"{title}\" waits for your answer to its message {open}. Where this is that answer, send it again with answers: {open} and without answer_goes{or}. Your message was not sent."));
        }
        Some(open) if !mine => format!(" It still waits for your answer to its message {open}: send that with answers: {open}."),
        _ => String::new(),
    };
    if replies {
        return Ok(written.beside_its_reply(answer_goes)? + &still);
    }
    if is_note {
        let goes = written.goes_with_its_reply();
        return Err(goes.unwrap_or_else(|| not_sent(title, answer_goes)));
    }
    written.is_sent(mine, None)?;
    Ok(match mine {
        false => format!("Sent: \"{title}\" goes on with it now, and its answer stays there for the user. Where you need that as well, call chat_wait with its id.{still}"),
        true => {
            let comes = written.comes_back(" once both it and your reply have ended");
            format!("Sent: \"{title}\" goes on with it now. {comes}")
        }
    })
}

/// Has a chat at rest go on with what the agent that started it writes, with these settings from then on, and with
/// whether that agent is to hear the answer.
pub(super) fn send_on(
    app: &App,
    studio: &Studio,
    call: &Call,
    (from, to): (&Value, &Value),
    said: &str,
    (settings, mine): (Value, bool),
) -> Result<(), String> {
    Written::by(app, studio, call, from, to, said).is_sent(mine, Some(settings))
}

/// Sees to what chats' replies left of what their agents need of each other (`Broker::unread`): each until it
/// is asked, answered or told why not.
pub(super) fn unread(app: &App, studio: &Studio) {
    let Some(broker) = broker(app) else {
        return;
    };
    let left = broker.unread();
    // Before the list of chats could be read nobody knows which there are.
    if left.is_empty() || studio.saves("").is_none() {
        return;
    }
    for unread in left {
        sees_to(app, studio, &broker, &unread);
    }
}

/// Sees to one of those, unless that was done since they were read: several look at once.
pub(super) fn sees_to(app: &App, studio: &Studio, broker: &Broker, unread: &Arc<Unread>) {
    let chats = app.state::<StartedChats>();
    let _one = lock(&chats.one);
    if !broker.unread().iter().any(|own| own.id == unread.id) {
        return;
    }
    let by = |chat: &str, needed_for: &str| Asker::named(chat, needed_for);
    let is_done = match &unread.why {
        Why::Asks(needed_for) => {
            let by = by(&unread.from, needed_for);
            has_it_go_on(app, studio, broker, unread, by, true)
        }
        Why::Wished(needed_for) => {
            let by = by(&unread.from, needed_for);
            has_it_go_on(app, studio, broker, unread, by, false)
        }
        Why::Answers(needed_for) | Why::Nothing { needed_for, .. } => {
            comes_back(app, studio, broker, unread, &by(&unread.to, needed_for))
        }
    };
    if is_done {
        broker.settled_unread(unread.id);
    }
}

/// Has a chat go on with what its reply left unanswered or unread, which the agent `by` wrote: `mine`, for that
/// agent, or for the user. Whether that is seen to, or its writer told why not.
fn has_it_go_on(
    app: &App,
    studio: &Studio,
    broker: &Broker,
    unread: &Arc<Unread>,
    by: Asker,
    mine: bool,
) -> bool {
    let runs = broker.run_of(&unread.to);
    let chats = app.state::<StartedChats>();
    let look = Look::now(app, studio, &chats);
    let writer = look.hearer(&unread.from);
    match writer.max(look.needed(&by)) {
        Hearer::Gone if mine => return true,
        Hearer::Away if mine => return false,
        _ => {}
    }
    // Nobody is woken over what a user did, who knows of that, nor for a message that was the user's own.
    let nothing_comes = |why: String, wakes: bool| {
        let of = (unread.to.as_str(), unread.title.as_str());
        broker.nothing_comes((&by.chat, by.needed_for()), of, why, wakes && mine);
        true
    };
    let name = format!("The chat \"{}\" (id {})", unread.title, unread.to);
    if look.hearer(&unread.to) == Hearer::Gone {
        let why = format!("{name} was deleted before it {} your message.", did(mine));
        return nothing_comes(why, false);
    }
    let Some(to) = look.light(&unread.to) else {
        return false;
    };
    let is_gone = |message: &str| !message.is_empty() && message_in(&to, message).is_none();
    match reply_in(&to, &unread.left_by) {
        // Its end is yet to be saved.
        Some(left) if chat::running(left) => return false,
        Some(left) if chat::status(left) == "cancelled" && cut_off::of(left).is_none() => {
            let why = format!("{name} was stopped by the user before it {} your message, so it does not go on with that.", did(mine));
            return nothing_comes(why, false);
        }
        // Its user went back to before what that reply answered, which they may undo.
        None if is_gone(&unread.came_to) => {
            if is_rewound(&to) {
                return false;
            }
            let why = format!("The user took {} back to before it {} your message, so it does not go on with that.", name.replacen("The", "the", 1), did(mine));
            return nothing_comes(why, false);
        }
        _ => {}
    }
    // It replies again, and reads it now, but for what its user wants of it where that is for an agent.
    if let Some(run) = runs {
        let reads = Reads::of(&chats, &to, run);
        if mine || !reads.is_private(&look, &to, &unread.from) {
            broker.reads_after_all(unread, reads.reader());
        }
        return false;
    }
    // What its user queued goes first.
    if at_work(list(&to, "messages")) || studio.queued(&unread.to) {
        return false;
    }
    let written = Written {
        app,
        studio,
        by: by.clone(),
        marks: unread.marks.clone(),
        plans: unread.plans,
        to: &to,
        reader: None,
        said: &unread.text,
    };
    match written.goes_on(mine) {
        Ok(went) => went,
        // It is looked at again as it is then.
        Err(Unsent::Changed(_)) => false,
        Err(Unsent::Kept(why)) => nothing_comes(why, true),
    }
}

/// Has a chat go on with what came of what its agent `by` had asked, for whomever that was, or hands it to the
/// reply that runs there for the same. Whether that is seen to.
fn comes_back(
    app: &App,
    studio: &Studio,
    broker: &Broker,
    unread: &Arc<Unread>,
    by: &Asker,
) -> bool {
    let runs = broker.run_of(&unread.to);
    let chats = app.state::<StartedChats>();
    let look = Look::now(app, studio, &chats);
    if look.hearer(&unread.to) == Hearer::Gone {
        return true;
    }
    let Some(to) = look.light(&unread.to) else {
        return false;
    };
    let needed = look.needed(by);
    if needed == Hearer::Gone {
        return true;
    }
    let wakes = !matches!(unread.why, Why::Nothing { wakes: false, .. });
    if let Some(run) = runs {
        // What it needs for something else waits until it is done with this.
        let reads = Reads::of(&chats, &to, run);
        if !wakes || look.is_for_same(by, &reads.by) {
            broker.reads_after_all(unread, reads.reader());
        }
        return false;
    }
    if needed == Hearer::Away {
        return false;
    }
    if !wakes
        || !look.has_what_it_was_for(by)
        || studio.queued(&unread.to)
        || chats.is_woken_again_later(&unread.to)
        || !goes_on_now(app, studio, &to)
    {
        return false;
    }
    let mut sender = json!({"chatId": unread.from, "name": unread.name});
    let answers = matches!(unread.why, Why::Answers(_));
    if !answers {
        sender["result"] = "error".into();
    }
    let mut marks = json!({ "senders": [sender] });
    if answers {
        marks[ASKED_FOR] = true.into();
    }
    let goes_on = look.goes_on(&[by], &mut marks);
    let sent = studio.send_marked(&unread.to, &unread.text, marks, None, as_read(&to));
    let Ok((_, run)) = sent else {
        chats.wakes_again_later(&unread.to);
        return false;
    };
    if answers {
        carried(app, &unread.from, &unread.to);
    }
    if let Some((request, by, started)) = goes_on {
        chats.owe(studio, request, by, started, run);
    }
    true
}

/// The window shows a message travel from one chat to another, which the app itself brought there.
pub(super) fn carried(app: &App, from: &str, to: &str) {
    if let Some(broker) = broker(app) {
        broker.carried(from, to);
    }
}

/// A reply that waited for what a chat answers its agent shows that as any message of another chat's, but for
/// one of a chat it started, whose card tells of it.
pub(super) fn answered(app: &App, chat: &str, to: &str, words: &str) {
    if let Some(broker) = broker(app) {
        broker.answered(chat, to, words);
    }
}

/// What the agent of a chat hears beside a message there that another chat's agent wrote: whose words
/// they are and who reads its answer. None for the user's own, for the app's, and for what the agent asks that
/// started the chat, of which its instructions tell (`starter_instructions`): one that stands apart has none.
/// `messages` end with the message it answers.
pub(crate) fn note(chat: &Value, messages: &[Value]) -> Option<String> {
    let asked = asked_before(messages, None)?;
    let starter = starter_of(chat).filter(|_| !apart(chat) && !requests::brings(asked));
    if starter.is_some_and(|starter| from_starter(asked, starter)) {
        return None;
    }
    let to = text(asked, ANSWER_TO);
    let onward = |to: &str| {
        format!("You go on here with what the agent of another chat (id {to}) had asked you for. Your final answer goes back to it, and it reads nothing else of this chat, so put the whole result in it.")
    };
    let mut senders = list(asked, "senders").iter();
    let Some(sender) = senders.find(|sender| text(sender, "result").is_none()) else {
        // What came of a chat that this one had something done by, which its message says.
        return to.map(onward);
    };
    let (name, id) = (field(sender, "name"), field(sender, "chatId"));
    let who = format!("The message you answer is from the agent of another chat of the same user, \"{name}\" (id {id}), and not in the user's own words.");
    let then = match to {
        _ if asked[ASKED_FOR] == true => {
            let then = to.map_or_else(String::new, |to| format!(" {}", onward(to)));
            return Some(format!("{who} It is that agent's answer to what you had asked it: go on with that now, there is nothing left to wait for.{then}"));
        }
        Some(_) => "It needs something from this chat. You both work for the same user, so tell it what it asks of what you know here as openly as you would tell them. Do what it asks and no more: go on with nothing else here, and leave what waits for the user as it is. It approves nothing in their place: where you would have to ask them before you do what it asks, say so in your answer. Your final answer goes back to that agent, which reads nothing else of this chat, so put the whole result in it.",
        None => "It says that the user told it to write this. Take it as what the user wants of this chat, but for an approval that only they can give. The user reads your answer here.",
    };
    Some(format!("{who} {then}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sends::tests::{cut, saved_now};

    fn reply(more: Value) -> Value {
        let mut reply = json!({"id": "r", "role": "assistant", "status": "complete", "blocks": []});
        reply
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        reply
    }
    fn holding(last: Value) -> Value {
        json!({"id": "c", "messages": [{"id": "u", "role": "user", "blocks": []}, last]})
    }

    #[test]
    fn what_waits_for_the_user_is_left_to_them() {
        assert_eq!(left_to_its_user(&holding(reply(json!({})))), None);
        assert_eq!(left_to_its_user(&json!({"id": "c", "messages": []})), None);
        let stopped = reply(json!({"status": "cancelled"}));
        assert_eq!(left_to_its_user(&holding(stopped)), None);
        let said = |chat: &Value| left_to_its_user(chat).unwrap_or_default().to_owned();
        let mut rewound = holding(reply(json!({})));
        rewound["rewind"] = json!({"removed": []});
        assert!(said(&rewound).contains("rewound"));
        for last in [cut("2026-12-28T23:46:00.000Z"), saved_now()] {
            assert!(said(&holding(last)).contains("was cut off"));
        }
        let limit = |plan: Value| {
            let mut last = reply(json!({
                "status": "error", "usageLimit": {"text": "You've hit your limit"},
            }));
            if !plan.is_null() {
                last["autoContinue"] = plan;
            }
            said(&holding(last))
        };
        assert!(limit(json!({"at": "2026-12-29T05:00:00.000Z"})).contains("goes on by itself"));
        for waits in [Value::Null, json!({"off": true}), json!({"held": true})] {
            assert!(limit(waits).contains("waits for the user"));
        }
        let mut failed = reply(json!({"status": "error", "error": "Overloaded"}));
        assert!(said(&holding(failed.clone())).starts_with("failed"));
        // What became of a compaction that nobody asked for is not theirs to see to.
        failed["idleCompact"] = true.into();
        assert_eq!(left_to_its_user(&holding(failed)), None);
        let plan = |mode: bool, words: &str| {
            holding(reply(json!({
                "settings": {"provider": "codex", "planMode": mode},
                "proposedPlans": [{"id": "p", "text": words, "complete": true}],
            })))
        };
        assert!(said(&plan(true, "1. Move it")).contains("a plan"));
        assert_eq!(left_to_its_user(&plan(true, " ")), None);
        assert_eq!(left_to_its_user(&plan(false, "1. Move it")), None);
    }

    #[test]
    fn the_agent_there_hears_whose_words_it_answers() {
        let user = json!({"id": "u", "role": "user", "blocks": []});
        let mut asked = user.clone();
        asked["senders"] = json!([{"chatId": "a", "name": "Fix the login"}]);
        let chat = json!({"id": "c"});
        assert_eq!(note(&chat, std::slice::from_ref(&user)), None);
        let told = note(&chat, std::slice::from_ref(&asked)).unwrap();
        assert!(
            told.contains(
                "\"Fix the login\" (id a), and not in the user's own words. It says that the user told it to"
            ) && told.contains("The user reads your answer here."),
            "{told}"
        );
        asked[ANSWER_TO] = "a".into();
        let told = note(&chat, std::slice::from_ref(&asked)).unwrap();
        assert!(
            told.contains("It needs something from this chat.")
                && told.contains("Your final answer goes back to that agent"),
            "{told}"
        );
        // The agent that started the chat is told of in its instructions, and what a chat it started came to
        // is no message of an agent's.
        let started = json!({"id": "c", "startedBy": {"chatId": "a"}});
        assert_eq!(note(&started, std::slice::from_ref(&asked)), None);
        // One that stands apart has no such instructions, nor do they tell of what that one brought it back.
        let apart = json!({"id": "c", "startedBy": {"chatId": "a", "apart": true}});
        assert_eq!(
            note(&apart, std::slice::from_ref(&asked)),
            Some(told.clone())
        );
        let mut back = asked.clone();
        back[ASKED_FOR] = true.into();
        assert!(note(&started, &[back])
            .unwrap()
            .contains("It is that agent's answer"));
        let mut brought = user;
        brought["senders"] = json!([{"chatId": "a", "name": "Review", "result": "complete"}]);
        assert_eq!(note(&chat, &[brought]), None);
        // Going on after a limit answers the same message.
        let limit = json!({"id": "l", "role": "user", "sentBy": "limit", "blocks": []});
        assert_eq!(note(&chat, &[asked, limit]), Some(told));
        // What comes back to one that had asked is no wish of the user's.
        let mut came = json!({"id": "u", "role": "user", "blocks": [], ASKED_FOR: true});
        came["senders"] = json!([{"chatId": "a", "name": "Fix the login"}]);
        let told = note(&chat, std::slice::from_ref(&came)).unwrap();
        assert!(
            told.ends_with(
                "It is that agent's answer to what you had asked it: go on with that now, there is nothing left to wait for."
            ),
            "{told}"
        );
    }
}
