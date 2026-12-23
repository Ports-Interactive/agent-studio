//! How highlight.js walks a text by a grammar (`_highlight` in its core.js), step by step, so that what
//! it colors is colored here alike. Its names are kept where one helps to find the step there.
use super::grammar::{Check, Grammar, Mode, Scopes, grammar};
use regress::Match;
use std::{collections::HashMap, ops::Range};

/// Hears what a text is made of, in order.
pub trait Emitter {
    fn open(&mut self, scope: &str);
    /// The code of another language begins, as `open`ed.
    fn open_language(&mut self, _language: &str) {}
    fn close(&mut self);
    /// The next piece of the text.
    fn text(&mut self, text: Range<usize>);
}

/// Walks `code` by the grammar of `language`. Answers whether it came to the end: where a grammar
/// goes round in circles, highlight.js leaves the code plain.
pub fn walk(language: &str, code: &str, emitter: &mut dyn Emitter) -> bool {
    Walk::new(language, code, 0, Held::default()).is_some_and(|mut walk| walk.run(emitter))
}

/// Closes at the end what a walk left open.
struct Balanced<'a> {
    emitter: &'a mut dyn Emitter,
    open: usize,
}

impl Emitter for Balanced<'_> {
    fn open(&mut self, scope: &str) {
        self.open += 1;
        self.emitter.open(scope);
    }

    fn open_language(&mut self, language: &str) {
        self.open += 1;
        self.emitter.open_language(language);
    }

    fn close(&mut self) {
        if self.open > 0 {
            self.open -= 1;
            self.emitter.close();
        }
    }

    fn text(&mut self, text: Range<usize>) {
        self.emitter.text(text);
    }
}

/// Where a walk stands.
#[derive(Clone)]
struct Held {
    /// The modes that hold one another, the language itself first.
    stack: Vec<usize>,
    /// What a mode's beginning kept for its end.
    kept: HashMap<usize, String>,
}

impl Default for Held {
    fn default() -> Self {
        Self {
            stack: vec![0],
            kept: HashMap::new(),
        }
    }
}

/// What a rule of a mode is for.
#[derive(Clone, Copy, PartialEq)]
enum Rule {
    /// Begins the mode of this number.
    Begin(usize),
    End,
    Illegal,
}

struct Walk<'a> {
    grammar: &'static Grammar,
    code: &'a str,
    ascii: bool,
    /// Where `code` begins in the text the emitter hears of.
    offset: usize,
    held: Held,
    /// What was read of the innermost mode and not yet told.
    buffer: Range<usize>,
    /// How far the text was told.
    told: usize,
    /// The next match of each expression, and from where it was looked for.
    found: Vec<Option<(usize, Option<Match>)>>,
    /// Where the walk stood in each other language of the text, which goes on there.
    others: HashMap<&'static str, Held>,
    /// The rules before this one were tried where the walk stands.
    next_rule: usize,
    same_place: bool,
    /// The last rule that began a mode, by where it matched.
    last_begun: Option<usize>,
}

impl<'a> Walk<'a> {
    fn new(language: &str, code: &'a str, offset: usize, held: Held) -> Option<Self> {
        let grammar = grammar(language)?;
        Some(Self {
            grammar,
            code,
            ascii: code.is_ascii(),
            offset,
            held,
            buffer: 0..0,
            told: 0,
            found: vec![None; grammar.count()],
            others: HashMap::new(),
            next_rule: 0,
            same_place: false,
            last_begun: None,
        })
    }

    fn top(&self) -> &'static Mode {
        self.mode_at(self.held.stack.len() - 1)
    }

    /// The mode at a place in the stack.
    fn mode_at(&self, at: usize) -> &'static Mode {
        &self.grammar.modes[self.held.stack[at]]
    }

    fn run(&mut self, emitter: &mut dyn Emitter) -> bool {
        let mut emitter = Balanced { emitter, open: 0 };
        for mode in 1..self.held.stack.len() {
            if let Some(scope) = &self.mode_at(mode).scope {
                emitter.open(scope);
            }
        }
        let (mut at, mut steps) = (0, 0);
        loop {
            steps += 1;
            if !std::mem::take(&mut self.same_place) {
                self.next_rule = 0;
            }
            let Some((rule, found)) = self.next_match(at) else {
                break;
            };
            let before = at.min(found.start());
            self.extend(before..found.start());
            let Some(read) = self.step(rule, &found, &mut emitter) else {
                return false;
            };
            if steps > 100_000 && steps > found.start() * 3 {
                return false;
            }
            at = found.start() + read;
        }
        self.extend(at.min(self.code.len())..self.code.len());
        self.tell(&mut emitter);
        while emitter.open > 0 {
            emitter.close();
        }
        true
    }

    /// Adds what comes next to what was read.
    fn extend(&mut self, next: Range<usize>) {
        if self.buffer.is_empty() {
            self.buffer = next;
        } else {
            self.buffer.end = next.end;
        }
    }

    /// The first match of the rules of the innermost mode from `at` on, the first rule's where several
    /// match in one place.
    fn next_match(&mut self, at: usize) -> Option<(Rule, Match)> {
        let mut found = self.first_match(at, self.next_rule);
        // A rule that was passed over leaves the others to try there, and then all of them after.
        if self.next_rule > 0 && !matches!(&found, Some((_, _, found)) if found.start() == at) {
            let next = self.code.ceil_char_boundary(at + 1);
            found = (at < self.code.len()).then(|| self.first_match(next, 0))?;
        }
        let (number, rule, found) = found?;
        self.next_rule += number + 1;
        if self.next_rule == self.top().contains.len() {
            self.next_rule = 0;
        }
        Some((rule, found))
    }

    fn first_match(&mut self, at: usize, skip: usize) -> Option<(usize, Rule, Match)> {
        if at > self.code.len() {
            return None;
        }
        let (grammar, top) = (self.grammar, self.top());
        let begins = top
            .contains
            .iter()
            .map(|mode| (grammar.modes[*mode].begin, Rule::Begin(*mode)));
        let ends = [(top.terminator, Rule::End), (top.illegal, Rule::Illegal)];
        let ends = ends.into_iter().filter(|(number, _)| number.is_some());
        let rules = begins.chain(ends).skip(skip);
        let mut best: Option<(usize, usize, Rule, usize)> = None;
        for (place, (number, rule)) in rules.enumerate() {
            let Some(number) = number else { continue };
            let Some(start) = self.search(number, at) else {
                continue;
            };
            if best.is_none_or(|(first, ..)| start < first) {
                best = Some((start, place, rule, number));
                if start == at {
                    break;
                }
            }
        }
        let (_, place, rule, number) = best?;
        let found = self.found[number].as_ref()?.1.clone()?;
        Some((place, rule, found))
    }

    /// Where the next match of an expression begins, which stays what it is until the walk passes it.
    fn search(&mut self, number: usize, at: usize) -> Option<usize> {
        if let Some((from, found)) = &self.found[number]
            && *from <= at
        {
            match found {
                None => return None,
                Some(found) if found.start() >= at => return Some(found.start()),
                Some(_) => {}
            }
        }
        let expression = self.grammar.expression(number);
        let found = expression.and_then(|expression| match self.ascii {
            true => expression.find_from_ascii(self.code, at).next(),
            false => expression.find_from(self.code, at).next(),
        });
        let start = found.as_ref().map(Match::start);
        self.found[number] = Some((at, found));
        start
    }

    /// Takes a match, and answers how much of the text it took. None leaves the code plain.
    fn step(&mut self, rule: Rule, found: &Match, emitter: &mut dyn Emitter) -> Option<usize> {
        let empty = found.range.is_empty();
        // A mode that began where it ends, with nothing in it: the walk goes on past a character.
        let begun = self.last_begun.take();
        if rule == Rule::End && empty && begun == Some(found.start()) {
            self.last_begun = begun;
            return Some(self.pass(found.start()).max(1));
        }
        match rule {
            Rule::Begin(mode) => {
                self.last_begun = Some(found.start());
                return Some(self.begin(mode, found, emitter));
            }
            Rule::End => match self.end(found, emitter) {
                End::Ended(read) => return Some(read),
                End::Whole => return None,
                End::Not => {}
            },
            Rule::Illegal if empty => return Some(self.pass(found.start()).max(1)),
            Rule::Illegal => {}
        }
        self.extend(found.range());
        Some(found.range.len())
    }

    /// Reads one character as it is.
    fn pass(&mut self, at: usize) -> usize {
        let end = self.code.ceil_char_boundary((at + 1).min(self.code.len()));
        self.extend(at..end);
        end - at
    }

    fn begin(&mut self, number: usize, found: &Match, emitter: &mut dyn Emitter) -> usize {
        let mode = &self.grammar.modes[number];
        if mode
            .on_begin
            .is_some_and(|check| !self.lets(check, number, found))
        {
            if self.next_rule > 0 {
                self.same_place = true;
                return 0;
            }
            return self.pass(found.start());
        }
        let own = found.range();
        if mode.does.skip {
            self.extend(own);
        } else {
            if mode.does.exclude_begin {
                self.extend(own.clone());
            }
            self.tell(emitter);
            if !mode.does.return_begin && !mode.does.exclude_begin {
                self.buffer = own;
            }
        }
        self.start(number, found, emitter);
        if mode.does.return_begin {
            0
        } else {
            found.range.len()
        }
    }

    fn start(&mut self, number: usize, found: &Match, emitter: &mut dyn Emitter) {
        let mode = &self.grammar.modes[number];
        if let Some(scope) = &mode.scope {
            emitter.open(self.grammar.alias(scope));
        }
        match &mode.begin_scope {
            Some(Scopes::Whole(scope)) => {
                let own = std::mem::take(&mut self.buffer);
                self.word(own, scope, emitter);
            }
            Some(Scopes::Groups(groups)) => {
                self.groups(groups, found, emitter);
                self.buffer = 0..0;
            }
            None => {}
        }
        self.held.stack.push(number);
    }

    fn end(&mut self, found: &Match, emitter: &mut dyn Emitter) -> End {
        let Some(ended) = self.ended(found) else {
            return End::Not;
        };
        if ended == 0 {
            return End::Whole;
        }
        let origin = self.top();
        match &origin.end_scope {
            Some(Scopes::Whole(scope)) => {
                self.tell(emitter);
                self.word(found.range(), scope, emitter);
            }
            Some(Scopes::Groups(groups)) => {
                self.tell(emitter);
                self.groups(groups, found, emitter);
            }
            None if origin.does.skip => self.extend(found.range()),
            None => {
                if !origin.does.return_end && !origin.does.exclude_end {
                    self.extend(found.range());
                }
                self.tell(emitter);
                if origin.does.exclude_end {
                    self.buffer = found.range();
                }
            }
        }
        let starts = self.mode_at(ended).starts;
        while self.held.stack.len() > ended {
            if self.top().scope.is_some() {
                emitter.close();
            }
            self.held.stack.pop();
        }
        if let Some(starts) = starts {
            self.start(starts, found, emitter);
        }
        End::Ended(if origin.does.return_end {
            0
        } else {
            found.range.len()
        })
    }

    /// The outermost mode that ends where `found` begins, by its place in the stack (`endOfMode`).
    fn ended(&self, found: &Match) -> Option<usize> {
        let rest = &self.code[found.start()..];
        let mut at = self.held.stack.len() - 1;
        loop {
            let mode = self.mode_at(at);
            let end = mode
                .end
                .and_then(|end| self.grammar.expression_at_start(end));
            let ends = end.is_some_and(|end| {
                let found = match self.ascii {
                    true => end.find_ascii(rest),
                    false => end.find(rest),
                };
                found.is_some_and(|found| found.start() == 0)
            });
            let as_kept = || {
                let kept = self.held.kept.get(&self.held.stack[at]);
                kept.map(String::as_str) == self.group(found, 1)
            };
            if ends && (mode.on_end != Some(Check::AsKept) || as_kept()) {
                while at > 0 && self.mode_at(at).does.ends_parent {
                    at -= 1;
                }
                return Some(at);
            }
            if !mode.does.ends_with_parent || at == 0 {
                return None;
            }
            at -= 1;
        }
    }

    fn group(&self, found: &Match, group: usize) -> Option<&'a str> {
        found.group(group).map(|range| &self.code[range])
    }

    /// Whether a mode begins here, by what its grammar has a function for.
    fn lets(&mut self, check: Check, mode: usize, found: &Match) -> bool {
        let after = &self.code[found.end()..];
        match check {
            Check::AtStart => found.start() == 0,
            Check::AfterNoDot => !self.code[..found.start()].ends_with('.'),
            Check::Keep | Check::KeepEither => {
                let mut kept = self.group(found, 1);
                if check == Check::KeepEither {
                    kept = kept
                        .filter(|kept| !kept.is_empty())
                        .or_else(|| self.group(found, 2));
                }
                match kept {
                    Some(kept) => self.held.kept.insert(mode, kept.to_owned()),
                    None => self.held.kept.remove(&mode),
                };
                true
            }
            // `isTrulyOpeningTag`: a tag of JSX, and no type's brackets.
            Check::Tag => {
                let space = |c: char| c.is_whitespace() || c == '\u{feff}';
                let bare = after.trim_start_matches(space);
                let extends = bare.len() < after.len()
                    && bare
                        .strip_prefix("extends")
                        .is_some_and(|rest| rest.starts_with(space));
                let closes = || after.contains(&format!("</{}", &found.as_str(self.code)[1..]));
                !after.starts_with(['<', ','])
                    && (!after.starts_with('>') || closes())
                    && !bare.starts_with('=')
                    && !extends
            }
            Check::AsKept => true,
        }
    }

    /// Tells the groups of a match, each in its scope.
    fn groups(
        &mut self,
        groups: &'static [(usize, Option<String>)],
        found: &Match,
        emitter: &mut dyn Emitter,
    ) {
        for (group, scope) in groups {
            let Some(own) = found.group(*group) else {
                continue;
            };
            match scope {
                Some(scope) => self.word(own, scope, emitter),
                None => {
                    self.buffer = own;
                    self.words(emitter);
                }
            }
        }
    }

    fn say(&mut self, own: Range<usize>, emitter: &mut dyn Emitter) {
        if !own.is_empty() {
            self.told = own.end;
            emitter.text(own.start + self.offset..own.end + self.offset);
        }
    }

    fn word(&mut self, own: Range<usize>, scope: &str, emitter: &mut dyn Emitter) {
        if !own.is_empty() {
            emitter.open(self.grammar.alias(scope));
            self.say(own, emitter);
            emitter.close();
        }
    }

    /// Tells what was read of the innermost mode (`processBuffer`).
    fn tell(&mut self, emitter: &mut dyn Emitter) {
        match &self.top().language {
            Some(language) => self.other(language, emitter),
            None => self.words(emitter),
        }
    }

    /// Tells what was read with the words it knows in their scopes.
    fn words(&mut self, emitter: &mut dyn Emitter) {
        let own = std::mem::take(&mut self.buffer);
        let top = self.top();
        let pattern = top
            .words
            .and_then(|number| self.grammar.expression(number))
            .filter(|_| !own.is_empty());
        let Some(pattern) = pattern else {
            return self.say(own, emitter);
        };
        let (code, ascii) = (&self.code[own.clone()], self.ascii);
        let mut told = 0;
        let mut each = |word: Range<usize>| {
            let text = &code[word.clone()];
            let scope = match self.grammar.ignores_case {
                true => top.keywords.get(&text.to_lowercase()),
                false => top.keywords.get(text),
            };
            // One that begins with an underscore only says how likely the language is.
            if let Some(scope) = scope.filter(|scope| !scope.starts_with('_')) {
                self.say(own.start + told..own.start + word.start, emitter);
                self.word(own.start + word.start..own.start + word.end, scope, emitter);
                told = word.end;
            }
        };
        match ascii {
            true => pattern
                .find_iter_ascii(code)
                .for_each(|found| each(found.range())),
            false => pattern
                .find_iter(code)
                .for_each(|found| each(found.range())),
        }
        self.say(own.start + told..own.end, emitter);
    }

    /// Tells what was read as code of another language (`processSubLanguage`).
    fn other(&mut self, language: &'static str, emitter: &mut dyn Emitter) {
        let own = std::mem::take(&mut self.buffer);
        if own.is_empty() {
            return;
        }
        let code = &self.code[own.clone()];
        let held = self.others.get(language).cloned().unwrap_or_default();
        let Some(mut walk) = Walk::new(language, code, self.offset + own.start, held) else {
            return self.say(own, emitter);
        };
        emitter.open_language(language);
        if !walk.run(emitter) {
            let left = own.start + walk.told..own.end;
            self.say(left, emitter);
        }
        emitter.close();
        self.others.insert(language, walk.held);
    }
}

enum End {
    Ended(usize),
    /// The whole language ended, which leaves highlight.js with nothing to go on by.
    Whole,
    Not,
}
