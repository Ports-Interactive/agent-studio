// Included inside the 1.x provider session implementation so the same
// parser verifies selected records and their paginated ancestor prefixes.

fn copy_once(
    locations: &crate::terminal::transfer::Locations,
    id: &str,
) -> Result<tempfile::TempPath, String> {
    use crate::terminal::transfer::Destination;
    let provider = locations.provider();
    let mut next = Some((id.to_owned(), None));
    let mut records = Vec::new();
    let mut imports = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut checked = Vec::new();
    while let Some((session, prefix)) = next.take() {
        if !seen.insert(session.clone()) {
            return Err("The native history lineage is cyclic.".into());
        }
        let (entry, file) = locations.source(&session)?.ok_or(
            "This session could not be found. Check the source or choose Use saved messages.",
        )?;
        let record = read_opened_transcript(
            locations.target(),
            provider,
            &session,
            entry.path.clone(),
            prefix,
            file,
        )?;
        locations.confirm(&entry, false)?;
        next = record.base.clone().map(|(parent, end)| (parent, Some(end)));
        if provider == "codex" {
            match locations.destination(entry, &session)? {
                Destination::Exists(other, file) => {
                    if !same_file(file, &record)? {
                        return Err("A different transcript already exists in the selected profile. Both copies were preserved.".into());
                    }
                    checked.push(other);
                }
                Destination::New(target) => imports.push((records.len(), target)),
            }
        }
        records.push(record);
    }
    locations.check()?;
    for existing in checked {
        locations.confirm(&existing, true)?;
    }
    // No CLI-owned destination is created before validating *all* records.
    // Put each parent before its child. Never overwrite, truncate or delete.
    for (index, import) in imports.into_iter().rev() {
        locations.stage(import, &records[index].copy)?;
    }
    locations.check()?;
    Ok(records.swap_remove(0).copy.into_temp_path())
}

impl Session {
    /// A prior import only grants Studio its own private history. A Codex
    /// fork by ID may need the lineage staged in the selected CLI's store.
    /// Treat that as a new transfer, even on the first turn after import.
    async fn terminal_import(
        &mut self,
        app: &crate::AppHandle,
        request: &RunRequest,
        mut import: crate::imports::Record,
        stop: &tokio_util::sync::CancellationToken,
        events: Option<&crate::runner::EventSink>,
    ) -> Result<(), String> {
        use crate::terminal::transfer::{Choice, Origin, choose};

        // A retained snapshot can only be reopened on the computer where
        // it was imported. A missing one must not select the default store.
        let mut original = crate::imports::source_profile(app, &import.source).ok();
        let retained = if import
            .path
            .as_deref()
            .is_some_and(|path| path.starts_with("device/"))
        {
            let root =
                crate::history::reopen(app, request.conversation_id.as_deref(), &mut import).ok();
            if root.is_none() {
                original = None;
            }
            root
        } else {
            if import.path.is_some() {
                original = None;
            }
            None
        };
        let selected = crate::profiles::current();
        // Never switch distributions merely to reach an old private login.
        let source =
            original.filter(|p| p.distribution == selected.distribution && p.terminal.is_none());
        let allowed = match choose(app, Origin::Import(source), request, stop, events).await? {
            Choice::Replay => {
                self.import = None;
                self.replay_instead();
                return Ok(());
            }
            Choice::Copy(transfer) => transfer,
        };
        let locations = allowed.resolve_import(retained).await?;
        let snapshot =
            crate::panics::spawn_blocking_tokio(move || copy_once(&locations, &import.session))
                .await
                .map_err(|_| "Cannot copy the imported session.")??;
        self.transfer_path = Some(crate::shared_context::native_path(
            &snapshot,
            selected.distribution.as_deref(),
        )?);
        self.transfer_file = Some(Arc::new(snapshot));
        self.resumed = true;
        self.instructions_changed = !request.agent.instructions.trim().is_empty();
        Ok(())
    }

    fn replay_instead(&mut self) {
        self.transfer_from = None;
        self.switched_account = false;
        self.start_over();
        self.transcript_missing = false;
        self.saved_only = true;
    }

    /// Keep normal native reuse, including two local aliases for the same
    /// CLI, entirely inside the provider. No transcript is read in this case.
    fn resume_here(&mut self, previous: &Record) {
        self.record.id = previous.id.clone();
        self.resumed = true;
        self.instructions_changed = true;
        self.pages_rule_changed = previous.before_pages_rule();
        self.reservations_rule_changed = previous.before_reservations_rule();
        self.withdraw_sub_agents(previous.before_sub_agents_rule());
        self.unconfirmed_message = (!previous.received).then_some(previous.history.len() - 1);
    }
}

impl Session {
    pub(crate) fn recovery_binding(&self) -> Result<String, String> {
        let r = &self.record;
        fingerprint(&(
            &r.id,
            &r.scope,
            &r.location,
            &r.account,
            r.history_revision,
            &r.history,
        ))
    }

    /// A retry may use its own prior refusal once. Reopening the app,
    /// changing account or changing the input returns to ordinary resume.
    async fn prepare_recovery(
        &mut self,
        app: &crate::AppHandle,
        request: &RunRequest,
        stop: &tokio_util::sync::CancellationToken,
        events: Option<&crate::runner::EventSink>,
    ) -> Result<(), String> {
        use crate::{
            Manager,
            terminal::transfer::{Choice, Origin, Pending, choose},
        };
        let Some(chat) = request.conversation_id.as_deref() else {
            return Ok(());
        };
        let pending = app.state::<Pending>();
        if !pending.listening() {
            return Ok(());
        }
        let receipt = pending.recovery.take(chat, &request.run_id);
        if request.agent.provider != "claude"
            || !self.resumed
            || request.compact
            || self.switched_account
            || self.history_rewritten
            || self.cut.is_some()
            || self.transfer_path.is_some()
            || self.native_fork.is_some()
            || self.import.is_some()
            || request.take_over.is_some()
            || crate::profiles::current().terminal.is_none()
            || crate::installed::active()
        {
            return Ok(());
        }
        if let Some(key) = receipt {
            if key == self.recovery_binding()? {
                match choose(app, Origin::MissingSession, request, stop, events).await? {
                    Choice::Replay => {
                        self.replay_instead();
                        return Ok(());
                    }
                    Choice::Copy(_) => return Err("The previous session is unavailable.".into()),
                }
            }
        }
        self.recovery = Some(pending.recovery.clone());
        Ok(())
    }
}
