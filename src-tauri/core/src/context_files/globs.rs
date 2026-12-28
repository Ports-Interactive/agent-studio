//! Which files a rule is for: the patterns of its head, as Claude Code matches them with the files an
//! agent opens, from the project's folder down.
use regex::RegexSet;

/// `pattern` as a regular expression over a path with slashes, none for one that says nothing.
fn expression(pattern: &str, exact: bool) -> Option<String> {
    let pattern = pattern.trim().trim_start_matches("./");
    let pattern = pattern.strip_prefix('/').unwrap_or(pattern);
    if pattern.is_empty() || pattern.starts_with('!') {
        return None;
    }
    let mut own = String::from(if exact { "^" } else { "(?i)^" });
    let mut deep = 0;
    let mut signs = pattern.chars().peekable();
    while let Some(sign) = signs.next() {
        match sign {
            '*' if signs.peek() == Some(&'*') => {
                signs.next();
                // `a/**/b` is `a/b` too.
                match signs.peek() {
                    Some('/') => {
                        signs.next();
                        own.push_str("(?:[^/]+/)*");
                    }
                    _ => own.push_str(".*"),
                }
            }
            '*' => own.push_str("[^/]*"),
            '?' => own.push_str("[^/]"),
            '{' => {
                deep += 1;
                own.push_str("(?:");
            }
            '}' if deep > 0 => {
                deep -= 1;
                own.push(')');
            }
            ',' if deep > 0 => own.push('|'),
            '[' => {
                let set: String = signs.by_ref().take_while(|sign| *sign != ']').collect();
                let (not, set) = match set.strip_prefix(['!', '^']) {
                    Some(set) => ("^", set),
                    None => ("", set.as_str()),
                };
                let set = set.replace('\\', "\\\\").replace('[', "\\[");
                own.push_str(&format!("[{not}{set}]"));
            }
            sign => own.push_str(&regex::escape(&sign.to_string())),
        }
    }
    own.push_str(&")".repeat(deep));
    // A folder is all that is in it.
    let folder = own.strip_suffix('/').map(str::to_owned);
    Some(match folder {
        Some(folder) => format!("{folder}/.*$"),
        None => format!("{own}(?:/.*)?$"),
    })
}

/// The files one rule is for.
#[derive(Clone, Debug)]
pub struct Globs(RegexSet);

impl Globs {
    /// None for a rule that names no files, which every chat has.
    pub fn new(patterns: &[String]) -> Option<Self> {
        Self::of(patterns, false)
    }

    /// The same where a letter's case counts, as in the paths Claude Code is told to leave out, on
    /// Windows too.
    pub fn exact(patterns: &[String]) -> Option<Self> {
        Self::of(patterns, true)
    }

    fn of(patterns: &[String], exact: bool) -> Option<Self> {
        let own = patterns.iter().filter_map(|own| expression(own, exact));
        let own: Vec<String> = own.collect();
        let good: Vec<String> = own
            .into_iter()
            .filter(|own| regex::Regex::new(own).is_ok())
            .collect();
        (!good.is_empty()).then(|| Self(RegexSet::new(good).unwrap_or_default()))
    }

    pub fn has(&self, path: &str) -> bool {
        self.0.is_match(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_is_for_the_files_its_patterns_name() {
        let has = |pattern: &str, path: &str| Globs::new(&[pattern.to_owned()]).unwrap().has(path);
        for (pattern, path) in [
            ("src/**/*.ts", "src/lib/deep/a.ts"),
            ("src/**/*.ts", "src/a.ts"),
            ("src/**", "src/lib/a.css"),
            ("**/*.rs", "main.rs"),
            ("*.md", "README.md"),
            (
                "src-tauri/core/src/{api,app}.rs",
                "src-tauri/core/src/app.rs",
            ),
            (
                "scripts/{gpui-fork,native-*,hidden-desktop}.mjs",
                "scripts/native-web.mjs",
            ),
            ("src/lib/native-*.test.ts", "src/lib/native-text.test.ts"),
            ("./docs/a.md", "docs/a.md"),
            ("docs", "docs/deep/a.md"),
            ("docs/", "docs/a.md"),
            ("src/[ab].rs", "src/b.rs"),
            ("Source/**", "source/x.cpp"),
            ("file?.txt", "file1.txt"),
        ] {
            assert!(has(pattern, path), "{pattern} has {path}");
        }
        for (pattern, path) in [
            ("*.md", "docs/README.md"),
            ("src/*.ts", "src/lib/a.ts"),
            ("src/**/*.ts", "source/a.ts"),
            ("src/[!ab].rs", "src/b.rs"),
            ("a.b", "axb"),
            ("docs/", "docs"),
        ] {
            assert!(!has(pattern, path), "{pattern} has not {path}");
        }
        assert!(Globs::new(&[]).is_none());
        assert!(Globs::new(&["!src/**".into(), " ".into()]).is_none());
        let two = Globs::new(&["a/**".into(), "b/**".into()]).unwrap();
        assert!(two.has("b/x") && !two.has("c/x"));
        let exact = Globs::exact(&["C:/Work/*/a.md".into()]).unwrap();
        assert!(exact.has("C:/Work/x/a.md") && !exact.has("C:/work/x/a.md"));
    }
}
