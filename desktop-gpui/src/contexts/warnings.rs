//! Match instruction-size.ts for both the toolbar badge and inspector.
use super::{Entry, Kind, Snapshot};
use serde_json::json;
use studio_domain::Provider;

const LARGE: u64 = 40_000;
const CLAUDE_SKIP: u64 = 4 * 1024 * 1024;
const MEMORY_LINES: u64 = 200;
const MEMORY_BYTES: u64 = 25_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Badge {
    Warning,
    Cut,
}

impl Badge {
    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::Warning => "Large instruction files",
            Self::Cut => "Instruction files cut",
        }
    }
}

pub fn badge(warnings: &[Warning]) -> Option<Badge> {
    if warnings.iter().any(|w| w.cut.is_some()) {
        Some(Badge::Cut)
    } else if warnings.is_empty() {
        None
    } else {
        Some(Badge::Warning)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cut {
    CodexBytes(u64),
    ClaudeBytes(u64),
    ClaudeChars(u64),
    ClaudeLines(u64),
}

impl Cut {
    pub fn text(self) -> String {
        match self {
            Self::CodexBytes(0) => "Codex skips it".into(),
            Self::CodexBytes(n) => format!("Codex reads the first {}", format_bytes(n)),
            Self::ClaudeBytes(0) => "Claude skips it".into(),
            Self::ClaudeBytes(n) => format!("Claude reads the first {}", format_bytes(n)),
            Self::ClaudeChars(n) => format!("Claude reads the first {} characters", grouped(n)),
            Self::ClaudeLines(n) => format!("Claude reads the first {} lines", grouped(n)),
        }
    }
}

fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut text = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(c);
    }
    text
}

pub(crate) fn format_bytes(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let mut amount = n as f64 / 1024.;
    for unit in ["KB", "MB", "GB"] {
        if amount < 1024. || unit == "GB" {
            return if amount < 10. {
                format!("{:.1} {unit}", (amount * 10.).round() / 10.)
            } else {
                format!("{} {unit}", amount.round())
            };
        }
        amount /= 1024.;
    }
    unreachable!()
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Warning {
    pub key: String,
    pub name: String,
    pub path: String,
    pub chars: u64,
    pub bytes: u64,
    pub cut: Option<Cut>,
}

impl Warning {
    pub fn tokens(&self) -> u64 {
        self.chars / 4 + u64::from(self.chars % 4 >= 2)
    }
}

fn claude(entry: &Entry, bytes: u64, chars: u64, window: Option<u64>) -> Option<Cut> {
    if bytes > CLAUDE_SKIP {
        return Some(Cut::ClaudeBytes(0));
    }
    if entry.kind == Kind::Memories {
        let lines = entry.lines.unwrap_or_default();
        if lines > MEMORY_LINES
            && (bytes <= MEMORY_BYTES
                || u128::from(bytes) * u128::from(MEMORY_LINES)
                    <= u128::from(lines) * u128::from(MEMORY_BYTES))
        {
            return Some(Cut::ClaudeLines(MEMORY_LINES));
        }
        return (bytes > MEMORY_BYTES).then_some(Cut::ClaudeBytes(MEMORY_BYTES));
    }
    let limit = if window.is_some_and(|n| n < 1_000_000) {
        40_000
    } else {
        150_000
    };
    (entry.scoped && chars > limit).then_some(Cut::ClaudeChars(limit))
}

/// Codex project files share one ordered byte budget. Reference-only and
/// disabled sources do not consume that budget. A reported zero disables it.
pub fn instruction_warnings(snapshot: &Snapshot, place: &str, window: Option<u64>) -> Vec<Warning> {
    let mut left = snapshot.instruction_limit.filter(|v| *v > 0);
    let mut warnings = vec![];
    for entry in &snapshot.entries {
        let Some(bytes) = entry.bytes else { continue };
        let memory = snapshot.provider == Provider::Claude
            && entry.kind == Kind::Memories
            && entry.name == "MEMORY.md";
        if !entry.status.loaded() || (entry.kind != Kind::Instructions && !memory) {
            continue;
        }
        let chars = entry.chars.unwrap_or(bytes);
        let cut = match snapshot.provider {
            Provider::Claude => claude(entry, bytes, chars, snapshot.context_window.or(window)),
            Provider::Codex if entry.scope == "Project" => left.as_mut().and_then(|budget| {
                let cut = (bytes > *budget).then_some(Cut::CodexBytes(*budget));
                *budget = budget.saturating_sub(bytes);
                cut
            }),
            _ => None,
        };
        if cut.is_none() && (memory || chars < LARGE) {
            continue;
        }
        let reason = if cut.is_some() { "cut" } else { "large" };
        warnings.push(Warning {
            key: json!([place, entry.path, reason]).to_string(),
            name: entry.name.clone(),
            path: entry.path.clone(),
            chars,
            bytes,
            cut,
        });
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    fn scan(agent: &str, entries: Vec<Value>) -> Snapshot {
        serde_json::from_value(json!({"provider":agent,"model":"","checkedAt":1200,"execution":"host","folder":"dir","profile":"profile","entries":entries})).unwrap()
    }
    fn file(name: &str, bytes: u64) -> Value {
        json!({"name":name,"path":name,"kind":"instructions","scope":"Project","status":"reported","bytes":bytes})
    }
    #[test]
    fn codex_shares_only_loaded_project_files_in_discovery_order() {
        let mut global = file("global", 100_000);
        global["scope"] = json!("User");
        let mut reference = file("shared", 50_000);
        reference["status"] = json!("reference");
        let mut s = scan(
            "codex",
            vec![
                global,
                reference,
                file("root", 30_000),
                file("nested", 5000),
                file("local", 12),
            ],
        );
        s.instruction_limit = Some(32768);
        let list = instruction_warnings(&s, "WSL", None);
        assert_eq!(badge(&list), Some(Badge::Cut));
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].cut, None);
        assert_eq!(list[0].key, r#"["WSL","global","large"]"#);
        assert_eq!(list[1].cut, Some(Cut::CodexBytes(2768)));
        assert_eq!(list[1].cut.unwrap().text(), "Codex reads the first 2.7 KB");
        assert_eq!(list[2].cut.unwrap().text(), "Codex skips it");
        s.instruction_limit = Some(0);
        assert_eq!(
            badge(&instruction_warnings(&s, "WSL", None)),
            Some(Badge::Warning)
        );
        s.entries.clear();
        assert_eq!(badge(&instruction_warnings(&s, "WSL", None)), None);
    }
    #[test]
    fn size_is_in_characters_and_never_guesses_a_short_window() {
        let mut medium = file("scoped", 100_000);
        medium["chars"] = json!(40002);
        medium["scoped"] = json!(true);
        let mut launch = medium.clone();
        launch["scoped"] = json!(false);
        let mut small = file("localized", 50000);
        small["chars"] = json!(39999);
        let mut snapshot = scan(
            "claude",
            vec![medium, launch, small, file("big", CLAUDE_SKIP + 1)],
        );
        let w = instruction_warnings(&snapshot, "", None);
        assert_eq!(w.len(), 3);
        assert_eq!(w[0].tokens(), 10001);
        assert_eq!(w[0].cut, None);
        assert_eq!(w[2].cut, Some(Cut::ClaudeBytes(0)));
        let w = instruction_warnings(&snapshot, "", Some(200_000));
        assert_eq!(w[0].cut, Some(Cut::ClaudeChars(40_000)));
        assert_eq!(w[1].cut, None);
        assert_eq!(
            w[0].cut.unwrap().text(),
            "Claude reads the first 40,000 characters"
        );
        snapshot.context_window = Some(1_000_000);
        assert_eq!(
            instruction_warnings(&snapshot, "", Some(200_000))[0].cut,
            None
        );
    }
    #[test]
    fn index_warning_uses_the_first_memory_limit_exceeded() {
        for (size, lines, result) in [
            (25_000, 201, Some(Cut::ClaudeLines(200))),
            (25_001, 200, Some(Cut::ClaudeBytes(25000))),
            (35_000, 201, Some(Cut::ClaudeBytes(25000))),
            (35_000, 500, Some(Cut::ClaudeLines(200))),
            (25_000, 200, None),
        ] {
            let mut index = file("MEMORY.md", size);
            index["kind"] = json!("memories");
            index["lines"] = json!(lines);
            let s = scan("claude", vec![index]);
            assert_eq!(
                instruction_warnings(&s, "", None)
                    .first()
                    .and_then(|w| w.cut),
                result
            );
        }
        assert_eq!(format_bytes(123), "123 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(32768), "32 KB");
        assert_eq!(format_bytes(1 << 23), "8.0 MB");
    }
}
