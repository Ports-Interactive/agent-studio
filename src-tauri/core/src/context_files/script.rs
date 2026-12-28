//! Which files a piece of code changes and which commands it runs, as far as it says so itself: JavaScript,
//! Python, and the calls of .NET a script of PowerShell makes. It runs nothing, and what it cannot tell it
//! says it cannot.
use super::expression::{receiver, Code, With};
use regex::Regex;
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

fn regex(text: &str) -> Regex {
    Regex::new(text).expect("a pattern of this app's own")
}

/// The calls that change the file they are given first, second, or both.
static FIRST: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?i)(?:^|[^a-z0-9_])(?:write_?(?:text_?)?file|write_?json|append_?file|output_?(?:file|json)|ensure_?(?:dir|file)|empty_?dir|rimraf|file_put_contents|writeall[a-z]*|appendall[a-z]*|createwritestream|truncate|unlink|rmtree|rmdir|rm|remove(?:sync|dirs)|mkdirp?|makedirs|(?:os|fs|fse|fsp|promises|deno)\.remove|(?-i:Bun|File|IO)\.(?:write|delete))(?:sync)?\s*\(",
    )
});
static SECOND: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"(?i)(?:^|[^a-z0-9_])(?:copy_?file|copy2|copytree|cpsync|copysync)(?:sync)?\s*\(")
});
/// A link in its folder that leads elsewhere would have it write there by a name of its own.
static BOTH: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?i)(?:^|[^a-z0-9_])(?:rename|renames|os\.replace|move_?file|movesync|(?:sym)?linksync|(?:os|fs|fsp|promises)\.link)(?:sync)?\s*\(",
    )
});
/// The same by names that say something else as well, unless two paths are given: `copy(a, b)` of `shutil`, `cp(a, b)`.
static PAIRS: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?:^|[^A-Za-z0-9_])(cp|copy|move|mv|symlink)\s*\("));
/// What says that a file is read and written over at once.
static IN_PLACE: LazyLock<Regex> = LazyLock::new(|| regex(r"\binplace\s*=\s*(?:True|1)\b"));
/// What code calls by another name than its own: `import shutil as sh`, `from os import remove`, `{ rm: drop }`,
/// `{ rm as drop }` and `drop = fs.rm`.
static MODULES: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?m)(?:^|;)\s*import\s+([^\n;#'\x22]+)"));
static IMPORTS: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?m)(?:^|;)\s*from\s+([\w.]+)\s+import\s+(\([^()]*\)|[^\n;#]+)"));
static TAKEN: LazyLock<Regex> = LazyLock::new(|| regex(r"\{([^{}]*)\}\s*(?:=|from\b)"));
static GIVEN: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r#"(?m)(?:^|[^\w.$])([A-Za-z_$][\w$]*)\s*=\s*((?:require\(\s*["'][^"'\n]*["']\s*\)|[A-Za-z_$][\w$]*)(?:\.[A-Za-z_$][\w$]*)+)\s*(?:[;,)]|$)"#,
    )
});
static NAME: LazyLock<Regex> = LazyLock::new(|| regex(r"[A-Za-z_$][\w$]*"));
/// What `from … import *` has called by a bare name that says nothing by itself.
const STARRED: [(&str, &str); 7] = [
    ("os", "remove"),
    ("os", "replace"),
    ("os", "link"),
    ("subprocess", "run"),
    ("subprocess", "call"),
    ("subprocess", "getoutput"),
    ("subprocess", "getstatusoutput"),
];
/// What .NET has by the names of its classes, and what is made of one to write with.
static NET: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?i)\[(?:System\.)?IO\.(?:File|Directory|FileInfo|DirectoryInfo|StreamWriter|FileStream)\]::(\w+)\s*\(",
    )
});
static WRITER: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r#"(?i)\bNew-Object\s+(?:-TypeName\s+)?(?:System\.)?IO\.(?:StreamWriter|FileStream)\s*(?:-ArgumentList\s+)?\(?\s*("[^"\n]*"|'[^'\n]*'|\$\w+)"#,
    )
});
/// Those of a path that changes what it leads to.
static OWN: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"\.(?:write_text|write_bytes|unlink|touch|rename|replace|rmdir|mkdir|symlink_to|hardlink_to)\(",
    )
});
/// The ways to open a file, and the mode by which one is opened to be changed.
static OPENS: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"(?:^|[^A-Za-z0-9_.])f?open\s*\(|(?:^|[^A-Za-z0-9_])openSync\s*\(|\.open\s*\(")
});
/// What is given by a name: `dst='a.md'`.
static NAMED: LazyLock<Regex> = LazyLock::new(|| regex(r"^(\w+)\s*=\s*([^=\s].*)$"));
/// The same in a list of names: `{ to: 'a.md' }`.
static KEYED: LazyLock<Regex> =
    LazyLock::new(|| regex(r#"(?s)^(?:[A-Za-z_$][\w$]*|"[^"\n]*"|'[^'\n]*')\s*:\s*(.+)$"#));
static MODE: LazyLock<Regex> =
    LazyLock::new(|| regex(r#"^(?:mode\s*=\s*)?["'][rbtsU]*[wax+][rwaxbtsU+]*["']$"#));
/// The ways of Perl and Ruby: a file that is opened to be written by a sign before its name, or by one before that, and
/// calls without brackets.
static SIGNED: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r#"\bopen\s*\(?[^,;()]*,\s*["']\+?>{1,2}\s*(?:([^"'\s][^"']*)["']|[^"',]*["']\s*,\s*([^,;)]+))"#,
    )
});
static BARE: LazyLock<Regex> = LazyLock::new(|| {
    regex(r#"\b(?:unlink|rmtree|File\.(?:write|delete)|FileUtils\.\w+)\s+("[^"\n]*"|'[^'\n]*')"#)
});
/// What goes to a folder, and what runs a command.
static GOES: LazyLock<Regex> = LazyLock::new(|| regex(r"(?:^|[^A-Za-z0-9_])chdir\s*\("));
static RUNS: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?i)(?:^|[^a-z0-9_])(?:execa?|execsync|execfile|spawn|system|popen|shell_exec|passthru|check_output|check_call|create_subprocess_\w+|subprocess\.(?:run|call|getoutput|getstatusoutput))(?:sync)?\s*\(",
    )
});
/// The same as a template of its own: `$`rm ${file}``.
static SHELLED: LazyLock<Regex> = LazyLock::new(|| regex(r"\$`([^`]+)`"));
static CWD: LazyLock<Regex> = LazyLock::new(|| regex(r#"\bcwd["']?\s*[:=]\s*([^,}\n]+)"#));
/// A call, or what reads as one, by its name, and what a piece of code calls something of its own.
static CALLED: LazyLock<Regex> = LazyLock::new(|| regex(r"([A-Za-z_$][\w$]*)\s*\("));
static DEFINES: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"\b(?:function\s*\*?|def|class|sub)\s+([A-Za-z_$][\w$]*)|([A-Za-z_$][\w$]*)\s*[=:]\s*(?:async\s*)?(?:function\b|\([^()]*\)\s*=>|[\w$]+\s*=>|lambda\b)|(?m:^)\s*(?:async\s+|static\s+)*([A-Za-z_$][\w$]*)\s*\([^()]*\)\s*\{",
    )
});
/// What a word before a bracket may be that is no call.
const WORDS: [&str; 24] = [
    "if", "elif", "else", "for", "foreach", "while", "until", "switch", "catch", "except", "with",
    "return", "yield", "await", "in", "of", "is", "and", "or", "not", "new", "typeof", "function",
    "assert",
];
/// The calls that make nothing of a path but another one, a text or what it says: what is handed to any other is known
/// to none here to stay as it is.
const READS: [&str; 253] = [
    "abspath",
    "access",
    "accesssync",
    "add",
    "all",
    "any",
    "append",
    "array",
    "as_posix",
    "assert",
    "assign",
    "at",
    "basename",
    "bool",
    "boolean",
    "buffer",
    "bytes",
    "charat",
    "cmp",
    "cmpfiles",
    "combine",
    "commonpath",
    "commonprefix",
    "compile",
    "concat",
    "contains",
    "context_diff",
    "count",
    "counter",
    "createhash",
    "createreadstream",
    "date",
    "debug",
    "decode",
    "decodeuri",
    "decodeuricomponent",
    "deepequal",
    "defaultdict",
    "dict",
    "digest",
    "dir",
    "dircmp",
    "dirname",
    "disk_usage",
    "dumps",
    "echo",
    "encode",
    "encodeuri",
    "encodeuricomponent",
    "endswith",
    "entries",
    "enumerate",
    "enumeratefiles",
    "equal",
    "error",
    "escape",
    "every",
    "exception",
    "exists",
    "existssync",
    "expanduser",
    "expandvars",
    "extend",
    "extname",
    "fileurltopath",
    "filter",
    "find",
    "findall",
    "findindex",
    "finditer",
    "flat",
    "flatmap",
    "float",
    "foreach",
    "format",
    "freeze",
    "from",
    "fromentries",
    "fspath",
    "fullmatch",
    "get",
    "get_close_matches",
    "getatime",
    "getctime",
    "getdirectoryname",
    "getextension",
    "getfilename",
    "getfiles",
    "getfullpath",
    "getline",
    "getlines",
    "getmtime",
    "getsize",
    "glob",
    "globsync",
    "guess_type",
    "has",
    "hash",
    "hexdigest",
    "htmldiff",
    "iglob",
    "includes",
    "index",
    "indexof",
    "info",
    "insert",
    "inspect",
    "int",
    "is_dir",
    "is_file",
    "is_relative_to",
    "is_symlink",
    "isabs",
    "isabsolute",
    "isarray",
    "isdir",
    "isfile",
    "isinstance",
    "islink",
    "join",
    "joinpath",
    "keys",
    "lastindexof",
    "len",
    "list",
    "listdir",
    "ljust",
    "loads",
    "localecompare",
    "log",
    "lower",
    "lstat",
    "lstatsync",
    "lstrip",
    "make_file",
    "make_table",
    "map",
    "match",
    "matchall",
    "max",
    "md5",
    "min",
    "ndiff",
    "normalize",
    "normcase",
    "normpath",
    "number",
    "object",
    "ok",
    "opendir",
    "opendirsync",
    "padend",
    "padstart",
    "parse",
    "parsefloat",
    "parseint",
    "partition",
    "path",
    "pathtofileurl",
    "posixpath",
    "pp",
    "pprint",
    "print",
    "printf",
    "println",
    "purepath",
    "pureposixpath",
    "purewindowspath",
    "push",
    "puts",
    "quote",
    "realpath",
    "realpathsync",
    "reduce",
    "regexp",
    "relative",
    "relative_to",
    "relpath",
    "removeprefix",
    "removesuffix",
    "repeat",
    "replace",
    "replaceall",
    "repr",
    "resolve",
    "reverse",
    "rfind",
    "rglob",
    "rjust",
    "rpartition",
    "rsplit",
    "rstrip",
    "runtimeerror",
    "samefile",
    "scandir",
    "search",
    "sequencematcher",
    "set",
    "sha1",
    "sha256",
    "slice",
    "some",
    "sort",
    "sorted",
    "splice",
    "split",
    "splitdrive",
    "splitext",
    "splitlines",
    "sprintf",
    "startswith",
    "stat",
    "statfssync",
    "statsync",
    "str",
    "strictequal",
    "string",
    "stringify",
    "strip",
    "structuredclone",
    "sub",
    "subn",
    "substr",
    "substring",
    "sum",
    "table",
    "test",
    "tolower",
    "tolowercase",
    "toupper",
    "touppercase",
    "trim",
    "trimend",
    "trimstart",
    "tuple",
    "typeerror",
    "unified_diff",
    "unquote",
    "unshift",
    "update",
    "upper",
    "url",
    "valueerror",
    "values",
    "walk",
    "walksync",
    "warn",
    "which",
    "windowspath",
    "with_name",
    "with_suffix",
    "write",
    "zip",
];

/// What code hands to calls of which nobody here knows that they only read, each by its name: the paths among that.
/// Those that are known to change a file, or run a command, say so themselves (`does`).
pub fn hands(text: &str, with: With, is_power: bool) -> Vec<(String, String)> {
    hands_so(&renamed(text), with, is_power)
}

fn hands_so<'a>(text: &'a str, with: With<'a>, is_power: bool) -> Vec<(String, String)> {
    let code = Code::new(text, with);
    let mut own: HashSet<&str> = HashSet::new();
    for found in DEFINES.captures_iter(text) {
        own.extend(found.iter().skip(1).flatten().map(|own| own.as_str()));
    }
    let known = [&FIRST, &SECOND, &BOTH, &OPENS, &RUNS, &GOES].into_iter();
    let known = known.flat_map(|own| own.find_iter(text).map(|own| own.end()));
    let paired = PAIRS.captures_iter(text).filter_map(|own| own.get(0));
    let net = NET.captures_iter(text).filter_map(|own| own.get(0));
    let known = known.chain(paired.chain(net).map(|own| own.end()));
    let known: HashSet<usize> = known.collect();
    let mut all = Vec::new();
    for found in CALLED.captures_iter(text) {
        let (Some(whole), Some(name)) = (found.get(0), found.get(1)) else {
            continue;
        };
        let called = name.as_str().to_ascii_lowercase();
        // A command of PowerShell stands apart from what it is given in brackets.
        let is_apart = is_power
            && whole
                .as_str()
                .trim_end_matches('(')
                .ends_with(char::is_whitespace);
        // What Python is to look for its modules in is where it takes others' code from.
        let is_taken = matches!(called.as_str(), "append" | "extend" | "insert")
            && text[..name.start()].ends_with("sys.path.");
        let reads = called.starts_with("read") || READS.contains(&called.as_str()) && !is_taken;
        if is_apart
            || reads
            || known.contains(&whole.end())
            || own.contains(name.as_str())
            || WORDS.contains(&called.as_str())
        {
            continue;
        }
        let (mut given, _) = code.given(text, whole.end());
        while let Some(own) = given.pop() {
            let named = NAMED.captures(own).and_then(|own| own.get(2));
            let named = named.or(KEYED.captures(own).and_then(|own| own.get(1)));
            let own = named.map_or(own, |own| own.as_str());
            // The parts of a list, or of what is given by names.
            if own.starts_with(['[', '{']) {
                given.extend(code.given(own, 1).0);
                continue;
            }
            // Code that is taken in from elsewhere may do anything, and what is no code nothing.
            let is_code = |path: &String| {
                let takes = matches!(called.as_str(), "require" | "import");
                !takes || !path.to_ascii_lowercase().ends_with(".json")
            };
            let paths = code.paths(own).into_iter().flatten().filter(is_code);
            all.extend(paths.map(|path| (called.clone(), path)));
        }
    }
    all
}

/// What stands where nobody knows what is put: in a command, or for one.
pub const UNTOLD: &str = "$";

/// A command a piece of code runs, as far as that says it: what it works out stands as `$`.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub command: String,
    /// The folder it runs in, where it says one.
    pub cwd: Option<String>,
}

/// What a piece of code does.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Does {
    /// The files it changes, by each of its calls that do: none for one whose path it works out, and with that each of
    /// those it may be.
    pub changes: Vec<Option<String>>,
    /// The folders it goes to.
    pub goes: Vec<Option<String>>,
    pub runs: Vec<Run>,
}

/// One word of a command, as a shell would be given it.
fn word<'a>(code: &Code<'a>, own: &'a str) -> String {
    match code.said(own) {
        Some((text, true)) if !text.contains('\'') => format!("'{text}'"),
        Some((text, true)) => text,
        Some((text, false)) => format!("{text}{UNTOLD}"),
        None => UNTOLD.into(),
    }
}

/// The command that `parts` have run: all in one text, or its program and what that is given.
fn command<'a>(code: &Code<'a>, parts: &[&'a str]) -> Option<String> {
    let list = |own: &'a str| {
        own.strip_prefix(['[', '('])?;
        let (words, _) = code.given(own, 1);
        let words = words.into_iter().filter(|own| !own.is_empty());
        let words = words.map(|own| word(code, own));
        Some(words.collect::<Vec<_>>().join(" "))
    };
    let first = parts.first().filter(|own| !own.is_empty())?;
    let begins = match list(first) {
        Some(own) => own,
        None => match code.said(first)? {
            (text, true) => text,
            (text, false) => format!("{text} {UNTOLD}"),
        },
    };
    let more = parts.get(1).and_then(|own| list(own));
    Some(match more {
        Some(more) => format!("{begins} {more}"),
        None => begins,
    })
}

/// What a piece of code does, as it is run `with`.
pub fn does(text: &str, with: With) -> Does {
    does_so(&renamed(text), with)
}

/// `text` with each call by the name its language has for it, where it says that of another.
fn renamed(text: &str) -> Cow<'_, str> {
    let is_name = |own: &str| NAME.find(own).is_some_and(|found| found.as_str() == own);
    // What it is called by, with what stands behind that, and what it is.
    let mut names: HashMap<(&str, char), String> = HashMap::new();
    for own in MODULES.captures_iter(text) {
        let all = own.get(1).map_or("", |own| own.as_str());
        for (own, name) in all.split(',').filter_map(|own| own.split_once(" as ")) {
            names.insert((name.trim(), '.'), own.trim().to_owned());
        }
    }
    for own in IMPORTS.captures_iter(text) {
        let (of, all) = (&own[1], own.get(2).map_or("", |own| own.as_str()));
        for own in all.split(['(', ',', ')']).map(str::trim) {
            let (real, name) = own.split_once(" as ").unwrap_or((own, own));
            if own == "*" {
                let starred = STARRED.iter().filter(|(module, _)| *module == of);
                let starred = starred.map(|(of, name)| ((*name, '('), format!("{of}.{name}")));
                names.extend(starred);
            }
            names.insert((name.trim(), '('), format!("{of}.{}", real.trim()));
        }
    }
    for own in TAKEN.captures_iter(text) {
        for own in own.get(1).map_or("", |own| own.as_str()).split(',') {
            let own = own.split_once(':').or(own.split_once(" as "));
            if let Some((real, name)) = own.filter(|(real, _)| is_name(real.trim())) {
                names.insert((name.trim(), '('), real.trim().to_owned());
            }
        }
    }
    for own in GIVEN.captures_iter(text) {
        let (Some(name), Some(real)) = (own.get(1), own.get(2)) else {
            continue;
        };
        // What it is a part of may go by another name itself.
        let real = real.as_str();
        let whole = real.split_once('.').and_then(|(first, rest)| {
            let module = names.get(&(first, '.'))?;
            Some(format!("{module}.{rest}"))
        });
        names.insert((name.as_str(), '('), whole.unwrap_or(real.to_owned()));
    }
    if names.is_empty() {
        return text.into();
    }
    let (mut out, mut from) = (String::new(), 0);
    for own in NAME.find_iter(text) {
        let next = text[own.end()..].trim_start().chars().next();
        let known = next.and_then(|next| names.get(&(own.as_str(), next)));
        let is_other = |real: &&String| *real != own.as_str();
        let is_part = text[..own.start()].ends_with('.');
        if let Some(real) = known.filter(is_other).filter(|_| !is_part) {
            out.push_str(&text[from..own.start()]);
            out.push_str(real);
            from = own.end();
        }
    }
    out.push_str(&text[from..]);
    out.into()
}

/// Whether a file is opened to be changed where it is opened with this: what nobody can tell may say so.
fn writes<'a>(code: &Code<'a>, mode: &'a str) -> bool {
    // A name may say it as well as a text does.
    if let Some((said, true)) = code.said(mode) {
        return MODE.is_match(&format!("'{said}'"));
    }
    let is_text = mode.starts_with(['"', '\'']);
    let is_other = mode.starts_with(|c: char| c.is_ascii_digit() || c == '(')
        || mode.starts_with("function")
        || mode.contains("=>");
    match (is_text, is_other) {
        (true, _) => MODE.is_match(mode),
        (false, true) => false,
        (false, false) => {
            let flags = mode.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
            let mut flags = flags.filter(|own| own.starts_with("O_")).peekable();
            let only_reads = [
                "O_RDONLY",
                "O_BINARY",
                "O_CLOEXEC",
                "O_NONBLOCK",
                "O_DIRECTORY",
            ];
            flags.peek().is_none() || !flags.all(|own| only_reads.contains(&own))
        }
    }
}

fn does_so<'a>(text: &'a str, with: With<'a>) -> Does {
    let code = Code::new(text, with);
    let mut all = Does::default();
    let given = |from: usize| {
        let (mut own, _) = code.given(text, from);
        // The last of them may end with a comma too.
        while own.last().is_some_and(|own| own.is_empty()) {
            own.pop();
        }
        own
    };
    let told = |own: Option<&&'a str>| own.map_or(vec![None], |own| code.paths(own));
    for own in FIRST.find_iter(text) {
        // One that is given nothing is a path's own.
        let given = given(own.end());
        let own = given.first().into_iter();
        all.changes.extend(own.flat_map(|own| told(Some(own))));
    }
    for own in SECOND.find_iter(text) {
        all.changes.extend(told(given(own.end()).get(1)));
    }
    for own in BOTH.find_iter(text) {
        let given = given(own.end());
        all.changes.extend(told(given.first()));
        all.changes.extend(told(given.get(1)));
    }
    for own in PAIRS.captures_iter(text) {
        let Some(all_of_it) = own.get(0) else {
            continue;
        };
        let (mut from, mut to) = (None, None);
        for (at, own) in given(all_of_it.end()).into_iter().enumerate() {
            let named = NAMED.captures(own);
            let named = named.and_then(|own| Some((own.get(1)?.as_str(), own.get(2)?.as_str())));
            match (named, at) {
                (Some(("dst" | "dest" | "destination" | "target" | "to", own)), _) => {
                    to = Some(own);
                }
                (Some(("src" | "source", own)), _) => from = Some(own),
                // An option is no path.
                (Some(_), _) => {}
                (None, _) if own.starts_with('{') => {}
                (None, 0) => from = Some(own),
                (None, 1) => to = Some(own),
                (None, _) => {}
            }
        }
        if to.is_none() {
            continue;
        }
        if !matches!(&own[1], "cp" | "copy") {
            all.changes.extend(told(from.as_ref()));
        }
        all.changes.extend(told(to.as_ref()));
    }
    for own in IN_PLACE.find_iter(text) {
        // The call it is given to.
        let mut deep = 0;
        let mut before = text[..own.start()].char_indices().rev();
        let opens = before.find(|(_, c)| {
            deep += i32::from(*c == ')') - i32::from(*c == '(');
            deep < 0
        });
        if let Some((at, _)) = opens {
            all.changes.extend(told(given(at + 1).first()));
        }
    }
    for own in NET.captures_iter(text) {
        let Some(all_of_it) = own.get(0) else {
            continue;
        };
        let (name, given) = (own[1].to_lowercase(), given(all_of_it.end()));
        let reads = ["read", "get", "exists", "enumerate", "openread", "opentext"];
        // `WriteAllText` and its like are known by their names.
        let is_known = name.starts_with("writeall") || name.starts_with("appendall");
        if is_known || reads.iter().any(|own| name.starts_with(own)) {
            continue;
        }
        if name != "copy" {
            all.changes.extend(told(given.first()));
        }
        if matches!(name.as_str(), "copy" | "move" | "replace") {
            all.changes.extend(told(given.get(1)));
        }
    }
    for own in WRITER.captures_iter(text) {
        all.changes
            .extend(told(own.get(1).map(|own| own.as_str()).as_ref()));
    }
    // `fs.rename(…)` is a call of its own, and no path.
    let module = |of: &str| {
        let last = of.rsplit('.').next().unwrap_or(of);
        [
            "fs", "fse", "fsp", "os", "io", "promises", "shutil", "codecs",
        ]
        .contains(&last)
    };
    for own in OWN.find_iter(text) {
        let (of, given) = (receiver(text, own.start()), given(own.end()));
        // A path takes the place of one other. A text has a part of it replaced by something.
        let is_text = own.as_str() == ".replace(" && given.len() != 1;
        if is_text || module(of) {
            continue;
        }
        all.changes.extend(told(Some(&of)));
        let both = ["link_to(", "rename(", "replace("];
        if both.iter().any(|end| own.as_str().ends_with(end)) {
            all.changes.extend(told(given.first()));
        }
    }
    for own in OPENS.find_iter(text) {
        // A path is asked to open itself, and is given how alone.
        let of = own.as_str().starts_with('.');
        let of = of.then(|| receiver(text, own.start()));
        let first = given(own.end()).first().copied().unwrap_or_default();
        let itself: Option<Vec<Option<String>>> = of
            .filter(|of| !module(of))
            .map(|of| code.paths(of))
            .filter(|own| own.iter().any(Option::is_some) || MODE.is_match(first));
        if let Some(paths) = itself {
            let how = given(own.end()).into_iter().filter_map(|own| {
                let named = NAMED.captures(own);
                match named.and_then(|own| Some((own.get(1)?.as_str(), own.get(2)?.as_str()))) {
                    Some(("mode", own)) => Some(own),
                    Some(_) => None,
                    None => Some(own),
                }
            });
            if how.into_iter().any(|own| writes(&code, own)) {
                all.changes.extend(paths);
            }
            continue;
        }
        let named = |own: &&'a str| {
            let found = NAMED.captures(own)?;
            Some((found.get(1)?.as_str(), found.get(2)?.as_str()))
        };
        let (mut path, mut rest) = (None, Vec::new());
        for own in given(own.end()) {
            match named(&own) {
                Some(("file" | "path" | "filename" | "name", own)) => path = Some(own),
                Some(("mode" | "flags" | "flag", own)) => rest.push(own),
                // How its text is read.
                Some(_) => {}
                None if path.is_none() => path = Some(own),
                None => rest.push(own),
            }
        }
        if rest.iter().any(|own| writes(&code, own)) {
            all.changes.extend(told(path.as_ref()));
        }
    }
    for own in SIGNED.captures_iter(text) {
        let named = own.get(1).map(|own| own.as_str().to_owned());
        let given = own.get(2).and_then(|own| code.path(own.as_str()));
        all.changes.push(named.or(given));
    }
    for own in BARE.captures_iter(text) {
        all.changes
            .push(own.get(1).and_then(|own| code.path(own.as_str())));
    }
    for own in GOES.find_iter(text) {
        all.goes.extend(told(given(own.end()).first()));
    }
    for own in RUNS.find_iter(text) {
        let given = given(own.end());
        // What a pattern is asked for in a text is no command.
        let is_pattern = own.as_str().trim_end().ends_with("exec(");
        let command = command(&code, &given);
        let Some(command) = command.or((!is_pattern).then(|| UNTOLD.to_owned())) else {
            continue;
        };
        let cwd = given.iter().skip(1).find_map(|own| CWD.captures(own));
        let cwd = cwd.and_then(|own| own.get(1));
        let cwd = cwd.map(|own| code.path(own.as_str()).unwrap_or(UNTOLD.into()));
        all.runs.push(Run { command, cwd });
    }
    for own in SHELLED.captures_iter(text) {
        all.runs.push(Run {
            command: own[1].to_owned(),
            cwd: None,
        });
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(code: &str) -> Does {
        does(code, With::new("-", &[]))
    }

    fn told(code: &str) -> Vec<String> {
        let own = of(code).changes.into_iter();
        own.map(|own| own.unwrap_or_else(|| "?".into())).collect()
    }

    /// Whatever a call is named by, a path that is handed to one nobody here knows is told of.
    #[test]
    fn code_says_what_it_hands_to_whom() {
        for (code, handed) in [
            ("console.log(fs.readFileSync(path.join('/data', 'a.md'), 'utf8').split('\\n').length)", vec![]),
            ("for (const own of fs.readdirSync('/data')) show(own);\nfunction show(own) {}\nshow('/data')", vec![]),
            ("const each = (own) => 1, all = lambda x: x;\neach('/data/a.md')", vec![]),
            ("const all = ['/data/a.md', '/data/b.md']; all.map(readText)", vec![]),
            ("fs['write' + 'FileSync']('/data/a.md', 'x'); save(`/data/${name}`, 'x')", vec!["save /data/"]),
            ("const p = path.join('/data', 'a.md');\nart.sheet({ into: p })", vec!["sheet /data/a.md"]),
            ("tidy({ all: ['/data/a.md', { 'own': '/data/b.md' }] })", vec!["tidy /data/b.md", "tidy /data/a.md"]),
            ("getattr(os, 'remove')('/data/a.md'); fileinput.input('/data/b.md', True)", vec!["input /data/b.md"]),
            ("require('/data/own.json'); require('/data/tidy.js'); import('/data/tidy.mjs')", vec!["require /data/tidy.js", "import /data/tidy.mjs"]),
            ("sys.path.insert(0, '/data'); own.insert(0, '/data')", vec!["insert /data"]),
            (
                "from subprocess import run\nfrom pathlib import Path as P\nimport filecmp, difflib\nrun(['git', '-C', '/data', 'log'])\nprint(P('/data/a.md').read_text(), filecmp.cmp('/data/a.md', '/data/b.md'))\ndifflib.unified_diff(a, b, fromfile='/data/a.md')",
                vec![],
            ),
            ("const { readFileSync: get } = require('fs'); console.log(get('/data/a.md', 'utf8'))", vec![]),
            ("from art import sheet as put\nput('/data/a.png')", vec!["sheet /data/a.png"]),
        ] {
            let own = hands(code, With::new("-", &[]), false).into_iter();
            let own: Vec<String> = own.filter(|(_, path)| path.starts_with("/data")).map(|(name, path)| format!("{name} {path}")).collect();
            assert_eq!(own, handed, "{code}");
        }
    }

    #[test]
    fn code_says_which_files_it_changes() {
        for (code, files) in [
            ("fs.writeFileSync('files/a.md', text)", vec!["files/a.md"]),
            (
                "const to = 'C:\\\\work\\\\a.md';\nawait fs.promises.writeFile(to, 'x');",
                vec!["C:\\work\\a.md"],
            ),
            (
                "const dir = path.join('files', 'app');\nwriteFileSync(path.join(dir, name), 'x')",
                vec!["files/app"],
            ),
            (
                "writeFileSync(`files/${name}.md`, x); appendFileSync(`${dir}/a.md`, x)",
                vec!["files/", "?"],
            ),
            (
                "fs.copyFileSync('/home/me/a.md', 'files/a.md')",
                vec!["files/a.md"],
            ),
            (
                "fs.renameSync('files/a.md', 'files/b.md'); fs.rmSync(own, { force: true })",
                vec!["?", "files/a.md", "files/b.md"],
            ),
            ("await fs.rename('files/a.md', to)", vec!["files/a.md", "?"]),
            ("for (const own of all) fs.unlinkSync(own.path)", vec!["?"]),
            // A link would lead out of its folder by a name of that.
            (
                "fs.symlinkSync('C:/work/app', 'files/link')",
                vec!["C:/work/app", "files/link"],
            ),
            (
                "Path('files/link').symlink_to('/home/me/app')",
                vec!["files/link", "/home/me/app"],
            ),
            (
                "fs.writeFileSync(path.join(process.cwd(), 'a.md'), x)",
                vec!["./a.md"],
            ),
            (
                "fs.writeFileSync(path.join(__dirname, '..', '..', 'a.md'), x)",
                vec!["-/../../../a.md"],
            ),
            (
                "const here = path.dirname(fileURLToPath(import.meta.url));\nfs.writeFileSync(path.join(here, 'a.md'), x)",
                vec!["-/../a.md"],
            ),
            (
                "fs.writeFileSync(path.join(os.homedir(), '.claude', 'CLAUDE.md'), x)",
                vec!["~//.claude/CLAUDE.md"],
            ),
            (
                "let to = 'files/a.md';\nif (x) to = 'C:/work/a.md';\nfs.writeFileSync(to, x)",
                vec!["?", "files/a.md", "C:/work/a.md"],
            ),
            ("const own = fs.openSync('/data/a.md', 'r+');", vec!["/data/a.md"]),
            ("await Bun.write('files/a.md', x)", vec!["files/a.md"]),
            (
                "with open(r'/home/me/a.md', 'w', encoding='utf-8') as out:\n    out.write(x)",
                vec!["/home/me/a.md"],
            ),
            (
                "text = open('/home/me/a.md').read()\nPath('files/a.md').write_text(text.replace('a', 'b'))",
                vec!["files/a.md"],
            ),
            (
                "own = Path('files') / 'app'\nown.write_text('x')\nwith own.open('a') as out: pass",
                vec!["files/app", "files/app"],
            ),
            (
                "(Path('/home/me/app') / 'CLAUDE.md').write_text(x)",
                vec!["/home/me/app/CLAUDE.md"],
            ),
            (
                "(\n    Path('/home/me/app')\n    .joinpath('CLAUDE.md')\n    .unlink()\n)",
                vec!["/home/me/app/CLAUDE.md"],
            ),
            (
                "Path('files/temp').replace(\n    '/home/me/a.md',\n)",
                vec!["files/temp", "/home/me/a.md"],
            ),
            ("shutil.move('files/a.md', dest)", vec!["files/a.md", "?"]),
            (
                "from shutil import copy, move\ncopy('files/a.md', '/data/a.md')\nmove('files/b.md', '/data/b.md')",
                vec!["/data/a.md", "files/b.md", "/data/b.md"],
            ),
            (
                "import shutil as sh\nsh.copy('files/a.md', '/data/a.md')\nown = names.copy()",
                vec!["/data/a.md"],
            ),
            (
                "from os import (remove,\n    replace)\nremove('/data/a.md')\nreplace('files/a.md', '/data/b.md')\ntext.replace('a', 'b')",
                vec!["/data/a.md", "files/a.md", "/data/b.md"],
            ),
            (
                "const { cp, symlink } = fs.promises;\nawait cp('files/a.md', '/data/a.md');\nawait symlink('/data', 'files/link')",
                vec!["/data/a.md", "/data", "files/link"],
            ),
            (
                "for line in fileinput.input('/data/a.md', inplace=True): print(line)\nfileinput.input('/data/b.md')",
                vec!["/data/a.md"],
            ),
            (
                "from fileinput import FileInput\nwith FileInput(('/data/a.md'), inplace = 1) as own: pass",
                vec!["/data/a.md"],
            ),
            // Whatever they are given by, and called.
            (
                "shutil.copy(src='files/a.md', dst='/data/a.md')\nshutil.move(dst='/data/b.md', src='files/b.md')\nshutil.copy('files/a.md', dst='/data/c.md', follow_symlinks=False)",
                vec!["/data/a.md", "files/b.md", "/data/b.md", "/data/c.md"],
            ),
            (
                "import json, os as o, shutil as sh\no.remove('/data/a.md'); sh.rmtree('/data/b')",
                vec!["/data/a.md", "/data/b"],
            ),
            (
                "from os import remove as drop, path\ndrop('/data/a.md'); print(path.join('a', 'b'))",
                vec!["/data/a.md"],
            ),
            ("from os import *\nremove('/data/a.md')", vec!["/data/a.md"]),
            (
                "const { writeFileSync: put, rmSync } = require('fs');\nput('/data/a.md', 'x'); rmSync('/data/b.md')",
                vec!["/data/a.md", "/data/b.md"],
            ),
            (
                "import { writeFile as put } from 'node:fs/promises';\nconst drop = fs.unlinkSync;\nawait put('/data/a.md', 'x'); drop('/data/b.md')",
                vec!["/data/a.md", "/data/b.md"],
            ),
            (
                "require('node:fs/promises').open('/data/a.md', 'w').then((own) => own.close()); (await import('fs')).promises.open('/data/b.md', 'r')",
                vec!["/data/a.md"],
            ),
            (
                "const save = require('fs').writeFileSync;\nsave('/data/a.md', 'x')\nimport shutil as sh\ndrop = sh.rmtree\ndrop('/data/b')",
                vec!["/data/a.md", "/data/b"],
            ),
            (
                "open(mode='w', file='/data/a.md')\nos.open('/data/b.md', os.O_WRONLY | os.O_TRUNC)\nos.open('/data/c.md', os.O_RDONLY)\nopen('/data/d.md', encoding='utf8')\nopen('/data/e.md', how)",
                vec!["/data/a.md", "/data/b.md", "/data/e.md"],
            ),
            (
                "own = Path('/data/a.md')\nhow = 'w'\nwith own.open(how, encoding='utf-8') as out: out.write(x)\nwith own.open(encoding='utf-8') as text: pass\nlooks = 'rb'\nwith own.open(looks) as text: pass\nPath('/data/b.md').open()",
                vec!["/data/a.md"],
            ),
            (
                "[IO.File]::Copy('files\\a.md', 'C:\\work\\a.md', $true); [System.IO.File]::Delete('C:\\work\\b.md'); [IO.Directory]::GetFiles('C:\\work')",
                vec!["C:\\work\\a.md", "C:\\work\\b.md"],
            ),
            (
                "$to = 'C:\\work\\a.md'; [IO.File]::Move('files\\a.md', $to); $own = New-Object IO.StreamWriter $to",
                vec!["files\\a.md", "C:\\work\\a.md", "C:\\work\\a.md"],
            ),
            (
                "temp = Path('files/temp')\ntemp.write_text(x)\ntemp.replace('/home/me/a.md')",
                vec!["files/temp", "files/temp", "/home/me/a.md"],
            ),
            (
                "[IO.File]::WriteAllText('C:\\work\\a.md', $x)",
                vec!["C:\\work\\a.md"],
            ),
            // What reads, and what changes a text or a list.
            (
                "console.log(fs.readFileSync('/home/me/a.md', 'utf8').replace(/a/g, 'b'))",
                vec![],
            ),
            (
                "names.remove('a')\nfor own in open('/home/me/a.md', 'rb'):\n    names.append(own)",
                vec![],
            ),
        ] {
            assert_eq!(told(code), files, "{code}");
        }
    }

    #[test]
    fn code_says_what_it_runs_and_where() {
        let runs = |code: &str| {
            let own = of(code).runs.into_iter();
            own.map(|own| (own.command, own.cwd.unwrap_or_default()))
                .collect::<Vec<_>>()
        };
        for (code, command, cwd) in [
            ("execSync('git log -5')", "git log -5", ""),
            (
                "execSync(`rm ${file}`, { cwd: 'C:/work/app', stdio: 'pipe' })",
                "rm  $",
                "C:/work/app",
            ),
            (
                "spawnSync('cp', ['files/a.md', 'C:/work/a.md'])",
                "cp 'files/a.md' 'C:/work/a.md'",
                "",
            ),
            (
                "subprocess.run(['rm', '-rf', target], check=True, cwd='/home/me/app')",
                "'rm' '-rf' $",
                "/home/me/app",
            ),
            ("os.system('rm /home/me/a.md')", "rm /home/me/a.md", ""),
            (
                "const dir = '/home/me/app';\nexecSync(`rm ${dir}/a.md`)",
                "rm /home/me/app/a.md",
                "",
            ),
            // Nobody knows which command, or where.
            ("const run = (own) => execSync(own)", "$", ""),
            ("execSync('npm test', { cwd: dir })", "npm test", "$"),
            ("await $`rm ${file}`", "rm ${file}", ""),
        ] {
            assert_eq!(runs(code), [(command.to_owned(), cwd.to_owned())], "{code}");
        }
        // A pattern that is looked for in a text is none.
        assert_eq!(runs("const own = /a(b)/.exec(line);"), []);
        assert_eq!(
            of("os.chdir('/home/me/app')").goes,
            [Some("/home/me/app".into())]
        );
    }
}
