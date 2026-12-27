//! Goes through a command's statements and notes what each looks at (`Reader` in
//! src/lib/command-reads.ts).
use super::{
    scripts::{awk_script, awk_writes, sed_commands, sed_script, sed_writes},
    shell::{
        count, is_digit, is_letter, is_name, program, range_of, value_of, List, Node, Other,
        Parser, Piece, Pipeline, Told, Value, Word, BRACE, UNTOLD,
    },
    Act, Lines, Look,
};
use std::collections::HashMap;

/// Programs that print something of their own, or nothing, and touch no file's content.
const QUIET: &str = ": true false cd pushd popd pwd export set unset shopt local declare typeset \
    readonly test [ read return exit break continue shift date basename dirname realpath readlink \
    which whereis type hash hostname whoami id uname printenv locale seq expr tput clear cygpath \
    wslpath df echo printf wait let";
/// Those of them that print nothing.
const SILENT: &str = ": true false cd pushd popd export set unset shopt local declare typeset \
    readonly test [ read return exit break continue shift wait let";
/// Programs that look at files, or at what is piped into them, each in its own way (`run`).
const LOOKING: &str = "cat bat batcat less more tac nl zcat head tail sed awk gawk grep egrep \
    fgrep zgrep rg ag ack ls ll dir tree du stat file wc find fd fdfind sort cut tr jq yq diff cmp \
    comm xargs git powershell pwsh";
const SHELLS: &str = "bash sh zsh dash";

/// Those that only pass on the text of the files they name, or of what is piped into them, in some
/// other form, with the letters of their flags that take a value.
fn filters(name: &str) -> Option<&'static str> {
    Some(match name {
        "uniq" => "fsw",
        "paste" => "d",
        "column" => "socNHR",
        "fold" | "fmt" => "w",
        "expand" => "t",
        "join" => "t12oeaj",
        "strings" => "nt",
        "xxd" => "lsc",
        "od" => "AjNtw",
        "hexdump" => "ns",
        "rev" | "md5sum" | "sha1sum" | "sha256sum" | "cksum" => "",
        _ => return None,
    })
}
/// Programs that run the command after their own flags, with the letters of those that take a value.
fn wrapping(name: &str) -> Option<&'static str> {
    Some(match name {
        "time" => "fo",
        "timeout" => "ks",
        "env" => "uCS",
        "nice" => "n",
        "exec" => "a",
        "sudo" => "ug",
        "stdbuf" => "ioe",
        "command" | "builtin" | "nohup" => "",
        _ => return None,
    })
}

/// PowerShell's own commands that only read, look up, work out or format.
const CMDLETS: &str = "get-content get-childitem get-item get-itemproperty get-itempropertyvalue \
    get-filehash get-location get-date get-command get-member get-unique get-variable select-string \
    select-object select-xml where-object foreach-object sort-object group-object measure-object \
    compare-object format-table format-list format-wide format-custom format-hex out-string out-host \
    out-null out-default convertfrom-json convertto-json convertfrom-csv convertto-csv import-csv \
    write-output write-host test-path resolve-path convert-path join-path split-path set-location \
    push-location pop-location set-strictmode";
/// A command of PowerShell's by its own name or one of its short ones.
fn cmdlet(name: &str) -> Option<&str> {
    Some(match name {
        "gc" | "cat" | "type" => "get-content",
        "gci" | "ls" | "dir" => "get-childitem",
        "gi" => "get-item",
        "gp" => "get-itemproperty",
        "gl" | "pwd" => "get-location",
        "gcm" => "get-command",
        "gm" => "get-member",
        "sls" => "select-string",
        "select" => "select-object",
        "?" | "where" => "where-object",
        "%" | "foreach" => "foreach-object",
        "sort" => "sort-object",
        "group" => "group-object",
        "measure" => "measure-object",
        "diff" => "compare-object",
        "ft" => "format-table",
        "fl" => "format-list",
        "echo" | "write" => "write-output",
        "cd" | "sl" | "chdir" => "set-location",
        name if among(CMDLETS, name) => name,
        _ => return None,
    })
}
/// The names of what each takes a value after, the one meant by few letters before the others.
fn cmdlet_values(name: &str) -> &'static str {
    match name {
        "get-content" => {
            "path literalpath totalcount head first tail last readcount delimiter filter include \
             exclude"
        }
        "select-object" => {
            "property first last skip skiplast index expandproperty excludeproperty inputobject"
        }
        "select-string" => "pattern path literalpath context include exclude inputobject",
        "get-childitem" => "path literalpath filter include exclude depth attributes",
        "get-item" => "path literalpath filter",
        "get-itemproperty" | "get-itempropertyvalue" => "path literalpath name",
        "get-filehash" => "path literalpath algorithm",
        "import-csv" => "path literalpath delimiter header",
        "format-hex" => "path literalpath count offset",
        "set-location" | "push-location" | "split-path" | "resolve-path" => "path literalpath",
        "foreach-object" => "process begin end membername",
        "where-object" => "filterscript property value",
        "sort-object" | "group-object" | "measure-object" => "property",
        "compare-object" => "referenceobject differenceobject property",
        "format-table" | "format-list" => "property groupby",
        "format-wide" => "property column",
        "convertto-json" => "depth inputobject",
        "join-path" => "path childpath",
        "test-path" => "path literalpath pathtype",
        "write-host" => "object foregroundcolor backgroundcolor separator",
        "write-output" => "inputobject",
        "out-string" => "width",
        "get-date" => "date format uformat",
        "get-command" => "name",
        _ => "",
    }
}
/// What any of them takes a value after.
const COMMON: &str = "erroraction encoding ea warningaction errorvariable outvariable";
/// What the files and programs a pipe of PowerShell's hands on can be told to do.
const CHANGING: &str = "delete kill moveto copyto start stop close dispose encrypt decrypt create";
/// What Git answers without changing anything, whatever follows.
const GIT_ASKS: &str = "log diff status rev-parse rev-list merge-base describe shortlog show-ref \
    for-each-ref name-rev diff-tree diff-index diff-files whatchanged count-objects check-ignore \
    check-attr cherry range-diff merge-tree var version --version";

fn among(names: &str, name: &str) -> bool {
    !name.is_empty() && names.split_ascii_whitespace().any(|own| own == name)
}
fn known(word: &str) -> bool {
    let name = program(word);
    let lists = [QUIET, LOOKING, SHELLS];
    lists.iter().any(|names| among(names, &name))
        || filters(&name).is_some()
        || wrapping(&name).is_some()
}
fn known_to_power(word: &str) -> bool {
    cmdlet(&program(word)).is_some() || known(word)
}

/// What a statement hands on to the next one it is piped into: some of the looks, by their places.
#[derive(Clone, Debug, Default)]
struct Stream {
    looks: Vec<usize>,
    /// A variable holds it, of which some can be taken more than once.
    held: bool,
}
type Fed = Option<Stream>;

/// How many values of a loop are gone through one by one, and how many names a word can come to.
const VALUES: usize = 40;

#[derive(Default)]
pub struct Reader {
    /// Everything it saw, which `looks`, `aside` and what is handed on name by its place.
    seen: Vec<Look>,
    pub looks: Vec<usize>,
    /// What its substitutions looked at, to name something or to print it.
    aside: Vec<usize>,
    /// It prints something beside the lines of files.
    pub mixed: bool,
    power: bool,
    folder: String,
    vars: HashMap<String, Vec<String>>,
    streams: HashMap<String, Stream>,
    /// How many times the loops around it have it go through a statement.
    times: usize,
}

impl Reader {
    pub fn new(power: bool) -> Self {
        Self {
            power,
            times: 1,
            ..Self::default()
        }
    }

    pub fn goes_through(&mut self, command: &str) -> Told<()> {
        let list = parsed(command, self.power)?;
        self.list(&list).map(|_| ())
    }

    /// What it looked at, or where that is nothing, what its substitutions did.
    pub fn told(self) -> Vec<Look> {
        let places = if self.looks.is_empty() {
            self.aside
        } else {
            self.looks
        };
        let seen = self.seen;
        places.into_iter().map(|at| seen[at].clone()).collect()
    }

    fn list(&mut self, list: &[Pipeline]) -> Told<Stream> {
        let from = self.looks.len();
        let mut last = None;
        for pipeline in list {
            last = self.pipeline(pipeline)?;
        }
        Ok(match last {
            Some(last) if list.len() == 1 => last,
            _ => self.since(from),
        })
    }
    fn since(&self, from: usize) -> Stream {
        Stream {
            looks: self.looks[from.min(self.looks.len())..].to_vec(),
            held: false,
        }
    }
    fn pipeline(&mut self, nodes: &[Node]) -> Told<Fed> {
        let mut fed = None;
        for node in nodes {
            fed = self.node(node, fed)?;
        }
        Ok(fed)
    }

    fn node(&mut self, node: &Node, fed: Fed) -> Told<Fed> {
        let from = self.looks.len();
        match node {
            Node::Simple { words, sets, input } => self.simple(words, sets, input.as_ref(), fed),
            Node::Group {
                lists,
                apart,
                input,
            } => {
                let folder = self.folder.clone();
                if let Some(input) = input {
                    let files = self.texts(input)?;
                    self.see(Act::Read, &files, None);
                }
                let mut streams = Vec::new();
                for list in lists {
                    streams.push(self.list(list)?);
                }
                if *apart {
                    self.folder = folder;
                }
                Ok(Some(match streams.len() {
                    1 => streams.remove(0),
                    _ => self.since(from),
                }))
            }
            Node::Loop {
                name,
                values,
                from: source,
                body,
            } => {
                let mut texts = self.all_texts(values)?;
                if let Some(list) = source {
                    match value_of(list).and_then(|value| value.words.as_ref()) {
                        Some(words) => texts = self.all_texts(words)?,
                        None => {
                            self.list(list)?;
                        }
                    }
                }
                if texts.is_empty() || texts.len() * self.times > VALUES {
                    texts = vec![UNTOLD.into()];
                }
                let count = texts.len();
                self.times *= count;
                for text in texts {
                    self.vars.insert(name.clone(), vec![text]);
                    self.list(body)?;
                }
                self.times /= count;
                Ok(Some(self.since(from)))
            }
            Node::Set { name, value } => {
                let words = value_of(std::slice::from_ref(value));
                let words = words.and_then(|value| value.words.as_ref());
                let mixed = self.mixed;
                let stream = self.pipeline(value)?;
                // It is kept, not printed.
                self.mixed = mixed;
                let texts = match words {
                    Some(words) => self.all_texts(words)?,
                    None => vec![UNTOLD.into()],
                };
                self.vars.insert(name.clone(), texts);
                self.streams.remove(name);
                if let Some(stream) = stream.filter(|stream| !stream.looks.is_empty()) {
                    let held = Stream {
                        held: true,
                        ..stream
                    };
                    self.streams.insert(name.clone(), held);
                }
                Ok(None)
            }
            Node::Value(value) => self.value(value, from),
        }
    }
    fn value(&mut self, value: &Value, from: usize) -> Told<Fed> {
        let mut streams = Vec::new();
        for list in &value.lists {
            streams.push(self.list(list)?);
        }
        let own = match &value.of {
            Some(name) => self.streams.get(name).cloned(),
            None => streams.into_iter().next(),
        };
        if let (Some((first, last)), true) = (value.slice, own.is_some()) {
            return Ok(self.clip(own, first - 1, Some((last - first + 1).max(0))));
        }
        let named = own.as_ref().is_some_and(|own| !own.looks.is_empty());
        if !named || value.of.is_none() {
            self.mixed = true;
        }
        Ok(own.or_else(|| Some(self.since(from))))
    }

    fn all_texts(&mut self, words: &[Word]) -> Told<Vec<String>> {
        let mut texts = Vec::new();
        for word in words {
            texts.extend(self.texts(word)?);
        }
        Ok(texts)
    }
    /// The texts a word stands for: one, unless a list or braces make more of it.
    fn texts(&mut self, word: &Word) -> Told<Vec<String>> {
        let untold = || vec![UNTOLD.to_owned()];
        let mut texts = vec![String::new()];
        for piece in &word.pieces {
            let own = match piece {
                Piece::Text(text) if self.power => vec![text.clone()],
                Piece::Text(text) => braces(text),
                Piece::Name { name, quoted } => {
                    let low = name.to_ascii_lowercase();
                    let home = low == "home" || low == "userprofile";
                    let known = self.vars.get(name).cloned();
                    let own = known.unwrap_or_else(|| match home {
                        true => vec!["~".into()],
                        false => untold(),
                    });
                    match !self.power && !quoted && word.pieces.len() == 1 {
                        true => own
                            .iter()
                            .flat_map(|names| names.split(' '))
                            .filter(|name| !name.is_empty())
                            .map(str::to_owned)
                            .collect(),
                        false => own,
                    }
                }
                Piece::List { list, .. } => self.printed(list)?,
            };
            texts = own
                .iter()
                .flat_map(|text| texts.iter().map(move |before| format!("{before}{text}")))
                .collect();
            if texts.is_empty() || texts.len() > VALUES {
                return Ok(untold());
            }
        }
        Ok(texts)
    }
    fn text(&mut self, word: &Word) -> Told<String> {
        Ok(self.texts(word)?.swap_remove(0))
    }
    /// What a substitution comes to, where it is as good as said.
    fn printed(&mut self, list: &List) -> Told<Vec<String>> {
        if let Some(words) = value_of(list).and_then(|value| value.words.as_ref()) {
            return self.all_texts(words);
        }
        if let ([pipeline], true) = (list.as_slice(), self.power) {
            if let [Node::Simple { words, .. }] = pipeline.as_slice() {
                if let [name, folder, file] = words.as_slice() {
                    let name = self.text(name)?;
                    let (folder, file) = (self.text(folder)?, self.text(file)?);
                    if name.to_lowercase() == "join-path" && !folder.starts_with('-') {
                        return Ok(vec![format!("{folder}/{file}")]);
                    }
                }
            }
        }
        // It has to look only as well. What it finds only names something for the command around it.
        let looks = std::mem::take(&mut self.looks);
        let (mixed, folder) = (self.mixed, self.folder.clone());
        self.list(list)?;
        self.aside.append(&mut self.looks);
        self.looks = looks;
        self.mixed = mixed;
        self.folder = folder;
        Ok(vec![UNTOLD.into()])
    }

    /// A path from the folder the command is in, or none where nobody can tell its name.
    fn path(&self, path: &str) -> Option<String> {
        let drive = has_drive(path);
        let mut path = match self.power || drive {
            true => path.replace('\\', "/"),
            false => path.to_owned(),
        };
        let whole = path.starts_with(['/', '~']) || drive;
        if !whole && !self.folder.is_empty() {
            path = format!("{}/{path}", self.folder);
        }
        let root = match () {
            () if path.starts_with("//") => "//",
            () if path.starts_with('/') => "/",
            () => "",
        };
        let mut parts: Vec<&str> = Vec::new();
        for part in path.split('/') {
            let goes_up = parts
                .last()
                .is_some_and(|last| *last != ".." && !last.contains(UNTOLD));
            if part == ".." && goes_up {
                parts.pop();
            } else if !part.is_empty() && part != "." {
                parts.push(part);
            }
        }
        let Some(name) = parts.pop() else {
            return Some(if root.is_empty() { "." } else { root }.to_owned());
        };
        let shown = name.replace(UNTOLD, "*");
        if shown != *name && shown.bytes().all(|c| c == b'*') {
            return None;
        }
        // What stands before folders nobody can tell says nothing.
        let untold = parts.iter().rposition(|part| part.contains(UNTOLD));
        let from = untold.map_or(0, |at| at + 1);
        let begins = if untold.is_some() { "…/" } else { root };
        let mut all = parts.split_off(from);
        all.push(&shown);
        Some(format!("{begins}{}", all.join("/")))
    }
    fn goes(&mut self, to: &str) {
        let path = self.path(to).unwrap_or_else(|| UNTOLD.into());
        self.folder = match path.strip_prefix('…') {
            Some(rest) => format!("{UNTOLD}{rest}"),
            None => path,
        };
    }

    fn note(&mut self, look: Look) -> usize {
        self.seen.push(look);
        let at = self.seen.len() - 1;
        self.looks.push(at);
        at
    }
    fn see(&mut self, act: Act, paths: &[String], text: Option<String>) -> Fed {
        let mut looks = Vec::new();
        for path in paths.iter().filter(|path| *path != "-") {
            let path = self.path(path);
            looks.push(self.note(Look {
                act,
                path,
                lines: Vec::new(),
                text: text.clone(),
            }));
        }
        Some(Stream { looks, held: false })
    }

    /// The one file whose text goes on.
    fn one(&mut self, fed: &Fed) -> Option<&mut Look> {
        let place = match fed.as_ref()?.looks.as_slice() {
            [place] => *place,
            _ => return None,
        };
        self.seen
            .get_mut(place)
            .filter(|look| look.act == Act::Read)
    }
    /// Of what it is fed only so many lines go on, after the first ones, which it skips.
    fn clip(&mut self, fed: Fed, skip: i64, count: Option<i64>) -> Fed {
        let held = fed.as_ref().is_some_and(|fed| fed.held);
        let own: Lines = (skip + 1, count.map_or(0, |count| skip + count));
        let Some(look) = self.one(&fed) else {
            self.mixed = true;
            return fed;
        };
        match (look.lines.first().copied(), look.lines.len()) {
            (None, _) => look.lines = vec![own],
            (Some((_, 0)), _) if held => look.lines = vec![own],
            (Some(_), _) if held => look.lines.push(own),
            (Some((first, last)), 1) if first > 0 => {
                let to = if own.1 == 0 { 0 } else { first + own.1 - 1 };
                let last = match (last, to) {
                    (0, to) => to,
                    (last, 0) => last,
                    (last, to) => last.min(to),
                };
                look.lines = vec![(first + skip, last)];
            }
            _ => self.mixed = true,
        }
        fed
    }
    /// Only its last lines go on.
    fn end(&mut self, fed: Fed, count: i64) -> Fed {
        let Some(look) = self.one(&fed) else {
            self.mixed = true;
            return fed;
        };
        match (look.lines.first().copied(), look.lines.len()) {
            (None, _) => look.lines = vec![(-count, 0)],
            (Some((first, last)), 1) if first > 0 && last != 0 => {
                look.lines = vec![(first.max(last - count + 1), last)];
            }
            _ => self.mixed = true,
        }
        fed
    }
    /// Only the lines that hold something go on: what was read was searched for it.
    fn sought(&mut self, fed: Fed, text: Option<&str>) -> Fed {
        self.mixed = true;
        let text = text.filter(|text| !text.is_empty() && !text.contains(UNTOLD));
        if let (Some(fed), Some(text)) = (&fed, text) {
            for place in &fed.looks {
                let look = &mut self.seen[*place];
                if matches!(look.act, Act::Read | Act::List) {
                    look.act = Act::Search;
                    look.text = Some(text.to_owned());
                }
            }
        }
        fed
    }

    fn simple(
        &mut self,
        words: &[Word],
        sets: &[(String, Vec<Word>)],
        input: Option<&Word>,
        mut fed: Fed,
    ) -> Told<Fed> {
        for (name, values) in sets {
            let texts = self.all_texts(values)?;
            if words.is_empty() {
                let texts = if texts.is_empty() {
                    vec![String::new()]
                } else {
                    texts
                };
                self.vars.insert(name.clone(), texts);
            }
        }
        // `wc -l < a.txt` reads that file as if it were piped into it.
        if let Some(input) = input {
            let files = self.texts(input)?;
            fed = self.see(Act::Read, &files, None);
        }
        let Some(first) = words.first() else {
            return Ok(fed);
        };
        if self.power {
            let name = program(&self.text(first)?);
            if let Some(cmdlet) = cmdlet(&name) {
                return self.cmdlet(cmdlet, &words[1..], fed);
            }
        }
        let args = self.all_texts(words)?;
        self.run(&args, fed)
    }

    /// The files a program names are read, else what it was fed goes on.
    fn through(&mut self, files: &[String], changes: bool, fed: Fed) -> Fed {
        self.mixed |= changes;
        match files.is_empty() {
            true => fed,
            false => self.see(Act::Read, files, None),
        }
    }

    /// Goes through a program with its arguments, `fed` being what is piped into it.
    fn run(&mut self, args: &[String], fed: Fed) -> Told<Fed> {
        let Some((first, own)) = args.split_first() else {
            return Err(Other);
        };
        let here = || vec![".".to_owned()];
        let name = program(first);
        match name.as_str() {
            "cd" | "pushd" => {
                let to = own.iter().find(|arg| *arg == "-" || !arg.starts_with('-'));
                match to.map(String::as_str) {
                    None => self.goes("~"),
                    Some("-") => self.goes(UNTOLD),
                    Some(to) => self.goes(to),
                }
                return Ok(None);
            }
            "popd" => {
                self.folder.clear();
                return Ok(None);
            }
            "read" => {
                for to in Flags::of(own, "adinNptu", "").rest {
                    self.vars.insert(to, vec![UNTOLD.into()]);
                }
                return Ok(fed);
            }
            "export" | "local" | "declare" | "typeset" | "readonly" => {
                for (name, value) in own.iter().filter_map(|arg| arg.split_once('=')) {
                    if !name.is_empty() {
                        self.vars.insert(name.to_owned(), vec![value.to_owned()]);
                    }
                }
                return Ok(None);
            }
            "cat" | "less" | "more" | "tac" | "zcat" => {
                // `less +F` goes on with what comes.
                let pages = name == "less" || name == "more";
                if pages && own.iter().any(|arg| arg.starts_with('+')) {
                    return Err(Other);
                }
                let flagged = own.iter().any(|arg| arg.len() > 1 && arg.starts_with('-'));
                let rest = Flags::of(own, "", "").rest;
                return Ok(self.through(&rest, name == "tac" || flagged, fed));
            }
            "bat" | "batcat" => {
                let flags = Flags::of(own, "rlmH", "line-range language style theme paging");
                let range = flags.last(&["-r", "--line-range"]).unwrap_or_default();
                let mut ends = range.split(':').map(count);
                let (first, last) = (ends.next().flatten(), ends.next().flatten());
                let stream = self.through(&flags.rest, true, fed);
                let Some(first) = first.filter(|first| *first > 0) else {
                    return Ok(stream);
                };
                let lines = last.filter(|last| *last > 0);
                let lines = lines.map(|last| (last - first + 1).max(0));
                return Ok(self.clip(stream, first - 1, lines));
            }
            "nl" => {
                let rest = Flags::of(own, "bdfhilnsvw", "").rest;
                return Ok(self.through(&rest, true, fed));
            }
            "head" | "tail" => return self.ends_of(name == "tail", own, fed),
            "sed" => return self.sed(own, fed),
            "awk" | "gawk" => return self.awk(own, fed),
            "grep" | "egrep" | "fgrep" | "zgrep" | "rg" | "ag" | "ack" => {
                return self.grep(&name, own, fed);
            }
            "ls" | "ll" | "dir" | "tree" | "du" | "stat" | "file" | "wc" => {
                let valued = match name.as_str() {
                    "tree" => "LIPo",
                    "stat" => "cf",
                    "du" => "d",
                    _ => "",
                };
                let flags = Flags::of(own, valued, "max-depth format exclude");
                if name == "tree" && flags.has(&["-o"]) {
                    return Err(Other);
                }
                if name == "file" && flags.has(&["-C", "--compile"]) {
                    return Err(Other);
                }
                self.mixed = true;
                if !flags.rest.is_empty() {
                    return Ok(self.see(Act::List, &flags.rest, None));
                }
                return Ok(match name.as_str() {
                    "wc" | "stat" | "file" => fed,
                    _ => self.see(Act::List, &here(), None),
                });
            }
            "find" => return self.find(own),
            "fd" | "fdfind" => {
                let long = "extension exclude type max-depth exec exec-batch";
                let flags = Flags::of(own, "eEtdcSjxX", long);
                if flags.has(&["-x", "-X", "--exec", "--exec-batch"]) {
                    return Err(Other);
                }
                self.mixed = true;
                let ending = || flags.last(&["-e", "--extension"]).map(str::to_owned);
                let text = flags.rest.first().cloned().or_else(ending);
                let text = text.filter(|text| !text.is_empty());
                let act = if text.is_some() {
                    Act::Search
                } else {
                    Act::List
                };
                let places = match flags.rest.len() {
                    0 | 1 => here(),
                    _ => flags.rest[1..].to_vec(),
                };
                return Ok(self.see(act, &places, text));
            }
            "sort" => {
                let flags = Flags::of(own, "ktoST", "key field-separator output");
                if flags.has(&["-o", "--output"]) {
                    return Err(Other);
                }
                return Ok(self.through(&flags.rest, true, fed));
            }
            "cut" => {
                let rest = Flags::of(own, "dfcb", "delimiter fields characters bytes").rest;
                return Ok(self.through(&rest, false, fed));
            }
            "tr" => {
                self.mixed = true;
                return Ok(fed);
            }
            "jq" | "yq" => {
                let flags = Flags::of(own, "fL", "from-file indent");
                if flags.has(&["-i"]) {
                    return Err(Other);
                }
                let named = ["--arg", "--argjson", "--slurpfile", "--rawfile"];
                let given = own.iter().filter(|arg| named.contains(&arg.as_str()));
                let from = given.count() * 2 + usize::from(!flags.has(&["-f", "--from-file"]));
                let files = flags.rest.get(from..).unwrap_or_default();
                return Ok(self.through(files, true, fed));
            }
            "diff" | "cmp" | "comm" => {
                let rest = Flags::of(own, "UCxXILn", "unified context exclude label").rest;
                return Ok(self.through(&rest, true, fed));
            }
            "xargs" => return self.xargs(own, fed),
            "git" => return self.git(own),
            "powershell" | "pwsh" => {
                let given = |arg: &String| {
                    let arg = arg.to_lowercase();
                    arg == "-command" || arg == "-c"
                };
                let at = own.iter().position(given).ok_or(Other)?;
                return self.inner(&own[at + 1..].join(" "), true).map(Some);
            }
            _ => {}
        }
        if let Some(letters) = filters(&name) {
            let rest = Flags::of(own, letters, "").rest;
            // The second one is where these write to.
            if rest.len() > 1 && (name == "uniq" || name == "xxd") {
                return Err(Other);
            }
            return Ok(self.through(&rest, true, fed));
        }
        if let Some(valued) = wrapping(&name) {
            return self.wrapped(&name, valued, own, fed);
        }
        if among(SHELLS, &name) {
            let given =
                |arg: &String| arg.starts_with('-') && !arg.starts_with("--") && arg.ends_with('c');
            let at = own.iter().position(given).ok_or(Other)?;
            let script = own[at + 1..].iter().find(|arg| !arg.starts_with('-'));
            let script = script.map(String::as_str).unwrap_or_default();
            return self.inner(script, false).map(Some);
        }
        if !among(QUIET, &name) {
            return Err(Other);
        }
        self.mixed |= !among(SILENT, &name);
        Ok(None)
    }

    /// Goes through a command that another shell is given as a text.
    fn inner(&mut self, script: &str, power: bool) -> Told<Stream> {
        if script.is_empty() || script.contains(UNTOLD) {
            return Err(Other);
        }
        let list = parsed(script, power)?;
        let own = std::mem::replace(&mut self.power, power);
        let folder = self.folder.clone();
        let vars = std::mem::take(&mut self.vars);
        let streams = std::mem::take(&mut self.streams);
        let stream = self.list(&list)?;
        self.power = own;
        self.folder = folder;
        self.vars = vars;
        self.streams = streams;
        Ok(stream)
    }

    /// What only runs the command that follows its own options.
    fn wrapped(&mut self, name: &str, valued: &str, args: &[String], fed: Fed) -> Told<Fed> {
        let mut at = 0;
        while let Some(arg) = args.get(at).filter(|arg| arg.starts_with('-')) {
            if name == "command" && arg.to_lowercase() == "-v" {
                self.mixed = true;
                return Ok(None);
            }
            at += if arg.len() == 2 && valued.contains(&arg[1..]) {
                2
            } else {
                1
            };
        }
        at += usize::from(name == "timeout");
        while name == "env" && args.get(at).is_some_and(|arg| arg.contains('=')) {
            at += 1;
        }
        if at < args.len() {
            return self.run(&args[at..], fed);
        }
        // `env` alone prints what it knows.
        if name != "env" {
            return Err(Other);
        }
        self.mixed = true;
        Ok(None)
    }

    /// Each of the files a program names by itself, or all it was fed at once.
    fn one_by_one(stream: &Fed, files: usize) -> Vec<Fed> {
        match stream {
            None => Vec::new(),
            Some(stream) if files > 1 => {
                let looks = stream.looks.iter();
                looks
                    .map(|look| {
                        Some(Stream {
                            looks: vec![*look],
                            held: false,
                        })
                    })
                    .collect()
            }
            Some(stream) => vec![Some(stream.clone())],
        }
    }

    /// `head` and `tail`.
    fn ends_of(&mut self, tail: bool, args: &[String], fed: Fed) -> Told<Fed> {
        let flags = Flags::of(args, "nc", "lines bytes");
        if tail && flags.has(&["-f", "-F", "--follow"]) {
            return Err(Other);
        }
        let files = flags.rest.len();
        let stream = self.through(&flags.rest, files > 1, fed);
        let said = flags.last(&["-n", "--lines", "-#"]);
        let said = said.unwrap_or(match flags.has(&["-c", "--bytes"]) {
            true => "",
            false => "10",
        });
        let rest = said.strip_prefix('+').filter(|_| tail);
        let Some(lines) = count(rest.unwrap_or(said)) else {
            self.mixed = true;
            return Ok(stream);
        };
        for one in Self::one_by_one(&stream, files) {
            if rest.is_some() {
                self.clip(one, (lines - 1).max(0), None);
            } else if tail {
                self.end(one, lines);
            } else {
                self.clip(one, 0, Some(lines));
            }
        }
        Ok(stream)
    }

    fn sed(&mut self, args: &[String], fed: Fed) -> Told<Fed> {
        let mut flags = Flags::of(args, "efl", "expression file line-length");
        if flags.has(&["-i", "--in-place", "-f", "--file"]) {
            return Err(Other);
        }
        let mut scripts: Vec<String> = flags
            .values(&["-e", "--expression"])
            .map(str::to_owned)
            .collect();
        if scripts.is_empty() {
            if flags.rest.is_empty() {
                return Err(Other);
            }
            scripts.push(flags.rest.remove(0));
        }
        let files = flags.rest.len();
        // Lines that the script was given by something nobody can tell are no lines.
        let script = scripts.join("\n");
        let commands = match script.contains(UNTOLD) {
            true => Vec::new(),
            false => sed_commands(&script),
        };
        if sed_writes(&commands) {
            return Err(Other);
        }
        let read = sed_script(&commands, flags.has(&["-n", "--quiet", "--silent"]));
        let stream = match files {
            0 => fed,
            _ => self.see(Act::Read, &flags.rest, None),
        };
        for one in Self::one_by_one(&stream, files) {
            match (&read.text, read.lines.as_slice()) {
                (Some(text), _) => {
                    self.sought(one, Some(text));
                }
                (None, []) => {}
                (None, [(first, _)]) if *first < 0 => {
                    self.end(one, -first);
                }
                (None, [(first, last)]) => {
                    let lines = (*last != 0).then_some(last - first + 1);
                    self.clip(one, first - 1, lines);
                }
                (None, lines) => {
                    let looks = one.map(|one| one.looks).unwrap_or_default();
                    if let [look] = looks.as_slice() {
                        let look = &mut self.seen[*look];
                        if look.lines.is_empty() {
                            look.lines = lines.to_vec();
                        }
                    }
                }
            }
        }
        self.mixed |= files > 1 || read.lines.len() != 1;
        Ok(stream)
    }

    fn awk(&mut self, args: &[String], fed: Fed) -> Told<Fed> {
        let mut flags = Flags::of(args, "Fvf", "field-separator assign file");
        let script = match flags.rest.is_empty() {
            true => String::new(),
            false => flags.rest.remove(0),
        };
        if awk_writes(&script) || flags.has(&["-i", "-f", "--file"]) {
            return Err(Other);
        }
        flags.rest.retain(|arg| !is_setting(arg));
        let files = flags.rest.len();
        let stream = match files {
            0 => fed,
            _ => self.see(Act::Read, &flags.rest, None),
        };
        let mixed = self.mixed;
        let read = awk_script(&script);
        for one in Self::one_by_one(&stream, files) {
            if let Some((first, last)) = read.lines {
                let lines = (last != 0).then_some((last - first + 1).max(0));
                self.clip(one, first - 1, lines);
            } else if let Some(text) = &read.text {
                self.sought(one, Some(text));
            }
        }
        self.mixed = mixed || files > 1 || read.lines.is_none() || !read.plain;
        Ok(stream)
    }

    fn grep(&mut self, name: &str, args: &[String], fed: Fed) -> Told<Fed> {
        const LONG: &str = "regexp file after-context before-context context max-count include \
            exclude exclude-dir glob type type-not iglob max-columns max-depth threads replace sort \
            sortr encoding color colors engine ignore-file path-separator pre";
        let ripgrep = name == "rg";
        let valued = if ripgrep {
            "ABCEMTdefgjmrt"
        } else {
            "ABCDdefm"
        };
        let mut flags = Flags::of(args, valued, LONG);
        // A program of the caller's own is run over each file.
        if flags.has(&["--pre"]) {
            return Err(Other);
        }
        self.mixed = true;
        let here = |files: Vec<String>| match files.is_empty() {
            true => vec![".".to_owned()],
            false => files,
        };
        if ripgrep && flags.has(&["--files"]) {
            let glob = flags
                .values(&["-g", "--glob", "--iglob"])
                .find(|own| !own.starts_with('!'))
                .filter(|glob| !glob.is_empty())
                .map(str::to_owned);
            let act = if glob.is_some() {
                Act::Search
            } else {
                Act::List
            };
            return Ok(self.see(act, &here(flags.rest), glob));
        }
        let mut texts: Vec<String> = flags
            .values(&["-e", "--regexp"])
            .map(str::to_owned)
            .collect();
        if texts.is_empty() && !flags.has(&["-f", "--file"]) && !flags.rest.is_empty() {
            texts.push(flags.rest.remove(0));
        }
        let text = (!texts.is_empty()).then(|| texts.join("|"));
        // Every line holds an empty text and nearly every one any letter: that reads the file.
        let any = ["", ".", "^", "$", ".*"];
        let reads = flags.has(&["-v", "--invert-match"])
            || text.as_deref().is_some_and(|text| any.contains(&text));
        let deep = ripgrep || name.starts_with('a') || flags.has(&["-r", "-R", "--recursive"]);
        if flags.rest.is_empty() && (fed.is_some() || !deep) {
            return Ok(match reads {
                true => fed,
                false => self.sought(fed, text.as_deref()),
            });
        }
        let places = here(flags.rest);
        Ok(match reads {
            true => self.see(Act::Read, &places, None),
            false => self.see(Act::Search, &places, told(text)),
        })
    }

    fn find(&mut self, args: &[String]) -> Told<Fed> {
        self.mixed = true;
        let is = |arg: &String, any: &[&str]| any.contains(&arg.as_str());
        let begins = args.iter().take_while(|arg| is(arg, &["-H", "-L", "-P"]));
        let args = &args[begins.count()..];
        let names = |arg: &&String| !arg.starts_with('-') && !is(arg, &["(", ")", "!", ","]);
        let (places, tests) = args.split_at(args.iter().take_while(names).count());
        let writes = ["-delete", "-fprint", "-fprintf", "-fls", "-ok", "-okdir"];
        if tests.iter().any(|arg| is(arg, &writes)) {
            return Err(Other);
        }
        let paths = match places.is_empty() {
            true => vec![".".to_owned()],
            false => places.to_vec(),
        };
        const NAMES: [&str; 7] = [
            "-name",
            "-iname",
            "-path",
            "-ipath",
            "-wholename",
            "-regex",
            "-iregex",
        ];
        let sought = |at: &usize| {
            let not = at
                .checked_sub(2)
                .is_some_and(|at| is(&tests[at], &["!", "-not"]));
            is(&tests[at - 1], &NAMES) && !not && !tests[*at].contains(UNTOLD)
        };
        let text = (1..tests.len()).find(sought).map(|at| tests[at].clone());
        let text = text.filter(|text| !text.is_empty());
        let runs = tests.iter().position(|arg| is(arg, &["-exec", "-execdir"]));
        let Some(runs) = runs else {
            let act = if text.is_some() {
                Act::Search
            } else {
                Act::List
            };
            return Ok(self.see(act, &paths, text));
        };
        // `find a -exec grep x {} +` searches what it finds.
        let rest = &tests[runs + 1..];
        if rest.iter().any(|arg| arg == "-exec") {
            return Err(Other);
        }
        let end = rest.iter().position(|arg| is(arg, &[";", "+"]));
        let found = self.see(Act::List, &paths, text);
        self.each(&rest[..end.unwrap_or(rest.len())], "{}", found)
    }

    fn xargs(&mut self, args: &[String], fed: Fed) -> Told<Fed> {
        const LONG: [&str; 5] = [
            "--arg-file",
            "--delimiter",
            "--max-args",
            "--max-chars",
            "--max-procs",
        ];
        let (mut at, mut item) = (0, String::new());
        while let Some(arg) = args.get(at).filter(|arg| arg.starts_with('-')) {
            let letter = arg[1..].chars().next();
            let own = &arg[1 + letter.map_or(0, char::len_utf8)..];
            let valued = letter.is_some_and(|c| "adEILnPs".contains(c)) && own.is_empty();
            if letter == Some('I') {
                let next = args.get(at + 1).cloned().unwrap_or_default();
                item = if own.is_empty() { next } else { own.to_owned() };
            }
            at += if valued || LONG.contains(&arg.as_str()) {
                2
            } else {
                1
            };
        }
        match args.get(at..).filter(|runs| !runs.is_empty()) {
            None => Ok(fed),
            Some(runs) => self.each(runs, &item, fed.or_else(|| Some(Stream::default()))),
        }
    }

    /// Goes through a command that is run on each of the files that `found` names.
    fn each(&mut self, args: &[String], item: &str, found: Fed) -> Told<Fed> {
        if args.is_empty() {
            return Err(Other);
        }
        let from = self.looks.len();
        let named = |arg: &String| !item.is_empty() && arg.contains(item);
        let runs = args.iter().map(|arg| match named(arg) {
            true => UNTOLD.to_owned(),
            false => arg.clone(),
        });
        let mut runs: Vec<String> = runs.collect();
        if item.is_empty() {
            runs.push(UNTOLD.into());
        }
        self.run(&runs, None)?;
        let own = self.looks.split_off(from.min(self.looks.len()));
        self.mixed = true;
        let places = found.as_ref().map(|found| found.looks.clone());
        let places = places.unwrap_or_default();
        if places.is_empty() {
            self.looks.extend(&own);
            return Ok(Some(Stream {
                looks: own,
                held: false,
            }));
        }
        let first = own.first().map(|place| self.seen[*place].clone());
        for place in places {
            let look = &mut self.seen[place];
            // What found the files is told by what is done with them, unless it looked into them.
            let Some(first) = first.as_ref().filter(|first| first.act != Act::Git) else {
                continue;
            };
            if look.act != Act::List && !is_glob(look) {
                continue;
            }
            if let (true, Some(text), Some(path)) =
                (first.act != Act::Search, &look.text, &look.path)
            {
                let name = text.rsplit('/').next().unwrap_or(text);
                look.path = Some(match path.as_str() {
                    "." => name.to_owned(),
                    path => format!("{path}/{name}"),
                });
            }
            look.act = first.act;
            look.text.clone_from(&first.text);
            look.lines.clone_from(&first.lines);
        }
        Ok(found)
    }

    fn git(&mut self, args: &[String]) -> Told<Fed> {
        let folder = self.folder.clone();
        let mut at = 0;
        while let Some(arg) = args.get(at).filter(|arg| arg.starts_with('-')) {
            match arg.as_str() {
                "--version" => break,
                "-C" => {
                    self.goes(args.get(at + 1).map(String::as_str).unwrap_or_default());
                    at += 2;
                }
                "-c" => at += 2,
                _ => at += 1,
            }
        }
        let does = args.get(at).map(String::as_str).unwrap_or_default();
        let stream = self.asked(does, args.get(at + 1..).unwrap_or_default())?;
        self.folder = folder;
        Ok(stream)
    }
    /// What a command of Git's looks at, where that is all it does.
    fn asked(&mut self, does: &str, args: &[String]) -> Told<Fed> {
        let parted = args.iter().position(|arg| arg == "--");
        let before = &args[..parted.unwrap_or(args.len())];
        let after = parted.map_or(&[][..], |at| &args[at + 1..]);
        let bare: Vec<String> = before
            .iter()
            .filter(|arg| !arg.starts_with('-'))
            .cloned()
            .collect();
        let has = |flags: &[&str]| {
            let mut names = before
                .iter()
                .map(|arg| arg.split('=').next().unwrap_or(arg));
            names.any(|name| flags.contains(&name))
        };
        let first = bare.first().map(String::as_str);
        let mixed = std::mem::replace(&mut self.mixed, true);
        let or_here = |paths: Vec<String>| match paths.is_empty() {
            true => vec![".".to_owned()],
            false => paths,
        };
        let refused = match does {
            "show" | "cat-file" => {
                // `HEAD:src/a.rs`, a file as it was then.
                let files: Vec<String> = bare
                    .iter()
                    .filter_map(|arg| arg.split_once(':'))
                    .filter(|(at, file)| !at.is_empty() && !file.is_empty())
                    .map(|(_, file)| file.to_owned())
                    .collect();
                if !files.is_empty() && !has(&["-s", "-t", "-e", "--stat", "--name-only"]) {
                    self.mixed = mixed || bare.len() > 1;
                    return Ok(self.see(Act::Read, &files, None));
                }
                false
            }
            "blame" => {
                let flags = Flags::of(args, "L", "");
                let range = flags.last(&["-L"]).unwrap_or_default();
                let mut ends = range.split(',');
                let from = ends.next().and_then(count).filter(|from| *from > 0);
                let to = ends.next().unwrap_or_default();
                let file = flags.rest.last().cloned();
                let stream = self.see(Act::Read, file.as_slice(), None);
                let Some(first) = from else {
                    return Ok(stream);
                };
                let last = count(to.strip_prefix('+').unwrap_or(to)).filter(|last| *last > 0);
                let lines = match to.starts_with('+') {
                    true => last,
                    false => last.map(|last| (last - first + 1).max(0)),
                };
                return Ok(self.clip(stream, first - 1, lines));
            }
            "grep" => {
                let mut flags = Flags::of(before, "ABCefm", "max-depth");
                if flags.has(&["-O", "--open-files-in-pager"]) {
                    return Err(Other);
                }
                let mut text = flags.last(&["-e"]).map(str::to_owned);
                if text.is_none() && !flags.rest.is_empty() {
                    text = Some(flags.rest.remove(0));
                }
                let places = match after.is_empty() {
                    true => flags.rest,
                    false => after.to_vec(),
                };
                return Ok(self.see(Act::Search, &or_here(places), told(text)));
            }
            "ls-files" | "ls-tree" => {
                let named = bare.iter().skip(usize::from(does == "ls-tree"));
                let paths = named.chain(after).cloned().collect();
                return Ok(self.see(Act::List, &or_here(paths), None));
            }
            "branch" | "tag" => {
                let lists = [
                    "-a",
                    "-l",
                    "-r",
                    "-v",
                    "-vv",
                    "-n",
                    "--list",
                    "--contains",
                    "--merged",
                    "--no-merged",
                    "--points-at",
                    "--format",
                    "--sort",
                    "--show-current",
                    "--all",
                ];
                let changes = [
                    "-d", "-D", "-m", "-M", "-f", "-s", "--delete", "--move", "--force",
                ];
                (!args.is_empty() && !has(&lists)) || has(&changes)
            }
            "remote" => first.is_some_and(|first| first != "show" && first != "get-url"),
            "config" => {
                let changes = [
                    "--unset",
                    "--unset-all",
                    "--add",
                    "--replace-all",
                    "--edit",
                    "-e",
                    "--remove-section",
                    "--rename-section",
                    "--default",
                ];
                let reads = ["--get", "--get-all", "--get-regexp", "--list", "-l", "list"];
                has(&changes) || (bare.len() != 1 && !has(&reads))
            }
            "stash" => first != Some("list") && first != Some("show"),
            "worktree" => first != Some("list"),
            "reflog" => first == Some("expire") || first == Some("delete"),
            "lfs" => first != Some("ls-files") && first != Some("status"),
            does => !among(GIT_ASKS, does) || has(&["--output"]),
        };
        if refused {
            return Err(Other);
        }
        // Paths by what they end with, and the rest names commits.
        let (files, commits): (Vec<String>, Vec<String>) =
            bare.into_iter().partition(|arg| is_file(arg));
        let files: Vec<String> = files.into_iter().chain(after.iter().cloned()).collect();
        let files: Vec<String> = files
            .into_iter()
            .filter(|path| !path.starts_with(':'))
            .collect();
        let text = std::iter::once(does.to_owned()).chain(commits);
        let text = text.collect::<Vec<_>>().join(" ").replace(UNTOLD, "…");
        if !files.is_empty() {
            return Ok(self.see(Act::Git, &files, Some(text)));
        }
        let look = self.note(Look {
            act: Act::Git,
            path: None,
            lines: Vec::new(),
            text: Some(text),
        });
        Ok(Some(Stream {
            looks: vec![look],
            held: false,
        }))
    }

    // ---- PowerShell's own commands --------------------------------------------------------------

    fn cmdlet(&mut self, name: &str, words: &[Word], fed: Fed) -> Told<Fed> {
        let given = Given::of(self, name, words)?;
        if name != "foreach-object" {
            for block in &given.blocks {
                self.list(block)?;
            }
        }
        let named = given.value(&["literalpath", "path"]).cloned();
        let files = named.clone().or_else(|| given.alone.first().cloned());
        let mixed = std::mem::replace(&mut self.mixed, true);
        Ok(match name {
            "get-content" => {
                if given.has("wait") {
                    return Err(Other);
                }
                let count = files.as_ref().map_or(0, Vec::len);
                self.mixed = mixed || count > 1;
                let stream = match &files {
                    Some(files) => self.see(Act::Read, files, None),
                    None => {
                        // Files that were listed are read now.
                        for place in fed.iter().flat_map(|fed| &fed.looks) {
                            let look = &mut self.seen[*place];
                            if look.act != Act::Git {
                                look.act = Act::Read;
                            }
                        }
                        fed
                    }
                };
                let first = given.number(&["totalcount", "head", "first"]);
                let end = given.number(&["tail", "last"]);
                for one in Self::one_by_one(&stream, count) {
                    let mut one = one;
                    if let Some(first) = first {
                        one = self.clip(one, 0, Some(first));
                    }
                    if let Some(end) = end {
                        self.end(one, end);
                    }
                }
                stream
            }
            "select-object" => {
                let range = given.value(&["index"]).and_then(|own| own.first());
                let range = range.and_then(|own| range_of(own));
                let skip = given.number(&["skip"]);
                let first = given.number(&["first"]);
                let end = given.number(&["last"]);
                if range.is_none() && skip.is_none() && first.is_none() && end.is_none() {
                    return Ok(fed);
                }
                self.mixed = mixed;
                match (range, end) {
                    (Some((from, to)), _) => self.clip(fed, from, Some((to - from + 1).max(0))),
                    (None, Some(end)) => self.end(fed, end),
                    (None, None) => self.clip(fed, skip.unwrap_or(0), first),
                }
            }
            "select-string" => {
                let own = given.value(&["pattern"]);
                let after = usize::from(own.is_none());
                let text = own.or(given.alone.first()).map(|own| own.join("|"));
                let places = named.or_else(|| given.alone.get(after).cloned());
                match places {
                    None if given.has("notmatch") => fed,
                    None => self.sought(fed, text.as_deref()),
                    Some(places) if given.has("notmatch") => self.see(Act::Read, &places, None),
                    Some(places) => self.see(Act::Search, &places, told(text)),
                }
            }
            "get-childitem" => {
                let second = given.alone.get(usize::from(named.is_none()));
                let text = given.value(&["filter"]).or(second);
                let text = text.or(given.value(&["include"]));
                let text = text.and_then(|own| own.first()).cloned();
                let text = told(text.filter(|text| !text.is_empty()));
                let places = files.unwrap_or_else(|| vec![".".into()]);
                let act = if text.is_some() {
                    Act::Search
                } else {
                    Act::List
                };
                self.see(act, &places, text)
            }
            "get-item" | "get-itemproperty" | "get-itempropertyvalue" | "get-filehash" => {
                match files {
                    Some(files) => self.see(Act::List, &files, None),
                    None => fed,
                }
            }
            "import-csv" | "format-hex" => match files {
                Some(files) => self.see(Act::Read, &files, None),
                None => fed,
            },
            "set-location" | "push-location" => {
                self.mixed = mixed;
                if let Some(to) = files.as_ref().and_then(|files| files.first()) {
                    self.goes(to);
                }
                None
            }
            "pop-location" => {
                self.mixed = mixed;
                self.folder.clear();
                None
            }
            "foreach-object" => {
                // `% FullName` reads what each holds, and `% Delete` deletes it.
                let does = given.alone.first().and_then(|own| own.first());
                if does.is_some_and(|does| among(CHANGING, &does.to_lowercase())) {
                    return Err(Other);
                }
                let from = self.looks.len();
                self.vars.insert("_".into(), vec![UNTOLD.into()]);
                for block in &given.blocks {
                    self.list(block)?;
                }
                // What it does with each of what it is fed, where that says more.
                let mut own = self.since(from);
                own.looks.retain(|place| self.seen[*place].path.is_some());
                if own.looks.is_empty() {
                    fed
                } else {
                    Some(own)
                }
            }
            "out-null" | "set-strictmode" => {
                self.mixed = mixed;
                None
            }
            _ => fed,
        })
    }
}

fn parsed(command: &str, power: bool) -> Told<List> {
    let knows = if power { known_to_power } else { known };
    Parser::new(command, power, knows).whole()
}

/// What a command of PowerShell's own is given: values after a name, those that stand by themselves,
/// and blocks.
struct Given<'a> {
    named: Vec<(String, Vec<String>)>,
    alone: Vec<Vec<String>>,
    blocks: Vec<&'a List>,
}
impl<'a> Given<'a> {
    fn of(reader: &mut Reader, name: &str, words: &'a [Word]) -> Told<Self> {
        let mut given = Self {
            named: Vec::new(),
            alone: Vec::new(),
            blocks: Vec::new(),
        };
        let valued = || {
            let own = cmdlet_values(name).split_ascii_whitespace();
            own.chain(COMMON.split_ascii_whitespace())
        };
        // Where the next word joined by a comma goes.
        enum Last {
            None,
            Named,
            Alone,
        }
        let mut last = Last::None;
        let mut words = words.iter();
        while let Some(word) = words.next() {
            // `-Path a`, or `-Path:a`.
            let flag = match word.pieces.first() {
                Some(Piece::Text(text)) if !word.quoted => flag_of(text),
                _ => None,
            };
            let Some((short, value)) = flag else {
                if let Some(block) = block_of(word) {
                    given.blocks.push(block);
                    last = Last::None;
                    continue;
                }
                let texts = reader.texts(word)?;
                let same = match last {
                    Last::Named => given.named.last_mut().map(|(_, own)| own),
                    Last::Alone => given.alone.last_mut(),
                    Last::None => None,
                };
                match same.filter(|_| word.joined) {
                    Some(own) => own.extend(texts),
                    None => {
                        given.alone.push(texts);
                        last = Last::Alone;
                    }
                }
                continue;
            };
            last = Last::None;
            let Some(full) = valued().find(|own| own.starts_with(&short)) else {
                given.set(short, Vec::new());
                continue;
            };
            if let Some(value) = value {
                given.set(full.to_owned(), vec![value]);
                continue;
            }
            let Some(next) = words.next() else {
                continue;
            };
            if let Some(block) = block_of(next) {
                given.blocks.push(block);
                continue;
            }
            let range = match next.pieces.first() {
                Some(Piece::List { raw, .. }) if range_of(raw).is_some() => Some(raw.clone()),
                _ => None,
            };
            let texts = match range {
                Some(range) => vec![range],
                None => reader.texts(next)?,
            };
            given.set(full.to_owned(), texts);
            last = Last::Named;
        }
        Ok(given)
    }
    /// What is given twice counts as it was given last.
    fn set(&mut self, name: String, values: Vec<String>) {
        self.named.retain(|(known, _)| *known != name);
        self.named.push((name, values));
    }
    fn has(&self, name: &str) -> bool {
        self.named.iter().any(|(known, _)| known == name)
    }
    fn value(&self, names: &[&str]) -> Option<&Vec<String>> {
        names.iter().find_map(|name| {
            let named = self.named.iter().find(|(known, _)| known == name);
            named.map(|(_, values)| values)
        })
    }
    fn number(&self, names: &[&str]) -> Option<i64> {
        count(self.value(names)?.first()?)
    }
}

/// The block that a word is.
fn block_of(word: &Word) -> Option<&List> {
    match word.pieces.first() {
        Some(Piece::List { list, raw }) if raw == "{" => Some(list),
        _ => None,
    }
}
/// The name of a flag of PowerShell's in small letters, and the value it is given with a colon.
fn flag_of(text: &str) -> Option<(String, Option<String>)> {
    let own = text.strip_prefix('-')?;
    let end = own.bytes().take_while(|c| is_letter(*c)).count();
    let (name, rest) = own.split_at(end);
    let value = rest.strip_prefix(':').map(str::to_owned);
    (end > 0).then(|| (name.to_ascii_lowercase(), value))
}

/// What a search looks for, where the command says it.
fn told(text: Option<String>) -> Option<String> {
    text.filter(|text| !text.contains(UNTOLD))
}
fn has_drive(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.first().is_some_and(|c| c.is_ascii_alphabetic()) && bytes.get(1) == Some(&b':')
}
/// Files that were found by their names, rather than by what they hold.
fn is_glob(look: &Look) -> bool {
    let text = look.text.as_deref().unwrap_or_default();
    look.act == Act::Search && text.contains(['*', '?'])
}
/// Whether an argument of Git's is a file's name and no commit's: `a/b.rs`, not `v1.2` or `a..b`.
fn is_file(arg: &str) -> bool {
    let Some((_, end)) = arg.rsplit_once('.') else {
        return false;
    };
    let is_end =
        !end.is_empty() && end.len() <= 8 && end.bytes().all(|c| c.is_ascii_alphanumeric());
    is_end && !end.bytes().all(is_digit) && !arg.contains("..") && !arg.contains(':')
}
/// `name=value`.
fn is_setting(arg: &str) -> bool {
    let name = arg.split_once('=').map(|(name, _)| name);
    name.is_some_and(|name| name.bytes().next().is_some_and(is_letter) && name.bytes().all(is_name))
}

/// The flags among some arguments, with their values, and the rest of them.
struct Flags {
    all: Vec<(String, String)>,
    rest: Vec<String>,
}
impl Flags {
    fn of(args: &[String], valued: &str, long: &str) -> Self {
        let (mut all, mut rest) = (Vec::new(), Vec::new());
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            if arg == "--" {
                rest.extend(args.cloned());
                break;
            }
            if let Some(name) = arg.strip_prefix("--") {
                all.push(match arg.split_once('=') {
                    Some((name, value)) => (name.to_owned(), value.to_owned()),
                    None if among(long, name) => {
                        (arg.clone(), args.next().cloned().unwrap_or_default())
                    }
                    None => (arg.clone(), String::new()),
                });
                continue;
            }
            let Some(letters) = arg.strip_prefix('-').filter(|own| !own.is_empty()) else {
                rest.push(arg.clone());
                continue;
            };
            let mut left = letters;
            while let Some(letter) = left.chars().next() {
                // `head -20`, `grep -3`: a number of its own.
                let digits = left.bytes().take_while(|c| is_digit(*c)).count();
                if digits > 0 {
                    all.push(("-#".into(), left[..digits].to_owned()));
                    left = &left[digits..];
                    continue;
                }
                left = &left[letter.len_utf8()..];
                let flag = format!("-{letter}");
                if !valued.contains(letter) {
                    all.push((flag, String::new()));
                    continue;
                }
                let value = match left.is_empty() {
                    true => args.next().cloned().unwrap_or_default(),
                    false => left.to_owned(),
                };
                all.push((flag, value));
                break;
            }
        }
        Self { all, rest }
    }
    fn has(&self, names: &[&str]) -> bool {
        self.all
            .iter()
            .any(|(flag, _)| names.contains(&flag.as_str()))
    }
    fn values<'a>(&'a self, names: &'a [&str]) -> impl Iterator<Item = &'a str> {
        let named = self.all.iter();
        named
            .filter(move |(flag, _)| names.contains(&flag.as_str()))
            .map(|(_, value)| value.as_str())
    }
    fn last(&self, names: &[&str]) -> Option<&str> {
        let named = self.all.iter().rev();
        let mut named = named.filter(|(flag, _)| names.contains(&flag.as_str()));
        named.next().map(|(_, value)| value.as_str())
    }
}

/// `src/{a,b}.rs` as the names it stands for.
fn braces(text: &str) -> Vec<String> {
    let from = text.rfind('{');
    let to = from.and_then(|from| Some(from + text[from..].find('}')?));
    let parted = from
        .zip(to)
        .filter(|(from, to)| text[from + 1..*to].contains(','));
    let Some((from, to)) = parted else {
        return vec![text.replace(BRACE, "{")];
    };
    // Each of them doubles what the others come to.
    if text.matches('{').count() > 5 {
        return vec![UNTOLD.into()];
    }
    let (before, after) = (&text[..from], &text[to + 1..]);
    let names = text[from + 1..to].split(',');
    let all: Vec<String> = names
        .flat_map(|own| braces(&format!("{before}{own}{after}")))
        .collect();
    match all.len() > VALUES {
        true => vec![UNTOLD.into()],
        false => all,
    }
}
