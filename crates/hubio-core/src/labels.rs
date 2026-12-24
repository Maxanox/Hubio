//! Contrôle de flux d'information : les étiquettes `private` et `untrusted`.
//!
//! L'agent est une boîte noire non fiable. On ne suit pas les données dans
//! le prompt : **on étiquette la tâche entière**. Ce que la tâche a touché
//! marque tout ce qu'elle fera ensuite. C'est grossier, mais imposé par le
//! cœur sans faire confiance ni à l'agent ni au modèle.
//!
//! - **Sources** ([`LabelRules::of_path`]) : le dossier personnel est
//!   `private`, `~/Downloads` est en plus `untrusted` ; l'utilisateur ajoute
//!   ou retire des étiquettes par dossier (`[[label]]` dans `policy.toml`) ;
//!   un fichier écrit par une tâche étiquetée hérite de ses étiquettes.
//! - **Propagation** : chaque résultat d'outil porte les étiquettes des
//!   chemins qu'il touche ; le cœur les ajoute à la tâche (événement
//!   `tool_returned`) **avant** de rendre le résultat à l'agent. Une tâche ne
//!   perd jamais une étiquette seule : seul l'utilisateur en lève une
//!   (`relabel_task`, événement `label_removed`).
//! - **Durcissement** ([`harden`]), appliqué après la politique ordinaire ;
//!   il ne peut que rendre un verdict plus strict :
//!   1. tâche `private` : un modèle dans le nuage ou une sortie réseau
//!      demande au mieux un accord ;
//!   2. tâche `untrusted` : toute écriture permise redevient « demander »,
//!      avec la source du contenu non fiable ; les lectures restent permises ;
//!   3. tâche `untrusted` : `delete`, `exec`, `delegate` sont refusés ;
//!   4. tâche `private` **et** `untrusted` : toute sortie de la machine est
//!      refusée, sans demande (c'est la combinaison de l'exfiltration).
//! - **Routage** du modèle ([`route`]) : une tâche `private` reste en local ;
//!   sans modèle local, le cœur demande à l'utilisateur s'il l'envoie dans
//!   le nuage (carte `model:cloud:private`, voir `models.rs`).

use std::collections::BTreeMap;

use hubio_manifest::Capability;
use hubio_protocol::model::Location;
use serde::{Deserialize, Serialize};

use crate::file_manager::MovedLabels;
use crate::policy::{Decision, Verdict};
use crate::protocol::Labels;
use crate::safety::{Cell, Choice, Safety, untrusted_cell};

/// Une étiquette, telle qu'on l'écrit dans `policy.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Label {
    Private,
    Untrusted,
}

fn labels_of(list: &[Label]) -> Labels {
    Labels {
        private: list.contains(&Label::Private),
        untrusted: list.contains(&Label::Untrusted),
    }
}

/// Une règle d'étiquetage par dossier :
///
/// ```toml
/// [[label]]
/// scope = "fs:~/Documents/Public"
/// remove = ["private"]
///
/// [[label]]
/// scope = "fs:~/Courrier"
/// add = ["private", "untrusted"]
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelRule {
    pub scope: String,
    #[serde(default)]
    pub add: Vec<Label>,
    #[serde(default)]
    pub remove: Vec<Label>,
}

impl LabelRule {
    /// Le chemin couvert (`~/…`), si la portée est bien de la forme `fs:~…`.
    pub fn path(&self) -> Option<&str> {
        self.scope
            .strip_prefix("fs:")
            .filter(|p| *p == "~" || p.starts_with("~/"))
            .filter(|p| !p.split('/').any(|s| s == ".."))
    }

    pub fn check(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.path().is_some(),
            "[[label]]: invalid scope “{}” (expected fs:~ or fs:~/folder, without ..)",
            self.scope
        );
        Ok(())
    }
}

/// Préférences de modèle de l'utilisateur (`[models]` dans `policy.toml`,
/// ou la page Réglages : voir `settings.rs`).
pub use hubio_protocol::model::ModelPreferences as ModelPolicy;

/// `true` si `base` couvre `path` (même chemin ou dossier parent, coupé
/// sur les `/`).
fn path_covers(base: &str, path: &str) -> bool {
    let base = base.trim_end_matches('/');
    path == base
        || path
            .strip_prefix(base)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Les étiquettes par défaut du système, avant les règles de l'utilisateur.
pub fn defaults() -> [LabelRule; 3] {
    [
        LabelRule {
            scope: "fs:~".into(),
            add: vec![Label::Private],
            remove: vec![],
        },
        LabelRule {
            scope: "fs:~/Downloads".into(),
            add: vec![Label::Untrusted],
            remove: vec![],
        },
        // A picture of the screen shows what a site or someone else wrote.
        LabelRule {
            scope: "fs:~/Pictures/Screenshots".into(),
            add: vec![Label::Untrusted],
            remove: vec![],
        },
    ]
}

/// Les règles d'étiquetage, plus les étiquettes posées par le cœur sur les
/// fichiers que les tâches ont écrits.
#[derive(Debug, Clone, Default)]
pub struct LabelRules {
    user: Vec<LabelRule>,
    /// Fichiers écrits par une tâche étiquetée (reconstruits depuis les
    /// journaux, événements `tool_returned`).
    written: BTreeMap<String, Labels>,
    /// What the user moved or copied keeps where it came from (kept by
    /// `file_manager`). A folder: all it holds.
    moved: MovedLabels,
}

/// Vérifie les règles lues dans `policy.toml`.
pub fn check_rules(rules: &[LabelRule]) -> anyhow::Result<()> {
    rules.iter().try_for_each(LabelRule::check)
}

impl LabelRules {
    /// Une règle à la portée invalide est ignorée ([`check_rules`] la
    /// signale au chargement de `policy.toml`).
    pub fn new(user: Vec<LabelRule>) -> Self {
        Self {
            user,
            written: BTreeMap::new(),
            moved: BTreeMap::new(),
        }
    }

    /// Remplace les règles de l'utilisateur (`policy.toml`, puis Settings ›
    /// Safety) ; les étiquettes des fichiers écrits restent.
    pub fn set_user(&mut self, user: Vec<LabelRule>) {
        self.user = user;
    }

    /// Les étiquettes d'un chemin `~/…`. Les règles s'appliquent de la moins
    /// précise à la plus précise (défauts, puis règles de l'utilisateur par
    /// longueur de portée) : une règle sur un sous-dossier l'emporte sur
    /// celle du dossier parent. Les étiquettes d'un fichier écrit par une
    /// tâche s'ajoutent à la fin : aucune règle ne les retire.
    pub fn of_path(&self, path: &str) -> Labels {
        let defaults = defaults();
        let mut rules: Vec<(&str, &LabelRule)> = defaults
            .iter()
            .chain(&self.user)
            .filter_map(|r| r.path().map(|p| (p, r)))
            .filter(|(p, _)| path_covers(p, path))
            .collect();
        // Tri stable : à longueur égale, les défauts d'abord, puis l'ordre
        // du fichier.
        rules.sort_by_key(|(p, _)| p.trim_end_matches('/').len());
        let mut labels = Labels::default();
        for (_, rule) in rules {
            labels = labels
                .union(labels_of(&rule.add))
                .minus(labels_of(&rule.remove));
        }
        if let Some(written) = self.written.get(path) {
            labels = labels.union(*written);
        }
        for (base, moved) in &self.moved {
            if path_covers(base, path) {
                labels = labels.union(*moved);
            }
        }
        labels
    }

    pub(crate) fn set_moved(&mut self, moved: MovedLabels) {
        self.moved = moved;
    }

    pub(crate) fn moved(&self) -> &MovedLabels {
        &self.moved
    }

    /// Nothing is left at `from`: what [`Self::moved`] said of it goes.
    /// `true` if it changed.
    pub(crate) fn forget(&mut self, from: &str) -> bool {
        let before = self.moved.len();
        self.moved.retain(|path, _| !path_covers(from, path));
        self.moved.len() != before
    }

    /// The user copies or moves `from` to `to`: the labels of what is there
    /// go along. `true` if [`Self::moved`] changed. After a move,
    /// [`Self::forget`] what was said of `from`.
    pub(crate) fn copy(&mut self, from: &str, to: &str) -> bool {
        let untrusted = self.of_path(from).untrusted;
        let inside: Vec<(String, Labels)> = self
            .written
            .iter()
            .chain(&self.moved)
            .filter(|(path, _)| path_covers(from, path))
            .map(|(path, labels)| (format!("{to}{}", &path[from.len()..]), *labels))
            .chain(self.ruled_inside(from).map(|path| {
                let untrusted = Labels {
                    untrusted: true,
                    ..Labels::default()
                };
                (format!("{to}{}", &path[from.len()..]), untrusted)
            }))
            .collect();
        let mut changed = !inside.is_empty();
        for (path, labels) in inside {
            let entry = self.moved.entry(path).or_default();
            *entry = entry.union(labels);
        }
        // From a folder whose content comes from outside (~/Downloads) to one
        // where that isn't said.
        if untrusted && !self.of_path(to).untrusted {
            self.moved.entry(to.to_owned()).or_default().untrusted = true;
            changed = true;
        }
        changed
    }

    /// The folders below `from` that a rule of the user calls untrusted: the
    /// rule stays with the old name when `from` moves. (`private` is not
    /// carried: every file is, unless the user says otherwise of a folder,
    /// and putting something there is their choice.)
    fn ruled_inside<'a>(&'a self, from: &'a str) -> impl Iterator<Item = String> + 'a {
        self.user
            .iter()
            .filter_map(|r| r.path())
            .map(|p| p.trim_end_matches('/'))
            .filter(move |p| *p != from && path_covers(from, p) && self.of_path(p).untrusted)
            .map(str::to_owned)
    }

    /// Les étiquettes de ce que touche un appel d'outil, d'après ses
    /// capabilities, et le premier chemin non fiable (pour l'expliquer à
    /// l'utilisateur).
    ///
    /// Une écriture seule (`write` : créer un fichier ou un dossier neuf,
    /// destination d'un déplacement) n'étiquette pas la tâche : le contenu va
    /// de la tâche vers le fichier, et l'outil ne rend rien de ce qui était
    /// là (au plus « existe déjà »). Le fichier écrit, lui, hérite des
    /// étiquettes de la tâche. Ainsi l'agent qui rédige une note dans
    /// `~/Documents/Docs` sans rien lire reste dans le nuage si
    /// l'utilisateur le préfère. Ce qu'un déplacement emporte est étiqueté
    /// par sa source (`move`).
    pub fn of_call(&self, capabilities: &[Capability]) -> (Labels, Option<String>) {
        let mut labels = Labels::default();
        let mut source = None;
        for c in capabilities
            .iter()
            .filter(|c| c.kind() == "fs" && c.action() != "write")
        {
            let l = self.of_path(c.scope());
            if l.untrusted && source.is_none() {
                source = Some(c.scope().to_owned());
            }
            labels = labels.union(l);
        }
        // Ce qui vient du Web (`web_search`, `web_read`) : non fiable, et
        // la source dit d'où (`net:www.example.org:read` → « the Web
        // (www.example.org) »).
        for c in capabilities
            .iter()
            .filter(|c| c.kind() == "net" && c.action() == "read")
        {
            labels.untrusted = true;
            if source.is_none() {
                source = Some(if c.scope() == "search" {
                    "a Web search".to_owned()
                } else {
                    format!("the Web ({})", c.scope())
                });
            }
        }
        (labels, source)
    }

    /// Un fichier écrit par une tâche porte ses étiquettes.
    pub fn stamp(&mut self, path: &str, labels: Labels) {
        if !labels.is_empty() {
            let entry = self.written.entry(path.to_owned()).or_default();
            *entry = entry.union(labels);
        }
    }
}

/// Une sortie de la machine : réseau, ou modèle hors de la machine.
fn is_external(capability: &Capability) -> bool {
    capability.kind() == "net" || is_cloud_model(capability)
}

/// Un appel de modèle qui sort de la machine.
fn is_cloud_model(capability: &Capability) -> bool {
    capability.kind() == "model" && capability.scope() != "local"
}

/// Une action qui ne change rien.
fn is_read(capability: &Capability) -> bool {
    matches!(capability.action(), "read" | "list" | "open")
        || (capability.kind() == "model" && capability.scope() == "local")
        || (capability.kind() == "task" && capability.action() == "changes")
}

/// Durcit un verdict d'après les étiquettes de la tâche (règles 1 à 4),
/// telles que Settings › Safety les règle (module [`crate::safety`] ; le
/// profil Balanced est le comportement historique). Ne rend jamais un
/// verdict plus permissif.
pub fn harden(
    labels: Labels,
    untrusted_from: Option<&str>,
    capability: &Capability,
    verdict: Verdict,
    safety: &Safety,
) -> Verdict {
    let source = || untrusted_from.unwrap_or("an untrusted source").to_owned();
    let stricter = |decision: Decision, reason: String, cell: Cell| {
        if decision > verdict.decision {
            Verdict {
                decision,
                reason: format!("{reason} ({})", Safety::cite(cell)),
            }
        } else {
            verdict.clone()
        }
    };
    if is_cloud_model(capability) {
        // Le lieu du modèle : les cases model.* (le routage choisit le
        // local avant d'en arriver là quand il le faut).
        if labels.private && labels.untrusted && safety.get(Cell::ModelBoth) != Choice::Cloud {
            return stricter(
                Decision::Deny,
                format!(
                    "private task that read untrusted content ({}): nothing leaves the machine",
                    source()
                ),
                Cell::ModelBoth,
            );
        }
        // Privée et non fiable, nuage permis par model.both : la case
        // model.untrusted s'applique encore (la plus stricte gagne).
        if labels.private && !labels.untrusted && safety.get(Cell::ModelPrivate) != Choice::Cloud {
            return stricter(
                Decision::Ask,
                "private task: sending outside the machine needs your approval".into(),
                Cell::ModelPrivate,
            );
        }
        if labels.untrusted && safety.get(Cell::ModelUntrusted) != Choice::Cloud {
            return stricter(
                Decision::Ask,
                format!("this task read untrusted content: {}", source()),
                Cell::ModelUntrusted,
            );
        }
        return verdict;
    }
    if is_external(capability) {
        if labels.private && labels.untrusted {
            // La plus stricte des cases qui s'appliquent.
            let decision = [
                Cell::BothNetwork,
                Cell::PrivateNetwork,
                Cell::UntrustedNetwork,
            ]
            .iter()
            .map(|c| safety.decision(*c))
            .max()
            .unwrap_or(Decision::Deny);
            return stricter(
                decision,
                format!(
                    "private task that read untrusted content ({}): nothing leaves the machine",
                    source()
                ),
                Cell::BothNetwork,
            );
        }
        if labels.private {
            return stricter(
                safety.decision(Cell::PrivateNetwork),
                "private task: sending outside the machine needs your approval".into(),
                Cell::PrivateNetwork,
            );
        }
    }
    if labels.untrusted && !is_read(capability) {
        let cell = untrusted_cell(capability);
        let decision = safety.decision(cell);
        let reason = if decision == Decision::Deny {
            format!(
                "this task read untrusted content ({}): “{}” is denied",
                source(),
                capability.action()
            )
        } else {
            format!("this task read untrusted content: {}", source())
        };
        return stricter(decision, reason, cell);
    }
    verdict
}

/// Les étiquettes qui comptent pour choisir le lieu d'un appel de modèle.
/// L'utilisateur peut laisser une tâche privée suivre sa préférence (case
/// `model.private` à « cloud », ex-`private_local = false`) ; une tâche
/// privée qui a aussi lu du contenu non fiable seulement si la case
/// `model.both` le dit (Balanced : jamais).
pub fn for_models(labels: Labels, safety: &Safety) -> Labels {
    let free = if labels.untrusted {
        safety.get(Cell::ModelBoth) == Choice::Cloud
    } else {
        safety.get(Cell::ModelPrivate) == Choice::Cloud
    };
    if labels.private && free {
        Labels {
            private: false,
            ..labels
        }
    } else {
        labels
    }
}

/// Où envoyer un appel de modèle, d'après les étiquettes de la tâche, le
/// manifeste, la préférence de l'utilisateur et le lieu des appels
/// précédents de la tâche. `cloud_allowed` dit si `model:cloud:invoke` est
/// déclarée et autorisée par la politique ordinaire (avant étiquettes).
///
/// Le lieu ne change que dans un sens : nuage → local quand `private`
/// apparaît. Une tâche `private` sans modèle local ne peut rien appeler
/// tant que l'utilisateur n'a pas levé l'étiquette ou accepté la carte du
/// cœur (qui appelle alors `route` sans `private`) : `Err(raison)`.
pub fn route(
    labels: Labels,
    prefs: ModelPolicy,
    safety: &Safety,
    cloud_allowed: bool,
    previous: Option<Location>,
) -> Result<Location, String> {
    let labels = for_models(labels, safety);
    let wants_cloud = prefs.prefer == Location::Cloud || !prefs.local;
    if !cloud_allowed || !wants_cloud || previous == Some(Location::Local) && prefs.local {
        // Sans modèle local, « local » n'existe pas : jamais de repli
        // silencieux vers un autre modèle (le modèle simulé de la démo, par
        // exemple), l'appel est refusé et la raison s'affiche.
        return if prefs.local {
            Ok(Location::Local)
        } else if labels.private {
            Err("private task and no local model".into())
        } else {
            Err("this agent may not use the cloud model, and there is no local model".into())
        };
    }
    if !labels.private {
        return Ok(Location::Cloud);
    }
    if prefs.local {
        return Ok(Location::Local);
    }
    if labels.untrusted {
        Err("private task that read untrusted content: the cloud model is denied".into())
    } else {
        Err("private task and no local model: lift the task's “private” label (relabel_task) to allow the cloud".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cap(s: &str) -> Capability {
        s.parse().unwrap()
    }

    /// Settings › Safety tels que l'ancien `private_local` les donne.
    fn sf(models: ModelPolicy) -> Safety {
        let mut policy = crate::policy::Policy {
            models,
            ..Default::default()
        };
        policy.sync_private_local();
        policy.safety
    }

    fn route_p(
        labels: Labels,
        prefs: ModelPolicy,
        cloud_allowed: bool,
        previous: Option<Location>,
    ) -> Result<Location, String> {
        route(labels, prefs, &sf(prefs), cloud_allowed, previous)
    }

    fn allow() -> Verdict {
        Verdict {
            decision: Decision::Allow,
            reason: "règle".into(),
        }
    }

    const P: Labels = Labels {
        private: true,
        untrusted: false,
    };
    const U: Labels = Labels {
        private: false,
        untrusted: true,
    };
    const PU: Labels = Labels {
        private: true,
        untrusted: true,
    };

    #[test]
    fn default_sources() {
        let rules = LabelRules::default();
        assert_eq!(rules.of_path("~/Documents/a.md"), P);
        assert_eq!(rules.of_path("~/Downloads/a.pdf"), PU);
        assert_eq!(rules.of_path("~/DownloadsX/a.pdf"), P);
    }

    /// Écrire seulement n'étiquette pas la tâche ; lire, déplacer, oui.
    #[test]
    fn a_write_alone_does_not_label_the_task() {
        let rules = LabelRules::default();
        let cap = |s: &str| s.parse::<Capability>().unwrap();
        let (l, _) = rules.of_call(&[cap("fs:~/Documents/Docs/a.md:write")]);
        assert_eq!(l, Labels::default());
        let (l, _) = rules.of_call(&[cap("fs:~/Downloads/x:write")]);
        assert_eq!(l, Labels::default());
        let (l, _) = rules.of_call(&[cap("fs:~/Documents:read")]);
        assert_eq!(l, P);
        let (l, source) = rules.of_call(&[
            cap("fs:~/Downloads/a.pdf:move"),
            cap("fs:~/Documents/PDF:write"),
        ]);
        assert_eq!(l, PU);
        assert_eq!(source.as_deref(), Some("~/Downloads/a.pdf"));
    }

    #[test]
    fn user_rules_most_precise_wins() {
        let rules = LabelRules::new(vec![
            LabelRule {
                scope: "fs:~/Documents/Public/Brouillons".into(),
                add: vec![Label::Private],
                remove: vec![],
            },
            LabelRule {
                scope: "fs:~/Documents/Public".into(),
                add: vec![],
                remove: vec![Label::Private],
            },
        ]);
        assert_eq!(rules.of_path("~/Documents/Public/a.md"), Labels::default());
        assert_eq!(rules.of_path("~/Documents/Public/Brouillons/a.md"), P);
        assert_eq!(rules.of_path("~/Documents/a.md"), P);
    }

    #[test]
    fn bad_scope_is_refused() {
        for scope in ["~/x", "fs:/etc", "fs:~/../x", "net:~/x"] {
            let rule = LabelRule {
                scope: scope.into(),
                add: vec![],
                remove: vec![],
            };
            assert!(check_rules(std::slice::from_ref(&rule)).is_err(), "{scope}");
            // Ignorée si elle arrive quand même.
            assert_eq!(LabelRules::new(vec![rule]).of_path("~/x"), P);
        }
    }

    #[test]
    fn written_files_keep_task_labels() {
        let mut rules = LabelRules::new(vec![LabelRule {
            scope: "fs:~/Public".into(),
            add: vec![],
            remove: vec![Label::Private],
        }]);
        rules.stamp("~/Public/copie.txt", PU);
        assert_eq!(rules.of_path("~/Public/copie.txt"), PU);
        assert_eq!(rules.of_path("~/Public/autre.txt"), Labels::default());
    }

    #[test]
    fn of_call_names_the_untrusted_source() {
        let rules = LabelRules::default();
        let (labels, source) = rules.of_call(&[
            cap("fs:~/Documents:write"),
            cap("fs:~/Downloads/a.pdf:move"),
        ]);
        assert_eq!(labels, PU);
        assert_eq!(source.as_deref(), Some("~/Downloads/a.pdf"));
    }

    #[test]
    fn rule_2_untrusted_writes_ask() {
        let v = harden(
            U,
            Some("~/Downloads/a.pdf"),
            &cap("fs:~/Documents:write"),
            allow(),
            &Safety::default(),
        );
        assert_eq!(v.decision, Decision::Ask);
        assert!(v.reason.contains("~/Downloads/a.pdf"));
        let v = harden(
            U,
            None,
            &cap("fs:~/Documents:read"),
            allow(),
            &Safety::default(),
        );
        assert_eq!(v.decision, Decision::Allow);
    }

    #[test]
    fn rule_3_untrusted_delete_exec_delegate_denied() {
        for c in ["fs:~/Downloads:delete", "exec:*:exec", "agent:*:delegate"] {
            assert_eq!(
                harden(U, None, &cap(c), allow(), &Safety::default()).decision,
                Decision::Deny,
                "{c}"
            );
        }
    }

    #[test]
    fn rules_1_and_4_external() {
        let cloud = cap("model:cloud:invoke");
        assert_eq!(
            harden(P, None, &cloud, allow(), &Safety::default()).decision,
            Decision::Ask
        );
        assert_eq!(
            harden(PU, None, &cloud, allow(), &Safety::default()).decision,
            Decision::Deny
        );
        assert_eq!(
            harden(
                PU,
                None,
                &cap("net:example.org:send"),
                allow(),
                &Safety::default()
            )
            .decision,
            Decision::Deny
        );
        assert_eq!(
            harden(Labels::default(), None, &cloud, allow(), &Safety::default()).decision,
            Decision::Allow
        );
        // Un modèle local n'est pas une sortie.
        assert_eq!(
            harden(
                PU,
                None,
                &cap("model:local:invoke"),
                allow(),
                &Safety::default()
            )
            .decision,
            Decision::Allow
        );
    }

    #[test]
    fn hardening_never_loosens() {
        let deny = Verdict {
            decision: Decision::Deny,
            reason: "manifeste".into(),
        };
        let v = harden(
            U,
            None,
            &cap("fs:~/Documents:write"),
            deny.clone(),
            &Safety::default(),
        );
        assert_eq!(v, deny);
    }

    #[test]
    fn routing_table() {
        let cloud = ModelPolicy {
            prefer: Location::Cloud,
            local: true,
            private_local: true,
        };
        let none = Labels::default();
        // Préférence locale (défaut) : local.
        assert_eq!(
            route_p(none, ModelPolicy::default(), true, None),
            Ok(Location::Local)
        );
        // Nuage préféré et permis.
        assert_eq!(route_p(none, cloud, true, None), Ok(Location::Cloud));
        assert_eq!(route_p(U, cloud, true, None), Ok(Location::Cloud));
        // Pas déclaré ou pas permis : local.
        assert_eq!(route_p(none, cloud, false, None), Ok(Location::Local));
        // Privé : local.
        assert_eq!(
            route_p(P, cloud, true, Some(Location::Cloud)),
            Ok(Location::Local)
        );
        // Une fois en local, la tâche y reste.
        assert_eq!(
            route_p(none, cloud, true, Some(Location::Local)),
            Ok(Location::Local)
        );
        // Sans modèle local.
        let no_local = ModelPolicy {
            prefer: Location::Local,
            local: false,
            private_local: true,
        };
        assert_eq!(route_p(none, no_local, true, None), Ok(Location::Cloud));
        assert!(
            route_p(P, no_local, true, None)
                .unwrap_err()
                .contains("relabel_task")
        );
        assert!(
            route_p(PU, no_local, true, None)
                .unwrap_err()
                .contains("denied")
        );
        assert!(route_p(P, no_local, false, None).is_err());
        // Sans modèle local ni droit au nuage : refusé, jamais « local »
        // (le modèle simulé de la démo répondait à la place de Gemini).
        assert!(
            route_p(none, no_local, false, None)
                .unwrap_err()
                .contains("no local model")
        );
        // L'utilisateur laisse les tâches privées aller dans le nuage.
        let free = ModelPolicy {
            private_local: false,
            ..cloud
        };
        assert_eq!(route_p(P, free, true, None), Ok(Location::Cloud));
        assert_eq!(
            route_p(
                P,
                ModelPolicy {
                    local: false,
                    ..free
                },
                true,
                None
            ),
            Ok(Location::Cloud)
        );
        // Le nuage non permis pour la tâche (non fiable : « demander ») : local.
        assert_eq!(route_p(P, free, false, None), Ok(Location::Local));
        // Privée et non fiable : rien ne sort, réglage ou pas.
        assert_eq!(for_models(PU, &sf(free)), PU);
        assert_eq!(route_p(PU, free, true, None), Ok(Location::Local));
        assert!(
            route_p(
                PU,
                ModelPolicy {
                    local: false,
                    ..free
                },
                true,
                None
            )
            .unwrap_err()
            .contains("denied")
        );
    }
}
