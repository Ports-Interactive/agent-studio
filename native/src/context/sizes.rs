//! Large instruction files, and those an agent reads only part of (src/lib/instruction-size.ts). An agent
//! sends its instruction files with every request, so a large one fills the model's context before any
//! work. Codex reads only `project_doc_max_bytes` of a project's files (32 KB unless its configuration
//! says otherwise). Claude Code skips a file over 4 MiB, reads only the start of a file it loads on
//! demand past a limit set by the model's context window, and only the first 200 lines or 25 KB of its
//! memory's MEMORY.md (code.claude.com/docs/en/memory). A dismissed warning stays dismissed on this
//! device; a cut cannot be dismissed.
use crate::{
    format,
    model::{
        HasModel, Provider,
        sources::{Inventory, Kind, Selection, Source, Standing},
    },
};
use gpui_kit::{App, SharedString};
use std::collections::HashMap;

/// Claude Code warns about an instruction file from this many characters (200K context window).
const LARGE: u64 = 40_000;
/// Claude Code skips an instruction file over 4 MiB.
const SKIPPED: u64 = 4 * 1024 * 1024;
/// Claude Code loads the first 200 lines or 25 KB of MEMORY.md, whichever comes first.
const MEMORY_LINES: u64 = 200;
const MEMORY_BYTES: u64 = 25_000;
/// Where this device keeps the warnings its reader dismissed, by their keys.
const DISMISSED: &str = "agent-studio.instruction-warnings";

/// The characters Claude Code reads of a file it loads on demand, such as a rule scoped by `paths`:
/// 40,000 with a 200K context window, 150,000 with a 1M one. An unknown window counts as 1M, so that a
/// cut is never claimed in error; a file that large is listed as large either way.
fn on_demand(window: Option<u64>) -> u64 {
    match window {
        Some(window) if window < 1_000_000 => 40_000,
        _ => 150_000,
    }
}

/// What an agent reads of a file it leaves the rest of out: none of it when that is 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reads {
    Bytes(u64),
    Characters(u64),
    Lines(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut {
    pub agent: Provider,
    pub reads: Reads,
}

impl Cut {
    /// As the warning says it.
    pub fn text(self) -> String {
        let agent = self.agent.name();
        let amount = match self.reads {
            Reads::Bytes(0) | Reads::Characters(0) | Reads::Lines(0) => {
                return format!("{agent} skips it");
            }
            Reads::Bytes(count) => format::bytes(count),
            Reads::Characters(count) => format!("{} characters", format::english(count as f64, 0)),
            Reads::Lines(count) => format!("{} lines", format::english(count as f64, 0)),
        };
        format!("{agent} reads the first {amount}")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Warning {
    /// What a dismissal names: the place, the file and why it is listed.
    pub key: SharedString,
    pub name: SharedString,
    pub path: SharedString,
    /// Its characters, or its bytes where its computer did not count them.
    pub chars: u64,
    pub bytes: u64,
    /// What the agent reads of it, when it cuts it.
    pub cut: Option<Cut>,
}

/// About how many tokens a text of so many characters takes.
pub fn tokens(chars: u64) -> f64 {
    (chars as f64 / 4.).round()
}

/// Where a chat's instruction files are: the environment it runs in, else its account's.
fn place(selection: &Selection) -> &str {
    match &selection.location {
        Some(location) => location.execution(),
        None => selection.connection.as_deref().unwrap_or_default(),
    }
}

/// Whether the agent loads it.
fn loaded(entry: &Source) -> bool {
    matches!(entry.status, Standing::Discovered | Standing::Reported)
}

/// The files of an inventory that the agent loads and that are large, or that it reads only part of.
/// `window` is the model's context window, where the inventory does not say it.
pub fn warnings(inventory: &Inventory, place: &str, window: Option<u64>) -> Vec<Warning> {
    let claude = inventory.provider == Provider::Claude;
    let files = inventory.entries.iter().filter(|entry| {
        let memory = claude && entry.kind == Kind::Memories && entry.name == "MEMORY.md";
        entry.bytes.is_some() && loaded(entry) && (entry.kind == Kind::Instructions || memory)
    });
    let files: Vec<&Source> = files.collect();
    let mut cuts: HashMap<&str, Reads> = HashMap::new();
    // Codex reads its project files from the repository's root down, within one budget, and leaves
    // out what goes past it; a limit of 0 turns project files off.
    let limit = inventory.instruction_limit.filter(|limit| *limit > 0);
    if let Some(mut left) = limit.filter(|_| inventory.provider == Provider::Codex) {
        for entry in files.iter().filter(|entry| entry.scope == "Project") {
            let size = entry.bytes.unwrap_or(0);
            if size > left {
                cuts.insert(&entry.path, Reads::Bytes(left));
            }
            left = left.saturating_sub(size);
        }
    }
    if claude {
        let most = on_demand(inventory.context_window.or(window));
        for entry in &files {
            if let Some(cut) = claude_reads(entry, most) {
                cuts.insert(&entry.path, cut);
            }
        }
    }
    let listed = files.into_iter().filter_map(|entry| {
        let chars = entry.chars.or(entry.bytes).unwrap_or(0);
        let cut = cuts.get(entry.path.as_ref()).copied();
        if cut.is_none() && (entry.kind != Kind::Instructions || chars < LARGE) {
            return None;
        }
        let why = if cut.is_some() { "cut" } else { "large" };
        // As 1.x writes it, whose dismissals this device keeps.
        let key = serde_json::to_string(&[place, &entry.path, why]).unwrap_or_default();
        Some(Warning {
            key: key.into(),
            name: entry.name.clone(),
            path: entry.path.clone(),
            chars,
            bytes: entry.bytes.unwrap_or(0),
            cut: cut.map(|reads| Cut {
                agent: inventory.provider,
                reads,
            }),
        })
    });
    listed.collect()
}

/// What Claude Code reads of a file it cuts, `most` characters of one it loads on demand.
fn claude_reads(entry: &Source, most: u64) -> Option<Reads> {
    let size = entry.bytes.unwrap_or(0);
    let chars = entry.chars.unwrap_or(size);
    let lines = entry.lines.unwrap_or(0);
    if size > SKIPPED {
        return Some(Reads::Bytes(0));
    }
    if entry.kind == Kind::Memories {
        let (over_lines, over_bytes) = (lines > MEMORY_LINES, size > MEMORY_BYTES);
        // Whichever limit comes first, its first 200 lines taken at its average line's size.
        let lines_first = over_lines
            && (!over_bytes
                || size as f64 / lines as f64 * MEMORY_LINES as f64 <= MEMORY_BYTES as f64);
        return match () {
            () if lines_first => Some(Reads::Lines(MEMORY_LINES)),
            () if over_bytes => Some(Reads::Bytes(MEMORY_BYTES)),
            () => None,
        };
    }
    (entry.scoped == Some(true) && chars > most).then_some(Reads::Characters(most))
}

/// The keys of the warnings this device's reader dismissed.
fn dismissed(cx: &App) -> Vec<String> {
    let device = cx.model().device.read(cx);
    let kept = device.read::<Vec<serde_json::Value>>(DISMISSED);
    let keys = kept.unwrap_or_default().into_iter();
    keys.filter_map(|key| key.as_str().map(str::to_owned))
        .collect()
}

/// The warnings `inventory` of `selection` still shows: every cut, and the large files its reader has
/// not dismissed.
pub fn shown(inventory: &Inventory, selection: &Selection, cx: &App) -> Vec<Warning> {
    let accounts = cx.model().accounts.read(cx);
    let window = accounts.context_window(
        selection.provider,
        selection.connection.as_ref(),
        &selection.model,
    );
    let mut warnings = warnings(inventory, place(selection), window);
    if !warnings.is_empty() {
        let dismissed = dismissed(cx);
        let kept = |warning: &Warning| !dismissed.iter().any(|key| *key == *warning.key);
        warnings.retain(|warning| warning.cut.is_some() || kept(warning));
    }
    warnings
}

/// Dismisses the large files among `warnings`, never a cut.
pub fn dismiss(warnings: &[Warning], cx: &mut App) {
    let mut keys = dismissed(cx);
    for warning in warnings.iter().filter(|warning| warning.cut.is_none()) {
        if !keys.iter().any(|key| *key == *warning.key) {
            keys.push(warning.key.to_string());
        }
    }
    let device = cx.model().device.clone();
    device.update(cx, |device, cx| device.write(DISMISSED, &keys, cx));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Location, Model};
    use gpui_kit::TestAppContext;
    use serde_json::{Value, json};

    /// An instruction file of a project, with `more` of its fields.
    fn file(name: &str, bytes: u64, more: Value) -> Value {
        let mut file = json!({
            "name": name, "path": format!("C:\\repo\\{name}"), "kind": "instructions",
            "scope": "Project", "status": "discovered", "detail": "", "bytes": bytes, "chars": bytes,
        });
        let more = more.as_object().cloned().unwrap_or_default();
        file.as_object_mut().unwrap().extend(more);
        file
    }

    fn memory(bytes: u64, lines: u64, more: Value) -> Value {
        let mut memory = file(
            "MEMORY.md",
            bytes,
            json!({ "kind": "memories", "scope": "Project memory", "lines": lines,
                "path": "C:\\claude\\projects\\repo\\memory\\MEMORY.md" }),
        );
        let more = more.as_object().cloned().unwrap_or_default();
        memory.as_object_mut().unwrap().extend(more);
        memory
    }

    fn inventory(provider: &str, entries: Vec<Value>, more: Value) -> Inventory {
        let mut inventory = json!({ "provider": provider, "checkedAt": 0, "entries": entries });
        let more = more.as_object().cloned().unwrap_or_default();
        inventory.as_object_mut().unwrap().extend(more);
        serde_json::from_value(inventory).unwrap()
    }

    fn cuts(warnings: &[Warning]) -> Vec<(&str, Option<Reads>)> {
        let all = warnings.iter();
        all.map(|warning| (warning.name.as_ref(), warning.cut.map(|cut| cut.reads)))
            .collect()
    }

    #[test]
    fn loaded_files_are_listed_from_the_size_claude_code_warns_at() {
        let files = vec![
            file(
                "CLAUDE.md",
                400_978,
                json!({ "chars": 400_875, "status": "reported" }),
            ),
            file("small.md", LARGE - 1, json!({})),
            file("edge.md", LARGE, json!({})),
            file("AGENTS.md", 90_000, json!({ "status": "reference" })),
            file("shadowed.md", 90_000, json!({ "status": "shadowed" })),
            file(
                "unsized.md",
                90_000,
                json!({ "bytes": null, "chars": null }),
            ),
            file("notes.md", 90_000, json!({ "kind": "memories" })),
        ];
        let found = warnings(&inventory("claude", files, json!({})), "env", None);
        // One Claude Code loads at launch is never cut below 4 MiB, however large.
        assert_eq!(cuts(&found), [("CLAUDE.md", None), ("edge.md", None)]);
        assert_eq!((found[0].chars, found[0].bytes), (400_875, 400_978));
        // Characters count, else bytes.
        let of = |chars: Value| {
            let file = file("CLAUDE.md", 50_000, json!({ "chars": chars }));
            warnings(&inventory("claude", vec![file], json!({})), "env", None).len()
        };
        assert_eq!((of(json!(null)), of(json!(30_000))), (1, 0));
    }

    #[test]
    fn codex_has_one_budget_from_the_repositorys_root_down_apart_from_global_files() {
        let files = vec![
            file("AGENTS.md", 30_000, json!({ "scope": "User" })),
            file("root.md", 20_000, json!({})),
            file("sub.md", 20_000, json!({ "path": "C:\\repo\\sub\\sub.md" })),
            file(
                "deep.md",
                5_000,
                json!({ "path": "C:\\repo\\sub\\deep\\deep.md" }),
            ),
        ];
        let limit = json!({ "instructionLimit": 32_768 });
        let found = warnings(&inventory("codex", files, limit), "env", None);
        assert_eq!(
            cuts(&found),
            [
                ("sub.md", Some(Reads::Bytes(12_768))),
                ("deep.md", Some(Reads::Bytes(0))),
            ]
        );
        assert_eq!(found[0].cut.unwrap().agent, Provider::Codex);
        // A cut and a large file are told apart, so dismissing one leaves the other.
        assert_eq!(found[0].key, r#"["env","C:\\repo\\sub\\sub.md","cut"]"#);
        // Nothing is cut where the limit is off, or for an agent without one.
        let one = |provider: &str, size: u64, limit: u64| {
            let files = vec![file("AGENTS.md", size, json!({}))];
            let limit = json!({ "instructionLimit": limit });
            warnings(&inventory(provider, files, limit), "env", None)
        };
        assert_eq!(cuts(&one("codex", 40_000, 0)), [("AGENTS.md", None)]);
        assert_eq!(cuts(&one("claude", 40_000, 1_000)), [("AGENTS.md", None)]);
        assert!(one("codex", 30_000, 32_768).is_empty());
    }

    #[test]
    fn a_rule_claude_loads_on_demand_is_cut_past_its_context_windows_limit() {
        let rules = || {
            vec![
                file("scoped.md", 100_000, json!({ "scoped": true })),
                file("everywhere.md", 100_000, json!({ "scoped": false })),
            ]
        };
        let known = |window: u64| inventory("claude", rules(), json!({ "contextWindow": window }));
        let first = |inventory: &Inventory, window| cuts(&warnings(inventory, "env", window))[0].1;
        assert_eq!(
            cuts(&warnings(&known(200_000), "env", None)),
            [
                ("scoped.md", Some(Reads::Characters(40_000))),
                ("everywhere.md", None),
            ]
        );
        // With a 1M window the same rule is only large; the inventory's window wins over the model's.
        assert_eq!(first(&known(1_000_000), Some(200_000)), None);
        let unsaid = inventory("claude", rules(), json!({}));
        let some = Some(Reads::Characters(40_000));
        assert_eq!(first(&unsaid, Some(200_000)), some);
        // An unknown window counts as 1M, which claims no cut in error.
        let long = |provider: &str| {
            let files = vec![file("scoped.md", 160_000, json!({ "scoped": true }))];
            inventory(provider, files, json!({}))
        };
        let some = Some(Reads::Characters(150_000));
        assert_eq!(first(&long("claude"), None), some);
        // Codex reads a scoped rule as any file, through its own budget alone.
        assert_eq!(first(&long("codex"), None), None);
    }

    #[test]
    fn claude_skips_a_huge_file_and_reads_the_start_of_its_memorys_index() {
        let one = |file: Value| {
            let found = warnings(&inventory("claude", vec![file], json!({})), "env", None);
            found
                .first()
                .map(|warning| warning.cut.map(|cut| cut.reads))
        };
        let huge = |bytes: u64| one(file("CLAUDE.md", bytes, json!({})));
        assert_eq!(huge(SKIPPED + 1), Some(Some(Reads::Bytes(0))));
        assert_eq!(huge(SKIPPED), Some(None));
        let index = |bytes: u64, lines: u64| one(memory(bytes, lines, json!({}))).flatten();
        assert_eq!(index(15_657, 90), None);
        assert_eq!(index(20_000, 250), Some(Reads::Lines(200)));
        assert_eq!(index(30_000, 150), Some(Reads::Bytes(25_000)));
        // Over both: 200 lines of 200 bytes pass 25 KB first, 200 lines of 100 bytes do not.
        assert_eq!(index(60_000, 300), Some(Reads::Bytes(25_000)));
        assert_eq!(index(30_000, 300), Some(Reads::Lines(200)));
        // Its topic files, read as they are needed, and Codex's index are not cut.
        assert_eq!(
            one(memory(60_000, 300, json!({ "name": "topic.md" }))),
            None
        );
        let codex = inventory("codex", vec![memory(60_000, 300, json!({}))], json!({}));
        assert!(warnings(&codex, "env", None).is_empty());
    }

    #[test]
    fn a_cut_says_what_the_agent_reads() {
        let text = |agent, reads| Cut { agent, reads }.text();
        assert_eq!(
            text(Provider::Codex, Reads::Bytes(32_768)),
            "Codex reads the first 32 KB"
        );
        assert_eq!(
            text(Provider::Claude, Reads::Characters(40_000)),
            "Claude reads the first 40,000 characters"
        );
        assert_eq!(
            text(Provider::Claude, Reads::Lines(200)),
            "Claude reads the first 200 lines"
        );
        assert_eq!(text(Provider::Claude, Reads::Bytes(0)), "Claude skips it");
        assert_eq!(tokens(400_875), 100_219.);
    }

    #[gpui_kit::test]
    fn a_dismissal_stays_on_this_device_and_never_hides_a_cut(cx: &mut TestAppContext) {
        // What another release, or a broken write, left there is no key.
        let kept = json!({ DISMISSED: "[\"a\", 3, null]" });
        let staged = cx.update(|cx| Model::stage(json!({ "device": kept }), 0, cx));
        let files = vec![
            file("AGENTS.md", 50_000, json!({ "scope": "User" })),
            file("CLAUDE.md", 400_978, json!({})),
        ];
        let inventory = inventory("codex", files, json!({ "instructionLimit": 32_768 }));
        let selection = Selection {
            provider: Provider::Codex,
            connection: Some("c1".into()),
            location: Some(Location {
                environment_id: "e1".into(),
                execution_environment_id: Some("e2".into()),
                ..Location::default()
            }),
            ..Selection::default()
        };
        assert_eq!(place(&selection), "e2");
        cx.update(|cx| {
            let all = shown(&inventory, &selection, cx);
            assert_eq!(all.len(), 2);
            dismiss(&all, cx);
            let left = shown(&inventory, &selection, cx);
            assert_eq!(left.len(), 1);
            assert_eq!(left[0].name, "CLAUDE.md");
            // Elsewhere the same file is another.
            let elsewhere = Selection {
                location: None,
                ..selection.clone()
            };
            assert_eq!(place(&elsewhere), "c1");
            assert_eq!(shown(&inventory, &elsewhere, cx).len(), 2);
        });
        let written = &staged.asked("change_device_settings")[0]["changes"][DISMISSED];
        let keys: Vec<String> = serde_json::from_str(written.as_str().unwrap()).unwrap();
        assert_eq!(keys, ["a", r#"["e2","C:\\repo\\AGENTS.md","large"]"#]);
    }
}
