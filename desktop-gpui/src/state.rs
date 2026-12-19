use super::*;
use crate::engine::{Answer, Catalog, bytes};
use std::collections::VecDeque;

#[derive(Clone)]
pub(super) struct Exchange {
    pub prompt: SharedString,
    pub reply: SharedString,
    pub steps: [String; 3],
    pub page: bool,
    pub recorded: Option<SharedString>,
    pub model: usize,
    pub opened: u8,
    pub stopped: bool,
    pub elapsed: f32,
}
impl Exchange {
    pub fn fixed(prompt: impl Into<SharedString>, answer: Answer, model: usize) -> Self {
        Self {
            prompt: prompt.into(),
            reply: answer.body.into(),
            steps: answer.steps,
            page: answer.page,
            model,
            recorded: None,
            opened: 0,
            stopped: false,
            elapsed: 0.,
        }
    }
}
pub(super) struct Run {
    pub answer: Answer,
    pub start: Instant,
    pub stage: usize,
    pub rate: f32,
}
impl Run {
    // Reveal complete code points even for multibyte file names.
    fn prefix(&self, elapsed: f32) -> (usize, usize) {
        let age = elapsed * self.rate;
        let stage = if age < 0.65 {
            0
        } else if age < 1.45 {
            1
        } else if age < 2.3 {
            2
        } else {
            3
        };
        let n = ((age - 2.3) * 128.) as usize;
        (
            stage,
            self.answer
                .body
                .floor_char_boundary(n.min(self.answer.body.len())),
        )
    }
}
pub(super) struct Chat {
    pub title: String,
    pub turns: Vec<Exchange>,
    pub scroll: ListState,
    pub reader: scroll::Reader,
    pub bar: scroll::Bar,
    pub draft: String,
    pub run: Option<Run>,
    pub queue: VecDeque<String>,
    pub pinned: bool,
    pub archived: bool,
    pub model: usize,
    pub plan: bool,
    pub fast: bool,
    pub effort: usize,
    pub page: Option<usize>,
    pub source: bool,
}
impl Chat {
    pub fn new(label: impl Into<String>, model: usize, turns: Vec<Exchange>) -> Self {
        // The tail belongs to the list itself. A bottom anchor preserves the
        // exact scroll extent instead of summing a partial prefix of measured
        // fractional rows after the user jumps back to the latest message.
        // The browser instead uses the first visible row to estimate the
        // scroll range. A bottom anchor has no such row until it is moved.
        let alignment = if cfg!(target_family = "wasm") {
            ListAlignment::Top
        } else {
            ListAlignment::Bottom
        };
        let scroll = ListState::new(turns.len(), alignment, px(360.));
        // The desktop can measure the complete list up front. On the single
        // browser thread, size the scrollbar from a sample after first layout.
        #[cfg(not(target_family = "wasm"))]
        let scroll = scroll.measure_all();
        scroll.set_follow_mode(FollowMode::Tail);
        Self {
            title: label.into(),
            turns,
            reader: scroll::Reader::new(scroll.clone()),
            bar: scroll::Bar::preview(scroll.clone()),
            scroll,
            draft: String::new(),
            run: None,
            queue: VecDeque::new(),
            pinned: false,
            archived: false,
            model,
            plan: false,
            fast: false,
            effort: 3,
            page: None,
            source: false,
        }
    }
    pub fn transcript(count: usize) -> Self {
        let scroll = ListState::new(count, ListAlignment::Top, px(380.));
        scroll.set_follow_mode(FollowMode::Tail);
        let reader = scroll::Reader::new(scroll.clone());
        let bar = scroll::Bar::conversation(scroll.clone(), reader.clone());
        Self {
            scroll,
            reader,
            bar,
            ..Self::new("", 0, Vec::new())
        }
    }
    pub fn begin(&mut self, prompt: String, inventory: &Catalog) {
        if self.run.is_some() {
            self.queue.push_back(prompt);
            return;
        }
        if self.turns.is_empty() {
            self.title = prompt.lines().next().unwrap_or("Conversation").into();
        }
        let answer = inventory.answer(&prompt, self.plan);
        let ix = self.turns.len();
        self.turns.push(Exchange {
            prompt: prompt.into(),
            reply: "".into(),
            steps: answer.steps.clone(),
            page: false,
            model: self.model,
            recorded: None,
            opened: 0,
            stopped: false,
            elapsed: 0.,
        });
        self.run = Some(Run {
            start: Instant::now(),
            stage: 0,
            answer,
            rate: if self.fast { 2.2 } else { 1. },
        });
        self.scroll.splice(ix..ix, 1);
        // Moving the bottom inset from the last turn changes both rows.
        self.scroll.remeasure_items(ix.saturating_sub(1)..ix + 1);
        self.scroll.set_follow_mode(FollowMode::Tail);
        self.archived = false;
    }
    pub fn replay_recording(turn: &Exchange) -> Self {
        let mut item = turn.clone();
        let answer = Answer {
            body: item.reply.to_string(),
            steps: [
                "Open recorded message".into(),
                "Read Markdown".into(),
                "Replay text".into(),
            ],
            page: false,
        };
        item.reply = "".into();
        item.opened = 0;
        item.elapsed = 0.;
        item.steps = answer.steps.clone();
        let mut c = Self::new(
            "Replay · ".to_owned() + item.prompt.lines().next().unwrap_or("Transcript"),
            item.model,
            vec![item],
        );
        c.run = Some(Run {
            answer,
            start: Instant::now(),
            stage: 0,
            rate: 1.,
        });
        c
    }
    pub fn stop(&mut self, inventory: &Catalog) {
        if self.run.take().is_some() {
            let last = self.turns.last_mut().unwrap();
            last.stopped = true;
            last.opened = 0;
            if last.reply.is_empty() {
                last.reply = "Stopped.".into();
            }
            self.scroll
                .remeasure_items(self.turns.len() - 1..self.turns.len());
            if let Some(next) = self.queue.pop_front() {
                self.begin(next, inventory);
            }
        }
    }
    pub fn tick(&mut self, inventory: &Catalog) {
        let Some(run) = &mut self.run else { return };
        let ix = self.turns.len() - 1;
        let turn = &mut self.turns[ix];
        turn.elapsed = run.start.elapsed().as_secs_f32();
        let (stage, len) = run.prefix(turn.elapsed);
        run.stage = stage;
        if turn.reply.len() != len {
            turn.reply = run.answer.body[..len].to_owned().into();
        }
        if len == run.answer.body.len() {
            turn.opened = 0;
            turn.page = run.answer.page;
            if turn.page {
                self.page = Some(ix);
                self.source = false;
            }
            self.run = None;
            if let Some(next) = self.queue.pop_front() {
                self.begin(next, inventory);
            }
        }
        self.scroll.remeasure_items(ix..ix + 1);
    }
}

pub(super) fn examples(c: &Catalog) -> Vec<Chat> {
    let first = "Can you chart the language breakdown of Agent Studio?";
    let mut map = Chat::new(
        "Map the Agent Studio codebase",
        0,
        vec![Exchange::fixed(first, c.answer(first, false), 0)],
    );
    map.pinned = true;
    let make = |title: &str, prompt: &str, i| {
        Chat::new(
            title,
            i,
            vec![Exchange::fixed(prompt, c.answer(prompt, false), i)],
        )
    };
    let mut history = make("Composer and drafts", "Find composer", 1);
    history.archived = true;
    let mut previous = make("Browser coverage", "Find tests/desktop", 2);
    previous.archived = true;
    let turns = c.entries.iter().enumerate().rev().map(|(ix, (path, size))| {
        let (parent, filename) = path.rsplit_once('/').unwrap();
        let text = format!(
            "`{path}` occupies **{}**. It ranks **{} of {}** by size.\n\nIts parent folder is `{parent}`.",
            bytes(*size), ix + 1, c.entries.len()
        );
        Exchange::fixed(
            format!("Where does {filename} rank?"),
            Answer {
                body: text,
                steps: ["Read file record".into(), "Compare sizes".into(), "Find rank".into()],
                page: false,
            },
            ix % 3,
        )
    }).collect();
    vec![
        map,
        make(
            "Moving chat to GPUI",
            "How would you approach a native migration?",
            1,
        ),
        make("Rust file sizes", "Show the Rust code to count bytes.", 0),
        make("Largest Svelte files", "List the 5 largest Svelte files", 2),
        make("Workspace storage", "Find workspace", 0),
        Chat::new(format!("Long chat · {} turns", c.entries.len()), 0, turns),
        history,
        previous,
    ]
}
#[cfg(test)]
mod checks {
    use super::{Catalog, Chat};
    #[test]
    fn queue_and_cancel() {
        let c = Catalog::bundled();
        let mut t = Chat::new("A", 0, vec![]);
        t.begin("Show chart".into(), &c);
        t.begin("Find tests".into(), &c);
        assert_eq!(t.queue.len(), 1);
        t.run.as_mut().unwrap().start -= std::time::Duration::from_secs(100);
        t.tick(&c);
        assert_eq!(t.page, Some(0));
        assert_eq!(t.turns.len(), 2);
        assert!(t.queue.is_empty());
        t.stop(&c);
        assert!(t.turns[1].stopped);
        assert!(t.run.is_none());
        assert_eq!(t.scroll.item_count(), 2);
    }
    #[test]
    fn stop_only_affects_current_reply() {
        let c = Catalog::bundled();
        let mut t = Chat::new("A", 0, vec![]);
        t.begin("Show chart".into(), &c);
        t.begin("Find composer".into(), &c);
        t.stop(&c);
        assert!(t.turns[0].stopped);
        assert!(t.run.is_some());
        assert_eq!(t.turns[1].prompt.as_str(), "Find composer");
        assert!(t.queue.is_empty());
        assert!(t.page.is_none());
    }
    #[test]
    fn stream_is_utf8() {
        let c = Catalog::bundled();
        let mut t = Chat::new("A", 0, vec![]);
        t.begin("Show chart".into(), &c);
        let run = t.run.as_mut().unwrap();
        run.answer.body = "à ç — 🛠️".into();
        for ms in 0..4000 {
            let (_, n) = run.prefix(ms as f32 / 1000.);
            assert!(run.answer.body.is_char_boundary(n));
        }
    }
}
