//! A shell command as the statements it is made of (src/lib/shell-parser.ts): a POSIX shell's and
//! PowerShell's, as far as commands that look at files use them. It runs nothing and works nothing
//! out, and gives up on whatever it does not know (`Other`), at the first program that `knows` does
//! not, before it reads on through what may be a long script.

/// What the text does not say, such as what a substitution prints.
pub const UNTOLD: &str = "\0";
/// A brace between quotes, which is a letter and no list of names.
pub const BRACE: &str = "\u{1}";

/// The command does something else than look, or cannot be told.
#[derive(Debug, PartialEq)]
pub struct Other;
pub type Told<T> = Result<T, Other>;

pub type Pipeline = Vec<Node>;
pub type List = Vec<Pipeline>;

#[derive(Clone, Debug)]
pub enum Piece {
    Text(String),
    /// A variable. Outside quotes a POSIX shell makes a word of each name it holds.
    Name {
        name: String,
        quoted: bool,
    },
    /// What some statements print, with what tells a block (`{`), a table (`@`) and a range apart.
    List {
        list: List,
        raw: String,
    },
}

#[derive(Clone, Debug, Default)]
pub struct Word {
    pub pieces: Vec<Piece>,
    /// Quotes stand around some of it, so that it is no flag of PowerShell's.
    pub quoted: bool,
    /// PowerShell: a comma joins it to the word before it, in one list.
    pub joined: bool,
}

/// Something worked out rather than run.
#[derive(Clone, Debug, Default)]
pub struct Value {
    pub lists: Vec<List>,
    /// The texts it comes to, where it is nothing but those.
    pub words: Option<Vec<Word>>,
    /// The variable it begins with, and the lines that are picked out of that.
    pub of: Option<String>,
    pub slice: Option<(i64, i64)>,
}

#[derive(Clone, Debug)]
pub enum Node {
    Simple {
        words: Vec<Word>,
        sets: Vec<(String, Vec<Word>)>,
        input: Option<Word>,
    },
    Group {
        lists: Vec<List>,
        apart: bool,
        input: Option<Word>,
    },
    Loop {
        name: String,
        values: Vec<Word>,
        from: Option<List>,
        body: List,
    },
    Set {
        name: String,
        value: Pipeline,
    },
    Value(Value),
}

pub fn is_digit(c: u8) -> bool {
    c.is_ascii_digit()
}
pub fn is_letter(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}
pub fn is_name(c: u8) -> bool {
    is_letter(c) || is_digit(c)
}
pub fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\r')
}
pub fn is_blank(c: u8) -> bool {
    is_space(c) || c == b'\n'
}

/// A whole number, no longer than lines are counted, or none.
pub fn count(text: &str) -> Option<i64> {
    let counts = !text.is_empty() && text.len() <= 9 && text.bytes().all(is_digit);
    counts.then(|| text.parse().ok()).flatten()
}

/// `10..20`, or a number alone.
pub fn range_of(text: &str) -> Option<(i64, i64)> {
    let mut numbers = text.split("..").map(|own| count(own.trim()));
    let first = numbers.next()??;
    let last = match numbers.next() {
        Some(last) => last?,
        None => first,
    };
    numbers.next().is_none().then_some((first, last))
}

/// A program by its name alone.
pub fn program(word: &str) -> String {
    let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let name = name.to_lowercase();
    name.strip_suffix(".exe").map(str::to_owned).unwrap_or(name)
}

/// How many lists lie in one another at most.
const DEEPEST: usize = 60;

/// Reads a command into the statements it is made of.
pub struct Parser<'a> {
    text: &'a str,
    power: bool,
    knows: fn(&str) -> bool,
    at: usize,
    /// How deep in one another the lists are that it is in.
    depth: usize,
}

impl<'a> Parser<'a> {
    /// `power` for PowerShell. `knows` says which programs are worth reading on for.
    pub fn new(text: &'a str, power: bool, knows: fn(&str) -> bool) -> Self {
        Self {
            text,
            power,
            knows,
            at: 0,
            depth: 0,
        }
    }

    pub fn whole(mut self) -> Told<List> {
        let list = match self.power {
            true => self.power_list("")?,
            false => self.list(&[])?,
        };
        self.done().then_some(list).ok_or(Other)
    }

    fn done(&self) -> bool {
        self.at >= self.text.len()
    }
    /// The sign `ahead` of where it is, or 0 past the end.
    fn c(&self, ahead: usize) -> u8 {
        let bytes = self.text.as_bytes();
        bytes.get(self.at + ahead).copied().unwrap_or(0)
    }
    /// The whole letter that stands here.
    fn letter(&self) -> &'a str {
        let rest = self.text.get(self.at..).unwrap_or_default();
        &rest[..rest.chars().next().map_or(0, char::len_utf8)]
    }
    fn starts(&self, text: &str) -> bool {
        let rest = self.text.as_bytes().get(self.at..);
        rest.is_some_and(|rest| rest.starts_with(text.as_bytes()))
    }
    fn eat(&mut self, text: &str) -> bool {
        let starts = self.starts(text);
        if starts {
            self.at += text.len();
        }
        starts
    }
    fn must(&mut self, text: &str) -> Told<()> {
        self.eat(text).then_some(()).ok_or(Other)
    }
    /// Goes on over all signs that are such, and answers them.
    fn takes(&mut self, is: impl Fn(u8) -> bool) -> &'a str {
        let from = self.at.min(self.text.len());
        let rest = &self.text.as_bytes()[from..];
        let count = rest.iter().take_while(|c| is(**c)).count();
        self.at = from + count;
        &self.text[from..self.at]
    }

    /// Goes on past spaces, lines that go on and comments, and with `lines` line breaks and `;` too.
    fn blank(&mut self, lines: bool) {
        let goes_on = if self.power {
            ["`\n", "`\r\n"]
        } else {
            ["\\\n", "\\\r\n"]
        };
        loop {
            if !self.takes(is_space).is_empty() || goes_on.iter().any(|end| self.eat(end)) {
                continue;
            }
            if self.power && self.eat("<#") {
                let end = self.text[self.at..].find("#>");
                self.at = end.map_or(self.text.len(), |end| self.at + end + 2);
            } else if self.c(0) == b'#' {
                self.takes(|c| c != b'\n');
            } else if !lines || self.takes(|c| c == b'\n' || c == b';').is_empty() {
                return;
            }
        }
    }

    /// Goes past a sum, `((n + 1))`.
    fn sum(&mut self) -> bool {
        if !self.starts("((") {
            return false;
        }
        let mut depth = 0;
        for (at, c) in self.text.bytes().enumerate().skip(self.at) {
            match c {
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ => continue,
            }
            if depth == 0 {
                let sum = self.text.as_bytes()[at - 1] == b')';
                if sum {
                    self.at = at + 1;
                }
                return sum;
            }
        }
        false
    }

    /// One more list within the others. Nobody writes them so deep, and each takes some of the stack.
    fn deeper(&mut self) -> Told<()> {
        self.depth += 1;
        (self.depth <= DEEPEST).then_some(()).ok_or(Other)
    }

    // ---- A POSIX shell --------------------------------------------------------------------------

    /// Whether the word or sign that ends a list stands here.
    fn ends(&self, end: &str) -> bool {
        let next = self.c(end.len());
        self.starts(end)
            && (end == ")" || next == 0 || is_blank(next) || b";|&()<>".contains(&next))
    }
    /// The statements up to the first of `ends`, which it goes past and answers.
    fn until<'b>(&mut self, ends: &[&'b str], list: &mut List) -> Told<&'b str> {
        self.deeper()?;
        loop {
            self.blank(true);
            let end = match self.done() {
                true if ends.is_empty() => Some(""),
                true => return Err(Other),
                false => ends.iter().find(|end| self.ends(end)).copied(),
            };
            if let Some(end) = end {
                self.at += end.len();
                self.depth -= 1;
                return Ok(end);
            }
            list.push(self.pipeline()?);
            self.blank(false);
            if !self.eat("&&") && !self.eat("||") {
                self.eat("&");
            }
        }
    }
    fn list(&mut self, ends: &[&str]) -> Told<List> {
        let mut list = List::new();
        self.until(ends, &mut list)?;
        Ok(list)
    }

    fn pipeline(&mut self) -> Told<Pipeline> {
        let mut nodes = vec![self.command()?];
        loop {
            self.blank(false);
            if self.c(0) != b'|' || self.c(1) == b'|' {
                return Ok(nodes);
            }
            self.at += if self.c(1) == b'&' { 2 } else { 1 };
            self.blank(true);
            nodes.push(self.command()?);
        }
    }

    fn command(&mut self) -> Told<Node> {
        self.blank(false);
        while self.ends("!") {
            self.at += 1;
            self.blank(false);
        }
        if self.sum() {
            return self.group(Vec::new(), false);
        }
        if self.eat("(") {
            let list = self.list(&[")"])?;
            return self.group(vec![list], true);
        }
        const WORDS: [&str; 9] = [
            "{", "[[", "if", "while", "until", "for", "select", "case", "function",
        ];
        let Some(word) = WORDS.iter().find(|word| self.ends(word)) else {
            return self.simple();
        };
        self.at += word.len();
        match *word {
            "{" => {
                let list = self.list(&["}"])?;
                self.group(vec![list], false)
            }
            "[[" => {
                // Its signs compare: `&&` and `<` part nothing within it.
                loop {
                    self.takes(|c| is_blank(c) || b"&|<>()!".contains(&c));
                    if self.done() {
                        return Err(Other);
                    }
                    if self.ends("]]") {
                        break;
                    }
                    self.word()?;
                }
                self.at += 2;
                self.group(Vec::new(), false)
            }
            "if" => {
                let mut lists = vec![self.list(&["then"])?];
                loop {
                    let mut body = List::new();
                    let end = self.until(&["elif", "else", "fi"], &mut body)?;
                    lists.push(body);
                    match end {
                        "fi" => return self.group(lists, false),
                        "elif" => lists.push(self.list(&["then"])?),
                        _ => {}
                    }
                }
            }
            "while" | "until" => {
                let lists = vec![self.list(&["do"])?, self.list(&["done"])?];
                self.group(lists, false)
            }
            "for" | "select" => {
                self.blank(false);
                let name = self.takes(is_name).to_owned();
                if name.is_empty() && !self.sum() {
                    return Err(Other);
                }
                self.blank(true);
                let mut values = Vec::new();
                if self.ends("in") {
                    self.at += 2;
                    loop {
                        self.blank(false);
                        if self.done() || b"\n;".contains(&self.c(0)) {
                            break;
                        }
                        values.push(self.word()?);
                    }
                }
                if !self.list(&["do"])?.is_empty() {
                    return Err(Other);
                }
                let looped = Node::Loop {
                    name,
                    values,
                    from: None,
                    body: self.list(&["done"])?,
                };
                Ok(match self.redirects()? {
                    None => looped,
                    input => Node::Group {
                        lists: vec![vec![vec![looped]]],
                        apart: false,
                        input,
                    },
                })
            }
            _ => Err(Other),
        }
    }
    fn group(&mut self, lists: Vec<List>, apart: bool) -> Told<Node> {
        let input = self.redirects()?;
        Ok(Node::Group {
            lists,
            apart,
            input,
        })
    }

    /// Where output goes and input comes from: the file it is read from, or no word for what changes
    /// nothing, and none where neither stands here. Anything written makes the command no read.
    fn redirect(&mut self) -> Told<Option<Option<Word>>> {
        let from = self.at;
        let apart = self.c(0) == b'&' || (self.power && self.c(0) == b'*');
        match apart {
            true => self.at += 1,
            false => {
                self.takes(is_digit);
            }
        }
        const SIGNS: [&str; 9] = ["<<<", "<<", "<&", "<>", "<", ">>", ">|", ">&", ">"];
        let sign = SIGNS.into_iter().find(|sign| self.starts(sign));
        let sign = sign.filter(|sign| {
            !(apart && sign.starts_with('<')) && !(sign.len() == 1 && self.c(1) == b'(')
        });
        let Some(sign) = sign else {
            self.at = from;
            return Ok(None);
        };
        self.at += sign.len();
        self.blank(false);
        // A text of its own follows, which is no file's.
        if sign == "<<" || sign == "<>" {
            return Err(Other);
        }
        if (sign == ">&" || sign == "<&") && !self.takes(|c| is_digit(c) || c == b'-').is_empty() {
            return Ok(Some(None));
        }
        let word = match self.power {
            true => self.power_word()?,
            false => self.word()?,
        };
        if sign == "<" {
            return Ok(Some(Some(word)));
        }
        if sign != "<<<" {
            let name = match word.pieces.as_slice() {
                [Piece::Text(text)] => text.to_lowercase(),
                [Piece::Name { name, .. }] => format!("${}", name.to_lowercase()),
                _ => String::new(),
            };
            const SINKS: [&str; 6] = [
                "/dev/null",
                "/dev/stderr",
                "/dev/stdout",
                "/dev/tty",
                "nul",
                "$null",
            ];
            if !SINKS.contains(&name.as_str()) {
                return Err(Other);
            }
        }
        Ok(Some(None))
    }
    /// All of those after a group, and the file it is read from: `done < list.txt`.
    fn redirects(&mut self) -> Told<Option<Word>> {
        let mut input = None;
        loop {
            self.blank(false);
            match self.redirect()? {
                Some(into) => input = into.or(input),
                None => return Ok(input),
            }
        }
    }

    /// `NAME=`, `NAME+=` or `NAME[0]=` at the start of a statement.
    fn setting(&mut self) -> Option<String> {
        let from = self.at;
        if !is_letter(self.c(0)) {
            return None;
        }
        let name = self.takes(is_name);
        if self.eat("[") {
            self.takes(|c| c != b']' && c != b'\n');
            self.eat("]");
        }
        self.eat("+");
        if self.eat("=") {
            return Some(name.to_owned());
        }
        self.at = from;
        None
    }

    fn simple(&mut self) -> Told<Node> {
        let (mut words, mut sets, mut input) = (Vec::<Word>::new(), Vec::new(), None);
        loop {
            self.blank(false);
            if self.done() || b"\n;|)".contains(&self.c(0)) {
                break;
            }
            if let Some(into) = self.redirect()? {
                input = into.or(input);
                continue;
            }
            if self.c(0) == b'&' {
                break;
            }
            let name = if words.is_empty() {
                self.setting()
            } else {
                None
            };
            if let Some(name) = name {
                let mut values = Vec::new();
                if self.eat("(") {
                    self.blank(true);
                    while !self.eat(")") {
                        values.push(self.word()?);
                        self.blank(true);
                    }
                } else if !self.done() && !is_blank(self.c(0)) && !b";|&)".contains(&self.c(0)) {
                    values.push(self.word()?);
                }
                sets.push((name, values));
                continue;
            }
            words.push(self.word()?);
            if words.len() > 1 {
                continue;
            }
            // A function, or a program that does something else, which ends the reading here.
            if self.c(0) == b'(' {
                return Err(Other);
            }
            if let [Piece::Text(first)] = words[0].pieces.as_slice() {
                if !(self.knows)(first) {
                    return Err(Other);
                }
            }
        }
        if words.is_empty() && sets.is_empty() && input.is_none() {
            return Err(Other);
        }
        Ok(Node::Simple { words, sets, input })
    }

    fn word(&mut self) -> Told<Word> {
        let mut built = Built::default();
        let from = self.at;
        let mut quoted = false;
        loop {
            built.text(self.takes(|c| !is_blank(c) && !b"'\"\\$`;|&()<>".contains(&c)));
            match (self.c(0), self.c(1)) {
                (b'\'', _) => {
                    self.at += 1;
                    built.quoted(self.takes(|c| c != b'\''));
                    self.must("'")?;
                    quoted = true;
                }
                (b'"', _) => {
                    self.at += 1;
                    self.quotes(&mut built)?;
                    quoted = true;
                }
                (b'\\', _) => {
                    self.at += 1;
                    let letter = self.letter();
                    if letter != "\n" {
                        built.quoted(letter);
                    }
                    self.at += letter.len();
                }
                (b'$', b'\'') => {
                    self.at += 2;
                    while !self.eat("'") {
                        if self.done() {
                            return Err(Other);
                        }
                        if self.eat("\\") {
                            let letter = self.letter();
                            built.quoted(match letter {
                                "n" => "\n",
                                "t" => "\t",
                                letter => letter,
                            });
                            self.at += letter.len();
                        } else {
                            built.quoted(self.takes(|c| c != b'\'' && c != b'\\'));
                        }
                    }
                    quoted = true;
                }
                (b'$' | b'`', _) => {
                    let piece = self.expansion()?;
                    built.add(piece);
                }
                (b'<' | b'>', b'(') => {
                    self.at += 2;
                    let list = self.list(&[")"])?;
                    built.list(list, "");
                }
                _ => break,
            }
        }
        if self.at == from {
            return Err(Other);
        }
        Ok(built.word(quoted))
    }
    /// What stands between double quotes, the first of which it has gone past.
    fn quotes(&mut self, built: &mut Built) -> Told<()> {
        while !self.eat("\"") {
            if self.done() {
                return Err(Other);
            }
            built.quoted(self.takes(|c| !b"\"\\$`".contains(&c)));
            if self.eat("\\") {
                let letter = self.letter();
                match letter {
                    "\n" => {}
                    "\"" | "\\" | "$" | "`" => built.quoted(letter),
                    letter => built.quoted(&format!("\\{letter}")),
                }
                self.at += letter.len();
            } else if matches!(self.c(0), b'$' | b'`') {
                built.add(match self.expansion()? {
                    Piece::Name { name, .. } => Piece::Name { name, quoted: true },
                    piece => piece,
                });
            }
        }
        Ok(())
    }

    /// What a `$` or a backtick stands for.
    fn expansion(&mut self) -> Told<Piece> {
        let untold = || Piece::Text(UNTOLD.into());
        let list = |list| Piece::List {
            list,
            raw: String::new(),
        };
        if self.eat("`") {
            let rest = &self.text[self.at..];
            let end = rest.find('`').ok_or(Other)?;
            let inner = rest[..end].replace("\\$", "$").replace("\\\\", "\\");
            self.at += end + 1;
            let mut parser = Parser::new(&inner, false, self.knows);
            parser.depth = self.depth;
            return Ok(list(parser.whole()?));
        }
        self.at += 1;
        if self.sum() {
            return Ok(untold());
        }
        if self.eat("(") {
            return Ok(list(self.list(&[")"])?));
        }
        if self.eat("{") {
            let inner = self.takes(|c| !matches!(c, b'}' | b'{' | b'\n'));
            self.must("}")?;
            let whole = ["[@]", "[*]"];
            let name = whole.iter().find_map(|end| inner.strip_suffix(end));
            let name = name.unwrap_or(inner);
            // What is made of a variable, `${f%.rs}`, nobody here works out.
            let is_one = name.bytes().next().is_some_and(is_letter) && name.bytes().all(is_name);
            return Ok(if is_one { named(name) } else { untold() });
        }
        if is_letter(self.c(0)) {
            return Ok(named(self.takes(is_name)));
        }
        if !is_digit(self.c(0)) && !b"@*#?$!-".contains(&self.c(0)) {
            return Ok(Piece::Text("$".into()));
        }
        self.at += 1;
        Ok(untold())
    }

    // ---- PowerShell -----------------------------------------------------------------------------

    /// The statements up to the sign that ends them, which it goes past.
    fn power_list(&mut self, end: &str) -> Told<List> {
        let mut list = List::new();
        self.deeper()?;
        loop {
            self.blank(true);
            let ends = match self.done() {
                true if end.is_empty() => true,
                true => return Err(Other),
                false => !end.is_empty() && self.eat(end),
            };
            if ends {
                self.depth -= 1;
                return Ok(list);
            }
            list.push(self.power_pipeline()?);
            self.blank(false);
            if self.eat("&&") || self.eat("||") || self.done() {
                continue;
            }
            if !b"\n;".contains(&self.c(0)) && !(!end.is_empty() && self.starts(end)) {
                return Err(Other);
            }
        }
    }
    fn block(&mut self) -> Told<List> {
        self.blank(true);
        self.must("{")?;
        self.power_list("}")
    }
    fn head(&mut self) -> Told<List> {
        self.blank(true);
        self.must("(")?;
        self.power_list(")")
    }
    /// The word of the language that stands here, in small letters, which it goes past.
    fn keyword(&mut self, words: &[&'static str]) -> Option<&'static str> {
        let from = self.at;
        let word = self.takes(is_letter).to_ascii_lowercase();
        let next = self.c(0);
        let ends = next == 0 || is_blank(next) || b"({;)}[".contains(&next);
        let found = words.iter().find(|own| ends && **own == word).copied();
        if found.is_none() {
            self.at = from;
        }
        found
    }
    /// As `keyword`, on a line further down too, where it goes on with the statement before it.
    fn goes_on(&mut self, words: &[&'static str]) -> Option<&'static str> {
        let from = self.at;
        self.blank(true);
        let word = self.keyword(words);
        if word.is_none() {
            self.at = from;
        }
        word
    }

    fn power_pipeline(&mut self) -> Told<Pipeline> {
        let word = self.keyword(&[
            "foreach", "for", "while", "do", "if", "try", "exit", "return", "break", "continue",
            "throw", "switch", "function", "filter", "param", "class", "using", "trap",
        ]);
        let mut nodes = vec![match word {
            Some(word) => self.power_blocks(word)?,
            None => self.power_node()?,
        }];
        loop {
            self.blank(false);
            if self.c(0) != b'|' || self.c(1) == b'|' {
                return Ok(nodes);
            }
            self.at += 1;
            self.blank(true);
            nodes.push(self.power_node()?);
        }
    }
    fn power_blocks(&mut self, word: &str) -> Told<Node> {
        let mut lists = Vec::new();
        match word {
            "foreach" => {
                self.blank(false);
                self.must("(")?;
                self.blank(false);
                self.must("$")?;
                let name = self.takes(is_name).to_ascii_lowercase();
                self.blank(false);
                self.keyword(&["in"]).ok_or(Other)?;
                let from = Some(self.power_list(")")?);
                return Ok(Node::Loop {
                    name,
                    values: Vec::new(),
                    from,
                    body: self.block()?,
                });
            }
            "for" | "while" => lists.extend([self.head()?, self.block()?]),
            "do" => {
                lists.push(self.block()?);
                self.goes_on(&["while", "until"]).ok_or(Other)?;
                lists.push(self.head()?);
            }
            "if" => {
                lists.extend([self.head()?, self.block()?]);
                while let Some(next) = self.goes_on(&["elseif", "else"]) {
                    if next == "elseif" || self.goes_on(&["if"]).is_some() {
                        lists.push(self.head()?);
                    }
                    lists.push(self.block()?);
                }
            }
            "try" => {
                lists.push(self.block()?);
                while self.goes_on(&["catch", "finally"]).is_some() {
                    self.blank(false);
                    while self.c(0) == b'[' {
                        self.kind()?;
                    }
                    lists.push(self.block()?);
                }
            }
            "exit" | "return" | "break" | "continue" | "throw" => {
                self.blank(false);
                if !self.done() && !b"\n;})".contains(&self.c(0)) {
                    lists.push(vec![self.power_pipeline()?]);
                }
            }
            _ => return Err(Other),
        }
        Ok(Node::Group {
            lists,
            apart: false,
            input: None,
        })
    }

    /// Goes past `[IO.File]`, or what is picked out of something.
    fn kind(&mut self) -> Told<&'a str> {
        let (from, mut depth) = (self.at, 0);
        loop {
            let c = self.c(0);
            match c {
                0 | b'\n' => return Err(Other),
                b'\'' | b'"' => {
                    self.at += 1;
                    self.takes(|own| own != c && own != b'\n');
                }
                b'[' => depth += 1,
                b']' => depth -= 1,
                _ => {}
            }
            self.at += 1;
            if depth == 0 {
                return self.text.get(from..self.at).ok_or(Other);
            }
        }
    }

    /// `$name =`, `[int]$name =`, `$env:NAME =`, `$a.b =`, `[Console]::OutputEncoding =`.
    fn power_setting(&mut self) -> Told<Option<String>> {
        let from = self.at;
        let found = self.power_set()?;
        if found.is_none() {
            self.at = from;
        }
        Ok(found)
    }
    fn power_set(&mut self) -> Told<Option<String>> {
        while self.c(0) == b'[' {
            let kind = self.kind()?.to_ascii_lowercase();
            if kind == "[console]" && self.eat("::") {
                self.takes(is_name);
                self.blank(false);
                return Ok(self.equals().then(String::new));
            }
            self.blank(false);
        }
        if !self.eat("$") {
            return Ok(None);
        }
        let own = self.takes(is_name).to_ascii_lowercase();
        if own.is_empty() {
            return Ok(None);
        }
        let mut name = String::new();
        if self.eat(":") {
            self.takes(is_name);
        } else {
            name = own;
        }
        while matches!(self.c(0), b'.' | b'[') {
            if self.c(0) == b'[' {
                self.kind()?;
            } else {
                self.at += 1;
                let member = self.takes(is_name).to_ascii_lowercase();
                // Those of a file are changed with it.
                if member.is_empty() || MARKS.contains(&member.as_str()) {
                    return Ok(None);
                }
            }
            name.clear();
        }
        self.blank(false);
        if b"-+*/%".contains(&self.c(0)) {
            self.at += 1;
        }
        Ok(self.equals().then_some(name))
    }
    /// Goes past the one `=` that sets something.
    fn equals(&mut self) -> bool {
        self.c(1) != b'=' && self.eat("=")
    }

    fn power_node(&mut self) -> Told<Node> {
        self.blank(false);
        let c = self.c(0);
        if matches!(c, b'$' | b'[') {
            if let Some(name) = self.power_setting()? {
                self.blank(true);
                let value = self.power_pipeline()?;
                return Ok(Node::Set { name, value });
            }
        }
        if self.eat("&") {
            self.blank(false);
            return self.power_simple();
        }
        match is_digit(c) || b"$(@[\"'{+-!".contains(&c) {
            true => Ok(Node::Value(self.power_value()?)),
            false => self.power_simple(),
        }
    }

    /// A command of PowerShell's own or a program, with its arguments.
    fn power_simple(&mut self) -> Told<Node> {
        let mut words = Vec::<Word>::new();
        loop {
            self.blank(false);
            if self.done() || b"\n;|)}".contains(&self.c(0)) || self.starts("&&") {
                break;
            }
            if self.redirect()?.is_some() {
                continue;
            }
            if !words.is_empty() && self.eat(",") {
                self.blank(true);
                words.push(Word {
                    joined: true,
                    ..self.power_word()?
                });
                continue;
            }
            words.push(self.power_word()?);
            if words.len() > 1 {
                continue;
            }
            match words[0].pieces.as_slice() {
                [Piece::Text(first)] if (self.knows)(first) => {}
                _ => return Err(Other),
            }
        }
        if words.is_empty() {
            return Err(Other);
        }
        Ok(Node::Simple {
            words,
            sets: Vec::new(),
            input: None,
        })
    }

    fn power_word(&mut self) -> Told<Word> {
        let mut built = Built::default();
        let from = self.at;
        let mut quoted = false;
        loop {
            built.text(self.takes(|c| !is_blank(c) && !b"'\"`$;|&(){}<>,@".contains(&c)));
            match (self.c(0), self.c(1)) {
                (b'\'' | b'"', _) | (b'@', b'\'' | b'"') => {
                    self.power_text(&mut built)?;
                    quoted = true;
                }
                (b'`', _) => {
                    self.at += 1;
                    let letter = self.letter();
                    built.text(letter);
                    self.at += letter.len();
                }
                (b'$', _) => {
                    let piece = self.power_name()?;
                    built.add(piece);
                }
                (c @ b'(', _) | (c @ b'@', b'(') => {
                    // Within a word it calls a method.
                    if !built.pieces.is_empty() {
                        return Err(Other);
                    }
                    self.at += if c == b'(' { 1 } else { 2 };
                    let began = self.at;
                    let list = self.power_list(")")?;
                    built.list(list, &self.text[began..self.at - 1]);
                    // (Get-Item a).FullName
                    while matches!(self.c(0), b'.' | b'[') {
                        if self.c(0) == b'[' {
                            self.kind()?;
                        } else {
                            self.at += 1;
                            if self.takes(is_name).is_empty() || self.c(0) == b'(' {
                                return Err(Other);
                            }
                        }
                        built.text(UNTOLD);
                    }
                }
                (b'{', _) => {
                    self.at += 1;
                    let list = self.power_list("}")?;
                    built.list(list, "{");
                }
                (b'@', b'{') => {
                    let list = self.table()?;
                    built.list(list, "@");
                }
                (b'@', _) => {
                    built.text("@");
                    self.at += 1;
                }
                _ => break,
            }
        }
        if self.at == from {
            return Err(Other);
        }
        Ok(built.word(quoted))
    }

    /// `@{Name = 'a'; Expression = { $_.Length }}`.
    fn table(&mut self) -> Told<List> {
        self.at += 2;
        self.deeper()?;
        let mut list = List::new();
        loop {
            self.blank(true);
            if self.eat("}") {
                self.depth -= 1;
                return Ok(list);
            }
            if matches!(self.c(0), b'\'' | b'"') {
                self.power_text(&mut Built::default())?;
            } else if self
                .takes(|c| is_name(c) || c == b'-' || c == b'.')
                .is_empty()
            {
                return Err(Other);
            }
            self.blank(false);
            self.must("=")?;
            self.blank(true);
            list.push(self.power_pipeline()?);
            self.blank(false);
        }
    }

    /// A quoted text, or a here-string.
    fn power_text(&mut self, built: &mut Built) -> Told<()> {
        if self.c(0) == b'@' {
            let mark = format!("\n{}@", char::from(self.c(1)));
            let end = self.text[self.at..].find(&mark).ok_or(Other)?;
            built.text(
                self.text[self.at..self.at + end]
                    .get(2..)
                    .unwrap_or("")
                    .trim(),
            );
            self.at += end + 3;
            return Ok(());
        }
        if self.eat("'") {
            loop {
                built.text(self.takes(|c| c != b'\''));
                self.must("'")?;
                if !self.eat("'") {
                    return Ok(());
                }
                built.text("'");
            }
        }
        self.at += 1;
        loop {
            built.text(self.takes(|c| !b"\"`$".contains(&c)));
            if self.done() {
                return Err(Other);
            }
            if self.eat("\"\"") {
                built.text("\"");
            } else if self.eat("\"") {
                return Ok(());
            } else if self.eat("`") {
                let letter = self.letter();
                built.text(letter);
                self.at += letter.len();
            } else {
                let piece = self.power_name()?;
                built.add(piece);
            }
        }
    }

    /// What a `$` stands for in a text or a word.
    fn power_name(&mut self) -> Told<Piece> {
        let untold = Piece::Text(UNTOLD.into());
        self.at += 1;
        if self.eat("(") {
            return Ok(Piece::List {
                list: self.power_list(")")?,
                raw: String::new(),
            });
        }
        if self.eat("{") {
            let name = self.takes(|c| c != b'}' && c != b'\n');
            self.must("}")?;
            let is_one = name.bytes().all(is_name);
            return Ok(if is_one {
                named(&name.to_ascii_lowercase())
            } else {
                untold
            });
        }
        if matches!(self.c(0), b'?' | b'$' | b'^') {
            self.at += 1;
            return Ok(untold);
        }
        let name = self.takes(is_name).to_ascii_lowercase();
        if name.is_empty() {
            return Ok(Piece::Text("$".into()));
        }
        // A property, an environment's variable, an item: nobody knows here what it holds.
        let mut own = true;
        if self.c(0) == b':' && is_letter(self.c(1)) {
            self.at += 1;
            self.takes(is_name);
            own = false;
        }
        while self.c(0) == b'[' || (self.c(0) == b'.' && is_letter(self.c(1))) {
            let from = self.at;
            if self.c(0) == b'[' {
                self.kind()?;
            } else {
                self.at += 1;
                self.takes(is_name);
                // It calls a method, which who reads the value looks at.
                if self.c(0) == b'(' {
                    self.at = from;
                    break;
                }
            }
            own = false;
        }
        Ok(if own { named(&name) } else { untold })
    }

    /// Something worked out rather than run: a text, a variable, a call of what only reads.
    fn power_value(&mut self) -> Told<Value> {
        let mut value = Value::default();
        let mut says = Says::default();
        let from = self.at;
        loop {
            self.blank(false);
            let (c, next) = (self.c(0), self.c(1));
            if c == 0 || b"\n;|)}".contains(&c) || self.starts("&&") {
                break;
            }
            let first = self.at == from;
            let before = self
                .at
                .checked_sub(1)
                .map_or(0, |at| self.text.as_bytes()[at]);
            match c {
                b'\'' | b'"' => says.say(self.power_quoted()?),
                b'@' if matches!(next, b'\'' | b'"') => says.say(self.power_quoted()?),
                b'(' | b'@' if c == b'(' || next == b'(' => {
                    // What a call is given are values, and what stands in parentheses is a statement.
                    let call = c == b'(' && (is_name(before) || before == b']');
                    if call && !self.calls() {
                        return Err(Other);
                    }
                    self.at += if c == b'(' { 1 } else { 2 };
                    let list = match call {
                        true => self.given()?,
                        false => self.power_list(")")?,
                    };
                    match value_of(&list).and_then(|own| own.words.as_ref()) {
                        Some(words) if !call => {
                            words.iter().cloned().for_each(|word| says.say(word))
                        }
                        _ => says.words = None,
                    }
                    value.lists.push(list);
                    if first {
                        value.slice = self.slice()?;
                    }
                }
                b'$' => {
                    let at = self.at;
                    let piece = self.power_name()?;
                    if first {
                        // $lines[10..20]: some of what it holds.
                        let end = self.at;
                        self.at = at + 1;
                        let name = self.takes(is_name).to_ascii_lowercase();
                        let whole = !matches!(piece, Piece::Text(_));
                        if !name.is_empty() && (self.c(0) == b'[' || whole) {
                            value.of = Some(name);
                        }
                        value.slice = self.slice()?;
                        if value.slice.is_none() {
                            self.at = end;
                        }
                    }
                    match piece {
                        Piece::Name { .. } if value.slice.is_none() || !first => says.say(Word {
                            pieces: vec![piece],
                            ..Word::default()
                        }),
                        Piece::List { list, .. } => {
                            value.lists.push(list);
                            says.words = None;
                        }
                        _ => says.words = None,
                    }
                }
                b'@' if next == b'{' => {
                    let table = self.table()?;
                    value.lists.push(table);
                    says.words = None;
                }
                b'[' => {
                    self.kind()?;
                    says.words = None;
                }
                b'{' => {
                    self.at += 1;
                    let list = self.power_list("}")?;
                    value.lists.push(list);
                    says.words = None;
                }
                b',' | b'+' => {
                    says.joins = c;
                    self.at += 1;
                }
                _ if c == b'>' || (is_digit(c) && next == b'>') => {
                    self.redirect()?.ok_or(Other)?;
                }
                // A program's name, where a value was to stand: nobody knows what it does.
                _ if is_letter(c) => {
                    if !is_digit(before) && !b".:-".contains(&before) {
                        return Err(Other);
                    }
                    self.takes(is_name);
                    says.words = None;
                }
                _ if is_digit(c) || b".:-*/%!?&<\\~".contains(&c) => {
                    self.at += 1;
                    says.words = None;
                }
                _ => return Err(Other),
            }
        }
        if self.at == from {
            return Err(Other);
        }
        value.words = says.words.filter(|words| !words.is_empty());
        Ok(value)
    }
    fn power_quoted(&mut self) -> Told<Word> {
        let mut built = Built::default();
        self.power_text(&mut built)?;
        Ok(built.word(true))
    }
    /// What a call's parentheses hold, the first of which it has gone past.
    fn given(&mut self) -> Told<List> {
        self.blank(true);
        if self.eat(")") {
            return Ok(List::new());
        }
        self.deeper()?;
        let value = self.power_value()?;
        self.depth -= 1;
        self.blank(true);
        self.must(")")?;
        Ok(vec![vec![Node::Value(value)]])
    }
    /// Whether the method whose arguments follow only reads, or works something out.
    fn calls(&self) -> bool {
        let before = &self.text[..self.at];
        let from = before.len() - before.bytes().rev().take_while(|c| is_name(*c)).count();
        let (before, name) = before.split_at(from);
        let name = name.to_ascii_lowercase();
        let ends = |end: &str| {
            let own = before.len().checked_sub(end.len());
            let own = own.and_then(|at| before.as_bytes().get(at..));
            own.is_some_and(|own| own.eq_ignore_ascii_case(end.as_bytes()))
        };
        if ends("[console]::") {
            return name == "write" || name == "writeline";
        }
        // Of files and folders themselves only what reads.
        let file = ends("file]::") || ends("directory]::");
        let reads = ["read", "exists", "get"];
        METHODS.contains(&name.as_str()) && (!file || reads.iter().any(|own| name.starts_with(own)))
    }
    /// `[10..20]`, counted from nothing, as lines.
    fn slice(&mut self) -> Told<Option<(i64, i64)>> {
        if self.c(0) != b'[' {
            return Ok(None);
        }
        let own = self.kind()?;
        let range = range_of(&own[1..own.len() - 1]);
        Ok(range.map(|(first, last)| (first + 1, last + 1)))
    }
}

fn named(name: &str) -> Piece {
    Piece::Name {
        name: name.to_owned(),
        quoted: false,
    }
}

/// The one value a list comes to.
pub fn value_of(list: &[Pipeline]) -> Option<&Value> {
    match list {
        [pipeline] => match pipeline.as_slice() {
            [Node::Value(value)] => Some(value),
            _ => None,
        },
        _ => None,
    }
}

/// The texts a value comes to, as they are said one after another.
struct Says {
    words: Option<Vec<Word>>,
    /// The sign that stood before the next one.
    joins: u8,
}
impl Default for Says {
    fn default() -> Self {
        Self {
            words: Some(Vec::new()),
            joins: 0,
        }
    }
}
impl Says {
    fn say(&mut self, word: Word) {
        let Some(words) = &mut self.words else {
            return;
        };
        match (words.last_mut(), std::mem::take(&mut self.joins)) {
            (None, 0) => words.push(word),
            (Some(_), b',') => words.push(Word {
                joined: true,
                ..word
            }),
            (Some(last), b'+') => last.pieces.extend(word.pieces),
            _ => self.words = None,
        }
    }
}

/// A word as it is read, its letters in one piece up to whatever stands for something.
#[derive(Default)]
struct Built {
    pieces: Vec<Piece>,
}
impl Built {
    fn add(&mut self, piece: Piece) {
        match piece {
            Piece::Text(text) => self.text(&text),
            piece => self.pieces.push(piece),
        }
    }
    fn text(&mut self, text: &str) {
        match self.pieces.last_mut() {
            Some(Piece::Text(before)) => before.push_str(text),
            _ if text.is_empty() => {}
            _ => self.pieces.push(Piece::Text(text.to_owned())),
        }
    }
    /// Letters between quotes, whose braces are letters as well.
    fn quoted(&mut self, text: &str) {
        match text.contains('{') {
            true => self.text(&text.replace('{', BRACE)),
            false => self.text(text),
        }
    }
    fn list(&mut self, list: List, raw: &str) {
        self.pieces.push(Piece::List {
            list,
            raw: raw.to_owned(),
        });
    }
    fn word(mut self, quoted: bool) -> Word {
        if self.pieces.is_empty() {
            self.pieces.push(Piece::Text(String::new()));
        }
        Word {
            pieces: self.pieces,
            quoted,
            joined: false,
        }
    }
}

/// What a file is marked with, which changes as they are set.
const MARKS: [&str; 8] = [
    "attributes",
    "isreadonly",
    "creationtime",
    "creationtimeutc",
    "lastwritetime",
    "lastwritetimeutc",
    "lastaccesstime",
    "lastaccesstimeutc",
];

/// What .NET's own types do without changing anything, by the names of their methods.
const METHODS: &[&str] = &[
    "substring",
    "min",
    "max",
    "trim",
    "trimend",
    "trimstart",
    "split",
    "replace",
    "indexof",
    "lastindexof",
    "contains",
    "startswith",
    "endswith",
    "tostring",
    "padleft",
    "padright",
    "join",
    "format",
    "tolower",
    "toupper",
    "tolowerinvariant",
    "toupperinvariant",
    "gettype",
    "readalltext",
    "readalllines",
    "readlines",
    "readallbytes",
    "getfilename",
    "getfilenamewithoutextension",
    "getdirectoryname",
    "getextension",
    "getfullpath",
    "combine",
    "exists",
    "matches",
    "match",
    "ismatch",
    "round",
    "floor",
    "ceiling",
    "abs",
    "parse",
    "tryparse",
    "escape",
    "unescape",
    "getenumerator",
    "containskey",
    "equals",
    "getstring",
    "getbytes",
    "getbytecount",
    "insert",
    "remove",
    "toarray",
    "getrelativepath",
    "isnullorempty",
    "isnullorwhitespace",
    "new",
    "parseexact",
    "tolocaltime",
    "touniversaltime",
    "adddays",
    "addhours",
    "addminutes",
    "addseconds",
    "fromunixtimeseconds",
    "fromunixtimemilliseconds",
    "frombase64string",
    "tobase64string",
    "item",
    "count",
    "reverse",
    "sort",
    "getcreationtime",
    "getlastwritetime",
    "isletter",
    "isdigit",
    "pow",
    "sqrt",
    "sum",
    "concat",
];
