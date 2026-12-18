//! An offline fixture for exercising the UI with real repository metadata.
//! No profile, shell, provider, relay, or workspace access.
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize)]
pub struct Segment {
    pub name: String,
    pub count: usize,
    pub bytes: u64,
}

#[derive(Debug, Default)]
pub struct Catalog {
    pub entries: Vec<(String, u64)>,
    pub groups: Vec<Segment>,
    pub total: u64,
}

pub fn bytes(n: u64) -> String {
    if n >= 1_048_576 {
        format!("{:.2} MiB", n as f64 / 1_048_576.)
    } else if n >= 1024 {
        format!("{:.1} KiB", n as f64 / 1024.)
    } else {
        format!("{n} B")
    }
}
fn language(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "rs" => "Rust",
        "ts" => "TypeScript",
        "svelte" => "Svelte",
        "md" => "Markdown",
        "js" | "mjs" => "JavaScript",
        "css" => "CSS",
        _ => "Other",
    }
}
#[derive(Debug, Clone)]
pub struct Answer {
    pub body: String,
    pub steps: [String; 3],
    pub page: bool,
}
impl Catalog {
    pub fn bundled() -> Self {
        let mut entries: Vec<(String, u64)> =
            serde_json::from_str(include_str!("../assets/snapshot.json")).unwrap();
        entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let mut by = BTreeMap::new();
        for (p, n) in &entries {
            let key = language(p);
            let v = by.entry(key).or_insert(Segment {
                name: key.into(),
                count: 0,
                bytes: 0,
            });
            v.count += 1;
            v.bytes += n;
        }
        let mut groups: Vec<_> = by.into_values().collect();
        groups.sort_by_key(|g| std::cmp::Reverse(g.bytes));
        let total = groups.iter().map(|v| v.bytes).sum();
        Self {
            entries,
            groups,
            total,
        }
    }
    pub fn answer(&self, question: &str, plan: bool) -> Answer {
        let q = question.trim().to_lowercase();
        let count = self.entries.len();
        let mut steps = [
            format!("Read {count} file records"),
            "Group files by language".into(),
            "Check the totals".into(),
        ];
        let wants_chart = [
            "chart",
            "graph",
            "visual",
            "dashboard",
            "artifact",
            "breakdown",
            "map ",
            "overview",
        ]
        .iter()
        .any(|t| q.contains(t));
        let query = ["find ", "search ", "/find ", "locate ", "filter "]
            .iter()
            .find_map(|p| q.strip_prefix(p));
        let page = query.is_none() && wants_chart;
        let mut body = String::new();
        if plan {
            body.push_str("### Proposed plan\n\n1. Read the bundled snapshot of **Agent Studio**.\n2. Group matching paths and compare their sizes.\n3. Check the totals and show the results in a table.\n\nSwitch to **Build** to run the query.");
            steps = [
                "Read your request".into(),
                "Choose the source inventory".into(),
                "Prepare a plan".into(),
            ];
        } else if let Some(term) = query {
            let term = term.trim_matches(|c: char| c.is_whitespace() || "`\"'?".contains(c));
            let files: Vec<_> = self
                .entries
                .iter()
                .filter(|(p, _)| p.to_lowercase().contains(term))
                .collect();
            steps[1] = "Match paths".into();
            steps[2] = "Sort by size".into();
            body.push_str(&format!(
                "I found **{} matching paths** in the snapshot. Together they account for **{}**.",
                files.len(),
                bytes(files.iter().map(|f| f.1).sum())
            ));
            for (p, n) in files {
                body.push_str(&format!("\n\n`{p}`  ·  {}", bytes(*n)));
            }
        } else if q.contains("largest") || q.contains("biggest") || q.contains("heaviest") {
            let filter = self
                .groups
                .iter()
                .find(|g| q.contains(&g.name.to_lowercase()));
            let scope = filter.map(|v| v.name.as_str()).unwrap_or("source");
            let requested = q
                .split_whitespace()
                .find_map(|s| s.parse::<usize>().ok())
                .unwrap_or(5);
            let files: Vec<_> = self
                .entries
                .iter()
                .filter(|(p, _)| filter.is_none_or(|g| language(p) == g.name))
                .take(requested)
                .collect();
            body.push_str(&format!("### Largest {scope} files\n\nThese {} files account for **{}** of the snapshot.\n\n| Path | Size |\n|---|---:|",files.len(),bytes(files.iter().map(|f|f.1).sum())));
            for (p, n) in files {
                body.push_str(&format!("\n| `{p}` | {} |", bytes(*n)));
            }
            steps[1] = "Rank files by size".into();
            steps[2] = "Check the subtotal".into();
        } else if q.contains("code") && (q.contains("rust") || q.contains("snippet")) {
            body.push_str("The snapshot stores each path alongside its size in bytes. This is how to sum the Rust files.\n\n```rust\nfn rust_bytes(files: &[(String, u64)]) -> u64 {\n    files.iter()\n        .filter(|(path, _)| path.ends_with(\".rs\"))\n        .map(|(_, size)| size)\n        .sum()\n}\n```\n\n");
            body.push_str(&format!(
                "The result for this snapshot is **{}** across **{} Rust files**.",
                bytes(self.group("Rust").bytes),
                self.group("Rust").count
            ));
            steps[1] = "Filter Rust files".into();
            steps[2] = "Sum the file sizes".into();
        } else if q.contains("migration") || q.contains("native") || q.contains("gpui") {
            body.push_str("### Start with the chat window\n\nMove chat storage and the reply queue behind a Rust interface. Feed the same conversation events into the desktop client and the PWA.\n\n- **Transcript** — keep a stable scroll position during streaming.\n- **Composer** — keep drafts separate when switching chats.\n- **Artifacts** — open the browser engine only for web content.\n\nThe first test is to start a reply, scroll up, open a side panel, then return to the end.");
        } else if page
            || [
                "files",
                "file",
                "size",
                "language",
                "inventory",
                "project",
                "summary",
                "repo",
                "source",
            ]
            .iter()
            .any(|v| q.contains(v))
        {
            let leader = &self.groups[0];
            body = format!(
                "I counted **{count} files** in the Agent Studio snapshot. {} takes up the most space at **{:.0}%** of {}.\n\n| Language | Files | Size | Share |\n|:--|--:|--:|--:|",
                leader.name,
                leader.bytes as f64 * 100. / self.total as f64,
                bytes(self.total)
            );
            for g in self.groups.iter().take(4) {
                body.push_str(&format!(
                    "\n| {} | {} | {} | {:.1}% |",
                    g.name,
                    g.count,
                    bytes(g.bytes),
                    g.bytes as f64 * 100. / self.total as f64
                ));
            }
            let rest = &self.groups[4..];
            let remain: u64 = rest.iter().map(|g| g.bytes).sum();
            body.push_str(&format!(
                "\n| {} more groups | {} | {} | {:.1}% |",
                rest.len(),
                rest.iter().map(|g| g.count).sum::<usize>(),
                bytes(remain),
                remain as f64 * 100. / self.total as f64
            ));
            if page {
                steps[2] = "Build the interactive chart".into();
            }
        } else {
            steps[1] = "Check available queries".into();
            steps[2] = "List examples".into();
            body.push_str("This prototype works offline with a snapshot of Agent Studio. I can answer questions about file paths, sizes and languages.\n\nTry **Show a language chart**, **Largest 5 Rust files**, **Find composer**, or **Show Rust code**.");
        }
        Answer {
            body,
            steps,
            page: page && !plan,
        }
    }
    pub fn group(&self, name: &str) -> &Segment {
        self.groups.iter().find(|g| g.name == name).unwrap()
    }
    pub fn html(&self) -> String {
        include_str!("../assets/chart.html")
            .replace("__DATA__", &serde_json::to_string(&self.groups).unwrap())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn consistent() {
        let c = Catalog::bundled();
        assert_eq!(c.groups.iter().map(|g| g.bytes).sum::<u64>(), c.total);
        assert_eq!(
            c.groups.iter().map(|g| g.count).sum::<usize>(),
            c.entries.len()
        );
        assert!(c.entries.windows(2).all(|f| f[0].1 >= f[1].1));
    }
    #[test]
    fn local_queries() {
        let c = Catalog::bundled();
        assert!(c.answer("Find composer", false).body.contains("src/"));
        assert!(
            c.answer("find xxyyzz-no-such-file", false)
                .body
                .contains("**0 matching")
        );
        assert_eq!(
            c.answer("largest 3 rust files", false)
                .body
                .matches(".rs`")
                .count(),
            3
        );
        assert!(c.answer("show chart", false).page);
        assert!(!c.answer("show chart", true).page);
        assert!(!c.answer("find artifact", false).page);
    }
    #[test]
    fn html_uses_only_aggregate_data() {
        let c = Catalog::bundled();
        let page = c.html();
        assert!(!page.contains("__DATA__"));
        assert!(!page.contains("src/"));
        assert!(page.contains("TypeScript"));
    }
}
