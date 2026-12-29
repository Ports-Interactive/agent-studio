//! What interfaces show of this computer where its chats need their user for it: that PowerShell does
//! not start, with the commands that wait for it (powershell.rs), and a restart on its way
//! (restart.rs).
use crate::{powershell, restart, App};
use serde::Serialize;

/// What every interface hears as any of it changes.
pub const EVENT: &str = "studio-computer";

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Computer {
    pub powershell: powershell::Shown,
    /// None while no restart is on its way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restart: Option<restart::Shown>,
}

pub fn state(app: &App) -> Computer {
    Computer {
        powershell: powershell::shown(app),
        restart: restart::shown(app),
    }
}

/// Tells every interface how it stands now.
pub fn tell(app: &App) {
    let _ = app.emit(EVENT, state(app));
}
