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
