//! Politique d'autonomie : pour chaque capability demandée, une réponse parmi
//! « autorisé », « demander » ou « refusé ».
//!
//! L'ordre d'évaluation est fixe :
//! 1. une capability que le composant n'a pas déclarée dans son `hubio.toml`
//!    est toujours refusée ;
//! 2. sinon, parmi les règles de l'utilisateur qui la couvrent, la plus
//!    stricte gagne (refuser > demander > autoriser). L'ordre des règles dans
//!    le fichier ne compte pas : ajouter une règle ne peut jamais rendre
//!    permis ce qu'une autre refuse ;
//! 3. sinon, le défaut de la classe d'action s'applique ([`default_for_action`]).
//!
//! Le cœur applique ensuite les autorisations « pour cette tâche », puis le
//! durcissement par étiquettes (module [`crate::labels`]).

use std::path::Path;

use hubio_manifest::{Capability, Manifest};
use serde::{Deserialize, Serialize};

use hubio_protocol::model::Location;

use crate::labels::{LabelRule, ModelPolicy};
use crate::safety::{Safety, base_cell};

fn cloud_invoke() -> Capability {
    "model:cloud:invoke".parse().expect("capability valide")
}

/// Les variantes sont rangées de la plus permissive à la plus stricte :
/// `Allow < Ask < Deny`, ce qui permet de prendre la plus stricte avec `max`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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

/// Défaut pour une capability : celui de son action, sauf :
/// - l'appel d'un modèle local, autorisé (rien ne sort de la machine ; le
///   budget de la tâche borne la consommation). Un modèle dans le nuage
///   reste à « demander » ;
/// - l'appel d'un outil fourni par un composant WASM (`tool:<id>/<nom>:invoke`),
///   autorisé : invoquer seul ne touche à rien, et chaque fichier que
///   l'outil lira ou écrira est une capability `fs` évaluée à part, dans le
///   même appel ;
/// - la délégation d'une tâche à un agent (`task:<agent>:delegate`),
///   autorisée : seul un orchestrateur la déclare, lancer un thread ne
///   touche à rien, et l'agent qui le reçoit agit avec ses propres droits et
///   les approbations de l'utilisateur. Une tâche non fiable ne délègue
///   jamais (règle 3 des étiquettes) ;
/// - créer, modifier ou supprimer un agent de l'utilisateur
///   (`agent:<id>:create|update|delete`, outils `agent_*`) : toujours
///   « demander », suppression comprise (l'utilisateur voit l'agent proposé
///   avant qu'il existe ; une suppression ne touche pas aux fichiers et
///   l'historique reste) ;
/// - voir et défaire ses propres changements (`task:*:changes|undo`, voir
///   [`is_implicit`]), autorisé ;
/// - le Home (`home:…`, outils `home_*`), autorisé : le réglage « Let
///   Hubio arrange my Home » tient lieu d'accord, et tout se défait ;
/// - l'écriture d'une app générée (`app:*:create`), autorisée : le cœur
///   l'écrit dans le dossier des apps générées, hors des données de
///   l'utilisateur, et l'app n'a aucun droit tant que l'utilisateur ne les a
///   pas approuvés depuis l'accueil.
pub fn default_for(capability: &Capability) -> Decision {
    if capability.kind() == "agent"
        || (capability.kind() == "component" && capability.action() != "list")
        || (capability.kind() == "hub" && capability.action() == "attach")
    {
        return Decision::Ask;
    }
    let invoke = capability.action() == "invoke";
    if (capability.kind() == "model" && capability.scope() == "local" && invoke)
        || (capability.kind() == "tool" && invoke)
        || (capability.kind() == "task" && capability.action() == "delegate")
        || (capability.kind() == "app" && capability.action() == "create")
        // Un widget fait par Hubio : des données que le cœur vérifie, sans
        // code ni accès aux fichiers ; l'utilisateur l'enlève du Home d'un
        // geste (W4). L'enlever pour de bon (`widget:<id>:remove`) demande.
        || (capability.kind() == "widget" && capability.action() == "create")
        // Le Home : le réglage « Let Hubio arrange my Home » est l'accord
        // de l'utilisateur, vérifié par le cœur (module `home`), et tout
        // se défait. Une tâche non fiable demande (étiquettes, règle 2).
        || capability.kind() == "home"
        // How Hubio looks: names and colours the core checks, changed when
        // the user asks, and undone in one click.
        || capability.kind() == "appearance"
        // The pages of a hub: the setting "Let Hubio name and group my
        // pages" is the user's consent, checked by the core (`web_pages`);
        // only names and groups change, and everything can be undone.
        || capability.kind() == "pages"
        // The overview of a hub: the setting "Let Hubio compose the overview
        // of my hubs" is the user's consent, checked by the core (`board`);
        // nothing but that page changes, and the user can undo it.
        || capability.kind() == "overview"
        // The agenda: a reminder or an event touches nothing else and can be
        // undone. A routine (`agenda:routine:write`), which makes Hubio
        // work later by itself, asks. An untrusted task asks for both.
        || (capability.kind() == "agenda"
            && (capability.action() == "read" || capability.scope() == "item"))
        // La mémoire de Hubio : le réglage Settings › Memory est l'accord
        // (« ask » y redemande chaque souvenir, voir `Policy::evaluate`), et
        // tout se défait. Une tâche non fiable demande pour écrire et ne
        // peut pas oublier (étiquettes, règles 2 et 3).
        || capability.kind() == "memory"
        // Défaire ce que l'agent a lui-même fait : rien de l'utilisateur
        // n'est touché (le cœur laisse en place ce qui a changé depuis).
        // Une tâche non fiable demande (étiquettes, règle 2).
        || is_implicit(capability)
    {
        Decision::Allow
    } else {
        default_for_action(capability.action())
    }
}

/// Les droits que tout agent a sans les déclarer : voir et défaire ses
/// propres changements (`task:<tâche>:changes|undo`, outils `changes_list`
/// et `changes_undo`). Le cœur ne les demande que pour les tâches de
/// l'agent (son thread ; pour Hubio, ses réponses et ses threads), et une
/// règle de l'utilisateur peut toujours les refuser.
pub fn is_implicit(capability: &Capability) -> bool {
    capability.kind() == "task" && matches!(capability.action(), "changes" | "undo")
}

/// Une exception de l'utilisateur : la réponse pour une capability (et ce
/// qu'elle couvre), pour tous les agents ou pour un seul (`agent`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub capability: Capability,
    pub decision: Decision,
    /// L'agent (ou l'app) que la règle vise ; absent : tous.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
}

impl Rule {
    /// La règle vaut-elle pour ce composant ?
    pub fn applies_to(&self, component: &str) -> bool {
        self.agent.as_deref().is_none_or(|a| a == component)
    }
}

/// Les règles de l'utilisateur. Leur ordre ne compte pas : parmi celles qui
/// couvrent une demande, la plus stricte gagne.
///
/// Format TOML :
/// ```toml
/// [[rule]]
/// capability = "fs:~/Downloads:move"
/// decision = "allow"
///
/// [[label]]                      # étiquettes par dossier (module labels)
/// scope = "fs:~/Documents/Public"
/// remove = ["private"]
///
/// [models]                       # préférences de modèle
/// prefer = "local"
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    /// Les règles de `policy.toml` (verrouillées dans l'interface).
    #[serde(default, rename = "rule")]
    pub rules: Vec<Rule>,
    #[serde(default, rename = "label")]
    pub labels: Vec<LabelRule>,
    #[serde(default)]
    pub models: ModelPolicy,
    /// Settings › Safety : profil et cases réglées (module [`crate::safety`]).
    #[serde(default)]
    pub safety: Safety,
    /// Les exceptions et sources d'étiquettes ajoutées dans Settings ›
    /// Safety (ou par « Always » sur une carte d'accord), gardées dans
    /// `settings.json`. Elles s'ajoutent à celles de `policy.toml` : pour
    /// les décisions, la plus stricte gagne toujours.
    #[serde(skip)]
    pub exceptions: crate::safety::Exceptions,
    /// Settings › Memory : chaque souvenir demande l'accord de
    /// l'utilisateur (« ask »). Tenu par le cœur (`memory.rs`), pas écrit
    /// dans `policy.toml`.
    #[serde(skip)]
    pub memory_ask: bool,
    /// The connected agents whose changes to the user's profile wait for a
    /// yes (Settings › Connected agents). Kept by the core.
    #[serde(skip)]
    pub profile_ask: std::collections::BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdict {
    pub decision: Decision,
    pub reason: String,
}

impl Policy {
    pub fn from_toml(text: &str) -> Result<Self, toml::de::Error> {
        let mut policy: Self = toml::from_str(text)?;
        policy.sync_private_local();
        Ok(policy)
    }

    /// `[models] private_local` (ancien réglage) et la case `model.private`
    /// de Settings › Safety disent la même chose : `private_local = false`
    /// devient la case à « cloud », puis `private_local` suit la case.
    pub fn sync_private_local(&mut self) {
        use crate::safety::{Cell, Choice};
        if !self.models.private_local && self.safety.get(Cell::ModelPrivate) != Choice::Cloud {
            self.safety
                .overrides
                .insert(Cell::ModelPrivate.id().into(), Choice::Cloud);
        }
        self.models.private_local = self.safety.get(Cell::ModelPrivate) == Choice::LocalOnly;
    }

    pub fn from_path(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let policy = Self::from_toml(&std::fs::read_to_string(path)?)?;
        crate::labels::check_rules(&policy.labels)?;
        policy.safety.check()?;
        Ok(policy)
    }

    /// Toutes les règles de l'utilisateur : `policy.toml`, puis Settings ›
    /// Safety.
    pub fn all_rules(&self) -> impl Iterator<Item = &Rule> {
        self.rules.iter().chain(&self.exceptions.rules)
    }

    /// Les sources d'étiquettes de l'utilisateur : `policy.toml`, puis
    /// Settings › Safety (à portée égale, la dernière l'emporte).
    pub fn all_labels(&self) -> Vec<LabelRule> {
        self.labels
            .iter()
            .chain(&self.exceptions.labels)
            .cloned()
            .collect()
    }

    pub fn evaluate(&self, manifest: &Manifest, requested: &Capability) -> Verdict {
        if !is_implicit(requested) && !manifest.declares(requested) {
            return Verdict {
                decision: Decision::Deny,
                reason: format!(
                    "{requested} is not declared in the hubio.toml of {}",
                    manifest.id
                ),
            };
        }
        // La plus stricte des règles qui couvrent ; à égalité, la première
        // écrite, pour que la raison affichée soit stable.
        let strictest = self
            .all_rules()
            .filter(|r| r.applies_to(manifest.id.as_str()) && r.capability.covers(requested))
            .reduce(|best, r| if r.decision > best.decision { r } else { best });
        if let Some(rule) = strictest {
            return Verdict {
                decision: rule.decision,
                reason: match &rule.agent {
                    Some(agent) => format!("user rule {} for {agent}", rule.capability),
                    None => format!("user rule {}", rule.capability),
                },
            };
        }
        // Settings › Memory, écriture « ask » : une règle écrite par
        // l'utilisateur passe avant (plus haut).
        if self.memory_ask && requested.kind() == "memory" && requested.action() != "read" {
            return Verdict {
                decision: Decision::Ask,
                reason: "setting: Hubio asks before changing its memory".into(),
            };
        }
        if self.profile_ask.contains(manifest.id.as_str())
            && *requested == hubio_tools::profile::capability("write")
        {
            return Verdict {
                decision: Decision::Ask,
                reason: format!(
                    "setting: {} asks before changing your profile",
                    manifest.name
                ),
            };
        }
        // Choisir le nuage (`prefer = "cloud"`, page Réglages ou `[models]`)
        // vaut accord pour l'appeler. Une règle écrite par l'utilisateur
        // passe avant (plus haut), et les étiquettes durcissent ensuite : une
        // tâche `private` reste en local.
        if self.models.prefer == Location::Cloud && *requested == cloud_invoke() {
            return Verdict {
                decision: Decision::Allow,
                reason: "setting: cloud models preferred".into(),
            };
        }
        // Settings › Safety : ce que les agents font seuls, par genre
        // d'action ; le reste garde son défaut fixe.
        if let Some(cell) = base_cell(requested) {
            let decision = self.safety.decision(cell);
            return Verdict {
                decision,
                reason: format!(
                    "{} is “{}”",
                    Safety::cite(cell),
                    self.safety.get(cell).as_str()
                ),
            };
        }
        Verdict {
            decision: default_for(requested),
            reason: format!("default for the action “{}”", requested.action()),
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
    fn strictest_rule_wins_whatever_the_order() {
        let deny = r#"
            [[rule]]
            capability = "fs:~/Downloads/private:move"
            decision = "deny"
            "#;
        let allow = r#"
            [[rule]]
            capability = "fs:~/Downloads:move"
            decision = "allow"
            "#;
        let m = sorter();
        for text in [format!("{deny}{allow}"), format!("{allow}{deny}")] {
            let p = Policy::from_toml(&text).unwrap();
            assert_eq!(
                p.evaluate(&m, &cap("fs:~/Downloads/a.pdf:move")).decision,
                Decision::Allow
            );
            let v = p.evaluate(&m, &cap("fs:~/Downloads/private/a.pdf:move"));
            assert_eq!(v.decision, Decision::Deny);
            assert_eq!(v.reason, "user rule fs:~/Downloads/private:move");
        }
    }

    #[test]
    fn ask_beats_allow() {
        let p = Policy::from_toml(
            r#"
            [[rule]]
            capability = "fs:~/Downloads:*"
            decision = "allow"
            [[rule]]
            capability = "fs:~/Downloads:move"
            decision = "ask"
            "#,
        )
        .unwrap();
        let m = sorter();
        assert_eq!(
            p.evaluate(&m, &cap("fs:~/Downloads/a.pdf:move")).decision,
            Decision::Ask
        );
        assert_eq!(
            p.evaluate(&m, &cap("fs:~/Downloads/a.pdf:read")).decision,
            Decision::Allow
        );
    }

    #[test]
    fn a_rule_for_one_agent_leaves_the_others_alone() {
        let mut p = Policy::default();
        p.exceptions.rules.push(Rule {
            capability: cap("fs:~/Downloads/a.pdf:move"),
            decision: Decision::Allow,
            agent: Some("org.example.other".into()),
        });
        let m = sorter();
        assert_eq!(
            p.evaluate(&m, &cap("fs:~/Downloads/a.pdf:move")).decision,
            Decision::Ask
        );
        p.exceptions.rules[0].agent = Some("org.hubio.file-sorter".into());
        let v = p.evaluate(&m, &cap("fs:~/Downloads/a.pdf:move"));
        assert_eq!(v.decision, Decision::Allow);
        assert!(v.reason.contains("for org.hubio.file-sorter"));
        // Une règle de policy.toml plus stricte gagne toujours.
        p.rules.push(Rule {
            capability: cap("fs:~/Downloads:move"),
            decision: Decision::Deny,
            agent: None,
        });
        assert_eq!(
            p.evaluate(&m, &cap("fs:~/Downloads/a.pdf:move")).decision,
            Decision::Deny
        );
    }

    #[test]
    fn parent_segments_are_denied() {
        // Même avec une règle très large, « .. » ne passe jamais.
        let policy = Policy::from_toml(
            r#"
            [[rule]]
            capability = "fs:*:*"
            decision = "allow"
            "#,
        )
        .unwrap();
        assert!(
            "fs:~/Downloads/../.ssh/id:read"
                .parse::<Capability>()
                .is_err()
        );
        let v = policy.evaluate(&sorter(), &cap("fs:~/Downloads/x:read"));
        assert_eq!(v.decision, Decision::Allow);
    }
}
