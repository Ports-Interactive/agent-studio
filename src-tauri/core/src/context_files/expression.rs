//! What an expression of a piece of code comes to, as far as it says so: a path, or a part of a command. It reads
//! those of JavaScript, of Python, and those PowerShell gives to .NET.
//!
//! The parts of a path are put together as its language does that. A later one that begins at a root stands for all
//! before it (`os.path.join`, `Path('files') / name`, `path.resolve`), so that all of them have to be known, or it is
//! only put behind these (`path.join`, `+`). What is worked out in any other way is not known.
use super::keeper::{is_rooted, is_unknown};
use regex::Regex;
use std::{
    cell::{OnceCell, RefCell},
    collections::HashMap,
    ops::Range,
    rc::Rc,
    sync::LazyLock,
};

/// How many names that stand for others are followed, and how many things one is given.
const DEEPEST: usize = 8;
const TURNS: usize = 8;
/// What stands for the name of a file nobody knows: it lies in the folder it is put in, whatever it is.
const NAME: &str = "-";

fn regex(text: &str) -> Regex {
    Regex::new(text).expect("a pattern of this app's own")
}

static PYTHON: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?m)^\s*(?:from\s+[\w.]+\s+import\s|import\s+[\w., ]+$|def\s+\w+\s*\(.*:\s*$|with\s+open\()|\bos\.path\.|\bPath\(",
    )
});
/// The folder of whoever runs it, and that by its name.
static HOME: LazyLock<Regex> = LazyLock::new(|| {
    const NAMES: &str = r"(?:HOME|USERPROFILE|APPDATA|LOCALAPPDATA|CLAUDE_CONFIG_DIR|CODEX_HOME)";
    regex(&format!(
        r#"(?i)^(?:process\.env\.{NAMES}\b|\$env:{NAMES}\b|(?:process\.env|os\.environ)\[\s*["']{NAMES}["']\s*\]|os\.(?:environ\.get|getenv)\(\s*["']{NAMES}["'][^()]*\))"#
    ))
});
/// A class of .NET's, or what something is to be taken for.
static TYPE: LazyLock<Regex> = LazyLock::new(|| regex(r"^\[[\w.]+\](?:::)?"));
static JOINS: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)^Join-Path\s+(?:-Path\s+)?"));
static CHILD: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)^\s+(?:-ChildPath\s+)?"));
/// What a function is given: another each time.
static PARAMS: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"\bdef\s+\w+\s*\(([^()]*)\)|\bfunction\b[^(\n]*\(([^()]*)\)|\(([^()]*)\)\s*=>|([A-Za-z_$][\w$]*)\s*=>|\blambda\s+([^:\n]*):",
    )
});
/// The names a loop goes on with, and what it goes through.
static LOOPS: LazyLock<Regex> =
    LazyLock::new(|| regex(r"\bfor(?:each)?\b\s*(?:await\s*)?([^\n;]*?)\s+(?:in|of)\s+([^\n]*)"));
/// What names the files of a folder, and says no path of them.
static LISTS: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"^(?:await\s+)?(?:(?:sorted|enumerate|list|reversed)\(\s*)*(?:os\.listdir|(?:\w+\.)*readdir(?:Sync)?)\(",
    )
});
/// How a name is given something, right behind it.
static SETS: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"^[ \t]*(?::[ \t]*[\w.\[\]|<> ]+?[ \t]*)?(=|\+=|/=|\|\|=|\?\?=|&&=)(?:[^=>]|$)")
});
/// The words a program is run with, each given a name: from which one on.
static WORDS: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?m)\[([^\[\]]*)\]\s*=\s*process\.argv(?:\.slice\(\s*(\d+)\s*\))?|^[ \t]*([\w, ]+?)\s*=\s*sys\.argv(?:\[\s*(\d+)\s*:[^\]\n]*\])?\s*$",
    )
});

/// A text as far as it is known from its beginning, and whether that is all of it.
type Said = (String, bool);

/// What names stand for, each by which of all it is given counts.
type Known<'a> = HashMap<(&'a str, Option<usize>), Option<Said>>;

/// How a piece of code is run.
#[derive(Clone, Copy, Debug)]
pub struct With<'a> {
    /// The file it is of: what it calls its own folder is where that lies.
    pub file: &'a str,
    /// What it is given, and as which of its words JavaScript has the first of these.
    pub words: &'a [&'a str],
    pub first: usize,
}

impl<'a> With<'a> {
    pub fn new(file: &'a str, words: &'a [&'a str]) -> Self {
        Self {
            file,
            words,
            first: 2,
        }
    }
}

#[derive(Clone)]
pub struct Code<'a> {
    text: &'a str,
    with: With<'a>,
    is_python: bool,
    /// It is PowerShell's: a backslash says nothing of what follows it, and a backtick opens no text.
    is_power: bool,
    /// Which of all that a name is given counts, where these are several: none for one that is given one thing alone.
    turn: Option<usize>,
    /// What gives names something in other ways than by a sign, and what is known of each name by now.
    bound: OnceCell<Rc<Bound<'a>>>,
    names: Rc<RefCell<Known<'a>>>,
}

/// What a piece of code gives names in other ways than by a sign.
struct Bound<'a> {
    /// What functions are given.
    params: Vec<&'a str>,
    /// The names of each loop, and what that goes through.
    loops: Vec<(&'a str, &'a str)>,
    /// The names of the words it is run with, where they stand, and which of these words the first is.
    words: Vec<(&'a str, Range<usize>, usize)>,
}

impl<'a> Bound<'a> {
    fn of(text: &'a str) -> Self {
        let params = PARAMS.captures_iter(text);
        let params = params.flat_map(|own| {
            let each = own.iter().skip(1).flatten().map(|own| own.as_str());
            each.collect::<Vec<_>>()
        });
        let loops = LOOPS.captures_iter(text).filter_map(|own| {
            let (names, through) = (own.get(1)?, own.get(2)?);
            Some((names.as_str(), through.as_str()))
        });
        let words = WORDS.captures_iter(text).filter_map(|own| {
            let (names, from) = match own.get(1) {
                Some(names) => (names, own.get(2)),
                None => (own.get(3)?, own.get(4)),
            };
            let from = from.map_or(0, |own| own.as_str().parse().unwrap_or(0));
            Some((names.as_str(), names.range(), from))
        });
        Self {
            params: params.collect(),
            loops: loops.collect(),
            words: words.collect(),
        }
    }
}

/// A text as code has it, and what follows that.
struct Literal<'a> {
    inside: &'a str,
    rest: &'a str,
    /// What is put into it stands behind these: `${` in a template, `{` in one of Python's, and `$` in PowerShell.
    puts: Option<&'static str>,
    is_raw: bool,
}

fn is_of_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$')
}

/// Where `name` stands by itself in `text`.
fn places<'t>(text: &'t str, name: &'t str) -> impl Iterator<Item = usize> + 't {
    text.match_indices(name)
        .map(|(at, _)| at)
        .filter(move |at| {
            let before = text[..*at].chars().next_back();
            let after = text[at + name.len()..].chars().next();
            !before.is_some_and(|c| is_of_name(c) || c == '.') && !after.is_some_and(is_of_name)
        })
}

/// `next` within `own`, unless it is a path by itself.
fn under(own: &str, next: &str) -> String {
    match own.is_empty() || is_rooted(next) {
        true => next.to_owned(),
        false => format!("{own}/{next}"),
    }
}

/// What a path has by such a name.
fn property((own, whole): Said, name: &str) -> Option<Said> {
    Some(match name {
        "parent" if whole => (format!("{own}/.."), true),
        "parent" => (own, false),
        "name" | "stem" | "base" | "Name" | "BaseName" => (NAME.into(), true),
        "pathname" | "href" | "FullName" | "Path" => (own, whole),
        _ => return None,
    })
}

impl<'a> Literal<'a> {
    fn plain(&self, own: &str) -> String {
        match self.is_raw {
            true => own.to_owned(),
            false => own.replace("\\\\", "\\").replace("\\/", "/"),
        }
    }

    /// Where something is put in next, what that is, and where the text goes on.
    fn put(&self, rest: &'a str, code: &Code<'a>) -> Option<(usize, &'a str, usize)> {
        let sign = self.puts?;
        let mut from = 0;
        loop {
            let at = from + rest[from..].find(sign)?;
            let after = &rest[at + sign.len()..];
            if sign != "$" {
                // Two of them say one.
                if sign == "{" && after.starts_with('{') {
                    from = at + 2;
                    continue;
                }
                let (_, end) = code.given(after, 0);
                let what = after[..end].trim_end_matches('}');
                let what = match sign {
                    "{" => what.split([':', '!']).next().unwrap_or(what),
                    _ => what,
                };
                return Some((at, what, at + sign.len() + end));
            }
            if let Some(home) = HOME.find(&rest[at..]) {
                return Some((at, &rest[at..at + home.end()], at + home.end()));
            }
            let end = after.find(|c: char| !is_of_name(c));
            let end = end.unwrap_or(after.len());
            match after.chars().next() {
                Some('{' | '(') => return Some((at, "", at + 1 + code.given(after, 1).1)),
                _ if end > 0 => return Some((at, &rest[at..at + 1 + end], at + 1 + end)),
                _ => from = at + 1,
            }
        }
    }
}

impl<'a> Code<'a> {
    pub fn new(text: &'a str, with: With<'a>) -> Self {
        let is_power = text.contains("]::");
        Self {
            text,
            with,
            is_python: !is_power && PYTHON.is_match(text),
            is_power,
            turn: None,
            bound: OnceCell::new(),
            names: Rc::default(),
        }
    }

    /// The path an expression comes to, as far as it begins with one that is said: `'files/a.md'`,
    /// `path.join(dir, name)` by what `dir` was given. None where that is worked out.
    pub fn path(&self, own: &'a str) -> Option<String> {
        self.said(own).map(|(own, _)| own)
    }

    /// The same, or where nobody can tell which it is, none and each of those it may be by what its names are given.
    pub fn paths(&self, own: &'a str) -> Vec<Option<String>> {
        let one = self.path(own);
        let mut all = vec![one.clone()];
        for turn in (0..TURNS).filter(|_| one.is_none()) {
            let turn = Some(turn);
            let own = Self {
                turn,
                ..self.clone()
            }
            .path(own);
            if !all.contains(&own) {
                all.push(own);
            }
        }
        all
    }

    /// The text it comes to, as far as that is known from its beginning, and whether that is all of it.
    pub fn said(&self, own: &'a str) -> Option<Said> {
        self.sum(own, 0).filter(|(own, _)| !own.is_empty())
    }

    /// The signs of `own` that stand in none of its texts.
    fn signs(&self, own: &'a str) -> impl Iterator<Item = (usize, char)> + 'a {
        let (mut quote, mut escaped, is_power) = (None, false, self.is_power);
        own.char_indices().filter(move |(_, c)| match quote {
            _ if escaped => {
                escaped = false;
                false
            }
            Some(_) if *c == '\\' && !is_power => {
                escaped = true;
                false
            }
            Some(own) => {
                quote = quote.filter(|_| own != *c);
                false
            }
            None if matches!(c, '"' | '\'') || *c == '`' && !is_power => {
                quote = Some(*c);
                false
            }
            None => true,
        })
    }

    /// What stands in the brackets that open right before `from`, parted by its commas, and where what follows them
    /// begins.
    pub fn given(&self, own: &'a str, from: usize) -> (Vec<&'a str>, usize) {
        let (mut parts, mut at, mut deep) = (Vec::new(), from, 0);
        for (place, c) in self.signs(&own[from..]) {
            let place = from + place;
            match c {
                '(' | '[' | '{' => deep += 1,
                ')' | ']' | '}' if deep == 0 => {
                    parts.push(own[at..place].trim());
                    return (parts, place + 1);
                }
                ')' | ']' | '}' => deep -= 1,
                ',' if deep == 0 => {
                    parts.push(own[at..place].trim());
                    at = place + 1;
                }
                _ => {}
            }
        }
        parts.push(own[at..].trim());
        (parts, own.len())
    }

    /// The expression `own` begins with, up to the end of its line or to what parts it from another. None where it is
    /// a part of something else, as what a name is given only where nothing else was.
    fn expression(&self, own: &'a str) -> Option<&'a str> {
        let own = own.trim_start();
        let (mut deep, mut before) = (0usize, (0, ' '));
        for (at, c) in self.signs(own) {
            let last = std::mem::replace(&mut before, (at, c));
            match c {
                '(' | '[' | '{' => deep += 1,
                ')' | ']' | '}' => deep = deep.checked_sub(1)?,
                _ if deep > 0 => {}
                '\n' | ';' | ',' => return Some(&own[..at]),
                // What is said of it.
                '#' if own[..at].ends_with(char::is_whitespace) => return Some(&own[..at]),
                '/' if last == (at.wrapping_sub(1), '/') => return Some(&own[..at - 1]),
                _ => {}
            }
        }
        Some(own)
    }

    /// The text `own` begins with, if it does.
    fn literal(&self, own: &'a str) -> Option<Literal<'a>> {
        let at = own.find(['"', '\'', '`']).filter(|at| *at < 3)?;
        let (signs, text) = own.split_at(at);
        if !signs.chars().all(|c| "rRbBfFuU@$".contains(c)) {
            return None;
        }
        let quote = text
            .chars()
            .next()
            .filter(|c| *c != '`' || !self.is_power)?;
        let three = text.len() > 5 && text.as_bytes()[..3] == [quote as u8; 3];
        let mark = &text[..if three { 3 } else { 1 }];
        let is_raw = self.is_power || signs.contains(['r', 'R', '@']);
        let mut end = mark.len();
        while !text[end..].starts_with(mark) {
            let c = text[end..].chars().next()?;
            end += c.len_utf8();
            if c == '\\' && !is_raw {
                end += text[end..].chars().next()?.len_utf8();
            } else if quote == '`' && c == '$' && text[end..].starts_with('{') {
                // Another template may stand in it.
                end = self.given(text, end + 1).1;
            }
        }
        Some(Literal {
            inside: &text[mark.len()..end],
            rest: &text[end + mark.len()..],
            puts: match quote {
                '`' => Some("${"),
                _ if signs.contains(['f', 'F']) => Some("{"),
                '"' if !self.is_python => Some("$"),
                _ => None,
            },
            is_raw,
        })
    }

    /// What a text says, with what is put into it, as far as that is known.
    fn filled(&self, own: &Literal<'a>, deep: usize) -> Option<Said> {
        let (mut said, mut rest) = (String::new(), own.inside);
        while let Some((at, what, end)) = own.put(rest, self) {
            said.push_str(&own.plain(&rest[..at]));
            match self.sum(what, deep + 1) {
                Some((next, true)) => said.push_str(&next),
                Some((next, false)) => return Some((said + &next, false)),
                None => return (!said.is_empty()).then_some((said, false)),
            }
            rest = &rest[end..];
        }
        said.push_str(&own.plain(rest));
        Some((said, true))
    }

    /// What the parts of an expression come to together.
    fn sum(&self, own: &'a str, deep: usize) -> Option<Said> {
        let (first, mut rest) = self.operand(own.trim(), deep);
        let (mut own, mut whole) = first?;
        loop {
            rest = rest.trim_start();
            let Some(sign) = rest.chars().next() else {
                return Some((own, whole));
            };
            if !matches!(sign, '/' | '+' | '%') {
                return None;
            }
            let (next, after) = self.operand(rest[1..].trim_start(), deep);
            match (sign, next) {
                // Behind a slash of Python's may stand a path of its own.
                ('/', None) => return None,
                ('/', Some((next, all))) if is_rooted(&next) => (own, whole) = (next, all),
                ('/', Some((next, all))) if whole => (own, whole) = (under(&own, &next), all),
                ('+', Some((next, all))) if whole => (own, whole) = (own + &next, all),
                // `'files/%s' % name`.
                ('%', _) => {
                    own.truncate(own.find('%').unwrap_or(own.len()));
                    whole = false;
                }
                _ => whole = false,
            }
            rest = after;
        }
    }

    /// One part of an expression with all that is called of it, and what stands behind that.
    fn operand(&self, own: &'a str, deep: usize) -> (Option<Said>, &'a str) {
        if deep > DEEPEST {
            return (None, "");
        }
        let mut own = own;
        loop {
            let leads = own.strip_prefix("await ").or(own.strip_prefix("new "));
            // `[IO.Path]::Combine(…)`, `[string]$own`, and what is said of it on a line before.
            let of = TYPE.find(own).map(|of| &own[of.end()..]);
            let of = of.filter(|own| own.starts_with(is_of_name));
            let is_note = own.starts_with("//") || own.starts_with('#');
            let below = is_note.then(|| own.split_once('\n').map_or("", |(_, own)| own));
            match leads.or(of).or(below) {
                Some(rest) => own = rest.trim_start(),
                None => break,
            }
        }
        let (mut said, mut rest) = self.first(own, deep);
        loop {
            // It may go on in the next line.
            let next = rest.trim_start();
            let after = next.strip_prefix("?.").or(next.strip_prefix('.'));
            if let Some(after) = after.filter(|own| own.starts_with(is_of_name)) {
                let end = after.find(|c: char| !is_of_name(c));
                let (name, after) = after.split_at(end.unwrap_or(after.len()));
                rest = after;
                said = match after.chars().next() {
                    Some(open @ ('(' | '[')) => {
                        let (given, end) = self.given(after, 1);
                        rest = &after[end..];
                        let nth = given.first().and_then(|own| own.parse::<usize>().ok());
                        match (open, name) {
                            ('(', _) => said.and_then(|own| self.method(own, name, &given, deep)),
                            (_, "parents") => said.zip(nth).map(|((own, whole), nth)| {
                                let up = if whole { nth + 1 } else { nth };
                                (own + &"/..".repeat(up), whole)
                            }),
                            _ => None,
                        }
                    }
                    _ => said.and_then(|own| property(own, name)),
                };
            } else if rest.starts_with('[') {
                rest = &rest[self.given(rest, 1).1..];
                said = None;
            } else {
                return (said, rest);
            }
        }
    }

    /// What an expression begins with, without what is called of that.
    fn first(&self, own: &'a str, deep: usize) -> (Option<Said>, &'a str) {
        if let Some(text) = self.literal(own) {
            return (self.filled(&text, deep), text.rest);
        }
        if let Some(home) = HOME.find(own) {
            return (Some(("~/".into(), true)), &own[home.end()..]);
        }
        if let Some(joins) = JOINS.find(own) {
            let (one, rest) = self.operand(&own[joins.end()..], deep + 1);
            let child = CHILD.find(rest).map_or(0, |own| own.end());
            let (two, rest) = self.operand(&rest[child..], deep + 1);
            let both = one.zip(two);
            return (both.map(|(one, two)| (one.0 + "/" + &two.0, two.1)), rest);
        }
        if own.starts_with(['(', '[', '{']) {
            let (given, end) = self.given(own, 1);
            let one = match given.as_slice() {
                [one] if own.starts_with('(') => self.sum(one, deep + 1),
                _ => None,
            };
            return (one, &own[end..]);
        }
        let end = own.find(|c: char| !(is_of_name(c) || c == '.'));
        let (name, rest) = own.split_at(end.unwrap_or(own.len()));
        if name.is_empty() {
            return (None, rest);
        }
        if rest.starts_with('(') {
            let (given, end) = self.given(rest, 1);
            return (self.call(name, &given, deep), &rest[end..]);
        }
        if matches!(name, "process.argv" | "sys.argv" | "$args") && rest.starts_with('[') {
            let (given, end) = self.given(rest, 1);
            let nth = given.first().and_then(|own| own.parse().ok());
            return (nth.and_then(|nth| self.word(nth)), &rest[end..]);
        }
        (self.name(name, deep), rest)
    }

    /// The word it is run with that it calls its `nth`.
    fn word(&self, nth: usize) -> Option<Said> {
        let first = match (self.is_power, self.is_python) {
            (true, _) => 0,
            (_, true) => 1,
            _ => self.with.first,
        };
        let own = self.with.words.get(nth.checked_sub(first)?)?;
        (!is_unknown(own)).then(|| ((*own).to_owned(), true))
    }

    /// Paths put together, where a later one may stand for all before it, or is put behind them.
    fn joined(&self, given: &[&'a str], may_stand: bool, deep: usize) -> Option<Said> {
        let mut all: Said = (String::new(), true);
        for (at, own) in given.iter().enumerate() {
            match self.sum(own, deep + 1) {
                Some((next, whole)) if at == 0 || may_stand && is_rooted(&next) => {
                    all = (next, whole);
                }
                Some((next, whole)) if all.1 => {
                    all = (under(&all.0, next.trim_start_matches(['/', '\\'])), whole)
                }
                None if at == 0 || may_stand => return None,
                _ => all.1 = false,
            }
        }
        Some(all)
            .filter(|(own, _)| !own.is_empty())
            .or(Some((".".into(), true)))
    }

    /// What a function makes of what it is given.
    fn call(&self, name: &'a str, given: &[&'a str], deep: usize) -> Option<Said> {
        let (of, last) = name.rsplit_once('.').unwrap_or(("", name));
        let given: Vec<&str> = given
            .iter()
            .filter(|own| !own.is_empty())
            .copied()
            .collect();
        // A name that stands for a path calls what that has.
        if let Some(own) = (!of.is_empty()).then(|| self.name(of, deep)).flatten() {
            return self.method(own, last, &given, deep);
        }
        let first = || self.sum(given.first()?, deep + 1);
        match last {
            "join" => self.joined(&given, self.is_python || of.ends_with("os.path"), deep),
            "resolve" | "Combine" | "Path" | "PurePath" | "PosixPath" | "WindowsPath"
            | "PurePosixPath" | "PureWindowsPath" => self.joined(&given, true, deep),
            "normalize" | "normpath" | "abspath" | "realpath" | "realpathSync" | "expanduser"
            | "expandvars" | "fileURLToPath" | "String" | "str" | "fspath" | "decodeURI"
            | "decodeURIComponent" | "GetFullPath" => {
                let (own, whole) = first()?;
                Some((own.trim_start_matches("file://").to_owned(), whole))
            }
            // By the file it stands beside.
            "URL" => {
                let (own, whole) = first()?;
                let own = own.trim_start_matches("file://").to_owned();
                match given.get(1) {
                    Some(beside) if !is_rooted(&own) => {
                        let (beside, _) = self.sum(beside, deep + 1)?;
                        Some((format!("{beside}/../{own}"), whole))
                    }
                    _ => Some((own, whole)),
                }
            }
            "dirname" | "GetDirectoryName" => property(first()?, "parent"),
            "basename" | "GetFileName" | "relpath" | "relative" => Some((NAME.into(), true)),
            "cwd" | "getcwd" => Some((".".into(), true)),
            "homedir" | "home" => Some(("~/".into(), true)),
            _ => None,
        }
    }

    /// What a path makes of itself.
    fn method(&self, own: Said, name: &str, given: &[&'a str], deep: usize) -> Option<Said> {
        let given: Vec<&str> = given
            .iter()
            .filter(|own| !own.is_empty())
            .copied()
            .collect();
        let (text, whole) = own;
        Some(match name {
            "joinpath" => {
                let (next, all) = self.joined(&given, true, deep)?;
                match whole || is_rooted(&next) {
                    true => (under(&text, &next), all),
                    false => (text, false),
                }
            }
            "with_name" if whole => {
                let name = given.first().and_then(|own| self.sum(own, deep + 1));
                let name = name.map_or(NAME.to_owned(), |(own, _)| own);
                (format!("{text}/../{name}"), true)
            }
            "with_suffix" | "with_stem" if whole => (format!("{text}/../{NAME}"), true),
            "with_name" | "with_suffix" | "with_stem" => (text, false),
            "relative_to" => (NAME.into(), true),
            "format" => {
                let end = text.find('{').unwrap_or(text.len());
                (text[..end].to_owned(), false)
            }
            "resolve" | "absolute" | "expanduser" | "as_posix" | "toString" | "trim" | "strip"
            | "normalize"
                if given.is_empty() =>
            {
                (text, whole)
            }
            _ => return None,
        })
    }

    /// What a name stands for.
    fn name(&self, name: &'a str, deep: usize) -> Option<Said> {
        let own = match name {
            "__dirname" | "import.meta.dirname" | "import.meta.dir" | "$PSScriptRoot" => {
                format!("{}/..", self.with.file)
            }
            "__filename"
            | "__file__"
            | "import.meta.filename"
            | "import.meta.url"
            | "import.meta.path"
            | "$PSCommandPath" => self.with.file.to_owned(),
            "$PWD" => ".".into(),
            "$HOME" => "~/".into(),
            _ => {
                return self.given_to(name, deep).or_else(|| {
                    let (of, last) = name.rsplit_once('.')?;
                    property(self.name(of, deep)?, last)
                })
            }
        };
        Some((own, true))
    }

    /// What a name was given: where whatever gives it something gives it the same, or in its turn each of all that.
    fn given_to(&self, name: &'a str, deep: usize) -> Option<Said> {
        if deep > DEEPEST || name.is_empty() {
            return None;
        }
        let key = (name, self.turn);
        if let Some(known) = self.names.borrow().get(&key) {
            return known.clone();
        }
        // What is made of itself is not known by that.
        self.names.borrow_mut().insert(key, None);
        let (known, is_one) = self.all_given(name, deep);
        let own = match self.turn {
            Some(turn) => known.get(turn).or(known.last()).cloned(),
            None => known.into_iter().next().filter(|_| is_one),
        };
        self.names.borrow_mut().insert(key, own.clone());
        own
    }

    /// All that a name is given, as far as that is known, and whether it is that one thing alone.
    fn all_given(&self, name: &'a str, deep: usize) -> (Vec<Said>, bool) {
        let has = |own: &str| places(own, name).next().is_some();
        let bound = self.bound.get_or_init(|| Rc::new(Bound::of(self.text)));
        let (mut known, mut is_told): (Vec<Said>, bool) = (vec![], true);
        let mut gives = |own: Option<Said>| match own {
            Some(own) if known.contains(&own) => {}
            Some(own) => known.push(own),
            None => is_told = false,
        };
        if bound.params.iter().any(|own| has(own)) {
            gives(None);
        }
        for (_, through) in bound.loops.iter().filter(|(names, _)| has(names)) {
            // The names a folder lists are no paths.
            let lists = LISTS.is_match(through);
            gives(lists.then(|| (NAME.into(), true)));
        }
        let mut listed = 0..0;
        for (names, at, from) in bound.words.iter().filter(|own| has(own.0)) {
            let nth = names.split(',').position(|own| own.trim() == name);
            gives(nth.and_then(|nth| self.word(from + nth)));
            listed = at.clone();
        }
        for at in places(self.text, name).filter(|at| !listed.contains(at)) {
            let after = &self.text[at + name.len()..];
            let Some(sets) = SETS.captures(after).and_then(|own| own.get(1)) else {
                continue;
            };
            // Nobody follows what more is put behind it.
            let own = (sets.as_str() == "=").then(|| self.expression(&after[sets.end()..]));
            gives(own.flatten().and_then(|own| self.sum(own, deep + 1)));
        }
        let is_one = is_told && known.len() < 2;
        (known, is_one)
    }
}

/// The expression right before `at` in `code`, of which something is called there.
pub fn receiver(code: &str, at: usize) -> &str {
    let bytes = code.as_bytes();
    let is_name = |byte: u8| byte.is_ascii_alphanumeric() || b"_$".contains(&byte) || byte >= 0x80;
    let mut from = code[..at].trim_end().len();
    let end = from;
    while from > 0 {
        let byte = bytes[from - 1];
        let start = match byte {
            b')' | b']' => opening(bytes, from - 1),
            b'"' | b'\'' | b'`' => bytes[..from - 1].iter().rposition(|own| *own == byte),
            _ if is_name(byte) => {
                let before = bytes[..from].iter().rposition(|own| !is_name(*own));
                Some(before.map_or(0, |at| at + 1))
            }
            _ => break,
        };
        let Some(start) = start else {
            return "";
        };
        from = start;
        // What stands before a dot, on another line too, or right before a bracket, is a part of it.
        let before = code[..from].trim_end();
        if before.ends_with('.') && !before.ends_with("..") {
            from = before[..before.len() - 1].trim_end().len();
        } else if !(matches!(byte, b')' | b']') && from > 0 && is_name(bytes[from - 1])) {
            break;
        }
    }
    code[from..end].trim_start()
}

/// Where the bracket opens that closes at `at`.
fn opening(bytes: &[u8], at: usize) -> Option<usize> {
    let (mut deep, mut from) = (0, at + 1);
    while from > 0 {
        from -= 1;
        match bytes[from] {
            b')' | b']' | b'}' => deep += 1,
            b'(' | b'[' | b'{' => {
                deep -= 1;
                if deep == 0 {
                    return Some(from);
                }
            }
            quote @ (b'"' | b'\'' | b'`') => {
                from = bytes[..from].iter().rposition(|own| *own == quote)?;
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the last line of a piece of code comes to.
    fn comes_to(code: &str, words: &[&str]) -> Option<String> {
        let (_, last) = code.rsplit_once('\n').unwrap_or(("", code));
        Code::new(code, With::new("scripts/tidy.mjs", words)).path(last)
    }

    #[test]
    fn an_expression_comes_to_a_path_as_its_language_has_it() {
        for (code, path) in [
            ("'files/a.md'", Some("files/a.md")),
            (r"'C:\\work\\a.md'", Some(r"C:\work\a.md")),
            ("dir + '/a.md'", None),
            ("const dir = 'files';\ndir + '/a.md'", Some("files/a.md")),
            ("let dir = 'files'\n`${dir}/${name}.md`", Some("files/")),
            ("`${dir}/a.md`", None),
            ("name = 'a'\nf'files/{name}.md'", Some("files/a.md")),
            ("f'files/{name:03d}.md'", Some("files/")),
            ("'files/{}.md'.format(name)", Some("files/")),
            ("'files/%s.md' % name", Some("files/")),
            // Node puts what follows behind it, and only `resolve` begins anew.
            ("path.join('files', name)", Some("files")),
            ("path.join('files', '/a.md')", Some("files/a.md")),
            ("path.resolve('files', '/data/a.md')", Some("/data/a.md")),
            ("path.resolve('files', name)", None),
            (
                "import { join } from 'node:path';\njoin('files', name)",
                Some("files"),
            ),
            // Python begins anew with whatever has a root of its own.
            ("os.path.join('files', '/data/a.md')", Some("/data/a.md")),
            ("os.path.join('files', name)", None),
            (
                "os.path.join('files', os.path.basename(own))",
                Some("files/-"),
            ),
            ("from os.path import join\njoin('files', name)", None),
            ("Path('files') / name", None),
            ("Path('files') / 'app' / '/data/a.md'", Some("/data/a.md")),
            ("Path('files', 'app') / 'a.md'", Some("files/app/a.md")),
            (
                "Path('/home/me/app/src').parent / 'CLAUDE.md'",
                Some("/home/me/app/src/../CLAUDE.md"),
            ),
            (
                "Path('files/a/b.md').parents[1]",
                Some("files/a/b.md/../.."),
            ),
            (
                "Path('files/a.md').with_name('b.md')",
                Some("files/a.md/../b.md"),
            ),
            ("Path('files').joinpath(name)", None),
            (
                "(Path('/home/me') / 'CLAUDE.md')",
                Some("/home/me/CLAUDE.md"),
            ),
            // The names of a folder's files are none of its paths.
            (
                "for name in sorted(os.listdir(src)):\n    pass\nos.path.join('notes', name)",
                Some("notes/-"),
            ),
            (
                "for own in glob.glob(src):\n    pass\nos.path.join('notes', own)",
                None,
            ),
            // Its own folder is where it lies.
            (
                "path.join(__dirname, 'a.md')",
                Some("scripts/tidy.mjs/../a.md"),
            ),
            (
                "Path(__file__).parent / 'a.md'",
                Some("scripts/tidy.mjs/../a.md"),
            ),
            (
                "new URL('../a.md', import.meta.url)",
                Some("scripts/tidy.mjs/../../a.md"),
            ),
            ("new URL('file:///home/me/a.md')", Some("/home/me/a.md")),
            ("path.join(process.cwd(), 'a.md')", Some("./a.md")),
            ("path.join(os.homedir(), 'a.md')", Some("~//a.md")),
            ("os.path.join(os.environ['HOME'], 'a.md')", Some("~//a.md")),
            // Another each time, or nobody knows which.
            ("function save(to) { }\nconst to = 'files/a.md';\nto", None),
            ("const save = (to) => 1;\nto = 'files/a.md'\nto", None),
            ("let to = 'files';\nto += name;\nto", None),
            ("let to = 'files';\nto = 'C:/work';\nto", None),
            ("const [, , to = 'files/a.md'] = process.argv;\nto", None),
            ("x ? 'files/a.md' : 'files/b.md'", None),
            ("'files/a.md' if x else '/data/a.md'", None),
            (
                "const out = path.join(\n  'files', // here\n  'a.md',\n);\nout",
                Some("files/a.md"),
            ),
            ("out = 'files/a.md'  # for later\nout", Some("files/a.md")),
        ] {
            assert_eq!(comes_to(code, &[]).as_deref(), path, "{code}");
        }
        let power = r#"$dir = 'C:\work\'; [IO.File]::Exists($dir)"#;
        for (own, path) in [
            (r#""$dir\a.md""#, Some(r"C:\work\\a.md")),
            (r#"$dir + 'a.md'"#, Some(r"C:\work\a.md")),
            (r#"Join-Path $dir 'a.md'"#, Some(r"C:\work\/a.md")),
            (r#""$env:USERPROFILE\a.md""#, Some(r"~/\a.md")),
            (r#""$other\a.md""#, None),
        ] {
            let code = format!("{power}\n{own}");
            assert_eq!(comes_to(&code, &[]).as_deref(), path, "{own}");
        }
    }

    #[test]
    fn a_name_that_is_given_several_may_be_any_of_them() {
        let all = |code: &str| {
            let (_, last) = code.rsplit_once('\n').unwrap();
            let own = Code::new(code, With::new("-", &[]));
            let own = own.paths(last).into_iter();
            own.map(|own| own.unwrap_or_else(|| "?".into()))
                .collect::<Vec<_>>()
        };
        for (code, paths) in [
            ("const to = 'files/a.md';\nto", vec!["files/a.md"]),
            (
                "let to = 'files/a.md';\nif (x) to = '/data/a.md';\nto",
                vec!["?", "files/a.md", "/data/a.md"],
            ),
            // One of that name is given to a function, and another goes through a loop of a text.
            (
                "const f = '/data/a.mjs';\nput(`for (const f of all) {}`);\nf",
                vec!["?", "/data/a.mjs"],
            ),
            (
                "const save = (to) => 1;\nto = '/data/a.md'\npath.join(to, 'b.md')",
                vec!["?", "/data/a.md/b.md"],
            ),
            (
                "let s = read(x);\ns = s.trim();\ns = s + '1';\ns",
                vec!["?"],
            ),
        ] {
            assert_eq!(all(code), paths, "{code}");
        }
        // However many there are.
        let many = "s = s.replace('a', 'b') + t;\nt = t + s;\n".repeat(400);
        assert_eq!(all(&format!("{many}s")), ["?"]);
    }

    #[test]
    fn what_a_program_is_given_is_known_as_it_is_run() {
        let words = ["/home/me/a.md", "files/b.md", "$own"];
        for (code, path) in [
            ("process.argv[2]", Some("/home/me/a.md")),
            ("process.argv[3]", Some("files/b.md")),
            ("process.argv[4]", None),
            ("process.argv[5]", None),
            (
                "const [, , from, to] = process.argv;\nto",
                Some("files/b.md"),
            ),
            (
                "const [from, to] = process.argv.slice(2);\nfrom",
                Some("/home/me/a.md"),
            ),
            ("import sys\nsys.argv[2]", Some("files/b.md")),
            (
                "import sys\n_, own, to = sys.argv\nown",
                Some("/home/me/a.md"),
            ),
            (
                "import sys\nown, to = sys.argv[1:3]\nto",
                Some("files/b.md"),
            ),
        ] {
            assert_eq!(comes_to(code, &words).as_deref(), path, "{code}");
        }
    }

    #[test]
    fn what_stands_before_a_call_is_what_it_is_called_of() {
        for (code, own) in [
            ("own", "own"),
            ("return own", "own"),
            ("x = Path('/x')", "Path('/x')"),
            ("(Path('/x') / 'a (1).md')", "(Path('/x') / 'a (1).md')"),
            ("out = (base / 'x').parent", "(base / 'x').parent"),
            ("Path('/x')\n    .parent", "Path('/x')\n    .parent"),
            ("files[0]", "files[0]"),
            ("'a.md'", "'a.md'"),
            (")", ""),
        ] {
            assert_eq!(receiver(code, code.len()), own, "{code}");
        }
    }
}
