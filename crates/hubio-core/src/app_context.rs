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

/// La demande sans le contexte joint en tête (`<Viewing …>…</Viewing>`),
/// et sans les passages cités, pour la résumer (titres, « à propos »).
pub fn without_viewing(text: &str) -> String {
    let rest = if text.starts_with("<Viewing ")
        && let Some(end) = text.find("</Viewing>")
    {
        text[end + "</Viewing>".len()..].trim_start()
    } else {
        text
    };
    without_quotes(rest)
}

/// A request without the passages it quotes (Markdown `>` lines, see
/// `ui/src/lib/quotes.ts`): only what the user wrote. A request that is
/// nothing but quotes keeps no text of theirs.
pub fn without_quotes(text: &str) -> String {
    if !text.lines().any(|l| l.starts_with('>')) {
        return text.to_owned();
    }
    let kept: Vec<&str> = text.lines().filter(|l| !l.starts_with('>')).collect();
    let kept = kept.join("\n").trim().to_owned();
    if kept.is_empty() {
        return "(a quoted passage)".to_owned();
    }
    // Two quotes in a row leave a hole of blank lines.
    let mut out = kept;
    while out.contains("\n\n\n") {
        out = out.replace("\n\n\n", "\n\n");
    }
    out
}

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

/// Un caractère qui change l'ordre d'affichage, ou invisible : une app
/// pourrait maquiller ce que l'utilisateur croit envoyer (ou couper une
/// balise sans que ça se voie). Il est retiré.
fn hidden(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'..='\u{200F}'
            | '\u{061C}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

/// Une ligne : sans contrôle ni caractère caché, espaces réduits, coupée.
fn line(text: &str, max: usize) -> Option<String> {
    let text: String = text
        .chars()
        .filter(|c| !hidden(*c))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text: String = text.chars().take(max).collect();
    (!text.is_empty()).then_some(text)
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
        let title = a.title.as_deref().and_then(|t| line(t, MAX_TITLE));
        let path = match a.path.as_deref() {
            Some(p) => {
                anyhow::ensure!(
                    p.chars().count() <= MAX_PATH
                        && !p.chars().any(|c| c.is_control() || hidden(c)),
                    "path: a file under ~/"
                );
                Some(
                    hubio_tools::HomePath::parse(p)
                        .map_err(|_| anyhow::anyhow!("path: a file under ~/"))?
                        .tilde(),
                )
            }
            None => None,
        };
        // La sélection garde ses lignes ; seuls les caractères de contrôle
        // (hors retour à la ligne et tabulation) et de sens partent.
        let mut truncated = false;
        let selection = a.selection.map(|s| {
            let clean: String = s
                .replace("\r\n", "\n")
                .chars()
                .filter(|c| (!c.is_control() || *c == '\n' || *c == '\t') && !hidden(*c))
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
                // Une erreur efface l'ancien contexte : jamais celui d'un
                // autre document à la place de celui qu'on regarde.
                let ctx = match self.checked_context(app, &args) {
                    Ok(c) => c,
                    Err(e) => {
                        self.app_contexts.0.remove(app);
                        return Err(e);
                    }
                };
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

    /// Le contexte, avec un document que l'app peut lire : elle ne fait pas
    /// viser à Hubio un fichier hors de ses droits.
    fn checked_context(&self, app: &ComponentId, args: &Value) -> anyhow::Result<AppContext> {
        let ctx = AppContext::parse(args)?;
        if let Some(p) = &ctx.path {
            let cap = hubio_tools::HomePath::parse(p)
                .and_then(|h| h.capability("read"))
                .map_err(|e| anyhow::anyhow!("path: {e}"))?;
            anyhow::ensure!(
                self.app_granted(app).iter().any(|d| d.covers(&cap)),
                "path: {app} can't read {p}"
            );
        }
        Ok(ctx)
    }

    /// L'app est supprimée ou désactivée : ce qu'elle disait aussi.
    pub(crate) fn forget_app_context(&mut self, app: &ComponentId) {
        self.app_contexts.0.remove(app);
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
    fn quotes_are_left_out_of_a_summary() {
        let text = "> First, the plan.\n> Then the image.\n\nok\n\n> Public?\n\ngo ahead";
        assert_eq!(without_quotes(text), "ok\n\ngo ahead");
        assert_eq!(without_quotes("a > b\nc"), "a > b\nc");
        assert_eq!(without_quotes("> only this"), "(a quoted passage)");
        assert_eq!(
            without_viewing("<Viewing app=\"Docs\">x</Viewing>\n\n> q\n\nyes"),
            "yes"
        );
    }

    #[test]
    fn parses_and_bounds_a_context() {
        let c = AppContext::parse(&json!({
            "title": "  Lisbon\ttrip ",
            "path": "~/Documents/Docs/Lisbon trip.md",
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
        // Un titre trop long est coupé, les caractères cachés retirés.
        let c =
            AppContext::parse(&json!({"title": format!("a\u{200B}b{}", "c".repeat(300))})).unwrap();
        assert_eq!(c.title.as_deref().unwrap().chars().count(), MAX_TITLE);
        assert!(c.title.unwrap().starts_with("abc"));
        assert!(AppContext::parse(&json!({"other": 1})).is_err());
    }
}
