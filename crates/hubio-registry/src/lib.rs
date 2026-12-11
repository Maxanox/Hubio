//! Le registre signé du Store de Hubio (docs/store.md, décision 22).
//!
//! - [`metadata`] : les métadonnées signées (sous-ensemble de TUF) et leur
//!   vérification, hors ligne, par le cœur ;
//! - [`archive`] : l'archive `.hubio` (tar + zstd) et son dépaquetage
//!   prudent ;
//! - [`stored`] : le protocole de `hubio-stored`, le téléchargeur, qui n'est
//!   pas de confiance ;
//! - [`publish`] : construire et signer un registre (développement, tests).

pub mod archive;
pub mod metadata;
pub mod publish;
pub mod stored;

pub use metadata::{CatalogEntry, DirFetcher, Fetch, PackageInfo, Target, Trusted};
