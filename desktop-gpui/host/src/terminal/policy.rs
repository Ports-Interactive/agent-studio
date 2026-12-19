//! Reading a CLI account is not consent to changing its sign-in, plugins or
//! MCP settings. Check the resolved profile and the *typed* 1.x action after
//! validation, including requests that originate on a paired computer.
use super::*;
const MESSAGE: &str = "Allow this terminal account change in Connections on its computer.";

pub(crate) fn account_change(profile: &profiles::Profile) -> Result<()> {
    if profile
        .terminal
        .as_ref()
        .is_some_and(|v| !v.0.permissions.account_changes)
    {
        return Err(MESSAGE.into());
    }
    Ok(())
}

fn extension_change(profile: &profiles::Profile) -> Result<()> {
    if profile
        .terminal
        .as_ref()
        .is_some_and(|v| !v.0.permissions.extension_changes)
    {
        return Err(MESSAGE.into());
    }
    Ok(())
}

pub(crate) fn mcp_action(profile: &profiles::Profile, action: &crate::mcp::Action) -> Result<()> {
    use crate::mcp::Action::*;
    match action {
        Status | Poll { .. } | Cancel { .. } => Ok(()),
        _ => extension_change(profile),
    }
}

pub(crate) fn plugin_action(
    profile: &profiles::Profile,
    action: &crate::plugins::Action,
) -> Result<()> {
    use crate::plugins::Action::*;
    match action {
        List | Details { .. } | Cancel { .. } => Ok(()),
        _ => extension_change(profile),
    }
}
