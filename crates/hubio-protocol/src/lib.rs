//! Protocole Hubio, séparé du cœur.
//!
//! - [`protocol`] : les messages, une ligne JSON par message (la spec de
//!   référence est `wit/hubio.wit`) ;
//! - [`client`] : un client synchrone pour parler au cœur.
//!
//! Cette crate ne dépend que du manifeste : un agent, `hubio-modeld` ou le
//! shell peuvent parler au cœur sans tirer `hubio-core` entier.
//! `hubio-core` ré-exporte ces deux modules pour ne rien casser.

pub mod client;
pub mod protocol;
