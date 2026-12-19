//! Keep the platform's existing COM, UAC, error and waiting protocol.
//! The GPUI helper gets an agent ID and a nonce, never a path or a user file.
use super::replace_once;
pub(super) fn mirror(text: &mut String) {
    let start = text
        .find("fn request_permission_with(exe: &Path, groups: &[Group], owner: isize)")
        .expect("Review shared file helper");
    let imports = start
        + text[start..]
            .find("    use std::os::windows::ffi::OsStrExt;")
            .expect("Review sharing imports");
    let groups = imports
        + text[imports..]
            .find("    let groups: Vec<&Group>")
            .expect("Review file group validation");
    let platform = text[imports..groups].to_string();
    text.replace_range(imports..groups, "");
    replace_once(text,
        "    // The elevated process starts in the system folder, so it needs the full path.",
        &format!("    ask_with_parameters(exe, parameters, owner)\n}}\n#[cfg(windows)]\nfn ask_with_parameters(exe:&Path, parameters:String, owner:isize) -> Result<(),String> {{\n{platform}"));
    let at = text
        .find("mod tests {")
        .and_then(|pos| text[..pos].rfind("#[cfg(test)]"))
        .expect("Review linking test module");
    text.insert_str(at,r#"
#[cfg(windows)]
pub(crate) fn ask_for_staged_files(kind:&Shared, id:uuid::Uuid) -> Result<(),String> {
    let exe = std::env::current_exe().map_err(|_|"Cannot locate Agent Studio")?;
    let agent = kind.provider;
    if !matches!(agent,"claude"|"codex"){ return Err("Invalid agent".into()); }
    ask_with_parameters(&exe,format!("{} {agent} {id}",crate::sharing::ARG),0)
}
#[cfg(windows)]
pub(crate) async fn lock_for_staged_files(root:&Path) -> Result<tokio::sync::OwnedMutexGuard<()>,String> {
    let mutex = tracked().lock().unwrap_or_else(|p| p.into_inner()).get(root)
        .map(|entry|entry.0.clone()).ok_or("Check this connection again.")?;
    Ok(mutex.lock_owned().await)
}
"#);
}
