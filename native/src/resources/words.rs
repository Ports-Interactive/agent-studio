//! What a reading of the computer says (src/lib/resource-usage.ts): shares and sizes as Task Manager
//! writes them, who an owner is, and the meters of the sidebar.
use crate::{
    format::{by_name, fixed},
    model::resources::{Owner, Program, Split, Usage, Use},
    reservations::{
        history::session_name,
        words::{is_train, job},
    },
};
use gpui_kit::SharedString;
use std::cmp::Ordering;

/// A share in percent: whole above ten, a tenth below.
pub fn percent(value: f64) -> String {
    match value {
        value if value <= 0. => "0%".into(),
        value if value < 0.1 => "<0.1%".into(),
        value if value < 10. => format!("{}%", fixed(value, 1)),
        value => format!("{}%", value.round()),
    }
}

/// Bytes of memory: a tenth of a gigabyte above one, whole megabytes below.
pub fn memory(bytes: f64) -> String {
    const MB: f64 = (1 << 20) as f64;
    match bytes / MB / 1024. {
        size if size >= 100. => format!("{} GB", size.round()),
        size if size >= 1. => format!("{} GB", fixed(size, 1)),
        _ => format!("{} MB", (bytes / MB).round()),
    }
}

/// A meter of the sidebar: how full it is and Agent Studio's part of that, of one.
#[derive(Clone, Debug, PartialEq)]
pub struct Meter {
    pub id: &'static str,
    pub name: &'static str,
    pub value: String,
    pub total: f32,
    pub studio: f32,
    /// What it holds, said in full.
    pub says: String,
}

fn fraction(value: f64) -> f32 {
    if value.is_finite() {
        value.clamp(0., 1.) as f32
    } else {
        0.
    }
}

/// The CPU, the memory, and the GPU where it was read.
pub fn meters(usage: &Usage) -> Vec<Meter> {
    let of_percent = |id, name, split: Split| Meter {
        id,
        name,
        value: format!("{}%", split.total.round()),
        total: fraction(split.total / 100.),
        studio: fraction(split.studio.min(split.total) / 100.),
        says: format!(
            "{name} {} · Agent Studio {}",
            percent(split.total),
            percent(split.studio)
        ),
    };
    let held = &usage.memory;
    let all = if held.total > 0. { held.total } else { 1. };
    let ram = Meter {
        id: "memory",
        name: "RAM",
        value: format!("{}%", (held.used / all * 100.).round()),
        total: fraction(held.used / all),
        studio: fraction(held.studio.min(held.used) / all),
        says: format!(
            "Memory {} of {} · Agent Studio {}",
            memory(held.used),
            memory(held.total),
            memory(held.studio)
        ),
    };
    let gpu = usage.gpu.map(|gpu| of_percent("gpu", "GPU", gpu));
    let cpu = of_percent("cpu", "CPU", usage.cpu);
    [Some(cpu), Some(ram), gpu].into_iter().flatten().collect()
}

/// The meters before the first reading, by their names alone: those that are read of a computer on
/// `platform`, which are no GPU of Linux and nothing of macOS.
pub fn unread(platform: &str) -> Vec<Meter> {
    let read = match platform {
        "windows" => 3,
        "macos" => 0,
        _ => 2,
    };
    let names = [("cpu", "CPU"), ("memory", "RAM"), ("gpu", "GPU")].into_iter();
    let meter = |(id, name)| Meter {
        id,
        name,
        value: String::new(),
        total: 0.,
        studio: 0.,
        says: name.to_owned(),
    };
    names.take(read).map(meter).collect()
}

/// Who an owner is: `title` names a chat, or a workflow's or a screen's command.
pub fn owner_name(owner: &Owner, title: &dyn Fn(&str) -> SharedString) -> SharedString {
    match owner {
        Owner::App => "App".into(),
        Owner::Chat(id) => title(id),
        Owner::Session(key) => session_name(key).into(),
        Owner::System => "System".into(),
        Owner::Wsl => "WSL".into(),
        Owner::User => "Your programs".into(),
    }
}

/// An owner as text, for what is kept of it.
pub fn owner_id(owner: &Owner) -> SharedString {
    match owner {
        Owner::App => "app".into(),
        Owner::Chat(id) => format!("chat:{id}").into(),
        Owner::Session(key) => format!("session:{key}").into(),
        Owner::System => "system".into(),
        Owner::Wsl => "wsl".into(),
        Owner::User => "user".into(),
    }
}

/// The chat an owner is, unless a workflow's or a screen's command or a merge train goes by its id.
pub fn owner_chat(owner: &Owner) -> Option<&SharedString> {
    match owner {
        Owner::Chat(id) if job(id).is_none() && !is_train(id) => Some(id),
        _ => None,
    }
}

/// What the owners are listed by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Column {
    #[default]
    Cpu,
    Memory,
    Gpu,
}

impl Column {
    fn of(self, uses: &Use) -> f64 {
        match self {
            Self::Cpu => uses.cpu,
            Self::Memory => uses.memory,
            Self::Gpu => uses.gpu.unwrap_or(0.),
        }
    }

    pub fn says(self, uses: &Use) -> String {
        let value = self.of(uses);
        match self {
            Self::Cpu | Self::Gpu => percent(value),
            Self::Memory => memory(value),
        }
    }
}

/// The larger first by `column`, then by CPU and memory, then by name.
pub fn by_column(column: Column, one: (&Use, &str), other: (&Use, &str)) -> Ordering {
    let larger = |of: Column| of.of(other.0).total_cmp(&of.of(one.0));
    let first = larger(column)
        .then_with(|| larger(Column::Cpu))
        .then_with(|| larger(Column::Memory));
    first.then_with(|| by_name(one.1, other.1))
}

/// The programs of an owner by `column`, each by its place in `programs`.
pub fn program_order(programs: &[Program], column: Column) -> Vec<usize> {
    let of = |at: usize| (&programs[at].uses, programs[at].name.as_ref());
    let mut order: Vec<usize> = (0..programs.len()).collect();
    order.sort_by(|one, other| by_column(column, of(*one), of(*other)));
    order
}

/// An engine of a GPU as Task Manager names it.
pub fn engine_name(kind: &str) -> String {
    match kind {
        "VideoDecode" => "Video decode".into(),
        "VideoEncode" => "Video encode".into(),
        "VideoProcessing" => "Video processing".into(),
        "Cuda" => "CUDA".into(),
        kind => {
            let mut name = String::new();
            for letter in kind.chars() {
                let after_small = name
                    .chars()
                    .last()
                    .is_some_and(|last| last.is_ascii_lowercase());
                if letter.is_ascii_uppercase() && after_small {
                    name.push(' ');
                }
                name.push(letter);
            }
            name
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const GB: f64 = (1u64 << 30) as f64;

    fn reading(more: Value) -> Usage {
        let mut reading = json!({
            "at": 1_000_000, "cores": 32, "cpu": { "total": 23.4, "studio": 9.1 },
            "memory": { "total": 64. * GB, "used": 26. * GB, "studio": 4.2 * GB },
            "gpu": { "total": 12, "studio": 3 },
        });
        let more = more.as_object().cloned().unwrap();
        reading.as_object_mut().unwrap().extend(more);
        serde_json::from_value(reading).unwrap()
    }

    #[test]
    fn shares_and_memory_read_as_task_manager_has_them() {
        let shares = [
            (0., "0%"),
            (0.04, "<0.1%"),
            (2.44, "2.4%"),
            (9.96, "10.0%"),
            (23.4, "23%"),
        ];
        for (share, text) in shares {
            assert_eq!(percent(share), text);
        }
        assert_eq!(memory(512. * (1 << 20) as f64), "512 MB");
        assert_eq!(memory(4.24 * GB), "4.2 GB");
        assert_eq!(memory(128. * GB), "128 GB");
    }

    #[test]
    fn a_meter_for_each_that_was_read_with_agent_studio_within() {
        let shown = meters(&reading(json!({})));
        let named: Vec<_> = shown.iter().map(|m| (m.name, m.value.as_str())).collect();
        assert_eq!(named, [("CPU", "23%"), ("RAM", "41%"), ("GPU", "12%")]);
        assert!((shown[0].total - 0.234).abs() < 1e-6);
        assert!((shown[1].studio - 4.2 / 64.).abs() < 1e-6);
        assert_eq!(
            shown[1].says,
            "Memory 26.0 GB of 64.0 GB · Agent Studio 4.2 GB"
        );
        assert_eq!(shown[2].says, "GPU 12% · Agent Studio 3.0%");
        // Before the first reading each of them has its name.
        let unread = |platform: &str| unread(platform).iter().map(|m| m.id).collect::<Vec<_>>();
        assert_eq!(
            unread("windows"),
            shown.iter().map(|m| m.id).collect::<Vec<_>>()
        );
        assert_eq!(unread("linux"), ["cpu", "memory"]);
        assert!(unread("macos").is_empty());
        // No GPU read, no meter of it; Agent Studio's part is never more than the whole.
        let more = json!({ "gpu": null, "cpu": { "total": 10, "studio": 12 } });
        let without = meters(&reading(more));
        assert_eq!(without.len(), 2);
        assert_eq!(without[0].studio, without[0].total);
    }

    #[test]
    fn owners_are_named_and_chats_alone_open() {
        let title = |id: &str| SharedString::from(format!("«{id}»"));
        let named = |owner: Owner| owner_name(&owner, &title).to_string();
        assert_eq!(named(Owner::App), "App");
        assert_eq!(named(Owner::User), "Your programs");
        assert_eq!(named(Owner::Chat("a1".into())), "«a1»");
        assert_eq!(named(Owner::Session("claude-app".into())), "Claude app");
        assert_eq!(named(Owner::Session("later".into())), "Another session");
        assert_eq!(owner_id(&Owner::Chat("a1".into())), "chat:a1");
        assert!(owner_chat(&Owner::Chat("a1".into())).is_some());
        for id in ["workflow:run-1:job-2", "screen:s1:job-2", "train:x"] {
            assert_eq!(owner_chat(&Owner::Chat(id.into())), None);
        }
        assert_eq!(owner_chat(&Owner::App), None);
    }

    #[test]
    fn rows_go_by_a_column_then_cpu_memory_and_name() {
        let uses = |cpu: f64, memory: f64, gpu: Option<f64>| Use {
            cpu,
            memory,
            gpu,
            gpu_memory: None,
        };
        let rows = [
            ("b", uses(1., 5., Some(9.))),
            ("a", uses(1., 5., Some(9.))),
            ("c", uses(4., 1., None)),
        ];
        let sorted = |column: Column| {
            let mut rows: Vec<_> = rows.iter().collect();
            rows.sort_by(|one, other| by_column(column, (&one.1, one.0), (&other.1, other.0)));
            rows.iter().map(|row| row.0).collect::<String>()
        };
        assert_eq!(sorted(Column::Cpu), "cab");
        assert_eq!(sorted(Column::Gpu), "abc");
        assert_eq!(sorted(Column::Memory), "abc");
    }

    #[test]
    fn engines_are_named() {
        assert_eq!(engine_name("VideoDecode"), "Video decode");
        assert_eq!(engine_name("LegacyOverlay"), "Legacy Overlay");
        assert_eq!(engine_name("3D"), "3D");
    }
}
