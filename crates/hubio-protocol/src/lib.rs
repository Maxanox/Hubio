//! Protocole Hubio, séparé du cœur.
//!
//! - [`protocol`] : les messages, une ligne JSON par message (la spec de
//!   référence est `wit/hubio.wit`) ;
//! - [`client`] : un client synchrone pour parler au cœur ;
//! - [`budget`] : les calculs du budget à plusieurs dimensions (purs) ;
//! - [`model`] : les appels de modèle (agent → cœur → `hubio-modeld`).
//! - [`shortcuts`] : les raccourcis clavier (Settings › Shortcuts) ;
//! - [`updates`] : les mises à jour du système (Settings › Updates).
//!
//! Cette crate ne dépend que du manifeste : un agent, `hubio-modeld` ou le
//! shell peuvent parler au cœur sans tirer `hubio-core` entier.
//! `hubio-core` ré-exporte ces deux modules pour ne rien casser.

pub mod appearance;
pub mod budget;
pub mod client;
pub mod model;
pub mod protocol;
pub mod shortcuts;
pub mod updates;
