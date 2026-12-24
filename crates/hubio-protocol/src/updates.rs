//! System updates (Settings › Updates, docs/mises-a-jour.md): what the
//! interface asks the core, and the core asks `hubio-updaterd`.

use serde::{Deserialize, Serialize};

/// What Hubio does on its own about a new version. It never restarts alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutomaticUpdates {
    /// Nothing: only when asked.
    Off,
    /// Looks once a day, and says so.
    #[default]
    Check,
    /// Looks once a day and downloads; applied at the next restart.
    Download,
}

/// A closed list: no image name, path or option ever comes from the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum UpdateAction {
    /// Where things stand. Changes nothing.
    Get,
    /// Looks for a new version, without downloading it.
    Check,
    /// Downloads the new version; it runs at the next restart.
    Download,
    /// Goes back to the previous version at the next restart.
    Rollback,
    /// Restarts now into the version that is ready.
    Restart,
    SetAutomatic {
        automatic: AutomaticUpdates,
    },
}

impl UpdateAction {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Get => "get",
            Self::Check => "check",
            Self::Download => "download",
            Self::Rollback => "rollback",
            Self::Restart => "restart",
            Self::SetAutomatic { .. } => "set_automatic",
        }
    }
}
