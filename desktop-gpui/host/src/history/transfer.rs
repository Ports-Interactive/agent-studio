/// The validated reader used for provider switches already understands Claude
/// session IDs and Codex paginated history. Give it only listed, verified paths.
pub(crate) fn capture_selected_history(
    scope: &crate::history::Browser,
    provider: &str,
    session: &str,
    target: &Path,
    reader: Option<&Path>,
) -> Result<PathBuf, String> {
    let root = scope.root(provider)?;
    let mut next = Some((session.to_owned(), None));
    let mut seen = std::collections::HashSet::new();
    let mut selected = None;
    let error = "Cannot prepare this chat’s private history.";
    while let Some((id, end)) = next.take() {
        if !seen.insert(id.clone()) {
            return Err("The native history lineage is cyclic".into());
        }
        let entry = scope.file(provider, &id)?;
        let record = read_opened_transcript(
            target,
            provider,
            &id,
            entry.path.clone(),
            end,
            entry.open()?,
        )?;
        entry.confirm()?;
        next = record.base.map(|(parent, prefix)| (parent, Some(prefix)));
        let relative = if provider == "claude" {
            PathBuf::from("projects/selected").join(format!("{id}.jsonl"))
        } else {
            // A retained snapshot is a new private CLI profile. Its
            // active thread directory supports both reading and forking.
            crate::history::active_rollout(entry.path.strip_prefix(&root).map_err(|_| error)?)?
        };
        let destination = target.join(&relative);
        std::fs::create_dir_all(destination.parent().ok_or(error)?).map_err(|_| error)?;
        crate::durable::persist_noclobber(record.copy, &destination).map_err(|_| error)?;
        if let Some(staging) = reader {
            let path = staging.join(relative);
            std::fs::create_dir_all(path.parent().ok_or(error)?).map_err(|_| error)?;
            std::fs::copy(&destination, path).map_err(|_| error)?;
        }
        selected.get_or_insert(destination);
    }
    selected.ok_or_else(|| error.into())
}
