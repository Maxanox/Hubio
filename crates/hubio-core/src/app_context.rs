//! Ce que l'utilisateur regarde dans une app : le document ouvert et le
//! texte qu'il y a sélectionné. Quand il ouvre Hubio par-dessus l'app
//! (Super+K), une pastille le montre, et ce contexte part avec sa demande
//! s'il la laisse. Voir docs/documents.md, « La sélection avec la demande ».
//!
//! - **Donné par l'app** : `hubio.context.set({title, path, selection})`,
//!   outil `context_set`, quand la sélection ou le document change ;
//!   `context_clear` l'efface. Aucun droit à déclarer : l'app ne parle que
//!   d'elle-même, et rien ne part sans l'utilisateur.
//! - **Pour l'utilisateur d'abord** : l'interface le lit (`app_context`)
//!   et le montre ; il ne va à Hubio que dans un message que l'utilisateur
//!   envoie, entre balises, comme une donnée.
//! - **En mémoire seulement** : perdu au redémarrage, comme une sélection.

use std::collections::BTreeMap;

use hubio_manifest::ComponentId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::{Core, now_ms};
use crate::protocol::Response;

/// Les outils que les apps appellent par `hubio://api/<nom>`.
pub const CONTEXT_TOOLS: &[&str] = &["context_set", "context_clear"];
const MAX_TITLE: usize = 120;
const MAX_PATH: usize = 1024;
/// Une sélection plus longue est coupée (et le dit).
pub const MAX_SELECTION: usize = 8000;

/// Vrai si `name` est un outil de contexte.
pub fn is_context_tool(name: &str) -> bool {
    CONTEXT_TOOLS.contains(&name)
}

/// Ce que l'app dit qu'on regarde.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppContext {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Le document ouvert, sous `~/` (un fichier de l'utilisateur).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<String>,
    /// La sélection a été coupée à `MAX_SELECTION` caractères.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
    #[serde(default)]
    pub updated_ms: u64,
}

#[derive(Debug, Clone, Default)]
pub struct AppContexts(pub BTreeMap<ComponentId, AppContext>);

/// Un caractère qui change l'ordre d'affichage : une app pourrait maquiller
/// ce que l'utilisateur croit envoyer.
fn bidi(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}' | '\u{061C}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Une ligne : sans contrôle ni caractère de sens, espaces réduits, bornée.
fn line(field: &str, text: &str, max: usize) -> anyhow::Result<Option<String>> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    anyhow::ensure!(
        !text.chars().any(|c| c.is_control() || bidi(c)),
        "{field}: no control or direction character"
    );
    anyhow::ensure!(
        text.chars().count() <= max,
        "{field}: {max} characters at most"
    );
    Ok((!text.is_empty()).then_some(text))
}

impl AppContext {
    pub fn parse(args: &Value) -> anyhow::Result<Self> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            #[serde(default)]
            title: Option<String>,
            #[serde(default)]
            path: Option<String>,
            #[serde(default)]
            selection: Option<String>,
        }
        let a: Args =
            serde_json::from_value(args.clone()).map_err(|e| anyhow::anyhow!("context: {e}"))?;
        let title = a
            .title
            .as_deref()
            .map(|t| line("title", t, MAX_TITLE))
            .transpose()?
            .flatten();
        let path = a
            .path
            .as_deref()
            .map(|p| line("path", p, MAX_PATH))
            .transpose()?
            .flatten();
        if let Some(p) = &path {
            anyhow::ensure!(
                p.starts_with("~/") && !p.split('/').any(|s| s == ".."),
                "path: a file under ~/"
            );
        }
        // La sélection garde ses lignes ; seuls les caractères de contrôle
        // (hors retour à la ligne et tabulation) et de sens partent.
        let mut truncated = false;
        let selection = a.selection.map(|s| {
            let clean: String = s
                .replace("\r\n", "\n")
                .chars()
                .filter(|c| (!c.is_control() || *c == '\n' || *c == '\t') && !bidi(*c))
                .collect();
            let trimmed = clean.trim();
            if trimmed.chars().count() > MAX_SELECTION {
                truncated = true;
                trimmed.chars().take(MAX_SELECTION).collect()
            } else {
                trimmed.to_owned()
            }
        });
        let selection = selection.filter(|s| !s.is_empty());
        Ok(AppContext {
            title,
            path,
            selection,
            truncated,
            updated_ms: now_ms(),
        })
    }
}

impl Core {
    /// Un outil `context_*` appelé par une app (voir `broker.rs`).
    pub(crate) fn app_context_tool(
        &mut self,
        app: &ComponentId,
        name: &str,
        args: Value,
    ) -> anyhow::Result<Response> {
        match name {
            "context_set" => {
                let ctx = AppContext::parse(&args)?;
                if ctx.title.is_none() && ctx.path.is_none() && ctx.selection.is_none() {
                    self.app_contexts.0.remove(app);
                } else {
                    self.app_contexts.0.insert(app.clone(), ctx);
                }
                Ok(Response::ok(json!({"ok": true})))
            }
            "context_clear" => {
                self.app_contexts.0.remove(app);
                Ok(Response::ok(json!({"ok": true})))
            }
            _ => anyhow::bail!("unknown context tool {name}"),
        }
    }

    /// `app_context`, pour l'interface : ce que l'app dit qu'on regarde, et
    /// son nom ; `context` nul si elle n'a rien dit.
    pub(crate) fn app_context(&self, app: &ComponentId) -> anyhow::Result<Value> {
        let manifest = self
            .components
            .get(app)
            .ok_or_else(|| anyhow::anyhow!("unknown component {app}"))?;
        Ok(json!({
            "app": app,
            "name": manifest.name,
            "context": self.app_contexts.0.get(app),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_bounds_a_context() {
        let c = AppContext::parse(&json!({
            "title": "  Lisbon\ttrip ",
            "path": "~/Documents/Notes/Lisbon trip.md",
            "selection": "  We leave\r\non May 4.\u{202E}  "
        }))
        .unwrap();
        assert_eq!(c.title.as_deref(), Some("Lisbon trip"));
        assert_eq!(c.selection.as_deref(), Some("We leave\non May 4."));
        assert!(!c.truncated);
        let long = "a".repeat(MAX_SELECTION + 5);
        let c = AppContext::parse(&json!({"selection": long})).unwrap();
        assert!(c.truncated);
        assert_eq!(c.selection.unwrap().chars().count(), MAX_SELECTION);
        assert!(AppContext::parse(&json!({"path": "/etc/passwd"})).is_err());
        assert!(AppContext::parse(&json!({"path": "~/a/../../etc"})).is_err());
        assert!(AppContext::parse(&json!({"title": "a\u{202E}b"})).is_err());
        assert!(AppContext::parse(&json!({"other": 1})).is_err());
    }
}
