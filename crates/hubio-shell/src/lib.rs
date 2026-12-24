//! Le shell de Hubio.
//!
//! L'interface de Hubio est une page Web écrite par Hubio, rendue par un moteur
//! choisi derrière le trait [`engine::UiEngine`] : Servo pour l'essai, WPE WebKit
//! en repli. Le shell ne connaît pas le moteur au-delà de ce trait.
//!
//! La page parle au cœur par des requêtes `hubio://` (Servo n'offre pas de
//! `postMessage` vers l'hôte) que le moteur intercepte et passe au [`bridge::Bridge`].

pub mod appearance;
pub mod bridge;
pub mod captures;
pub mod clips;
pub mod downloads;
pub mod engine;
pub mod form;
pub mod home_kept;
pub mod machine;
pub mod pictures;
pub mod session;
pub mod sites;
pub mod steam;
