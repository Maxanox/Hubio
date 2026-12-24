//! Settings › Safety : ce que déclenchent les étiquettes et les défauts par
//! action, réglables case par case (décision 45, `docs/securite.md`).
//!
//! Les étiquettes `private` / `untrusted` restent toujours calculées,
//! montrées et auditées (module [`crate::labels`]) ; seuls leurs **effets**
//! se règlent ici. Trois profils tout prêts placent le curseur contrôle ↔
//! tranquillité :
//!
//! - **Strict** : plus de demandes, rien de privé ou de non fiable dans le
//!   nuage ;
//! - **Balanced** (défaut d'une installation neuve) : le comportement
//!   historique de Hubio, case par case (règles 1 à 4 des étiquettes,
//!   défauts de `policy.rs`, routage des modèles) ;
//! - **Open** : tout permis, dans le nuage aussi. Ses cases **rouges**
//!   (celles où un contenu piégé pourrait prendre la main) ne s'appliquent
//!   qu'une fois levées par l'utilisateur (`lift_red`), avec confirmation.
//!
//! Changer une case fait passer en « Custom » (des `overrides` par-dessus le
//! profil). Un agent ne change jamais ces réglages : seule l'interface de
//! l'utilisateur appelle `set_safety`.

use std::collections::BTreeMap;

use hubio_manifest::Capability;
use serde::{Deserialize, Serialize};

use crate::policy::Decision;

/// Un profil tout prêt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    Strict,
    #[default]
    Balanced,
    Open,
}

impl Profile {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "strict" => Some(Self::Strict),
            "balanced" => Some(Self::Balanced),
            "open" => Some(Self::Open),
            _ => None,
        }
    }
}

/// La valeur d'une case. Chaque case n'accepte que certaines valeurs
/// ([`Cell::choices`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Allow,
    Ask,
    Deny,
    /// Modèle : dans le nuage, même avec cette étiquette.
    Cloud,
    /// Modèle : le local s'il existe, sinon le nuage.
    LocalFirst,
    /// Modèle : le local seulement ; sans modèle local, la carte « Send this
    /// task to the cloud model » pour une tâche privée, un refus sinon.
    LocalOnly,
    /// Plafond de dépense atteint : le modèle local s'il existe, sinon arrêt.
    SwitchToLocal,
    /// Plafond de dépense atteint (ou quota, hors ligne) : arrêt.
    Stop,
    /// Quota du fournisseur ou nuage injoignable : réessayer plus tard
    /// (quelques essais espacés), sans changer de modèle.
    Wait,
}

impl Choice {
    pub fn as_str(self) -> &'static str {
        match self {
            Choice::Allow => "allow",
            Choice::Ask => "ask",
            Choice::Deny => "deny",
            Choice::Cloud => "cloud",
            Choice::LocalFirst => "local_first",
            Choice::LocalOnly => "local_only",
            Choice::SwitchToLocal => "switch_to_local",
            Choice::Stop => "stop",
            Choice::Wait => "wait",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        serde_json::from_value(serde_json::Value::String(s.into())).ok()
    }

    /// La décision d'une case d'action.
    pub fn decision(self) -> Decision {
        match self {
            Choice::Allow => Decision::Allow,
            Choice::Ask => Decision::Ask,
            _ => Decision::Deny,
        }
    }
}

macro_rules! cells {
    ($( $v:ident = $id:literal ),* $(,)?) => {
        /// Une case du tableau. L'identifiant (`untrusted.write`…) est celui
        /// des `overrides`, de l'audit et des raisons affichées.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Cell { $($v),* }

        impl Cell {
            pub const ALL: &'static [Cell] = &[$(Cell::$v),*];

            pub fn id(self) -> &'static str {
                match self { $(Cell::$v => $id),* }
            }

            pub fn parse(s: &str) -> Option<Self> {
                match s { $($id => Some(Cell::$v),)* _ => None }
            }
        }
    };
}

cells! {
    // Ce que les agents font seuls (sans étiquette).
    BaseWrite = "base.write",
    // A new doc or table, in its own folder: nothing is replaced.
    BaseNewDocs = "base.new_docs",
    BaseDelete = "base.delete",
    BaseShell = "base.shell",
    BaseDelegate = "base.delegate",
    BaseApps = "base.apps",
    BaseHubs = "base.hubs",
    // Hubio writes from one hub's conversation to another's.
    BaseHubMessages = "base.hub_messages",
    BaseAgents = "base.agents",
    BaseNetwork = "base.network",
    // Tâche qui a lu du contenu non fiable.
    UntrustedWrite = "untrusted.write",
    UntrustedShell = "untrusted.shell",
    UntrustedDestructive = "untrusted.destructive",
    UntrustedAgents = "untrusted.agents",
    UntrustedNetwork = "untrusted.network",
    UntrustedUndo = "untrusted.undo",
    // Hubio lit lui-même un contenu non fiable (un doc écrit par un
    // agent, un téléchargement, un thread qui a lu le Web).
    UntrustedHubioRead = "untrusted.hubio_read",
    // Sorties de la machine d'une tâche privée.
    PrivateNetwork = "private.network",
    BothNetwork = "both.network",
    // Où tourne le modèle.
    ModelPrivate = "model.private",
    ModelUntrusted = "model.untrusted",
    ModelBoth = "model.both",
    ModelSpendCap = "model.spend_cap",
    ModelQuota = "model.quota",
    ModelOffline = "model.offline",
}

use Choice::*;

impl Cell {
    /// Les valeurs permises, de la plus sûre à la plus ouverte.
    pub fn choices(self) -> &'static [Choice] {
        match self {
            Cell::ModelPrivate => &[LocalOnly, Cloud],
            Cell::ModelUntrusted => &[LocalOnly, LocalFirst, Cloud],
            Cell::ModelBoth => &[Deny, LocalOnly, Cloud],
            Cell::ModelSpendCap => &[Stop, SwitchToLocal],
            Cell::ModelQuota | Cell::ModelOffline => &[Wait, SwitchToLocal, Stop],
            Cell::UntrustedHubioRead => &[Deny, Allow],
            _ => &[Deny, Ask, Allow],
        }
    }

    /// La valeur de chaque profil, rouges comprises pour Open.
    pub fn profile_value(self, profile: Profile) -> Choice {
        let [strict, balanced, open] = match self {
            Cell::BaseWrite => [Ask, Ask, Allow],
            Cell::BaseNewDocs => [Ask, Allow, Allow],
            Cell::BaseDelete => [Deny, Deny, Allow],
            Cell::BaseShell => [Deny, Ask, Allow],
            Cell::BaseDelegate => [Ask, Allow, Allow],
            Cell::BaseApps => [Ask, Allow, Allow],
            Cell::BaseHubs => [Ask, Ask, Allow],
            Cell::BaseHubMessages => [Ask, Ask, Allow],
            Cell::BaseAgents => [Ask, Ask, Allow],
            Cell::BaseNetwork => [Deny, Ask, Allow],
            Cell::UntrustedWrite => [Ask, Ask, Allow],
            Cell::UntrustedShell => [Deny, Ask, Allow],
            Cell::UntrustedDestructive => [Deny, Deny, Allow],
            Cell::UntrustedAgents => [Deny, Ask, Allow],
            Cell::UntrustedNetwork => [Deny, Ask, Allow],
            Cell::UntrustedUndo => [Ask, Ask, Allow],
            // Lire ne relâche rien : la tâche de Hubio prend l'étiquette et
            // la règle 3 lui retire la délégation pour le reste du tour.
            // Strict garde la lecture pour un thread.
            Cell::UntrustedHubioRead => [Deny, Allow, Allow],
            Cell::PrivateNetwork => [Deny, Ask, Allow],
            Cell::BothNetwork => [Deny, Deny, Allow],
            Cell::ModelPrivate => [LocalOnly, LocalOnly, Cloud],
            Cell::ModelUntrusted => [LocalOnly, LocalFirst, Cloud],
            Cell::ModelBoth => [Deny, LocalOnly, Cloud],
            // Open ne passe jamais au modèle local de lui-même (Maxence,
            // 2026-12-16 : « jamais le local » dans ses essais).
            Cell::ModelSpendCap => [Stop, SwitchToLocal, Stop],
            Cell::ModelQuota => [SwitchToLocal, Wait, Wait],
            Cell::ModelOffline => [SwitchToLocal, Wait, Wait],
        };
        match profile {
            Profile::Strict => strict,
            Profile::Balanced => balanced,
            Profile::Open => open,
        }
    }

    /// Une case qui relâche ce qu'un contenu non fiable peut faire : plus
    /// ouverte que Balanced, elle est rouge (prise de contrôle possible).
    fn red_capable(self) -> bool {
        matches!(
            self,
            Cell::UntrustedWrite
                | Cell::UntrustedShell
                | Cell::UntrustedDestructive
                | Cell::UntrustedAgents
                | Cell::UntrustedNetwork
                | Cell::BothNetwork
        )
    }

    /// Ce qu'on risque, en une ligne, pour la confirmation d'une case rouge.
    pub fn risk(self) -> &'static str {
        match self {
            Cell::UntrustedWrite => {
                "Content you didn't write could make an agent change your files without asking."
            }
            Cell::UntrustedShell => {
                "Content you didn't write could make an agent run commands without asking."
            }
            Cell::UntrustedDestructive => {
                "Content you didn't write could make an agent delete things or start threads."
            }
            Cell::UntrustedAgents => {
                "Content you didn't write could create agents or install components that stay."
            }
            Cell::UntrustedNetwork => "Content you didn't write could make an agent send data out.",
            Cell::BothNetwork => {
                "A task that read your private files and untrusted content could send them out."
            }
            Cell::ModelBoth => {
                "Untrusted content would see your private files and could act on them."
            }
            _ => "",
        }
    }
}

/// Rang d'une valeur dans [`Cell::choices`] : plus grand = plus ouvert.
fn openness(cell: Cell, choice: Choice) -> usize {
    cell.choices()
        .iter()
        .position(|c| *c == choice)
        .unwrap_or(0)
}

/// Couleur d'une case : rouge (prise de contrôle) ou ambre (vie privée).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Color {
    Red,
    Amber,
}

/// Les réglages de sécurité de l'utilisateur (`safety` de
/// `<state>/settings.json`, ou `[safety]` de `policy.toml`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Safety {
    pub profile: Profile,
    /// Open : les cases rouges du profil s'appliquent (confirmé par
    /// l'utilisateur). Sinon elles gardent la valeur de Balanced.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub lift_red: bool,
    /// Les cases changées à la main, par identifiant (`Custom`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub overrides: BTreeMap<String, Choice>,
}

impl Safety {
    /// Vérifie les identifiants et les valeurs des `overrides`.
    pub fn check(&self) -> anyhow::Result<()> {
        for (id, choice) in &self.overrides {
            let cell = Cell::parse(id).ok_or_else(|| anyhow::anyhow!("unknown setting “{id}”"))?;
            anyhow::ensure!(
                cell.choices().contains(choice),
                "“{}” is not a value for {id}",
                choice.as_str()
            );
        }
        Ok(())
    }

    /// La valeur du profil pour une case, avant les `overrides`.
    pub fn profile_value(&self, cell: Cell) -> Choice {
        let value = cell.profile_value(self.profile);
        if cell.red_capable()
            && !self.lift_red
            && openness(cell, value) > openness(cell, cell.profile_value(Profile::Balanced))
        {
            cell.profile_value(Profile::Balanced)
        } else {
            value
        }
    }

    /// La valeur effective d'une case.
    pub fn get(&self, cell: Cell) -> Choice {
        self.overrides
            .get(cell.id())
            .copied()
            .filter(|c| cell.choices().contains(c))
            .unwrap_or_else(|| self.profile_value(cell))
    }

    pub fn decision(&self, cell: Cell) -> Decision {
        self.get(cell).decision()
    }

    pub fn is_custom(&self) -> bool {
        self.overrides
            .iter()
            .any(|(id, c)| Cell::parse(id).is_some_and(|cell| self.profile_value(cell) != *c))
    }

    /// Une sortie d'une tâche non fiable est-elle permise sans demande ?
    fn untrusted_exit_open(&self) -> bool {
        [
            Cell::UntrustedWrite,
            Cell::UntrustedShell,
            Cell::UntrustedDestructive,
            Cell::UntrustedAgents,
            Cell::UntrustedNetwork,
            Cell::BothNetwork,
        ]
        .iter()
        .any(|c| self.get(*c) == Allow)
    }

    pub fn color(&self, cell: Cell) -> Option<Color> {
        let value = self.get(cell);
        let balanced = cell.profile_value(Profile::Balanced);
        if cell.red_capable() {
            return (openness(cell, value) > openness(cell, balanced)).then_some(Color::Red);
        }
        match (cell, value) {
            // Une tâche privée qui a lu du non fiable, dans le nuage : la vie
            // privée seulement, tant qu'aucune sortie d'une tâche non fiable
            // n'est ouverte ; sinon le contenu piégé voit tes données et agit.
            (Cell::ModelBoth, Cloud) if self.untrusted_exit_open() => Some(Color::Red),
            (Cell::ModelBoth | Cell::ModelPrivate, Cloud) | (Cell::PrivateNetwork, Allow) => {
                Some(Color::Amber)
            }
            _ => None,
        }
    }

    /// Les cases rouges de `next` qui ne l'étaient pas dans `self`, ou qui
    /// s'ouvrent davantage : celles qu'il faut confirmer.
    pub fn newly_red(&self, next: &Safety) -> Vec<Cell> {
        next.red()
            .into_iter()
            .filter(|c| {
                self.color(*c) != Some(Color::Red)
                    || openness(*c, next.get(*c)) > openness(*c, self.get(*c))
            })
            .collect()
    }

    /// Garde les cases valides des `overrides` et rend les autres : un
    /// fichier abîmé ne fait pas perdre tout le réglage.
    pub fn sanitize(&mut self) -> Vec<String> {
        let mut bad = Vec::new();
        self.overrides.retain(|id, c| {
            let ok = Cell::parse(id).is_some_and(|cell| cell.choices().contains(c));
            if !ok {
                bad.push(id.clone());
            }
            ok
        });
        if self.profile != Profile::Open {
            self.lift_red = false;
        }
        bad
    }

    /// Les cases rouges de ces réglages.
    pub fn red(&self) -> Vec<Cell> {
        Cell::ALL
            .iter()
            .copied()
            .filter(|c| self.color(*c) == Some(Color::Red))
            .collect()
    }

    /// Les cases qui deviendraient rouges si l'utilisateur levait les
    /// rouges du profil (Open).
    pub fn red_candidates(&self) -> Vec<Cell> {
        let lifted = Safety {
            lift_red: true,
            ..self.clone()
        };
        let now = self.red();
        lifted
            .red()
            .into_iter()
            .filter(|c| !now.contains(c))
            .collect()
    }

    /// La raison affichée d'une décision prise par une case.
    pub fn cite(cell: Cell) -> String {
        format!("Settings › Safety › {}", cell.id())
    }
}

/// Les cases de base : ce que les agents font sans étiquette. `None` : le
/// défaut fixe de [`crate::policy::default_for`] s'applique.
pub fn base_cell(capability: &Capability) -> Option<Cell> {
    let (kind, action) = (capability.kind(), capability.action());
    let read = matches!(action, "read" | "list" | "open");
    match kind {
        "agent" => Some(Cell::BaseAgents),
        "component" if action != "list" => Some(Cell::BaseAgents),
        "hub" if matches!(action, "create" | "update" | "attach") => Some(Cell::BaseHubs),
        "hub" if action == "message" => Some(Cell::BaseHubMessages),
        "task" if action == "delegate" => Some(Cell::BaseDelegate),
        "app" if action == "create" => Some(Cell::BaseApps),
        "shell" if action == "run" => Some(Cell::BaseShell),
        "net" if !read && !matches!(action, "delete" | "exec") => Some(Cell::BaseNetwork),
        "fs" if action == "delete" => Some(Cell::BaseDelete),
        "fs" if !read && action != "exec" => Some(Cell::BaseWrite),
        _ => None,
    }
}

/// La case qui durcit une action d'une tâche non fiable (hors sorties de la
/// machine et lectures).
pub fn untrusted_cell(capability: &Capability) -> Cell {
    let (kind, action) = (capability.kind(), capability.action());
    // A message to another hub starts work there: the same rule as a thread.
    if matches!(action, "delete" | "exec" | "delegate" | "message") {
        Cell::UntrustedDestructive
    } else if kind == "shell" {
        Cell::UntrustedShell
    } else if matches!(kind, "agent" | "component") {
        Cell::UntrustedAgents
    } else if kind == "task" && action == "undo" {
        Cell::UntrustedUndo
    } else if kind == "net" {
        Cell::UntrustedNetwork
    } else {
        Cell::UntrustedWrite
    }
}

/// Ce que l'interface affiche : chaque case, sa valeur, celle du profil,
/// celle de Balanced, ses choix et sa couleur.
pub fn describe(safety: &Safety) -> serde_json::Value {
    let cells: Vec<_> = Cell::ALL
        .iter()
        .map(|c| {
            serde_json::json!({
                "id": c.id(),
                "value": safety.get(*c),
                "profile_value": safety.profile_value(*c),
                "balanced": c.profile_value(Profile::Balanced),
                "choices": c.choices(),
                "color": safety.color(*c),
                "risk": (!c.risk().is_empty()).then(|| c.risk()),
            })
        })
        .collect();
    let candidates: Vec<_> = safety
        .red_candidates()
        .iter()
        .map(|c| serde_json::json!({"id": c.id(), "risk": c.risk()}))
        .collect();
    serde_json::json!({
        "profile": safety.profile,
        "custom": safety.is_custom(),
        "lift_red": safety.lift_red,
        "overrides": safety.overrides,
        "cells": cells,
        "red_candidates": candidates,
    })
}

/// Une demande de changement (`set_safety`), avant validation.
#[derive(Debug, Clone, Default)]
pub struct Change {
    pub profile: Option<String>,
    pub lift_red: Option<bool>,
    /// `None` retire la case des `overrides` (retour à la valeur du profil).
    pub overrides: BTreeMap<String, Option<String>>,
}

impl Change {
    /// Les réglages après ce changement. Choisir un profil efface les cases
    /// changées à la main ; `lift_red` repart de non, sauf s'il est donné.
    pub fn apply(&self, current: &Safety) -> anyhow::Result<Safety> {
        let mut next = current.clone();
        if let Some(profile) = &self.profile {
            next.profile = Profile::parse(profile)
                .ok_or_else(|| anyhow::anyhow!("unknown profile “{profile}”"))?;
            next.overrides.clear();
            next.lift_red = false;
        }
        if let Some(lift) = self.lift_red {
            next.lift_red = lift && next.profile == Profile::Open;
        }
        for (id, value) in &self.overrides {
            let cell = Cell::parse(id).ok_or_else(|| anyhow::anyhow!("unknown setting “{id}”"))?;
            match value {
                None => {
                    next.overrides.remove(id);
                }
                Some(v) => {
                    let choice = Choice::parse(v)
                        .filter(|c| cell.choices().contains(c))
                        .ok_or_else(|| anyhow::anyhow!("“{v}” is not a value for {id}"))?;
                    if choice == next.profile_value(cell) {
                        next.overrides.remove(id);
                    } else {
                        next.overrides.insert(id.clone(), choice);
                    }
                }
            }
        }
        // Une case laissée à la valeur du profil n'est plus une exception.
        let base = Safety {
            overrides: BTreeMap::new(),
            ..next.clone()
        };
        next.overrides
            .retain(|id, c| Cell::parse(id).is_some_and(|cell| base.profile_value(cell) != *c));
        Ok(next)
    }
}

/// Les exceptions et les sources d'étiquettes réglées dans Settings ›
/// Safety (clé `exceptions` de `settings.json`). Elles s'ajoutent aux
/// `[[rule]]` et `[[label]]` de `policy.toml`, que l'interface montre
/// verrouillées.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Exceptions {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<crate::policy::Rule>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<crate::labels::LabelRule>,
    /// Les sources qui gardent une tâche sur le modèle local (S4).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub model_sources: Vec<ModelSource>,
}

/// Une source qui fait passer une tâche au modèle local : le hub où elle
/// est (`hub:<id>`), l'agent qui la fait (`agent:<id>`). `local_only` :
/// jamais le nuage (sans modèle local, l'appel est refusé) ; `local_first` :
/// le local s'il existe. Pour un dossier, on le marque `private` (sources
/// d'étiquettes) avec `model.private` à « local only » : l'étiquette suit
/// le contenu (fichiers écrits, suites d'un thread, mémoire), ce qu'une
/// source de modèle ne saurait pas faire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSource {
    pub scope: String,
    pub model: Choice,
}

impl ModelSource {
    /// Le genre et la cible : (`hub`, id), (`agent`, id).
    pub fn target(&self) -> Option<(&str, &str)> {
        let (kind, rest) = self.scope.split_once(':')?;
        let ok = matches!(kind, "hub" | "agent")
            && !rest.trim().is_empty()
            && rest.len() <= 200
            && !rest.contains(':');
        ok.then_some((kind, rest))
    }
}

/// Le risque d'une source dont on retire `untrusted`.
pub const UNTRUSTED_REMOVED_RISK: &str = "Content in this folder would no longer count as untrusted: a trap there could make agents act without the usual checks.";

impl Exceptions {
    /// Vérifie ce que l'interface envoie : une source d'étiquettes vise un
    /// dossier sous `~` (jamais `~` entier : dossier par dossier), ajoute ou
    /// retire au moins une étiquette, jamais la même des deux côtés, et
    /// n'apparaît qu'une fois ; une exception n'apparaît qu'une fois.
    pub fn check(&self) -> anyhow::Result<()> {
        let mut scopes = std::collections::BTreeSet::new();
        for l in &self.labels {
            l.check()?;
            let path = l.path().unwrap_or_default().trim_end_matches('/');
            anyhow::ensure!(
                path != "~" && !path.split('/').any(|s| s.is_empty() || s == "."),
                "a label source is set folder by folder (~/folder), not on the whole home folder"
            );
            anyhow::ensure!(
                !l.add.is_empty() || !l.remove.is_empty(),
                "the label source {} adds or removes nothing",
                l.scope
            );
            anyhow::ensure!(
                !l.add.iter().any(|a| l.remove.contains(a)),
                "the label source {} adds and removes the same label",
                l.scope
            );
            anyhow::ensure!(
                scopes.insert(l.path().unwrap_or_default().trim_end_matches('/')),
                "the folder {} has two label sources",
                l.scope
            );
        }
        let mut sources = std::collections::BTreeSet::new();
        for m in &self.model_sources {
            let (kind, target) = m.target().ok_or_else(|| {
                anyhow::anyhow!(
                    "invalid model source “{}” (expected hub:<id> or agent:<id>; for a folder, mark it private in Label sources)",
                    m.scope
                )
            })?;
            anyhow::ensure!(
                matches!(m.model, Choice::LocalOnly | Choice::LocalFirst),
                "a model source is “local_only” or “local_first”"
            );
            anyhow::ensure!(
                sources.insert((kind.to_owned(), target.to_owned())),
                "the model source {} is there twice",
                m.scope
            );
        }
        let mut seen = std::collections::BTreeSet::new();
        for r in &self.rules {
            // Ce que le cœur redemande toujours (rattacher à un hub, ranger
            // dans un hub pour un autre agent que Hubio, la mémoire) ne
            // devient pas silencieux par une exception.
            let c = &r.capability;
            let always_asked = c.kind() == "memory"
                || (c.kind() == "hub"
                    && (matches!(c.action(), "attach" | "*")
                        || (c.action() == "update"
                            && r.agent.as_deref() != Some(crate::components::NATIVE_AGENT))));
            anyhow::ensure!(
                !(always_asked && r.decision == crate::policy::Decision::Allow),
                "{} is asked each time: it can't be allowed by an exception",
                c
            );
            anyhow::ensure!(
                seen.insert((r.capability.to_string(), r.agent.clone())),
                "the exception {} is there twice",
                r.capability
            );
            if let Some(agent) = &r.agent {
                anyhow::ensure!(
                    !agent.trim().is_empty() && agent.len() <= 200,
                    "invalid agent for the exception {}",
                    r.capability
                );
            }
        }
        Ok(())
    }

    /// Garde ce qui est valide (un fichier abîmé ne fait pas tout perdre)
    /// et rend la description de ce qui a été écarté.
    pub fn sanitize(&mut self) -> Vec<String> {
        let mut bad = Vec::new();
        let mut kept = Exceptions::default();
        for l in std::mem::take(&mut self.labels) {
            let mut next = kept.clone();
            next.labels.push(l.clone());
            if next.check().is_ok() {
                kept = next;
            } else {
                bad.push(format!("label source {}", l.scope));
            }
        }
        for m in std::mem::take(&mut self.model_sources) {
            let mut next = kept.clone();
            next.model_sources.push(m.clone());
            if next.check().is_ok() {
                kept = next;
            } else {
                bad.push(format!("model source {}", m.scope));
            }
        }
        for r in std::mem::take(&mut self.rules) {
            let mut next = kept.clone();
            next.rules.push(r.clone());
            if next.check().is_ok() {
                kept = next;
            } else {
                bad.push(format!("exception {}", r.capability));
            }
        }
        *self = kept;
        bad
    }

    /// Couleur d'une source d'étiquettes : retirer `untrusted` est rouge
    /// (toutes les cases « non fiable » s'éteignent pour ce dossier),
    /// retirer `private` est ambre (le contenu peut partir chez le
    /// fournisseur ou sur le réseau comme le reste).
    pub fn label_color(rule: &crate::labels::LabelRule) -> Option<Color> {
        use crate::labels::Label;
        if rule.remove.contains(&Label::Untrusted) {
            Some(Color::Red)
        } else if rule.remove.contains(&Label::Private) {
            Some(Color::Amber)
        } else {
            None
        }
    }

    /// Les sources de `next` qui retirent `untrusted` d'un dossier où
    /// `self` ne le retirait pas : à confirmer.
    pub fn newly_red(&self, next: &Exceptions) -> Vec<String> {
        let red = |e: &Exceptions| -> std::collections::BTreeSet<String> {
            e.labels
                .iter()
                .filter(|l| Self::label_color(l) == Some(Color::Red))
                .filter_map(|l| l.path().map(|p| p.trim_end_matches('/').to_owned()))
                .collect()
        };
        let before = red(self);
        red(next)
            .into_iter()
            .filter(|p| !before.contains(p))
            .collect()
    }
}

/// Ce que l'interface affiche des exceptions et des sources d'étiquettes :
/// celles du système et de `policy.toml` verrouillées, celles de Settings ›
/// Safety modifiables (`origin` : `system`, `policy.toml`, `settings`).
pub fn describe_exceptions(
    locked_rules: &[crate::policy::Rule],
    locked_labels: &[crate::labels::LabelRule],
    mine: &Exceptions,
) -> serde_json::Value {
    let rule = |r: &crate::policy::Rule, origin: &str| {
        serde_json::json!({
            "capability": r.capability.to_string(),
            "decision": r.decision,
            "agent": r.agent,
            "origin": origin,
        })
    };
    let label = |l: &crate::labels::LabelRule, origin: &str| {
        serde_json::json!({
            "scope": l.scope,
            "path": l.path(),
            "add": l.add,
            "remove": l.remove,
            "origin": origin,
            "color": Exceptions::label_color(l),
        })
    };
    let rules: Vec<_> = locked_rules
        .iter()
        .map(|r| rule(r, "policy.toml"))
        .chain(mine.rules.iter().map(|r| rule(r, "settings")))
        .collect();
    let labels: Vec<_> = crate::labels::defaults()
        .iter()
        .map(|l| label(l, "system"))
        .chain(locked_labels.iter().map(|l| label(l, "policy.toml")))
        .chain(mine.labels.iter().map(|l| label(l, "settings")))
        .collect();
    serde_json::json!({ "rules": rules, "label_sources": labels, "model_sources": mine.model_sources })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cap(s: &str) -> Capability {
        s.parse().unwrap()
    }

    #[test]
    fn balanced_base_cells_match_the_fixed_defaults() {
        let safety = Safety::default();
        for c in [
            "fs:~/Documents:write",
            "fs:~/Documents:move",
            "fs:~/Documents:delete",
            "shell:sandbox:run",
            "task:*:delegate",
            "app:*:create",
            "hub:new:create",
            "hub:*:update",
            "hub:*:attach",
            "agent:new:create",
            "agent:*:delete",
            "component:x:install",
            "net:example.org:send",
        ] {
            let c = cap(c);
            let cell = base_cell(&c).expect("a base cell");
            assert_eq!(safety.decision(cell), crate::policy::default_for(&c), "{c}");
        }
        for c in ["fs:~/Documents:read", "model:local:invoke", "tool:*:invoke"] {
            assert_eq!(base_cell(&cap(c)), None, "{c}");
        }
    }

    #[test]
    fn open_keeps_red_cells_safe_until_lifted() {
        let open = Safety {
            profile: Profile::Open,
            ..Safety::default()
        };
        assert_eq!(open.get(Cell::BaseWrite), Allow);
        assert_eq!(open.get(Cell::UntrustedWrite), Ask);
        assert_eq!(open.get(Cell::BothNetwork), Deny);
        assert_eq!(open.get(Cell::ModelBoth), Cloud);
        assert_eq!(open.color(Cell::ModelBoth), Some(Color::Amber));
        assert!(open.red().is_empty());
        assert!(open.red_candidates().contains(&Cell::UntrustedDestructive));
        assert!(open.red_candidates().contains(&Cell::ModelBoth));

        let lifted = Safety {
            lift_red: true,
            ..open
        };
        assert_eq!(lifted.get(Cell::UntrustedDestructive), Allow);
        assert_eq!(lifted.color(Cell::ModelBoth), Some(Color::Red));
        assert!(lifted.red_candidates().is_empty());
    }

    #[test]
    fn choosing_a_profile_clears_overrides_and_values_equal_to_the_profile_vanish() {
        let mut change = Change::default();
        change
            .overrides
            .insert("base.write".into(), Some("allow".into()));
        let custom = change.apply(&Safety::default()).unwrap();
        assert!(custom.is_custom());
        assert_eq!(custom.get(Cell::BaseWrite), Allow);

        let mut back = Change::default();
        back.overrides
            .insert("base.write".into(), Some("ask".into()));
        assert!(!back.apply(&custom).unwrap().is_custom());

        let profile = Change {
            profile: Some("strict".into()),
            ..Change::default()
        };
        let strict = profile.apply(&custom).unwrap();
        assert!(strict.overrides.is_empty());
        assert_eq!(strict.get(Cell::BaseShell), Deny);
    }

    #[test]
    fn opening_an_already_red_cell_further_needs_confirmation() {
        let mut change = Change::default();
        change
            .overrides
            .insert("untrusted.destructive".into(), Some("ask".into()));
        let ask = change.apply(&Safety::default()).unwrap();
        assert_eq!(ask.color(Cell::UntrustedDestructive), Some(Color::Red));
        let mut change = Change::default();
        change
            .overrides
            .insert("untrusted.destructive".into(), Some("allow".into()));
        let allow = change.apply(&ask).unwrap();
        assert_eq!(ask.newly_red(&allow), vec![Cell::UntrustedDestructive]);
        // Refermer ne demande rien.
        assert!(allow.newly_red(&ask).is_empty());
    }

    #[test]
    fn the_strictest_cell_wins_for_a_private_untrusted_task() {
        use crate::labels::harden;
        use crate::policy::Verdict;
        let mut s = Safety::default();
        s.overrides.insert("both.network".into(), Allow);
        s.overrides.insert("untrusted.network".into(), Deny);
        let pu = crate::protocol::Labels {
            private: true,
            untrusted: true,
        };
        let allow = Verdict {
            decision: Decision::Allow,
            reason: "x".into(),
        };
        let v = harden(pu, None, &cap("net:example.org:send"), allow, &s);
        assert_eq!(v.decision, Decision::Deny);
    }

    #[test]
    fn a_damaged_file_keeps_the_valid_cells() {
        let mut s: Safety = serde_json::from_value(serde_json::json!({
            "profile": "strict",
            "overrides": {"base.write": "allow", "nope": "deny", "model.private": "ask"}
        }))
        .unwrap();
        let mut bad = s.sanitize();
        bad.sort();
        assert_eq!(bad, vec!["model.private", "nope"]);
        assert_eq!(s.profile, Profile::Strict);
        assert_eq!(s.get(Cell::BaseWrite), Allow);
    }

    #[test]
    fn bad_settings_are_refused() {
        let mut change = Change::default();
        change
            .overrides
            .insert("model.private".into(), Some("allow".into()));
        assert!(change.apply(&Safety::default()).is_err());
        let mut change = Change::default();
        change.overrides.insert("nope".into(), Some("allow".into()));
        assert!(change.apply(&Safety::default()).is_err());
        assert!(
            Change {
                profile: Some("yolo".into()),
                ..Change::default()
            }
            .apply(&Safety::default())
            .is_err()
        );
    }
}
