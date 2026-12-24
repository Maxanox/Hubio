//! Les moteurs de rendu de l'interface.
//!
//! Tout moteur doit : afficher une URL de départ (`hubio://ui/`), intercepter
//! les requêtes `hubio://` et les confier au [`Bridge`]. Rien d'autre du shell
//! ne dépend du moteur, ce qui garde le repli WPE WebKit possible.

use std::sync::Arc;

use crate::bridge::Bridge;

#[cfg(feature = "servo")]
mod asks;
#[cfg(feature = "servo")]
mod deferred;
#[cfg(feature = "servo")]
mod floating;
pub mod headless;
#[cfg(feature = "servo")]
mod probe;
#[cfg(feature = "servo")]
pub mod servo;

pub trait UiEngine {
    fn name(&self) -> &'static str;
    /// Prend la main jusqu'à la fermeture de l'interface.
    fn run(self: Box<Self>, start_url: &str, bridge: Arc<Bridge>) -> anyhow::Result<()>;
}

/// Si ce processus a été lancé par Servo comme processus de contenu
/// (`--content-process <jeton>`), le fait tourner et renvoie vrai.
pub fn run_content_process_if_asked() -> bool {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("--content-process") {
        return false;
    }
    #[cfg(feature = "servo")]
    if let Some(token) = args.next() {
        ::servo::run_content_process(token);
        return true;
    }
    eprintln!("hubio-shell: --content-process without the Servo engine");
    true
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
            "engine “{other}” not in this binary (available: {})",
            available().join(", ")
        ),
    }
}
