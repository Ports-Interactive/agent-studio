//! Typed client-side projections for the native broker. Ownership, grants,
//! command admission and shutdown remain authoritative in studio-host.
#![forbid(unsafe_code)]

mod controller;
mod format;
mod history;
mod hold;
mod presentation;
pub use presentation::*;
pub mod flight;
pub mod shutdown;
mod snapshot;
pub use controller::*;
pub mod resources;
mod work;

pub use format::*;
pub use history::*;
pub use hold::*;
pub use snapshot::*;
pub use work::*;

use serde::{Deserialize, Deserializer};

/// Optional extensions in 1.x are decoded independently. A bad grant list,
/// for example, must not hide a valid reservation.
fn recover<'de, T: serde::de::DeserializeOwned + Default, D: Deserializer<'de>>(
    d: D,
) -> Result<T, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).unwrap_or_default())
}
