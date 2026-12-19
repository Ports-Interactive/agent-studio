//! Host path operations are lexical. GPUI never opens a directory. Drive and
//! UNC paths must behave exactly the same on a phone and a Windows host.
use serde::{Deserialize, Serialize};

const SEPS: [char; 2] = ['\\', '/'];

fn drive(path: &str) -> bool {
    matches!(path.as_bytes(), [b'a'..=b'z'|b'A'..=b'Z', b':'] | [b'a'..=b'z'|b'A'..=b'Z', b':',b'/'|b'\\',..])
}
pub(super) fn absolute(path: &str) -> bool {
    let value = path.trim();
    value.starts_with('/')
        || drive(value)
        || value
            .strip_prefix("\\\\")
            .and_then(|s| s.split_once(SEPS))
            .is_some_and(|(name, _)| !name.is_empty())
}
pub(super) fn expanded(text: &str, home: Option<&str>) -> String {
    let text = text.trim();
    let Some(home) = home.filter(|h| !h.is_empty()) else {
        return text.into();
    };
    let Some(suffix) = text
        .strip_prefix('~')
        .filter(|p| p.is_empty() || p.starts_with(SEPS))
    else {
        return text.into();
    };
    let rest = suffix.trim_start_matches(SEPS);
    if rest.is_empty() {
        return home.into();
    }
    let slash = if drive(home) || home.starts_with("\\\\") {
        "\\"
    } else {
        "/"
    };
    format!("{}{slash}{rest}", home.trim_end_matches(SEPS))
}
pub(super) fn name(path: &str) -> &str {
    path.rsplit(SEPS)
        .find(|part| !part.is_empty())
        .unwrap_or(path)
}
pub(super) fn context(path: &str) -> String {
    let mut tail: Vec<_> = path
        .rsplit(SEPS)
        .filter(|s| !s.is_empty() && !(s.len() == 2 && drive(s)))
        .take(3)
        .collect();
    if tail.is_empty() {
        return path.trim().into();
    }
    tail.reverse();
    tail.join("/")
}
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub(super) struct Segment {
    pub name: String,
    pub path: String,
}
pub(super) fn segments(path: &str) -> Vec<Segment> {
    let path = path.trim();
    if path.is_empty() {
        return Vec::new();
    }
    let (root, parts, slash) = if let Some(unc) = path.strip_prefix("\\\\") {
        let mut parts = unc.split(SEPS).filter(|p| !p.is_empty());
        if let (Some(server), Some(share)) = (parts.next(), parts.next()) {
            (
                format!("\\\\{server}\\{share}"),
                parts.collect::<Vec<_>>(),
                "\\",
            )
        } else {
            (path.to_owned(), vec![], "\\")
        }
    } else if drive(path) {
        (
            format!("{}:\\", path[..1].to_ascii_uppercase()),
            path[2..].split(SEPS).filter(|s| !s.is_empty()).collect(),
            "\\",
        )
    } else if path.starts_with('/') {
        (
            "/".to_string(),
            path.split('/').filter(|s| !s.is_empty()).collect(),
            "/",
        )
    } else {
        (path.to_owned(), vec![], "/")
    };
    let mut out = Vec::with_capacity(parts.len() + 1);
    let mut next = root.clone();
    out.push(Segment {
        name: root.clone(),
        path: root,
    });
    for item in parts {
        if !next.ends_with(slash) {
            next.push_str(slash)
        }
        next.push_str(item);
        out.push(Segment {
            name: item.to_string(),
            path: next.clone(),
        });
    }
    out
}
pub(super) fn compact(path: &str) -> String {
    let parts = segments(path);
    if parts.len() <= 4 {
        return path.trim().to_owned();
    }
    let sep = if drive(path) || path.starts_with("\\\\") {
        "\\"
    } else {
        "/"
    };
    let root = parts[0].path.trim_end_matches(SEPS);
    let tail = &parts[parts.len() - 2..];
    format!("{root}{sep}…{sep}{}{sep}{}", tail[0].name, tail[1].name)
}
pub(super) fn share(path: &str) -> Option<(&str, String)> {
    let rest = path
        .strip_prefix("\\\\")
        .or_else(|| path.strip_prefix("//"))?;
    if rest.starts_with(SEPS) {
        return None;
    }
    let mut parts = rest.split(SEPS).filter(|part| !part.is_empty());
    let host = parts.next()?;
    if !host.eq_ignore_ascii_case("wsl.localhost") && !host.eq_ignore_ascii_case("wsl$") {
        return None;
    }
    let distro = parts.next()?;
    Some((distro, format!("/{}", parts.collect::<Vec<_>>().join("/"))))
}
#[derive(Debug, Clone, Deserialize, Serialize)]
pub(super) struct Place {
    pub name: String,
    pub path: String,
    pub kind: String,
}
#[derive(Debug, Deserialize, Serialize)]
pub(super) struct Entry {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub repository: bool,
}
#[derive(Debug, Deserialize)]
pub(super) struct Listing {
    pub path: String,
    pub parent: Option<String>,
    pub places: Option<Vec<Place>>,
    pub entries: Vec<Entry>,
    #[serde(default)]
    truncated: bool,
    #[serde(skip)]
    names: Vec<String>,
    #[serde(skip)]
    pub description: String,
}
impl Listing {
    pub fn parse(value: serde_json::Value) -> Result<Self, String> {
        let mut result: Self =
            serde_json::from_value(value).map_err(|_| "Invalid folder listing.")?;
        if !absolute(&result.path) {
            return Err("Invalid folder path.".into());
        }
        result.names = result
            .entries
            .iter()
            .map(|e| e.name.to_lowercase())
            .collect();
        let total = result.entries.len();
        let hidden = result.entries.iter().filter(|e| e.hidden).count();
        let git = result.entries.iter().filter(|e| e.repository).count();
        let mut summary = vec![format!(
            "{total} folder{}",
            if total == 1 { "" } else { "s" }
        )];
        if git > 0 {
            summary.push(format!(
                "{git} repositor{}",
                if git == 1 { "y" } else { "ies" }
            ))
        }
        if hidden > 0 {
            summary.push(format!("{hidden} hidden"))
        }
        // A legacy host can flag an incomplete listing. Never truncate here
        // and never make a partial remote response look exhaustive.
        if result.truncated {
            summary.push(format!("first {total} shown"));
        }
        result.description = summary.join(" · ");
        Ok(result)
    }
    pub fn filter(&self, query: &str, show_hidden: bool) -> Vec<usize> {
        let needle = query.trim().to_lowercase();
        let mut start = Vec::new();
        let mut within = Vec::new();
        for (i, name) in self.names.iter().enumerate() {
            if self.entries[i].hidden && !show_hidden {
                continue;
            }
            if name.starts_with(&needle) {
                start.push(i);
            } else if name.contains(&needle) {
                within.push(i);
            }
        }
        start.extend(within);
        start
    }
}
