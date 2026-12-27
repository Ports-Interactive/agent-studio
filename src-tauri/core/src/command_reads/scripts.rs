//! What the small scripts of sed and awk let through of a file, and whether they do anything else
//! (src/lib/command-reads.ts).
use super::{
    joined,
    shell::{count, is_blank, is_digit, is_name, is_space},
    Lines,
};
use std::sync::LazyLock;

/// What a script lets through of what it reads: some lines, those that hold something, or all.
#[derive(Debug, Default, PartialEq)]
pub struct Lets {
    pub lines: Vec<Lines>,
    pub text: Option<String>,
}

/// A command of sed: the lines it is for, what it does with them, and the flags of an `s`.
pub struct SedCommand<'a> {
    from: &'a str,
    to: &'a str,
    not: bool,
    does: u8,
    flags: &'a str,
}

fn at(text: &str, at: usize) -> u8 {
    text.as_bytes().get(at).copied().unwrap_or(0)
}

/// The commands of a script of sed, those of a block after the one that opens it.
pub fn sed_commands(script: &str) -> Vec<SedCommand<'_>> {
    let mut found = Vec::new();
    let mut rest = script;
    loop {
        rest = rest.trim_start_matches(|c: char| {
            u8::try_from(c).is_ok_and(|c| is_blank(c) || c == b';' || c == b'}')
        });
        let (from, mut own) = sed_address(rest);
        let mut to = "";
        if let Some(next) = own
            .trim_start()
            .strip_prefix(',')
            .filter(|_| !from.is_empty())
        {
            (to, own) = sed_address(next.trim_start());
        }
        own = own.trim_start();
        let not = own.starts_with('!');
        if not {
            own = own[1..].trim_start();
        }
        if own.is_empty() {
            return found;
        }
        let does = at(own, 0);
        // A letter that is none of sed's is gone past whole.
        let mut end = own.chars().next().map_or(1, char::len_utf8);
        if does == b's' || does == b'y' {
            let sign = at(own, 1);
            end = sed_end(own, 2, sign, true);
            end = sed_end(own, end + 1, sign, false) + 1;
        }
        let begins = end.min(own.len());
        // A text or a file's name goes on to the end of its line.
        let ends: &[u8] = if b"aicrRwW".contains(&does) {
            b"\n"
        } else {
            b";\n}"
        };
        end = begins;
        while does != b'{' && end < own.len() && !ends.contains(&at(own, end)) {
            end += 1;
        }
        found.push(SedCommand {
            from,
            to,
            not,
            does,
            flags: own.get(begins..end).unwrap_or_default(),
        });
        rest = own.get(end..).unwrap_or_default();
    }
}
/// Where what begins at `from` ends, a pattern or what takes its place, by the sign after it.
fn sed_end(text: &str, from: usize, sign: u8, pattern: bool) -> usize {
    let mut end = from;
    while end < text.len() && at(text, end) != sign {
        match at(text, end) {
            b'\\' => end += 1,
            b'[' if pattern => {
                // The sign is a letter like any other in `[^/]`.
                let from = end + if at(text, end + 1) == b'^' { 3 } else { 2 };
                let rest = text.as_bytes().get(from..).unwrap_or_default();
                if let Some(close) = rest.iter().position(|c| *c == b']') {
                    end = from + close;
                }
            }
            _ => {}
        }
        end += 1;
    }
    end
}
/// The address a command of sed begins with, `10`, `$`, `+5` or `/word/`, and what follows it.
fn sed_address(text: &str) -> (&str, &str) {
    match at(text, 0) {
        b'/' => match sed_end(text, 1, b'/', true) {
            end if end < text.len() => text.split_at(end + 1),
            _ => ("", text),
        },
        b'$' => text.split_at(1),
        first => {
            let plus = usize::from(first == b'+');
            let digits = text[plus..].bytes().take_while(|c| is_digit(*c)).count();
            match count(&text[plus..plus + digits]) {
                Some(_) => text.split_at(plus + digits),
                None => ("", text),
            }
        }
    }
}
/// Whether a script of sed writes a file or runs a program: `w a.txt`, `s/a/b/w a.txt`.
pub fn sed_writes(commands: &[SedCommand]) -> bool {
    commands.iter().any(|own| {
        b"wWe".contains(&own.does) || (own.does == b's' && own.flags.contains(['w', 'e']))
    })
}
/// What a script of sed lets through.
pub fn sed_script(commands: &[SedCommand], silent: bool) -> Lets {
    let mut lets = Lets::default();
    let number = |own: &str| count(own.strip_prefix('+').unwrap_or(own)).unwrap_or(0);
    for own in commands {
        if !silent {
            // Up to a line and no further: `sed 40q`.
            let quits = own.does == b'q' && commands.len() == 1;
            if let Some(last) = count(own.from).filter(|last| quits && *last > 0) {
                lets.lines.push((1, last));
            }
            continue;
        }
        if own.from.is_empty() || own.not || !b"p{=".contains(&own.does) {
            continue;
        }
        let pattern = [own.from, own.to]
            .into_iter()
            .find(|side| side.starts_with('/'));
        if let Some(pattern) = pattern {
            let text = pattern[1..pattern.len() - 1].to_owned();
            lets.text.get_or_insert(text);
        } else if own.from == "$" {
            lets.lines.push((-1, 0));
        } else {
            let (first, more) = (number(own.from), number(own.to));
            let last = match own.to {
                "" => first,
                "$" => 0,
                to if to.starts_with('+') => first + more,
                _ => more,
            };
            if first > 0 {
                let last = if last == 0 { 0 } else { first.max(last) };
                lets.lines.push((first, last));
            }
        }
    }
    match lets.text {
        Some(_) => lets.lines.clear(),
        None => lets.lines = joined(&lets.lines),
    }
    lets
}

/// Whether a script of awk writes a file or runs a program.
pub fn awk_writes(script: &str) -> bool {
    let bytes = script.as_bytes();
    let (mut prints, mut before) = (false, b' ');
    let mut place = 0;
    while place < bytes.len() {
        let c = bytes[place];
        if c == b'"' || (c == b'/' && b"(,~!&|{;\n ".contains(&before)) {
            place += 1;
            while place < bytes.len() && bytes[place] != c && bytes[place] != b'\n' {
                place += if bytes[place] == b'\\' { 2 } else { 1 };
            }
            before = c;
            place += 1;
            continue;
        }
        let rest = &bytes[place..];
        if rest.starts_with(b"system") {
            return true;
        }
        prints |= rest.starts_with(b"print");
        if b";}\n".contains(&c) {
            prints = false;
        }
        if c == b'>' && prints {
            return true;
        }
        if c == b'|' {
            if rest.get(1) != Some(&b'|') {
                return true;
            }
            place += 1;
        }
        // A space after a name does not make the slash that follows it a pattern's.
        if !(is_space(c) && (is_name(before) || before == b' ')) {
            before = c;
        }
        place += 1;
    }
    false
}

/// What a script of awk lets through, and whether it prints those lines as they are.
#[derive(Debug, Default, PartialEq)]
pub struct AwkLets {
    pub lines: Option<Lines>,
    pub text: Option<String>,
    pub plain: bool,
}
pub fn awk_script(script: &str) -> AwkLets {
    static RANGE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"^NR(>=|>|==)([0-9]{1,9})(?:&&NR(<=|<)([0-9]{1,9})|,NR==([0-9]{1,9}))?$")
            .expect("the lines a script of awk is for")
    });
    static UNTIL: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"^NR(<=|<)([0-9]{1,9})$").expect("the lines up to one")
    });
    let own = script.trim();
    let (test, body) = match own.split_once('{') {
        None => (own, ""),
        Some((test, body)) => {
            let body = body.strip_suffix('}').unwrap_or(body).trim_end();
            (test, body.strip_suffix(';').unwrap_or(body).trim())
        }
    };
    let plain = matches!(body, "" | "print" | "print $0");
    let test: String = test.split_whitespace().collect();
    let test = test.replace("FNR", "NR");
    let lets = |lines: Lines| AwkLets {
        lines: Some(lines),
        text: None,
        plain,
    };
    if let Some(found) = RANGE.captures(&test) {
        let number = |at: usize| found.get(at).and_then(|own| count(own.as_str()));
        let sign = found.get(1).map_or("", |own| own.as_str());
        let first = number(2).unwrap_or(0) + i64::from(sign == ">");
        let less = found.get(3).is_some_and(|own| own.as_str() == "<");
        return lets(match (number(5), number(4)) {
            (Some(last), _) => (first, last),
            (None, Some(last)) => (first, last - i64::from(less)),
            (None, None) => (first, if sign == "==" { first } else { 0 }),
        });
    }
    if let Some(found) = UNTIL.captures(&test) {
        let last = count(&found[2]).unwrap_or(0);
        return lets((1, last - i64::from(&found[1] == "<")));
    }
    let text = match own.starts_with('/') {
        true => sed_address(own).0,
        false => "",
    };
    AwkLets {
        text: (text.len() > 2).then(|| text[1..text.len() - 1].to_owned()),
        ..AwkLets::default()
    }
}
