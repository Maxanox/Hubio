//! Cœur de Hubio.
//!
//! - [`policy`] : la réponse d'autonomie par capability (autorisé, demander, refusé) ;
//! - [`identity`] : qui est au bout de la socket (SO_PEERCRED + unité systemd) ;
//! - [`journal`] : le journal de chaque tâche, source de vérité de l'état ;
//! - [`budget`] : budget à plusieurs dimensions, réserver puis régler ;
//! - [`broker`] : le courtier, qui exécute les outils des agents ;
//! - [`hubs`] : les hubs (lieux de travail), leurs membres, leurs
//!   tâches et leurs accords « dans ce hub » ;
//! - [`index`] : l'index de recherche des conversations (SQLite FTS5) ;
//! - [`catalog`] : le catalogue de l'OS (tout ce qui existe et ses liens), dans
//!   la même base que l'index ;
//! - [`recent`] : ce que l'utilisateur a ouvert dernièrement (page Home) ;
//! - [`apps`] : les apps générées par les agents, et l'approbation de leurs droits ;
//! - [`appdata`] : les données propres de chaque app (clé-valeur, base SQLite) ;
//! - [`labels`] : étiquettes `private` / `untrusted`, durcissement, routage ;
//! - [`models`] : le relais des appels de modèle vers `hubio-modeld` ;
//! - [`audit`] : un journal en lignes JSON, chaîné par empreintes SHA-256 ;
//! - [`protocol`] : les messages échangés, une ligne JSON par message, sur une
//!   socket Unix (la spec de référence est `wit/hubio.wit`). Ré-exporté depuis
//!   la crate `hubio-protocol`, comme [`client`] ;
//! - [`core`] : l'état (composants, tâches, demandes en attente) et le
//!   traitement des requêtes ;
//! - [`server`] et [`client`] : le transport.

pub mod agenda;
pub mod agents;
pub mod app_check;
pub mod app_context;
pub mod app_index;
pub mod app_preview;
pub mod appdata;
pub mod appearance;
pub mod apps;
pub mod audit;
pub mod board;
pub mod broker;
pub mod budget;
pub mod calendars;
pub mod catalog;
pub mod components;
pub mod connections;
pub mod content;
pub mod core;
pub mod docs_migration;
mod drawing;
pub mod file_manager;
mod files;
pub mod home;
pub mod hub_messages;
pub mod hubs;
mod ical;
pub mod identity;
pub mod index;
pub mod insight;
pub mod journal;
pub mod labels;
mod map;
pub mod memory;
pub mod models;
pub mod os_tools;
pub mod policy;
pub mod profile;
pub mod pulse;
pub mod recent;
pub mod safety;
pub mod server;
pub mod settings;
pub mod store;
pub mod threads;
pub mod timeline;
pub mod todo_lists;
pub mod updates;
pub mod user_widgets;
pub mod web_pages;
pub mod widget;

pub use hubio_protocol::{client, protocol};

pub use crate::core::Core;
