//! Whether the app keeps this computer's CLIs up to date, and what the last check of each installation
//! came to (model/cli_updates.rs).
use super::parts::{alert, section, then};
use crate::{
    kit::{el, many, soft, switch},
    model::{
        CliUpdates as Held, HasModel,
        cli_updates::{CliUpdate, Phase, UPDATED, cli_name},
    },
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, Render, SharedString, Task, Window,
};

pub(super) struct CliUpdates {
    held: Entity<Held>,
    busy: bool,
    error: Option<SharedString>,
}

/// What a CLI's installations come to in one line: its version, and where it is another or did not go
/// well.
fn note(updates: &[&CliUpdate], place: impl Fn(&CliUpdate) -> SharedString) -> Option<String> {
    let version = |update: &CliUpdate| update.version.clone();
    let first = updates.first()?;
    if updates.iter().any(|update| update.phase == Phase::Checking) {
        return Some("Looks for updates…".into());
    }
    let same = updates
        .iter()
        .all(|update| version(update) == version(first));
    let versions = match same {
        true => {
            let version = version(first).unwrap_or_else(|| "Unknown version".into());
            format!(
                "{version} on {}",
                many(updates.len(), "computer", "computers")
            )
        }
        false => {
            let each = updates.iter().map(|update| {
                let version = version(update).unwrap_or_else(|| "unknown".into());
                format!("{version} on {}", place(update))
            });
            each.collect::<Vec<_>>().join(", ")
        }
    };
    let failed = updates
        .iter()
        .filter(|update| update.phase == Phase::Failed);
    let failed: Vec<String> = failed.map(|update| place(update).to_string()).collect();
    Some(match failed.is_empty() {
        true => versions,
        false => format!("{versions}. The update failed on {}", failed.join(", ")),
    })
}

impl CliUpdates {
    pub(super) fn new(cx: &mut App) -> Entity<Self> {
        let held = cx.model().cli_updates.clone();
        cx.new(|_| Self {
            held,
            busy: false,
            error: None,
        })
    }

    fn act(
        &mut self,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut Held, &mut Context<Held>) -> Task<Result<(), String>>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let done = self.held.update(cx, action);
        then(cx, done, |card, done, _| {
            card.busy = false;
            card.error = done.err().map(Into::into);
        });
        cx.notify();
    }
}

impl Render for CliUpdates {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let section = section("cli-updates");
        let error = self.error.clone();
        let Some(updates) = self.held.read(cx).updates().cloned() else {
            return section.children(error.map(alert));
        };
        let place = |update: &CliUpdate| {
            let workspace = cx.model().workspace.read(cx);
            let place = workspace
                .settings()
                .fleet
                .environment(&update.environment_id);
            place.map_or("This computer".into(), |place| place.name.clone())
        };
        let switches = UPDATED.map(|provider| {
            let own = updates
                .statuses
                .iter()
                .filter(|update| update.provider == provider);
            let own: Vec<&CliUpdate> = own.collect();
            let note = note(&own, place);
            let says = own.iter().map(|update| {
                let version = update
                    .version
                    .clone()
                    .unwrap_or_else(|| "Unknown version".into());
                format!("{}, {version}: {}", place(update), update.summary())
            });
            let says = says.collect::<Vec<_>>().join("\n");
            (provider, note, says, updates.automatic.of(provider))
        });
        let switches = switches.map(|(provider, note, says, on)| {
            let change = cx.processor(move |card: &mut Self, automatic, _, cx| {
                card.act(cx, |held, cx| held.set_automatic(provider, automatic, cx));
            });
            let name = cli_name(provider).trim_end_matches(" CLI");
            let name = format!("Update {name} by itself");
            let own = switch(name, note.map(Into::into), on, !self.busy, change)
                .key(SharedString::from(format!("update-{}", provider.id())));
            match says.is_empty() {
                true => own,
                false => own.title(says),
            }
        });
        let checking = updates
            .statuses
            .iter()
            .any(|update| update.phase == Phase::Checking);
        let working = self.busy || checking;
        let own = cx.weak_entity();
        let check = soft(if working {
            "Looks for updates…"
        } else {
            "Look for updates"
        })
        .key("check-clis")
        .disabled(working)
        .press(move |_, _, cx| {
            let _ = own.update(cx, |card, cx| card.act(cx, |held, cx| held.check(cx)));
        });
        section
            .child(el("h4").child("CLI updates"))
            .children(switches)
            .children(updates.notice.map(|notice| el("p.none").child(notice)))
            .child(el("div.acts").child(check))
            .children(error.map(alert))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installations_of_one_version_are_told_together() {
        let update = |place: &str, version: &str, phase| CliUpdate {
            environment_id: place.to_owned().into(),
            version: Some(version.to_owned().into()),
            phase,
            ..CliUpdate::default()
        };
        let place = |update: &CliUpdate| update.environment_id.clone();
        let (one, other) = (
            update("Windows", "2.1.0", Phase::Current),
            update("WSL", "2.1.0", Phase::Current),
        );
        assert_eq!(
            note(&[&one, &other], place).unwrap(),
            "2.1.0 on 2 computers"
        );
        let failed = update("WSL", "2.0.9", Phase::Failed);
        assert_eq!(
            note(&[&one, &failed], place).unwrap(),
            "2.1.0 on Windows, 2.0.9 on WSL. The update failed on WSL"
        );
        assert_eq!(note(&[], place), None);
    }
}
