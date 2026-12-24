//! Les réglages de Hubio (page Réglages de l'interface).
//!
//! Deux sortes de réglages, deux gardiens :
//!
//! - **où tournent les modèles** ([`ModelPreferences`] : `prefer`, `local`)
//!   : le cœur les applique à chaque appel de modèle. Ils sont enregistrés
//!   dans `<state>/settings.json` (`hubiod --state`), qui passe devant
//!   `[models]` de `policy.toml` : c'est le dernier choix de l'utilisateur ;
//! - **le fournisseur dans le nuage** (fournisseur, modèle, clé d'API) :
//!   `hubio-modeld`, seul détenteur des clés et du réseau, les garde. Le
//!   cœur relaie la demande hors verrou ([`SettingsTicket`]) et ne garde
//!   pas la clé : ni en mémoire, ni au journal, ni à l'audit.
//!
//! Choisir `prefer = "cloud"` vaut accord pour `model:cloud:invoke` (voir
//! [`crate::policy::Policy::evaluate`]) ; les étiquettes s'appliquent
//! toujours après : une tâche `private` reste en local.

use std::path::{Path, PathBuf};
use std::time::Duration;

use hubio_protocol::model::{
    CloudStatus, CloudUpdate, History, InterfacePreferences, Limits, ModelPreferences,
    ModeldClient, ModeldRequest, WEB_ENGINES, WebSearchPreferences,
};
use hubio_protocol::shortcuts::{
    Combo, KEYS, Keymap, ShortcutAction, ShortcutOverrides, check_overrides,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::{Core, Step};
use crate::protocol::Response;
use crate::safety::{Cell, Safety};

/// Le fichier `<state>/settings.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Absent : `[models]` de `policy.toml`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub models: Option<ModelPreferences>,
    /// Absent : les défauts (aucun réglage d'interface changé).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interface: Option<InterfacePreferences>,
    /// Absent : les défauts de [`Limits`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limits: Option<Limits>,
    /// Absent : `hubiod --retention-days` (30 jours par défaut).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history: Option<History>,
    /// Absent : `[safety]` de `policy.toml` (Balanced par défaut).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub safety: Option<Safety>,
    /// Absent : aucune exception ni source d'étiquettes ajoutée dans
    /// Settings › Safety (celles de `policy.toml` restent).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exceptions: Option<crate::safety::Exceptions>,
    /// Absent : DuckDuckGo, avec les autres moteurs en repli.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub web: Option<WebSearchPreferences>,
    /// Absent : les raccourcis par défaut. Seulement les actions changées.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shortcuts: Option<ShortcutOverrides>,
    /// Absent : les défauts de Settings › Pulse.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pulse: Option<crate::pulse::PulsePrefs>,
    /// Settings › Appearance. Absent: the default look.
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::appearance::lenient"
    )]
    pub appearance: Option<crate::appearance::Kept>,
}

impl Settings {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => Ok(serde_json::from_str(&text)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// Comme [`Settings::load`], mais un fichier illisible (disque abîmé…)
    /// est signalé et remplacé par les défauts : le cœur doit démarrer quand
    /// même. The file is kept aside, and the safety level becomes Strict:
    /// what the user had chosen is unknown, so nothing gets looser or erased.
    pub fn load_or_default(path: &Path) -> Self {
        Self::load(path).unwrap_or_else(|e| {
            let strict = Self {
                safety: Some(Safety {
                    profile: crate::safety::Profile::Strict,
                    ..Safety::default()
                }),
                // Maybe the user kept everything: nothing gets erased.
                history: Some(History { keep_days: 0 }),
                ..Self::default()
            };
            let kept = serde_json::to_vec_pretty(&strict)
                .map_err(std::io::Error::from)
                .and_then(|bytes| crate::files::replace_unreadable(path, &bytes))
                .map_or_else(
                    |e| format!("not replaced ({e})"),
                    |aside| format!("kept in {}", aside.display()),
                );
            eprintln!(
                "hubiod: {} unreadable ({e}), {kept}: default settings, Strict safety",
                path.display()
            );
            strict
        })
    }

    /// Écrit le fichier d'un coup : temporaire synchronisé, puis renommé.
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        crate::files::write_atomic(path, &serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }
}

/// Un changement des exceptions ou des sources d'étiquettes
/// (`set_safety`) : chaque liste donnée remplace celle de Settings › Safety.
#[derive(Debug, Clone, Default)]
pub struct ExceptionsChange {
    pub rules: Option<Vec<crate::policy::Rule>>,
    pub labels: Option<Vec<crate::labels::LabelRule>>,
    pub model_sources: Option<Vec<crate::safety::ModelSource>>,
}

impl ExceptionsChange {
    pub fn parse(
        rules: Option<Value>,
        labels: Option<Value>,
        model_sources: Option<Value>,
    ) -> anyhow::Result<Self> {
        Ok(Self {
            rules: rules
                .map(serde_json::from_value)
                .transpose()
                .map_err(|e| anyhow::anyhow!("invalid exceptions: {e}"))?,
            labels: labels
                .map(serde_json::from_value)
                .transpose()
                .map_err(|e| anyhow::anyhow!("invalid label sources: {e}"))?,
            model_sources: model_sources
                .map(serde_json::from_value)
                .transpose()
                .map_err(|e| anyhow::anyhow!("invalid model sources: {e}"))?,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_none() && self.labels.is_none() && self.model_sources.is_none()
    }

    pub fn apply(
        &self,
        current: &crate::safety::Exceptions,
    ) -> anyhow::Result<crate::safety::Exceptions> {
        let mut next = current.clone();
        if let Some(rules) = &self.rules {
            next.rules = rules.clone();
        }
        if let Some(labels) = &self.labels {
            next.labels = labels.clone();
        }
        if let Some(sources) = &self.model_sources {
            next.model_sources = sources.clone();
        }
        next.check()?;
        Ok(next)
    }
}

/// Ce qu'on demande à `hubio-modeld`.
#[derive(Debug)]
enum Ask {
    Get,
    Set(CloudUpdate),
    Test,
}

/// Une demande de réglage pour `hubio-modeld`, à faire hors verrou.
#[derive(Debug)]
pub struct SettingsTicket {
    socket: PathBuf,
    ask: Ask,
}

/// Le résultat de [`SettingsTicket::run`].
pub struct SettingsOutcome(anyhow::Result<Value>);

impl SettingsTicket {
    /// Appelle `hubio-modeld`. Sans tenir le verrou du cœur.
    pub fn run(&self) -> SettingsOutcome {
        let (request, timeout) = match &self.ask {
            Ask::Get => (ModeldRequest::GetCloud, Duration::from_secs(5)),
            Ask::Set(update) => (
                ModeldRequest::SetCloud(update.clone()),
                Duration::from_secs(5),
            ),
            // modeld coupe lui-même à 20 s.
            Ask::Test => (ModeldRequest::TestCloud, Duration::from_secs(30)),
        };
        SettingsOutcome(ModeldClient::request::<Value>(
            &self.socket,
            &request,
            timeout,
        ))
    }
}

/// Settings › Shortcuts : les raccourcis effectifs (`bindings`, que le
/// shell applique), les actions avec leurs défauts, ce qui a changé, et ce
/// que l'éditeur doit savoir des combinaisons (refusées, déjà prises par
/// les apps) pour prévenir avant d'enregistrer.
fn shortcuts_reply(overrides: &ShortcutOverrides) -> Value {
    let keymap = Keymap::from_overrides(overrides);
    let actions: Vec<Value> = ShortcutAction::ALL
        .iter()
        .map(|a| {
            json!({
                "id": a.id(),
                "name": a.name(),
                "combos": keymap.bindings[a.id()],
                "on_a_page": a.on_a_page(),
                "defaults": a.defaults().iter().map(|c| c.parse::<Combo>().map(|c| c.to_string()).unwrap_or_default()).collect::<Vec<_>>(),
                "changed": overrides.contains_key(a.id()),
            })
        })
        .collect();
    // Les combinaisons usuelles à Ctrl et Ctrl+Shift, pour que l'éditeur
    // sache lesquelles sont refusées ou déjà prises, sans tout redemander.
    let mut notes = serde_json::Map::new();
    let keys = ('A'..='Z')
        .map(String::from)
        .chain(('0'..='9').map(String::from))
        .chain(KEYS.iter().map(|(k, _)| (*k).to_owned()))
        .chain((1..=12).map(|n| format!("F{n}")));
    for key in keys {
        for (ctrl, alt, shift, logo) in [
            (true, false, false, false),
            (true, false, true, false),
            (true, true, false, false),
            (false, true, false, false),
        ] {
            let Some(combo) = Combo::new(ctrl, alt, shift, logo, &key) else {
                continue;
            };
            if let Some(why) = combo.refused() {
                notes.insert(combo.to_string(), json!({"refused": why}));
            } else if let Some(why) = combo.warning() {
                notes.insert(combo.to_string(), json!({"warning": why}));
            }
        }
    }
    json!({ "bindings": keymap.bindings, "actions": actions, "notes": notes })
}

impl Core {
    /// Charge `<state>/settings.json` et l'applique. À appeler au démarrage.
    pub fn open_settings(&mut self, path: impl Into<PathBuf>) -> anyhow::Result<()> {
        let path = path.into();
        let damaged = Settings::load(&path).is_err();
        let settings = Settings::load_or_default(&path);
        if damaged {
            self.audit(
                "core",
                json!({"type": "settings_unreadable", "safety": "strict"}),
            )?;
        }
        if let Some(models) = settings.models {
            self.policy.models = models;
        }
        if let Some(interface) = settings.interface {
            self.interface = interface;
        }
        if let Some(kept) = settings.appearance {
            self.appearance = kept;
        }
        if let Some(limits) = settings.limits {
            self.limits = limits;
        }
        if let Some(history) = settings.history {
            self.history = history;
        }
        if let Some(shortcuts) = settings.shortcuts {
            match check_overrides(&shortcuts) {
                Ok(clean) => self.shortcuts = clean,
                Err(e) => eprintln!("hubiod: shortcuts ignored: {e}"),
            }
        }
        if let Some(pulse) = settings.pulse {
            match pulse.check() {
                Ok(()) => self.pulse_prefs = pulse,
                Err(e) => eprintln!("hubiod: Pulse settings ignored: {e:#}"),
            }
        }
        if let Some(web) = settings.web.filter(|w| w.check().is_ok()) {
            self.web.set(web);
        }
        if let Some(mut exceptions) = settings.exceptions {
            let bad = exceptions.sanitize();
            if !bad.is_empty() {
                eprintln!("hubiod: safety exceptions ignored: {}", bad.join(", "));
            }
            self.set_exceptions(exceptions);
        }
        match settings.safety {
            // Le dernier choix de l'utilisateur fait foi : `private_local`
            // suit la case, jamais l'inverse.
            Some(mut safety) => {
                let bad = safety.sanitize();
                if !bad.is_empty() {
                    eprintln!("hubiod: safety settings ignored: {}", bad.join(", "));
                }
                self.policy.safety = safety;
                self.policy.models.private_local =
                    self.policy.safety.get(Cell::ModelPrivate) == crate::safety::Choice::LocalOnly;
            }
            None => self.policy.sync_private_local(),
        }
        self.settings_path = Some(path);
        Ok(())
    }

    fn settings_ticket(&self, ask: Ask) -> Option<Step> {
        let socket = self.models.socket.clone()?;
        Some(Step::RunSettings(SettingsTicket { socket, ask }))
    }

    fn settings_reply(&self, cloud: Result<Value, String>) -> Response {
        let (cloud, cloud_error) = match cloud {
            Ok(v) => (v, None),
            Err(e) => (Value::Null, Some(e)),
        };
        Response::ok(json!({
            "models": self.policy.models,
            "interface": self.interface,
            "limits": self.limits,
            "limits_default": Limits::default(),
            "history": self.history,
            "web": self.web.get(),
            "web_engines": WEB_ENGINES
                .iter()
                .map(|(id, name, note)| json!({"id": id, "name": name, "note": note}))
                .collect::<Vec<_>>(),
            "web_available": self.broker.ctx.as_ref().is_some_and(|c| c.has_web()),
            "shortcuts": shortcuts_reply(&self.shortcuts),
            "saved": self.settings_path.is_some(),
            "cloud": cloud,
            "cloud_error": cloud_error,
        }))
    }

    pub(crate) fn get_settings(&self) -> Step {
        self.settings_ticket(Ask::Get).unwrap_or_else(|| {
            Step::Reply(self.settings_reply(Err("the core has no hubio-modeld".into())))
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn set_settings(
        &mut self,
        actor: &str,
        models: Option<ModelPreferences>,
        interface: Option<InterfacePreferences>,
        cloud: Option<CloudUpdate>,
        limits: Option<Limits>,
        history: Option<History>,
        web: Option<WebSearchPreferences>,
        shortcuts: Option<ShortcutOverrides>,
    ) -> anyhow::Result<Step> {
        if let Some(web) = &web {
            web.check().map_err(|e| anyhow::anyhow!(e))?;
        }
        if let Some(scale) = interface.and_then(|i| i.scale) {
            use hubio_protocol::model::{SCALE_MAX, SCALE_MIN};
            anyhow::ensure!(
                (SCALE_MIN..=SCALE_MAX).contains(&scale),
                "interface scale must be between {SCALE_MIN} and {SCALE_MAX} %"
            );
        }
        // Vérifiés avant tout changement : une erreur ne change rien.
        let shortcuts = shortcuts
            .map(|s| check_overrides(&s).map_err(|e| anyhow::anyhow!(e)))
            .transpose()?;
        if cloud.is_some() {
            anyhow::ensure!(
                self.models.socket.is_some(),
                "the core has no hubio-modeld: can't set up the cloud"
            );
        }
        if let Some(models) = models {
            // « Keep private tasks on this machine » est la case
            // model.private de Settings › Safety.
            if models.private_local != self.policy.models.private_local {
                let value = if models.private_local {
                    "local_only"
                } else {
                    "cloud"
                };
                let change = crate::safety::Change {
                    overrides: [(Cell::ModelPrivate.id().to_owned(), Some(value.to_owned()))]
                        .into(),
                    ..Default::default()
                };
                self.change_safety(actor, &change)?;
            }
            if let Some(path) = &self.settings_path {
                let mut settings = Settings::load_or_default(path);
                settings.models = Some(models);
                settings.save(path)?;
            }
            let before = self.policy.models;
            self.policy.models = models;
            self.policy.sync_private_local();
            if before != models {
                self.audit(
                    actor,
                    json!({"type": "settings_changed", "models": models, "before": before}),
                )?;
            }
        }
        // Un réglage d'affichage : gardé, pas audité (il ne change aucun droit).
        if let Some(interface) = interface {
            if let Some(path) = &self.settings_path {
                let mut settings = Settings::load_or_default(path);
                settings.interface = Some(interface);
                settings.save(path)?;
            }
            self.interface = interface;
        }
        // Les garde-fous des agents : gardés et audités (ils bornent ce que
        // les agents peuvent faire et dépenser).
        if let Some(limits) = limits {
            if let Some(path) = &self.settings_path {
                let mut settings = Settings::load_or_default(path);
                settings.limits = Some(limits);
                settings.save(path)?;
            }
            let before = self.limits;
            self.limits = limits;
            if before != limits {
                self.audit(
                    actor,
                    json!({"type": "limits_changed", "limits": limits, "before": before}),
                )?;
            }
        }
        // L'historique des conversations : gardé, audité, et appliqué tout
        // de suite (ce qui dépasse la nouvelle durée s'efface).
        if let Some(history) = history {
            if let Some(path) = &self.settings_path {
                let mut settings = Settings::load_or_default(path);
                settings.history = Some(history);
                settings.save(path)?;
            }
            let before = self.history;
            self.history = history;
            if before != history {
                self.journal.purge(history.retention())?;
                self.index.purge(history.retention())?;
                self.refresh_catalog_now();
                self.purge_moments(history.retention())?;
                self.audit(
                    actor,
                    json!({"type": "history_changed", "keep_days": history.keep_days, "before": before.keep_days}),
                )?;
            }
        }
        // Le moteur de recherche des agents : gardé et audité (les
        // recherches des agents partent chez lui).
        if let Some(mut web) = web {
            web.searxng = web.searxng.trim().to_owned();
            if let Some(path) = &self.settings_path {
                let mut settings = Settings::load_or_default(path);
                settings.web = Some(web.clone());
                settings.save(path)?;
            }
            let before = self.web.get();
            if before != web {
                self.web.set(web.clone());
                self.audit(
                    actor,
                    json!({"type": "web_search_changed", "engine": web.engine, "fallback": web.fallback, "searxng": !web.searxng.is_empty(), "before": before.engine}),
                )?;
            }
        }
        // Les raccourcis : gardés, pas audités (ils ne changent aucun droit).
        if let Some(shortcuts) = shortcuts {
            if let Some(path) = &self.settings_path {
                let mut settings = Settings::load_or_default(path);
                settings.shortcuts = (!shortcuts.is_empty()).then(|| shortcuts.clone());
                settings.save(path)?;
            }
            self.shortcuts = shortcuts;
        }
        Ok(match cloud {
            Some(update) => self
                .settings_ticket(Ask::Set(update))
                .expect("socket vérifiée plus haut"),
            None => self.get_settings(),
        })
    }

    pub(crate) fn get_safety(&self) -> Response {
        let mut v = crate::safety::describe(&self.policy.safety);
        let ex = crate::safety::describe_exceptions(
            &self.policy.rules,
            &self.policy.labels,
            &self.policy.exceptions,
        );
        v["rules"] = ex["rules"].clone();
        v["label_sources"] = ex["label_sources"].clone();
        v["model_sources"] = ex["model_sources"].clone();
        Response::ok(v)
    }

    /// Les exceptions et sources d'étiquettes de Settings › Safety entrent
    /// en vigueur (les étiquettes déjà sur une tâche restent : une tâche ne
    /// perd jamais une étiquette seule).
    pub(crate) fn set_exceptions(&mut self, exceptions: crate::safety::Exceptions) {
        self.policy.exceptions = exceptions;
        let all = self.policy.all_labels();
        self.labels.set_user(all);
    }

    /// Ajoute des exceptions (choix « Always » d'une carte), les enregistre
    /// et les audite. Une exception déjà là n'est pas doublée.
    pub(crate) fn add_exceptions(
        &mut self,
        actor: &str,
        rules: Vec<crate::policy::Rule>,
        request: u64,
    ) -> anyhow::Result<Vec<crate::policy::Rule>> {
        let mut next = self.policy.exceptions.clone();
        let mut added = Vec::new();
        for r in rules {
            if !next
                .rules
                .iter()
                .any(|x| x.capability == r.capability && x.agent == r.agent)
            {
                next.rules.push(r.clone());
                added.push(r);
            }
        }
        if added.is_empty() {
            return Ok(added);
        }
        next.check()?;
        self.save_exceptions(&next)?;
        self.set_exceptions(next);
        for r in &added {
            self.audit(
                actor,
                json!({"type": "safety_rule_added", "capability": r.capability, "decision": r.decision, "agent": r.agent, "request": request}),
            )?;
        }
        Ok(added)
    }

    /// Retire les exceptions qui visent ce composant (modifié, mis à jour
    /// ou supprimé), et l'audite.
    pub(crate) fn purge_exceptions(
        &mut self,
        actor: &str,
        component: &hubio_manifest::ComponentId,
    ) -> anyhow::Result<()> {
        let mut next = self.policy.exceptions.clone();
        let before = next.rules.len();
        next.rules
            .retain(|r| r.agent.as_deref() != Some(component.as_str()));
        if next.rules.len() == before {
            return Ok(());
        }
        self.save_exceptions(&next)?;
        self.set_exceptions(next);
        self.audit(
            actor,
            json!({"type": "safety_rules_purged", "component": component, "count": before - self.policy.exceptions.rules.len()}),
        )
    }

    /// Retire des exceptions ajoutées par « Always » quand la réponse à la
    /// carte n'a pas pu s'enregistrer.
    pub(crate) fn drop_exceptions(&mut self, rules: &[crate::policy::Rule]) {
        let mut next = self.policy.exceptions.clone();
        next.rules.retain(|r| !rules.contains(r));
        if let Err(e) = self.save_exceptions(&next) {
            eprintln!("hubiod: exceptions not saved: {e:#}");
        }
        self.set_exceptions(next);
    }

    fn save_exceptions(&self, next: &crate::safety::Exceptions) -> anyhow::Result<()> {
        if let Some(path) = &self.settings_path {
            let mut settings = Settings::load_or_default(path);
            settings.exceptions =
                (next != &crate::safety::Exceptions::default()).then(|| next.clone());
            settings.save(path)?;
        }
        Ok(())
    }

    /// Change les exceptions et les sources d'étiquettes, enregistre et
    /// audite (une ligne par exception ou source ajoutée ou retirée).
    fn change_exceptions(
        &mut self,
        actor: &str,
        next: crate::safety::Exceptions,
    ) -> anyhow::Result<()> {
        let before = self.policy.exceptions.clone();
        if next == before {
            return Ok(());
        }
        self.save_exceptions(&next)?;
        self.set_exceptions(next.clone());
        for r in &before.rules {
            if !next.rules.contains(r) {
                self.audit(
                    actor,
                    json!({"type": "safety_rule_removed", "capability": r.capability, "decision": r.decision, "agent": r.agent}),
                )?;
            }
        }
        for r in &next.rules {
            if !before.rules.contains(r) {
                self.audit(
                    actor,
                    json!({"type": "safety_rule_added", "capability": r.capability, "decision": r.decision, "agent": r.agent}),
                )?;
            }
        }
        for l in &before.labels {
            if !next.labels.contains(l) {
                self.audit(
                    actor,
                    json!({"type": "label_source_removed", "scope": l.scope, "add": l.add, "remove": l.remove}),
                )?;
            }
        }
        for m in &before.model_sources {
            if !next.model_sources.contains(m) {
                self.audit(
                    actor,
                    json!({"type": "model_source_removed", "scope": m.scope, "model": m.model}),
                )?;
            }
        }
        for m in &next.model_sources {
            if !before.model_sources.contains(m) {
                self.audit(
                    actor,
                    json!({"type": "model_source_added", "scope": m.scope, "model": m.model}),
                )?;
            }
        }
        for l in &next.labels {
            if !before.labels.contains(l) {
                self.audit(
                    actor,
                    json!({"type": "label_source_added", "scope": l.scope, "add": l.add, "remove": l.remove, "red": crate::safety::Exceptions::label_color(l) == Some(crate::safety::Color::Red)}),
                )?;
            }
        }
        Ok(())
    }

    /// Change Settings › Safety (interface de l'utilisateur seulement). Une
    /// case qui deviendrait rouge demande `confirm_red` : sinon rien ne
    /// change et la réponse dit lesquelles, avec leur risque.
    pub(crate) fn set_safety(
        &mut self,
        actor: &str,
        change: &crate::safety::Change,
        exceptions: &ExceptionsChange,
        confirm_red: bool,
    ) -> anyhow::Result<Response> {
        let next = change.apply(&self.policy.safety)?;
        let next_ex = exceptions.apply(&self.policy.exceptions)?;
        let new_red = self.policy.safety.newly_red(&next);
        let red_labels = self.policy.exceptions.newly_red(&next_ex);
        if (!new_red.is_empty() || !red_labels.is_empty()) && !confirm_red {
            let cells: Vec<_> = new_red
                .iter()
                .map(|c| json!({"id": c.id(), "risk": c.risk()}))
                .chain(red_labels.iter().map(|p| {
                    json!({"id": format!("label:{p}"), "risk": crate::safety::UNTRUSTED_REMOVED_RISK})
                }))
                .collect();
            return Ok(Response::ok(json!({"needs_confirmation": cells})));
        }
        self.change_safety(actor, change)?;
        self.change_exceptions(actor, next_ex)?;
        Ok(self.get_safety())
    }

    /// Applique, enregistre et audite un changement de Settings › Safety
    /// (une ligne d'audit par case changée).
    fn change_safety(&mut self, actor: &str, change: &crate::safety::Change) -> anyhow::Result<()> {
        let before = self.policy.safety.clone();
        let next = change.apply(&before)?;
        if next == before {
            return Ok(());
        }
        self.policy.safety = next.clone();
        // L'ancien réglage suit la case (et non l'inverse : il vient de changer).
        self.policy.models.private_local =
            next.get(Cell::ModelPrivate) == crate::safety::Choice::LocalOnly;
        if let Some(path) = &self.settings_path {
            let mut settings = Settings::load_or_default(path);
            settings.safety = Some(next.clone());
            // Que l'ancien `private_local` ne remette pas la case au
            // prochain démarrage.
            settings.models = Some(self.policy.models);
            settings.save(path)?;
        }
        if before.profile != next.profile {
            // Settings › Memory suit le profil : Strict demande avant chaque
            // souvenir et ne rappelle que ce qu'on a confirmé ; Open rappelle
            // tout (jamais un souvenir non fiable, garde-fou de memory.rs).
            let (write, recall) = match next.profile {
                crate::safety::Profile::Strict => ("ask", "confirmed"),
                crate::safety::Profile::Balanced => ("explicit", "user"),
                crate::safety::Profile::Open => ("explicit", "all"),
            };
            if let Err(e) = self.set_memory_settings(None, Some(write.into()), Some(recall.into()))
            {
                eprintln!("hubiod: memory settings not changed with the profile: {e}");
            }
        }
        if before.profile != next.profile || before.lift_red != next.lift_red {
            self.audit(
                actor,
                json!({"type": "safety_profile_changed", "profile": next.profile, "lift_red": next.lift_red, "before": before.profile, "before_lift_red": before.lift_red}),
            )?;
        }
        for cell in Cell::ALL {
            let (old, new) = (before.get(*cell), next.get(*cell));
            if old != new {
                self.audit(
                    actor,
                    json!({"type": "safety_changed", "setting": cell.id(), "value": new, "before": old, "red": next.color(*cell) == Some(crate::safety::Color::Red)}),
                )?;
            }
        }
        Ok(())
    }

    pub(crate) fn test_cloud(&self) -> anyhow::Result<Step> {
        self.settings_ticket(Ask::Test)
            .ok_or_else(|| anyhow::anyhow!("the core has no hubio-modeld"))
    }

    /// Second temps d'une demande de réglage : audit et réponse.
    pub fn finish_settings(
        &mut self,
        ticket: SettingsTicket,
        outcome: SettingsOutcome,
    ) -> Response {
        self.index.catalog.dirty = true;
        let result = outcome.0.map_err(|e| e.to_string());
        match ticket.ask {
            Ask::Get => self.settings_reply(result),
            Ask::Set(update) => {
                let key = if update.api_key.is_some() {
                    "new"
                } else if update.forget_key {
                    "forgotten"
                } else {
                    "unchanged"
                };
                match result {
                    Ok(status) => {
                        let shown: CloudStatus =
                            serde_json::from_value(status.clone()).unwrap_or_default();
                        // Jamais la clé : seulement ce qui a changé.
                        let event = json!({"type": "cloud_settings_changed", "provider": shown.provider, "model": shown.model, "key": key});
                        if let Err(e) = self.audit("user", event) {
                            return Response::err(e);
                        }
                        self.settings_reply(Ok(status))
                    }
                    Err(e) => Response::err(format!("the cloud provider wasn't set: {e}")),
                }
            }
            Ask::Test => {
                let event = match &result {
                    Ok(v) => json!({"type": "cloud_tested", "ok": true, "model": v["model"]}),
                    Err(e) => json!({"type": "cloud_tested", "ok": false, "error": e}),
                };
                if let Err(e) = self.audit("user", event) {
                    return Response::err(e);
                }
                match result {
                    Ok(v) => Response::ok(v),
                    Err(e) => Response::err(e),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::AuditLog;
    use crate::policy::Policy;
    use crate::protocol::Request;
    use hubio_protocol::model::{ApiKey, Location, ModalLayout, WebSearch};

    fn safety(core: &mut Core, params: serde_json::Value) -> serde_json::Value {
        let request: Request =
            serde_json::from_value(json!({"method": "set_safety", "params": params})).unwrap();
        let r = core.handle(request);
        assert!(r.ok, "{r:?}");
        r.result.unwrap()
    }

    /// Settings › Web search : gardé, relu au démarrage, partagé avec les
    /// outils ; un moteur inconnu ou SearXNG sans adresse est refusé.
    #[test]
    fn web_search_settings_are_saved_and_checked() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.open_settings(&path).unwrap();
        assert_eq!(core.web.get().engine, "duckduckgo");
        let set = |core: &mut Core, web: serde_json::Value| {
            let request: Request =
                serde_json::from_value(json!({"method": "set_settings", "params": {"web": web}}))
                    .unwrap();
            core.handle(request)
        };
        let r = set(
            &mut core,
            json!({"engine": "altavista", "fallback": true, "searxng": ""}),
        );
        assert!(!r.ok && r.error.unwrap().contains("unknown search engine"));
        let r = set(
            &mut core,
            json!({"engine": "searxng", "fallback": true, "searxng": ""}),
        );
        assert!(!r.ok && r.error.unwrap().contains("SearXNG address"));
        let r = set(
            &mut core,
            json!({"engine": "bing", "fallback": false, "searxng": " https://searx.example.org/ "}),
        );
        assert!(r.ok, "{r:?}");
        assert_eq!(r.result.unwrap()["web"]["engine"], "bing");
        assert_eq!(core.web.get().engines(), ["bing"]);
        let mut again = Core::new(Policy::default(), AuditLog::in_memory());
        again.open_settings(&path).unwrap();
        let web = again.web.get();
        assert_eq!(
            (web.engine.as_str(), web.fallback, web.searxng.as_str()),
            ("bing", false, "https://searx.example.org/")
        );
    }

    #[test]
    fn the_interface_scale_is_checked_and_saved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.open_settings(&path).unwrap();
        let set = |core: &mut Core, scale: serde_json::Value| {
            let request: Request = serde_json::from_value(
                json!({"method": "set_settings", "params": {"interface": {"scale": scale}}}),
            )
            .unwrap();
            core.handle(request)
        };
        let r = set(&mut core, json!(900));
        assert!(!r.ok && r.error.unwrap().contains("between"));
        assert_eq!(core.interface.scale, None);
        assert!(set(&mut core, json!(250)).ok);
        assert_eq!(
            Settings::load(&path).unwrap().interface.unwrap().scale,
            Some(250)
        );
        assert!(set(&mut core, json!(null)).ok);
        assert_eq!(core.interface.scale, None);
    }

    #[test]
    fn shortcuts_are_checked_saved_and_reset() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.open_settings(&path).unwrap();
        let set = |core: &mut Core, shortcuts: serde_json::Value| {
            let request: Request = serde_json::from_value(
                json!({"method": "set_settings", "params": {"shortcuts": shortcuts}}),
            )
            .unwrap();
            core.handle(request)
        };
        // Ctrl+J est à « Talk to Hubio » : refusée pour une autre action.
        let r = set(&mut core, json!({"search": ["Ctrl+J"]}));
        assert!(!r.ok && r.error.unwrap().contains("used twice"));
        let r = set(&mut core, json!({"web": ["Ctrl+C"]}));
        assert!(!r.ok && r.error.unwrap().contains("paste"));
        let r = set(&mut core, json!({"search": ["ctrl+k", "Super+K"]}));
        assert!(r.ok, "{r:?}");
        let result = r.result.unwrap();
        assert_eq!(
            result["shortcuts"]["bindings"]["search"],
            json!(["Ctrl+K", "Super+K"])
        );
        assert_eq!(result["shortcuts"]["bindings"]["chat"][0], json!("Ctrl+J"));
        assert!(result["shortcuts"]["notes"]["Ctrl+K"]["warning"].is_string());
        assert!(result["shortcuts"]["notes"]["Ctrl+V"]["refused"].is_string());

        let mut again = Core::new(Policy::default(), AuditLog::in_memory());
        again.open_settings(&path).unwrap();
        assert_eq!(again.shortcuts["search"], ["Ctrl+K", "Super+K"]);

        // `{}` : les défauts reviennent, et le fichier n'en garde rien.
        assert!(set(&mut core, json!({})).ok);
        assert!(core.shortcuts.is_empty());
        assert!(Settings::load(&path).unwrap().shortcuts.is_none());
    }

    #[test]
    fn safety_is_saved_audited_and_red_needs_confirmation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.open_settings(&path).unwrap();

        // Une case rouge : rien ne change sans confirmation.
        let r = safety(
            &mut core,
            json!({"overrides": {"untrusted.destructive": "allow"}}),
        );
        assert_eq!(
            r["needs_confirmation"][0]["id"], "untrusted.destructive",
            "{r}"
        );
        assert_eq!(core.policy.safety, Safety::default());
        let r = safety(
            &mut core,
            json!({"overrides": {"untrusted.destructive": "allow"}, "confirm_red": true}),
        );
        assert_eq!(r["custom"], true, "{r}");
        let cell = r["cells"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == "untrusted.destructive")
            .unwrap()
            .clone();
        assert_eq!(cell["value"], "allow");
        assert_eq!(cell["color"], "red");

        // Une case plus stricte, sans confirmation ; gardée au redémarrage.
        safety(&mut core, json!({"overrides": {"base.apps": "ask"}}));
        let mut again = Core::new(Policy::default(), AuditLog::in_memory());
        again.open_settings(&path).unwrap();
        assert_eq!(again.policy.safety, core.policy.safety);
        assert_eq!(
            again.policy.safety.get(Cell::BaseApps),
            crate::safety::Choice::Ask
        );
    }

    #[test]
    fn private_local_and_the_model_private_cell_agree() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.open_settings(&path).unwrap();
        let prefs = ModelPreferences {
            prefer: Location::Cloud,
            local: true,
            private_local: false,
        };
        let r = core.handle(Request::SetSettings {
            models: Some(prefs),
            interface: None,
            cloud: None,
            limits: None,
            history: None,
            web: None,
            shortcuts: None,
        });
        assert!(r.ok, "{r:?}");
        assert_eq!(
            core.policy.safety.get(Cell::ModelPrivate),
            crate::safety::Choice::Cloud
        );
        // Remis par Settings › Safety : l'ancien réglage suit, et ne remet
        // pas la case au redémarrage.
        safety(
            &mut core,
            json!({"overrides": {"model.private": "local_only"}}),
        );
        assert!(core.policy.models.private_local);
        let mut again = Core::new(Policy::default(), AuditLog::in_memory());
        again.open_settings(&path).unwrap();
        assert!(again.policy.models.private_local);
        assert_eq!(
            again.policy.safety.get(Cell::ModelPrivate),
            crate::safety::Choice::LocalOnly
        );
    }

    #[test]
    fn preferences_are_saved_and_reloaded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.open_settings(&path).unwrap();
        let prefs = ModelPreferences {
            prefer: Location::Cloud,
            local: false,
            private_local: false,
        };
        let r = core.handle(Request::SetSettings {
            models: Some(prefs),
            interface: None,
            cloud: None,
            limits: None,
            history: None,
            web: None,
            shortcuts: None,
        });
        assert!(r.ok, "{r:?}");
        let v = r.result.unwrap();
        assert_eq!(v["models"]["prefer"], "cloud");
        assert!(v["cloud_error"].is_string());

        let mut again = Core::new(Policy::default(), AuditLog::in_memory());
        again.open_settings(&path).unwrap();
        assert_eq!(again.policy.models, prefs);
    }

    #[test]
    fn interface_preferences_are_kept_without_touching_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.open_settings(&path).unwrap();
        let v = core.handle(Request::GetSettings).result.unwrap();
        assert_eq!(v["interface"]["reduce_motion"], false);
        assert_eq!(v["interface"]["web_search"], "duckduckgo");
        let r = core.handle(Request::SetSettings {
            models: None,
            interface: Some(InterfacePreferences {
                reduce_motion: true,
                scale: Some(150),
                web_search: WebSearch::Google,
                modal: Some(ModalLayout {
                    left: 30,
                    right: 120,
                    thread: 520,
                }),
                ..Default::default()
            }),
            cloud: None,
            limits: None,
            history: None,
            web: None,
            shortcuts: None,
        });
        assert!(r.ok, "{r:?}");
        assert_eq!(r.result.unwrap()["interface"]["reduce_motion"], true);
        // Un réglage d'affichage ne laisse pas de trace dans l'audit.
        let audit = serde_json::to_string(&core.audit.tail(100)).unwrap();
        assert!(!audit.contains("settings_changed"), "{audit}");

        let mut again = Core::new(Policy::default(), AuditLog::in_memory());
        again.open_settings(&path).unwrap();
        assert!(again.interface.reduce_motion);
        assert_eq!(again.interface.web_search, WebSearch::Google);
        assert_eq!(again.interface.modal.map(|m| m.right), Some(120));
        assert_eq!(again.policy.models, ModelPreferences::default());
    }

    #[test]
    fn limits_are_saved_audited_and_reloaded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.open_settings(&path).unwrap();
        let v = core.handle(Request::GetSettings).result.unwrap();
        assert_eq!(v["limits"]["steps_per_reply"], 30);
        assert_eq!(v["limits"]["threads_at_once"], 8);
        let limits = Limits {
            steps_per_reply: 50,
            ..Limits::default()
        };
        let r = core.handle(Request::SetSettings {
            models: None,
            interface: None,
            cloud: None,
            limits: Some(limits),
            history: None,
            web: None,
            shortcuts: None,
        });
        assert!(r.ok, "{r:?}");
        assert_eq!(r.result.unwrap()["limits_default"]["steps_per_reply"], 30);
        let audit = serde_json::to_string(&core.audit.tail(100)).unwrap();
        assert!(audit.contains("limits_changed"), "{audit}");
        let mut again = Core::new(Policy::default(), AuditLog::in_memory());
        again.open_settings(&path).unwrap();
        assert_eq!(again.limits, limits);
        assert_eq!(again.limits.reply_budget().turns, 50);
    }

    #[test]
    fn cloud_needs_modeld_and_the_key_never_reaches_the_audit() {
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        let r = core.handle(Request::SetSettings {
            models: None,
            interface: None,
            cloud: Some(CloudUpdate {
                provider: "mistral".into(),
                model: String::new(),
                api_key: Some(ApiKey("secret-123456".into())),
                forget_key: false,
                endpoint: None,
            }),
            limits: None,
            history: None,
            web: None,
            shortcuts: None,
        });
        assert!(!r.ok);
        assert!(!format!("{r:?}").contains("secret-123456"));
        let audit = serde_json::to_string(&core.audit.tail(100)).unwrap();
        assert!(!audit.contains("secret-123456"));
        let request = Request::SetSettings {
            models: None,
            interface: None,
            cloud: Some(CloudUpdate {
                provider: "mistral".into(),
                model: String::new(),
                api_key: Some(ApiKey("secret-123456".into())),
                forget_key: false,
                endpoint: None,
            }),
            limits: None,
            history: None,
            web: None,
            shortcuts: None,
        };
        assert!(!format!("{request:?}").contains("secret-123456"));
    }

    /// What the user had chosen is unknown: nothing may get looser, and the
    /// damaged file is kept.
    #[test]
    fn unreadable_settings_start_strict() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("settings.json"), b"{\"safety\": {\"prof").unwrap();
        for _ in 0..2 {
            let mut core = Core::new(Policy::default(), AuditLog::in_memory());
            core.open_state(dir.path(), crate::journal::DEFAULT_RETENTION)
                .unwrap();
            core.open_settings(dir.path().join("settings.json"))
                .unwrap();
            assert_eq!(core.policy.safety.profile, crate::safety::Profile::Strict);
            assert_eq!(core.history.keep_days, 0);
        }
        assert!(dir.path().join("settings.json.unreadable").exists());
    }
}
