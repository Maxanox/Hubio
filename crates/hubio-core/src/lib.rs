//! Cœur de Hubio.
//!
//! - [`policy`] : la réponse d'autonomie par capability (autorisé, demander, refusé) ;
//! - [`audit`] : un journal en lignes JSON, chaîné par empreintes SHA-256 ;
//! - [`protocol`] : les messages échangés, une ligne JSON par message, sur une
//!   socket Unix (la spec de référence est `wit/hubio.wit`) ;
//! - [`core`] : l'état (composants, tâches, demandes en attente) et le
//!   traitement des requêtes ;
//! - [`server`] et [`client`] : le transport.

pub mod audit;
pub mod client;
pub mod core;
pub mod policy;
pub mod protocol;
pub mod server;

pub use crate::core::Core;
