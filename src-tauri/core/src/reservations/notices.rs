//! What Agent Studio tells the agents of replying chats at once: that the computer restarts, or does
//! not after all (restart.rs), and that a command of theirs waited for PowerShell, which does not start
//! (powershell.rs). Each agent of the chat reads it with its next tool call, a sub-agent too, which its
//! chat's own agent may wait for; and a Codex chat's own at once, as a message to its turn, since the
//! hook that would hand it over runs in PowerShell.
use super::{Broker, Message, State, Taken};
use crate::restart::NOTICE;
use std::time::Instant;

/// What such a message is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Urgent {
    PowerShell,
    Restart,
    /// The restart was called off.
    Stays,
}

impl Broker {
    /// Whether a measurement holds the computer now: its window is open.
    pub fn measures(&self) -> bool {
        let state = self.lock();
        let first = state.queue.first();
        first.is_some_and(|first| first.opened.is_some())
    }

    /// Whether the chat replies on this computer.
    pub fn replies(&self, chat: &str) -> bool {
        replies(&self.lock(), chat)
    }

    /// The reply the chat runs on this computer, while it does.
    pub fn run_of(&self, chat: &str) -> Option<String> {
        let state = self.lock();
        let mut runs = state.runs.iter();
        let own = runs.find(|(_, run)| run.conversation == chat);
        own.map(|(id, _)| id.clone())
    }

    /// The same with when it took up a turn its CLI had begun by itself, where it did.
    pub fn reply_of(&self, chat: &str) -> Option<(String, Option<Instant>)> {
        let state = self.lock();
        let mut runs = state.runs.iter();
        let own = runs.find(|(_, run)| run.conversation == chat);
        own.map(|(id, run)| (id.clone(), run.took_up))
    }

    /// The reply `run` takes up a turn its chat's CLI began by itself a moment ago.
    pub fn takes_up(&self, run: &str) {
        if let Some(run) = self.lock().runs.get_mut(run) {
            run.took_up = Some(Instant::now());
        }
    }

    /// Whether `run` is the reply the chat runs, or one whose work that took over.
    pub fn is_of_reply(&self, chat: &str, run: &str) -> bool {
        let state = self.lock();
        let mut runs = state.runs.iter();
        runs.any(|(id, own)| {
            own.conversation == chat && (id == run || own.before.iter().any(|own| own == run))
        })
    }

    /// Whether the chat's own agent waits for one of these processes, each by when it `began` in milliseconds
    /// since 1970, and nothing of its reply does anything else: each call that runs in the foreground began
    /// right before one of them, which no other has, and its own is among those. A process says nothing of
    /// the call it is of, so where any call is left without one the chat is at work.
    pub fn waits_only_for(&self, chat: &str, began: &[u64]) -> bool {
        /// How long a call takes to have its process, as a shell of its own in between does.
        const TAKES: u64 = 15_000;
        /// How long after it began a call may be reported.
        const REPORTED: u64 = 5_000;
        let now = super::epoch_ms();
        let state = self.lock();
        let runs = state.runs.values().filter(|run| run.conversation == chat);
        let calls = runs.flat_map(|run| run.calls.values());
        let calls = calls.filter(|call| !call.background && !call.monitor);
        let mut calls: Vec<(u64, bool)> = calls
            .map(|call| {
                let at = now.saturating_sub(super::ms(call.begun.elapsed()));
                (at, call.agent.is_none())
            })
            .collect();
        // Each takes the first that is left of those it may have, in the order they began.
        calls.sort_unstable();
        let mut left = began.to_vec();
        left.sort_unstable();
        for (at, _) in &calls {
            let own = at.saturating_sub(REPORTED)..=at + TAKES;
            let Some(first) = left.iter().position(|began| own.contains(began)) else {
                return false;
            };
            left.remove(first);
        }
        calls.iter().any(|(_, is_its)| *is_its)
    }

    /// Whether a reply of the chat reads what Agent Studio tells it: one of Claude's or Codex's with
    /// tools.
    pub fn is_told(&self, chat: &str) -> bool {
        let state = self.lock();
        let mut readers = state.readers.values();
        readers.any(|reader| reader.conversation == chat)
    }

    /// Tells the agents of a replying chat something. `says` is what its reply shows of it, where that
    /// is less than they read. Answers when it did, by which that can be taken back.
    pub fn notify(&self, chat: &str, text: &str, says: Option<&str>) -> Option<Instant> {
        self.tell_now(chat, text, says, Urgent::PowerShell)
    }

    /// Takes back what a chat was told by `notify` at that moment, where none of its agents read it yet.
    pub fn take_back(&self, chat: &str, at: Instant) {
        let mut state = self.lock();
        state.messages.retain(|message| {
            let is_it = message.to == chat && message.urgent.is_some() && message.came == at;
            !is_it || message.own_heard || !message.read_by.is_empty()
        });
    }

    /// Tells the agents of a replying chat that the computer restarts, each once for as long as the chat
    /// replies. Returns whether they are there to read it: a reply that only begins is told once its CLI
    /// runs.
    pub fn tell_restart(&self, chat: &str, text: &str) -> bool {
        let is_told = {
            let state = self.lock();
            let mut messages = state.messages.iter();
            messages.any(|own| own.to == chat && own.urgent == Some(Urgent::Restart))
        };
        is_told
            || self
                .tell_now(chat, text, Some(NOTICE), Urgent::Restart)
                .is_some()
    }

    fn tell_now(
        &self,
        chat: &str,
        text: &str,
        says: Option<&str>,
        about: Urgent,
    ) -> Option<Instant> {
        let at = {
            let mut state = self.lock();
            if !replies(&state, chat) {
                return None;
            }
            let message = Message {
                says: says.map(str::to_owned),
                urgent: Some(about),
                ..Message::notice(chat, text.into())
            };
            let at = message.came;
            state.messages.push(message);
            at
        };
        self.version.send_modify(|version| *version += 1);
        Some(at)
    }

    /// Whether the own agent of the reply `run` ends it for a restart of the computer: it read that
    /// one comes, and not that it does not after all, of that one or a later.
    pub fn ends_for_restart(&self, run: &str) -> bool {
        let state = self.lock();
        let heard = |about| state.heard.get(&(about, run.to_owned())).copied();
        let stays = heard(Urgent::Stays);
        heard(Urgent::Restart).is_some_and(|comes| stays.is_none_or(|stays| comes > stays))
    }

    /// The computer restarts no more: whoever has yet to read of it never does. The agents that have hear
    /// `text`, which their reply shows as `says`, and with a sub-agent its chat's own.
    pub fn restart_over(&self, text: &str, says: &str) {
        {
            let mut state = self.lock();
            let messages = std::mem::take(&mut state.messages);
            let (over, rest): (Vec<_>, Vec<_>) = messages
                .into_iter()
                .partition(|message| message.urgent == Some(Urgent::Restart));
            state.messages = rest;
            for message in over {
                let read = message.own_heard || !message.read_by.is_empty();
                if read && replies(&state, &message.to) {
                    state.messages.push(Message {
                        says: Some(says.into()),
                        urgent: Some(Urgent::Stays),
                        among: Some(message.read_by),
                        ..Message::notice(&message.to, text.into())
                    });
                }
            }
        }
        self.version.send_modify(|version| *version += 1);
    }

    /// The computer is to restart again: what was left to read of the last time is no longer so.
    pub fn restart_again(&self) {
        let mut state = self.lock();
        state.restarts += 1;
        let about = [Urgent::Restart, Urgent::Stays];
        state
            .messages
            .retain(|message| !message.urgent.is_some_and(|own| about.contains(&own)));
    }

    /// What became of the reply `run`, which had read of a restart, is settled.
    pub fn forget_restart(&self, run: &str) {
        self.lock().heard.retain(|(_, own), _| own != run);
    }

    /// The chat's own agent reads what it was handed, from when it knows what that said of a restart: until
    /// its CLI took it, it had not heard of that. Returns the text.
    pub(super) fn heard(&self, chat: &str, taken: Taken) -> String {
        // Of the restart it was told of, though its CLI may take it once another is on its way.
        let mut state = self.lock();
        let State { runs, heard, .. } = &mut *state;
        let own = runs.iter().filter(|(_, run)| run.conversation == chat);
        for (run, _) in own {
            for about in &taken.heard {
                let last = heard.entry((*about, run.clone())).or_default();
                *last = taken.restart.max(*last);
            }
        }
        taken.text
    }

    /// Codex did not take what its chat's own agent was handed at once: all of it waits as before, in its
    /// place among what came since.
    pub(super) fn refused(&self, chat: &str, taken: Taken) {
        let snapshot = {
            let mut state = self.lock();
            let is_of_this = taken.restart == state.restarts;
            let messages = &mut state.messages;
            for own in taken.messages {
                let is_it = |other: &&mut Message| {
                    (&other.to, &other.text, other.came) == (&own.to, &own.text, own.came)
                };
                match messages.iter_mut().find(is_it) {
                    // It stayed for the other agents of its chat.
                    Some(there) => there.own_heard = own.own_heard,
                    // One of a restart that was called off meanwhile is nothing to hear of any more, nor
                    // that it was.
                    None if own.urgent.is_some() && !is_of_this => {}
                    None if own.urgent.is_some() => {
                        let stays = messages.iter_mut().filter(|other| {
                            other.to == chat && other.urgent == Some(Urgent::Stays)
                        });
                        stays.for_each(|other| other.own_heard = true);
                    }
                    None => messages.push(Message { shown: true, ..own }),
                }
            }
            messages.sort_by_key(|own| own.came);
            self.view(&state)
        };
        // The window shows that a chat's message waits again.
        self.publish(snapshot);
    }

    /// Whether something waits that the chat's own agent is to read at once, of what came `since`.
    pub(super) fn presses(&self, chat: &str, since: Option<Instant>) -> bool {
        let state = self.lock();
        let mut messages = state.messages.iter();
        messages.any(|message| {
            message.urgent.is_some()
                && message.reaches(chat.into(), false)
                && since.is_none_or(|since| message.came > since)
        })
    }
}

/// A reply of `chat` begins as `run`. One that takes over another of its chat goes on as the agent that
/// read what that one had. Returns those it follows so.
pub(super) fn takes_on(state: &mut State, chat: &str, run: &str) -> Vec<String> {
    let State { runs, heard, .. } = state;
    let mut before = vec![];
    for (id, own) in runs.iter() {
        if id != run && own.conversation == chat {
            before.push(id.clone());
            before.extend(own.before.iter().cloned());
        }
    }
    let read = heard.iter().filter(|((_, own), _)| before.contains(own));
    let read: Vec<_> = read
        .map(|((about, _), of)| ((*about, run.to_owned()), *of))
        .collect();
    for (own, of) in read {
        let last = heard.entry(own).or_default();
        *last = of.max(*last);
    }
    before
}

pub(super) fn replies(state: &State, chat: &str) -> bool {
    state.runs.values().any(|run| run.conversation == chat)
}

#[cfg(test)]
mod tests {
    use super::super::Asker;
    use super::*;
    use std::sync::Arc;

    const CHAT: &str = "chat";

    /// A chat that replies as the run "run", which tools reach.
    fn broker() -> Arc<Broker> {
        let broker = Broker::new(
            Box::new(|_| {}),
            Box::new(|_| None),
            Box::new(Vec::new),
            None,
        );
        broker.run_started("run", CHAT);
        broker.attach("run", CHAT, None);
        broker
    }

    fn helper(agent: &str) -> Asker<'_> {
        Asker {
            chat: CHAT,
            agent: Some(agent),
        }
    }

    #[test]
    fn every_agent_of_a_chat_reads_it_once_whoever_comes_first() {
        let broker = broker();
        assert!(
            !broker.tell_restart("another", "Save."),
            "it does not reply"
        );
        assert!(broker.tell_restart(CHAT, "Save.") && broker.tell_restart(CHAT, "Save."));
        let read = Some("Agent Studio: Save.".to_owned());
        assert_eq!(broker.deliver(helper("one")), read);
        assert!(!broker.ends_for_restart("run"), "only its helper read it");
        assert_eq!(broker.deliver(CHAT), read);
        assert!(broker.ends_for_restart("run"));
        // One that began to work since hears of it after the chat's own did.
        assert_eq!(broker.deliver(helper("two")), read);
        for asker in [CHAT.into(), helper("one"), helper("two")] {
            assert_eq!(broker.deliver(asker), None);
        }
        assert!(!broker.presses(CHAT, None));
        // The chat's next reply knows nothing of it.
        broker.run_ended("run");
        broker.run_started("next", CHAT);
        assert_eq!(broker.deliver(CHAT), None);
        assert!(!broker.ends_for_restart("next"));
    }

    #[test]
    fn whoever_read_of_a_restart_hears_that_it_does_not_come() {
        let broker = broker();
        broker.run_started("other", "other");
        broker.tell_restart(CHAT, "Save.");
        broker.tell_restart("other", "Save.");
        broker.deliver(helper("one"));
        broker.restart_over("Go on.", "Called off.");
        // Its chat's own agent waits for that one, and hears of it with it.
        let read = Some("Agent Studio: Go on.".to_owned());
        assert_eq!(broker.deliver(helper("one")), read);
        assert_eq!(broker.deliver(helper("two")), None);
        assert_eq!(broker.deliver(CHAT), read);
        assert!(!broker.ends_for_restart("run"));
        // Nobody there had read of any.
        assert_eq!(broker.deliver("other"), None);
        // Another one is told of anew, though it had read both.
        broker.restart_again();
        assert!(broker.tell_restart(CHAT, "Save."));
        assert!(broker.deliver(CHAT).is_some() && broker.ends_for_restart("run"));
        broker.forget_restart("run");
        assert!(!broker.ends_for_restart("run"));
    }

    #[test]
    fn a_reply_that_takes_over_goes_on_as_the_agent_that_read_it() {
        let broker = broker();
        broker.tell_restart(CHAT, "Save.");
        broker.deliver(CHAT);
        broker.run_started("next", CHAT);
        broker.run_ended("run");
        assert!(broker.ends_for_restart("next"));
        assert_eq!(broker.deliver(CHAT), None);
        assert_eq!(broker.run_of(CHAT).as_deref(), Some("next"));
    }

    #[test]
    fn what_its_cli_did_not_take_was_never_read() {
        let broker = broker();
        broker.tell_restart(CHAT, "Save.");
        let mut mail = super::super::tools::Session::new(broker.clone(), CHAT, "run").mail();
        let mut handed = mail.handed();
        assert!(mail.presses());
        // Until Codex took it, its agent heard nothing.
        handed.sent(1, mail.hand().unwrap());
        assert!(!mail.presses() && !broker.ends_for_restart("run"));
        // Codex refused it: its hook hands it over with its next call instead, or its next turn takes it.
        handed.answered(1, false, &mut mail);
        assert!(!mail.presses() && broker.presses(CHAT, None));
        assert!(!broker.ends_for_restart("run"));
        mail.turns();
        assert!(mail.presses());
        handed.sent(2, mail.hand().unwrap());
        handed.answered(2, true, &mut mail);
        drop(handed);
        assert!(!mail.presses() && broker.ends_for_restart("run"));
        // One that its turn ended before.
        broker.notify(CHAT, "Stopped.", None);
        let mut handed = mail.handed();
        handed.sent(3, mail.hand().unwrap());
        drop(handed);
        assert_eq!(
            broker.deliver(CHAT).as_deref(),
            Some("Agent Studio: Stopped.")
        );
        assert!(broker.ends_for_restart("run"), "that one was taken");
    }

    #[test]
    fn a_chat_s_message_taken_along_waits_again_where_its_cli_took_neither() {
        let broker = broker();
        broker.run_started("theirs", "other");
        broker.attach("theirs", "other", None);
        broker
            .message("other", CHAT, "Is the port free?", false)
            .unwrap();
        broker.tell_restart(CHAT, "Save.");
        let mut mail = super::super::tools::Session::new(broker.clone(), CHAT, "run").mail();
        let mut handed = mail.handed();
        let taken = mail.hand().unwrap();
        assert!(taken.text.contains("Is the port free?") && taken.text.contains("Save."));
        assert!(broker.snapshot().messages.is_empty());
        handed.sent(1, taken);
        // Another comes meanwhile, which presses though that one was refused.
        broker.notify(CHAT, "Stopped.", None);
        handed.answered(1, false, &mut mail);
        assert!(mail.presses());
        // Its row in the sidebar says so, and its agent reads all with its next call, once and in the order
        // they came.
        assert_eq!(broker.snapshot().messages.len(), 1);
        let read = broker.deliver(CHAT).unwrap();
        let at = |words: &str| {
            read.find(words)
                .unwrap_or_else(|| panic!("{words}: {read}"))
        };
        assert!(at("Is the port free?") < at("Save.") && at("Save.") < at("Stopped."));
        assert_eq!(broker.deliver(CHAT), None);
        assert!(broker.ends_for_restart("run") && broker.snapshot().messages.is_empty());
    }

    #[test]
    fn a_restart_called_off_before_its_cli_refused_the_notice_is_nothing_it_heard_of() {
        let broker = broker();
        broker.tell_restart(CHAT, "Save.");
        broker.deliver(helper("one"));
        let mut mail = super::super::tools::Session::new(broker.clone(), CHAT, "run").mail();
        let mut handed = mail.handed();
        handed.sent(1, mail.hand().unwrap());
        broker.restart_over("It stays on.", "Called off.");
        handed.answered(1, false, &mut mail);
        assert!(
            !broker.ends_for_restart("run"),
            "a reply that ends does so by itself"
        );
        assert_eq!(broker.deliver(CHAT), None);
        assert!(!mail.presses());
        // The sub-agent that had read of it hears that it does not come.
        assert_eq!(
            broker.deliver(helper("one")).as_deref(),
            Some("Agent Studio: It stays on.")
        );
    }

    #[test]
    fn a_turn_that_ends_before_it_takes_that_the_computer_stays_ended_for_the_restart() {
        let broker = broker();
        broker.tell_restart(CHAT, "Save.");
        broker.deliver(CHAT).unwrap();
        broker.restart_over("It stays on.", "Called off.");
        let mail = super::super::tools::Session::new(broker.clone(), CHAT, "run").mail();
        let mut handed = mail.handed();
        handed.sent(1, mail.hand().unwrap());
        // Nobody may count it as one that works on, for which its chat would never go on.
        assert!(broker.ends_for_restart("run"));
        drop(handed);
        assert!(broker.ends_for_restart("run"));
        assert!(broker.deliver(CHAT).unwrap().contains("It stays on."));
        assert!(!broker.ends_for_restart("run"));
    }

    #[test]
    fn what_a_turn_takes_late_is_nothing_of_the_restart_after_it() {
        let broker = broker();
        broker.tell_restart(CHAT, "Save.");
        broker.deliver(CHAT).unwrap();
        broker.restart_over("It stays on.", "Called off.");
        let mut mail = super::super::tools::Session::new(broker.clone(), CHAT, "run").mail();
        let mut handed = mail.handed();
        handed.sent(1, mail.hand().unwrap());
        // Another begins before its turn took that the first was called off.
        broker.restart_again();
        broker.tell_restart(CHAT, "Save again.");
        handed.sent(2, mail.hand().unwrap());
        // It knows by then that the first does not come, and has yet to hear of the second.
        handed.answered(1, true, &mut mail);
        assert!(!broker.ends_for_restart("run"));
        handed.answered(2, true, &mut mail);
        assert!(
            broker.ends_for_restart("run"),
            "it ends its reply for that one"
        );
    }

    #[test]
    fn what_did_not_happen_is_taken_back_where_nobody_read_it() {
        let broker = broker();
        let at = broker.notify(CHAT, "Stopped.", None).unwrap();
        broker.take_back(CHAT, at);
        assert_eq!(broker.deliver(CHAT), None);
        let at = broker.notify(CHAT, "Stopped.", None).unwrap();
        broker.deliver(helper("one"));
        broker.take_back(CHAT, at);
        assert!(broker.deliver(CHAT).is_some());
        // Another of the same words, which came to pass, stays.
        broker.notify(CHAT, "Stopped.", None);
        std::thread::sleep(std::time::Duration::from_millis(2));
        let at = broker.notify(CHAT, "Stopped.", None).unwrap();
        broker.take_back(CHAT, at);
        assert!(broker.deliver(CHAT).is_some());
        assert_eq!(broker.notify("another", "Stopped.", None), None);
    }

    #[test]
    fn a_chat_is_held_up_only_where_all_it_runs_waits() {
        let broker = broker();
        let call = |id: &str| crate::reservations::tests::command(id, "powershell -File test.ps1");
        let now = crate::reservations::epoch_ms;
        assert!(!broker.waits_only_for(CHAT, &[now()]), "it runs nothing");
        let (began, _) = call("own");
        broker.tool("run", &began);
        assert!(broker.waits_only_for(CHAT, &[now()]));
        // Another that began with it needs one of its own to wait for.
        let (beside, done) = call("beside");
        broker.tool("run", &beside);
        assert!(!broker.waits_only_for(CHAT, &[now()]));
        assert!(broker.waits_only_for(CHAT, &[now(), now()]));
        broker.tool("run", &done);
        // One that began long after it or before is another's, as a Monitor's.
        assert!(!broker.waits_only_for(CHAT, &[now() + 60_000]));
        assert!(!broker.waits_only_for(CHAT, &[now() - 60_000]));
        // A sub-agent of it that still works is no reason to end it, and one that waits as well is.
        let (helps, _) = call("helps");
        broker.tool("run", &helps);
        let mut state = broker.lock();
        let calls = &mut state.runs.get_mut("run").unwrap().calls;
        let helps = calls.get_mut(&helps.id).unwrap();
        helps.agent = Some("helper".into());
        helps.begun -= std::time::Duration::from_secs(60);
        drop(state);
        assert!(!broker.waits_only_for(CHAT, &[now()]));
        assert!(broker.waits_only_for(CHAT, &[now(), now() - 59_000]));
        // Where only that one waits the chat's own agent may be at work.
        let (_, ended) = call("own");
        broker.tool("run", &ended);
        assert!(!broker.waits_only_for(CHAT, &[now() - 59_000]));
    }
}
