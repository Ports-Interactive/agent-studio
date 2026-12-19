//! An action can become unavailable while an operation is in progress.
//! Call only for non-operable states. Availability must be recomputed on
//! every render so success and failure restore the original tab behavior.
use super::*;

pub(crate) fn unavailable(d: Stateful<Div>) -> Stateful<Div> {
    d.cursor_default().tab_stop(false).aria_disabled(true)
}
