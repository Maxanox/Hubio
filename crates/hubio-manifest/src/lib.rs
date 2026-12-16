//! Manifestes `hubio.toml` et capabilities.
//!
//! Chaque composant Hubio (application, agent ou service) décrit son identité et
//! ses droits dans un fichier `hubio.toml` de sept champs :
//!
//! ```toml
//! id = "org.hubio.file-sorter"
//! name = "Rangement de fichiers"
//! version = "0.1.0"
//! kind = "agent"
//! entry = "bin/file-sorter"
//! capabilities = ["fs:~/Downloads:read", "fs:~/Documents:write"]
//! provides = ["task:sort-files"]
//! ```
//!
//! Une capability s'écrit `type:portée:action`. Un orchestrateur n'est pas un
//! type à part : c'est un agent qui détient la capability `task:*:delegate`.

mod capability;
mod manifest;
pub mod web;

pub use capability::{Capability, CapabilityError};
pub use manifest::{
    AgentLimits, AgentSection, ComponentId, HUB_RESOURCE_KINDS, HubSection, Kind, MANIFEST_FORMAT,
    Manifest, ManifestError, PipSection, PreviewSection, PulseSection,
};
