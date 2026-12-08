//! Les moteurs de rendu de l'interface.
//!
//! Tout moteur doit : afficher une URL de départ (`hubio://ui/`), intercepter
//! les requêtes `hubio://` et les confier au [`Bridge`]. Rien d'autre du shell
//! ne dépend du moteur, ce qui garde le repli WPE WebKit possible.

use std::sync::Arc;

use crate::bridge::Bridge;

pub mod headless;
#[cfg(feature = "servo")]
pub mod servo;

pub trait UiEngine {
    fn name(&self) -> &'static str;
    /// Prend la main jusqu'à la fermeture de l'interface.
    fn run(self: Box<Self>, start_url: &str, bridge: Arc<Bridge>) -> anyhow::Result<()>;
}

/// Moteurs compilés dans ce binaire, le préféré en premier.
pub fn available() -> Vec<&'static str> {
    vec![
        #[cfg(feature = "servo")]
        "servo",
        "headless",
    ]
}

pub fn by_name(name: &str) -> anyhow::Result<Box<dyn UiEngine>> {
    match name {
        "headless" => Ok(Box::new(headless::Headless)),
        #[cfg(feature = "servo")]
        "servo" => Ok(Box::new(servo::ServoEngine)),
        other => anyhow::bail!(
            "moteur « {other} » absent de ce binaire (disponibles : {})",
            available().join(", ")
        ),
    }
}
