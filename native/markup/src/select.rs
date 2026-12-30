//! Selectors: which elements a rule is of, as CSS has it.
use crate::{
    names::Name,
    split::{split, words},
};
use smallvec::SmallVec;
use std::cell::Cell;

/// What the pointer and the keyboard do to an element, or it says of itself.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct States(pub u16);

impl States {
    pub const HOVER: Self = Self(1);
    pub const ACTIVE: Self = Self(1 << 1);
    pub const FOCUS: Self = Self(1 << 2);
    pub const FOCUS_VISIBLE: Self = Self(1 << 3);
    pub const FOCUS_WITHIN: Self = Self(1 << 4);
    pub const CHECKED: Self = Self(1 << 5);
    pub const DISABLED: Self = Self(1 << 6);

    pub fn has(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    pub fn with(self, other: Self, on: bool) -> Self {
        match on {
            true => Self(self.0 | other.0),
            false => Self(self.0 & !other.0),
        }
    }
}

impl std::ops::BitOr for States {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// How an element is told from others: its tag, its classes, its attributes.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub struct Sign {
    pub tag: Option<Name>,
    pub classes: SmallVec<[Name; 4]>,
    pub attributes: SmallVec<[(Name, Name); 2]>,
}

impl std::fmt::Display for Sign {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.tag.map_or("div", Name::text))?;
        for class in &self.classes {
            write!(f, ".{}", class.text())?;
        }
        for (name, value) in &self.attributes {
            write!(f, "[{}={}]", name.text(), value.text())?;
        }
        Ok(())
    }
}

/// Where an element stands among its siblings.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct Among {
    pub at: u32,
    pub of: u32,
    /// The same among those of its tag.
    pub at_kind: u32,
    pub of_kind: u32,
}

/// An element as a selector sees it.
pub trait Seen: Sized {
    fn sign(&self) -> &Sign;
    fn states(&self) -> States;
    fn among(&self) -> Among;
    /// Which of the sheet's \`:has()\` hold for what is in it, a bit each.
    fn holds(&self) -> u128;
    fn is_empty(&self) -> bool;
    fn parent(&self) -> Option<&Self>;
    fn before(&self) -> Option<&Self>;
}

/// How an element is told by its attribute.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attribute {
    name: Name,
    value: Option<Name>,
    /// Its value is one of the words there (`~=`), and not all of them.
    word: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Combinator {
    /// Anywhere in it, a space.
    Within,
    /// Right in it, `>`.
    Child,
    /// Right after it, `+`.
    Next,
    /// Somewhere after it, `~`.
    After,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Test {
    Is(Vec<Selector>),
    Not(Vec<Selector>),
    /// Something in it is one of these: by the bit it is told by.
    Has(u32),
    State(States),
    /// `:nth-child()` and its kin: every `step`th from `first` on.
    Nth {
        step: i32,
        first: i32,
        from_end: bool,
        of_kind: bool,
    },
    /// It has no siblings.
    Only,
    Empty,
    /// The element everything stands in.
    Root,
    /// What nothing here ever is.
    Never,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Compound {
    pub tag: Option<Name>,
    pub classes: SmallVec<[Name; 2]>,
    pub attributes: SmallVec<[Attribute; 1]>,
    pub tests: Vec<Test>,
}

/// What a rule draws beside an element's own children.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Beside {
    Before,
    After,
    Placeholder,
    Thumb,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Selector {
    pub last: Compound,
    /// What stands before it, the nearest first, and how it stands to what comes after.
    pub before: Vec<(Combinator, Compound)>,
    pub weight: u32,
    pub beside: Option<Beside>,
}

/// What an element has to hold for a `:has()`, from it on.
#[derive(Clone, Debug, PartialEq)]
pub struct Holding {
    /// Each begins right in it (`> .x`) or anywhere within.
    pub any: Vec<(Combinator, Selector)>,
}

const CLASS: u32 = 1 << 10;

/// Reads selectors, and gathers what their `:has()` ask for.
#[derive(Default)]
pub struct Reader {
    pub holdings: Vec<Holding>,
}

impl Reader {
    /// The selectors of a rule, those apart by commas.
    pub fn list(&mut self, text: &str) -> Vec<Selector> {
        let list = split(text, ',').into_iter();
        list.map(|one| self.one(one)).collect()
    }

    fn one(&mut self, text: &str) -> Selector {
        let mut parts: Vec<(Combinator, Compound)> = Vec::new();
        let mut combinator = Combinator::Within;
        let (mut weight, mut beside) = (0, None);
        for word in words(&spaced(text)) {
            combinator = match word {
                ">" => Combinator::Child,
                "+" => Combinator::Next,
                "~" => Combinator::After,
                _ => {
                    let compound = self.compound(word, &mut weight, &mut beside);
                    parts.push((combinator, compound));
                    Combinator::Within
                }
            };
        }
        // Each says how it stands to the one before it: turned round, to the one after.
        let (mut to_before, last) = parts
            .pop()
            .unwrap_or((Combinator::Within, Compound::default()));
        let mut before = Vec::with_capacity(parts.len());
        while let Some((next, compound)) = parts.pop() {
            before.push((to_before, compound));
            to_before = next;
        }
        Selector {
            last,
            before,
            weight,
            beside,
        }
    }

    fn compound(&mut self, text: &str, weight: &mut u32, beside: &mut Option<Beside>) -> Compound {
        let mut compound = Compound::default();
        let mut rest = text;
        let name_end = |text: &str| {
            text.find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
                .unwrap_or(text.len())
        };
        while let Some(first) = rest.chars().next() {
            match first {
                '*' => rest = &rest[1..],
                '.' => {
                    let end = 1 + name_end(&rest[1..]);
                    compound.classes.push(Name::of(&rest[1..end]));
                    *weight += CLASS;
                    rest = &rest[end..];
                }
                '#' => {
                    let end = 1 + name_end(&rest[1..]);
                    let id = Attribute {
                        name: Name::of("id"),
                        value: Some(Name::of(&rest[1..end])),
                        word: false,
                    };
                    compound.attributes.push(id);
                    *weight += CLASS << 10;
                    rest = &rest[end..];
                }
                '[' => {
                    let end = rest.find(']').unwrap_or(rest.len() - 1);
                    let inside = &rest[1..end];
                    let attribute = match inside.split_once('=') {
                        Some((name, value)) => Attribute {
                            name: Name::of(name.trim_end_matches('~').trim()),
                            value: Some(Name::of(value.trim().trim_matches(['\'', '"']))),
                            word: name.ends_with('~'),
                        },
                        None => Attribute {
                            name: Name::of(inside.trim()),
                            value: None,
                            word: false,
                        },
                    };
                    compound.attributes.push(attribute);
                    *weight += CLASS;
                    rest = &rest[end + 1..];
                }
                ':' => {
                    let double = rest.starts_with("::");
                    let from = if double { 2 } else { 1 };
                    let end = from + name_end(&rest[from..]);
                    let name = &rest[from..end];
                    let (inside, after) = arguments(&rest[end..]);
                    rest = after;
                    if double {
                        *beside = match name {
                            "before" => Some(Beside::Before),
                            "after" => Some(Beside::After),
                            "placeholder" => Some(Beside::Placeholder),
                            "-webkit-slider-thumb" => Some(Beside::Thumb),
                            _ => {
                                compound.tests.push(Test::Never);
                                None
                            }
                        };
                        *weight += 1;
                    } else {
                        let test = self.test(name, inside, weight);
                        compound.tests.push(test);
                    }
                }
                _ => {
                    let end = name_end(rest).max(first.len_utf8());
                    compound.tag = Some(Name::of(&rest[..end]));
                    *weight += 1;
                    rest = &rest[end..];
                }
            }
        }
        compound
    }

    fn test(&mut self, name: &str, inside: Option<&str>, weight: &mut u32) -> Test {
        let heaviest = |list: &[Selector]| list.iter().map(|one| one.weight).max().unwrap_or(0);
        let inside = inside.unwrap_or_default();
        match name {
            "is" | "where" | "matches" | "-webkit-any" => {
                // What a rule draws beside an element is none of what `:is()` takes.
                let mut list = self.list(inside);
                list.retain(|one| one.beside.is_none());
                if name != "where" {
                    *weight += heaviest(&list);
                }
                return Test::Is(list);
            }
            "not" => {
                let list = self.list(inside);
                *weight += heaviest(&list);
                return Test::Not(list);
            }
            "has" => {
                let any: Vec<_> = split(inside, ',')
                    .into_iter()
                    .map(|one| match one.trim().strip_prefix('>') {
                        Some(one) => (Combinator::Child, self.one(one)),
                        None => (Combinator::Within, self.one(one)),
                    })
                    .collect();
                *weight += any.iter().map(|(_, one)| one.weight).max().unwrap_or(0);
                let holding = Holding { any };
                let known = self.holdings.iter().position(|known| *known == holding);
                let at = known.unwrap_or_else(|| {
                    self.holdings.push(holding);
                    self.holdings.len() - 1
                });
                return Test::Has(at as u32);
            }
            _ => *weight += CLASS,
        }
        let nth = |step, first, from_end, of_kind| Test::Nth {
            step,
            first,
            from_end,
            of_kind,
        };
        match name {
            "hover" => Test::State(States::HOVER),
            "active" => Test::State(States::ACTIVE),
            "focus" => Test::State(States::FOCUS),
            "focus-visible" => Test::State(States::FOCUS_VISIBLE),
            "focus-within" => Test::State(States::FOCUS_WITHIN),
            "checked" => Test::State(States::CHECKED),
            "disabled" => Test::State(States::DISABLED),
            "first-child" => nth(0, 1, false, false),
            "last-child" => nth(0, 1, true, false),
            "first-of-type" => nth(0, 1, false, true),
            "last-of-type" => nth(0, 1, true, true),
            "only-child" => Test::Only,
            "empty" => Test::Empty,
            "root" => Test::Root,
            "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => {
                let (step, first) = every(inside);
                nth(step, first, name.contains("last"), name.contains("type"))
            }
            _ => Test::Never,
        }
    }
}

/// `an+b`, `odd`, `even` or a number.
fn every(text: &str) -> (i32, i32) {
    let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    match text.as_str() {
        "odd" => return (2, 1),
        "even" => return (2, 0),
        _ => {}
    }
    let Some((step, first)) = text.split_once('n') else {
        return (0, text.parse().unwrap_or(0));
    };
    let step = match step {
        "" | "+" => 1,
        "-" => -1,
        step => step.parse().unwrap_or(0),
    };
    (step, first.trim_start_matches('+').parse().unwrap_or(0))
}

/// What stands in parentheses at the start of `text`, and what follows them.
fn arguments(text: &str) -> (Option<&str>, &str) {
    if !text.starts_with('(') {
        return (None, text);
    }
    let mut depth = 0;
    for (at, letter) in text.char_indices() {
        match letter {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return (Some(&text[1..at]), &text[at + 1..]);
                }
            }
            _ => {}
        }
    }
    (Some(&text[1..]), "")
}

/// `text` with spaces around what combines two parts of a selector.
fn spaced(text: &str) -> String {
    let (mut out, mut depth) = (String::with_capacity(text.len() + 8), 0);
    for letter in text.chars() {
        match letter {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            '>' | '+' | '~' if depth == 0 => {
                out.push(' ');
                out.push(letter);
                out.push(' ');
                continue;
            }
            _ => {}
        }
        out.push(letter);
    }
    out
}

thread_local! {
    /// While set, states are taken for anything: what an element *may* come to look like.
    static ANY_STATE: Cell<bool> = const { Cell::new(false) };
}

impl Compound {
    fn matches(&self, element: &impl Seen) -> bool {
        let sign = element.sign();
        if self.tag.is_some() && self.tag != sign.tag {
            return false;
        }
        let has = |class: &Name| sign.classes.contains(class);
        if !self.classes.iter().all(has) {
            return false;
        }
        let told = |attribute: &Attribute| {
            sign.attributes.iter().any(|(name, value)| {
                let is = |asked: Name| match attribute.word {
                    true => value.text().split(' ').any(|word| word == asked.text()),
                    false => asked == *value,
                };
                *name == attribute.name && attribute.value.is_none_or(is)
            })
        };
        self.attributes.iter().all(told) && self.tests.iter().all(|test| test.holds(element))
    }

    /// The names it can be looked up by: an element it matches has one of them. None where it says
    /// none.
    pub fn keys(&self) -> Option<Vec<Key>> {
        if let Some(class) = self.classes.first() {
            return Some(vec![Key::Class(*class)]);
        }
        let mut within = self.tests.iter().filter_map(|test| match test {
            Test::Is(list) if !list.is_empty() => {
                let keys: Option<Vec<Vec<Key>>> = list.iter().map(|one| one.last.keys()).collect();
                keys.map(|keys| keys.into_iter().flatten().collect::<Vec<_>>())
            }
            _ => None,
        });
        if let Some(keys) = within.next() {
            return Some(keys);
        }
        if let Some(attribute) = self.attributes.first() {
            return Some(vec![Key::Attribute(attribute.name)]);
        }
        self.tag.map(|tag| vec![Key::Tag(tag)])
    }

    /// Calls `each` with the tests of it, those within others too.
    pub fn each_test(&self, each: &mut impl FnMut(&Test)) {
        for test in &self.tests {
            each(test);
            if let Test::Is(list) | Test::Not(list) = test {
                for one in list {
                    one.last.each_test(each);
                }
            }
        }
    }
}

/// What an element is looked up by.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Key {
    Class(Name),
    Tag(Name),
    Attribute(Name),
}

impl Test {
    fn holds(&self, element: &impl Seen) -> bool {
        match self {
            Self::Is(list) => list.iter().any(|one| one.matches(element)),
            Self::Not(list) => match ANY_STATE.get() {
                // What may be otherwise in another state is no reason to leave it out.
                true if list.iter().any(Selector::asks_states) => true,
                _ => !list.iter().any(|one| one.matches(element)),
            },
            Self::Has(at) => element.holds() & (1 << at) != 0,
            Self::State(state) => ANY_STATE.get() || element.states().has(*state),
            Self::Nth {
                step,
                first,
                from_end,
                of_kind,
            } => {
                let among = element.among();
                let (at, of) = match of_kind {
                    true => (among.at_kind, among.of_kind),
                    false => (among.at, among.of),
                };
                let at = match from_end {
                    true => of as i32 - at as i32,
                    false => at as i32 + 1,
                };
                let from = at - first;
                match step {
                    0 => from == 0,
                    step => from % step == 0 && from / step >= 0,
                }
            }
            Self::Only => element.among().of == 1,
            Self::Empty => element.is_empty(),
            Self::Root => element.parent().is_none(),
            Self::Never => false,
        }
    }
}

impl Selector {
    fn asks_states(&self) -> bool {
        let mut asks = false;
        let mut each = |test: &Test| asks |= matches!(test, Test::State(_));
        self.last.each_test(&mut each);
        for (_, compound) in &self.before {
            compound.each_test(&mut each);
        }
        asks
    }

    pub fn matches<E: Seen>(&self, element: &E) -> bool {
        self.last.matches(element) && rest_matches(&self.before, element)
    }

    /// Whether it may match `element` in some state of it and of what it is in.
    pub fn may_match<E: Seen>(&self, element: &E) -> bool {
        ANY_STATE.set(true);
        let may = self.matches(element);
        ANY_STATE.set(false);
        may
    }
}

fn rest_matches<E: Seen>(before: &[(Combinator, Compound)], element: &E) -> bool {
    let Some(((combinator, compound), rest)) = before.split_first() else {
        return true;
    };
    let mut at = match combinator {
        Combinator::Within | Combinator::Child => element.parent(),
        Combinator::Next | Combinator::After => element.before(),
    };
    while let Some(other) = at {
        if compound.matches(other) && rest_matches(rest, other) {
            return true;
        }
        at = match combinator {
            Combinator::Child | Combinator::Next => None,
            Combinator::Within => other.parent(),
            Combinator::After => other.before(),
        };
    }
    false
}
