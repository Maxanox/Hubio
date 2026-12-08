//! Politique d'autonomie : pour chaque capability demandée, une réponse parmi
//! « autorisé », « demander » ou « refusé ».
//!
//! L'ordre d'évaluation est fixe :
//! 1. une capability que le composant n'a pas déclarée dans son `hubio.toml`
//!    est toujours refusée ;
//! 2. sinon, la première règle de l'utilisateur qui la couvre décide ;
//! 3. sinon, le défaut de la classe d'action s'applique ([`default_for_action`]).

use std::path::Path;

use hubio_manifest::{Capability, Manifest};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Allow,
    Ask,
    Deny,
}

/// Défaut par classe d'action, quand aucune règle ne s'applique.
///
/// Lire ne change rien : autorisé. Supprimer ou exécuter est difficile à
/// défaire : refusé tant que l'utilisateur n'a pas écrit de règle. Le reste
/// (écrire, déplacer, réseau, déléguer, actions inconnues) : demander.
pub fn default_for_action(action: &str) -> Decision {
    match action {
        "read" | "list" | "open" => Decision::Allow,
        "delete" | "exec" => Decision::Deny,
        _ => Decision::Ask,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub capability: Capability,
    pub decision: Decision,
}

/// Les règles de l'utilisateur, dans l'ordre (la première qui couvre gagne).
///
/// Format TOML :
/// ```toml
/// [[rule]]
/// capability = "fs:~/Downloads:move"
/// decision = "allow"
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    #[serde(default, rename = "rule")]
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdict {
    pub decision: Decision,
    pub reason: String,
}

impl Policy {
    pub fn from_toml(text: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(text)
    }

    pub fn from_path(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        Ok(Self::from_toml(&std::fs::read_to_string(path)?)?)
    }

    pub fn evaluate(&self, manifest: &Manifest, requested: &Capability) -> Verdict {
        if !manifest.declares(requested) {
            return Verdict {
                decision: Decision::Deny,
                reason: format!(
                    "{requested} n'est pas déclarée dans le hubio.toml de {}",
                    manifest.id
                ),
            };
        }
        if let Some(rule) = self.rules.iter().find(|r| r.capability.covers(requested)) {
            return Verdict {
                decision: rule.decision,
                reason: format!("règle utilisateur {}", rule.capability),
            };
        }
        Verdict {
            decision: default_for_action(requested.action()),
            reason: format!("défaut pour l'action « {} »", requested.action()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorter() -> Manifest {
        Manifest::from_toml(
            r#"
            id = "org.hubio.file-sorter"
            name = "Rangement"
            version = "0.1.0"
            kind = "agent"
            entry = "bin/file-sorter"
            capabilities = ["fs:~/Downloads:*", "fs:~/Documents:write"]
            "#,
        )
        .unwrap()
    }

    fn cap(s: &str) -> Capability {
        s.parse().unwrap()
    }

    #[test]
    fn undeclared_is_always_denied() {
        let policy = Policy::from_toml(
            r#"
            [[rule]]
            capability = "fs:*:*"
            decision = "allow"
            "#,
        )
        .unwrap();
        let v = policy.evaluate(&sorter(), &cap("fs:~/.ssh/id_ed25519:read"));
        assert_eq!(v.decision, Decision::Deny);
    }

    #[test]
    fn defaults_by_action_class() {
        let p = Policy::default();
        let m = sorter();
        assert_eq!(
            p.evaluate(&m, &cap("fs:~/Downloads/a:read")).decision,
            Decision::Allow
        );
        assert_eq!(
            p.evaluate(&m, &cap("fs:~/Downloads/a:move")).decision,
            Decision::Ask
        );
        assert_eq!(
            p.evaluate(&m, &cap("fs:~/Downloads/a:delete")).decision,
            Decision::Deny
        );
    }

    #[test]
    fn first_matching_rule_wins() {
        let p = Policy::from_toml(
            r#"
            [[rule]]
            capability = "fs:~/Downloads/private:move"
            decision = "deny"
            [[rule]]
            capability = "fs:~/Downloads:move"
            decision = "allow"
            "#,
        )
        .unwrap();
        let m = sorter();
        assert_eq!(
            p.evaluate(&m, &cap("fs:~/Downloads/a.pdf:move")).decision,
            Decision::Allow
        );
        assert_eq!(
            p.evaluate(&m, &cap("fs:~/Downloads/private/a.pdf:move"))
                .decision,
            Decision::Deny
        );
    }
}
