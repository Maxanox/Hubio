//! L'aperçu d'une app dans les hubs : une petite carte de données (son
//! dernier score, ses tâches du jour) que la vue d'ensemble d'un hub montre
//! dans le bloc de l'app. Voir docs/hubs.md, « Aperçu d'une app ».
//!
//! - **Déclaré** : l'app porte une table `[preview]` (`label`, ce que montre
//!   l'aperçu) dans son `hubio.toml`. Sans elle, `preview_set` est refusé
//!   et le bloc de l'app ne propose que de l'ouvrir.
//! - **Donné par l'app** : `hubio.preview.set({...})` (SDK), outil
//!   `preview_set`, quand ce qu'elle veut montrer change (une partie finie,
//!   à son lancement). `preview_clear` l'efface.
//! - **Une donnée, jamais du code** : titre, valeur, légende, quelques
//!   lignes, une barre de progression. Le cadre de confiance (l'interface du
//!   shell) la dessine, en texte.
//! - **Pour l'utilisateur seulement** : la carte vient de l'app (peut-être
//!   de ce qu'elle a lu) ; aucun agent ne la reçoit. Hubio sait seulement si
//!   une app a un aperçu (le `label`).
//! - **Pas de droit à approuver** : l'app n'écrit que sa propre carte,
//!   montrée seulement à l'utilisateur.
//! - **Où** : `<state>/app-previews.json` (sans `--state`, en mémoire).

use std::collections::BTreeMap;
use std::path::Path;

use hubio_manifest::ComponentId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::{Core, now_ms};
use crate::protocol::Response;

const STATE_FILE: &str = "app-previews.json";
/// Les outils que les apps appellent par `hubio://api/<nom>`.
/// `widget_*` est le nom actuel ; `preview_*`, l'ancien, reste accepté.
pub const PREVIEW_TOOLS: &[&str] = &["widget_set", "widget_clear", "preview_set", "preview_clear"];
const MAX_TITLE: usize = 60;
const MAX_VALUE: usize = 40;
const MAX_CAPTION: usize = 160;
const MAX_LABEL: usize = 60;
/// Lignes d'une carte, au plus.
pub const MAX_ITEMS: usize = 6;

/// Vrai si `name` est un outil d'aperçu.
pub fn is_preview_tool(name: &str) -> bool {
    PREVIEW_TOOLS.contains(&name)
}

/// Toute la carte (vues comprises) : elle repart à chaque relevé du Home.
const MAX_CARD: usize = 96 * 1024;

/// Une ligne de la carte : « Quantum basics · 8/10 ».
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewItem {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Ce que l'app ouvre quand on touche la ligne (`?item=` dans son
    /// adresse) : une tâche, une recette.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
}

/// Ce que fait une action d'un widget, sans l'app : l'ouvrir (sur un
/// repère), écrire une valeur dans son stockage clé-valeur, ou ajouter à un
/// nombre de ce stockage. Toujours au toucher de l'utilisateur, avec un
/// verbe visible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionKind {
    Open,
    Set,
    Add,
}

/// Une action du widget (un bouton, ou une brique qui la nomme).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WidgetAction {
    pub id: String,
    /// Le verbe que l'utilisateur lit : « Done », « +1 glass ».
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(rename = "do")]
    pub kind: ActionKind,
    /// `open` : ce que l'app ouvre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// `set` / `add` : la clé du stockage de l'app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// `set` : la valeur écrite (JSON).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    /// `add` : ce qu'on ajoute (1 par défaut).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<f64>,
    /// `set` / `add` : ce que la carte montre aussitôt après (les champs
    /// d'une entrée de `timeline`), avant que l'app ne la redonne.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<Value>,
    /// Un second toucher pour confirmer (effacer, finir pour de bon).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub confirm: bool,
}

/// Au plus tant d'actions par carte.
const MAX_ACTIONS: usize = 4;
/// Le verbe d'une action.
const MAX_ACTION_LABEL: usize = 24;

/// La carte qu'une app donne. Tout est facultatif, mais elle montre au
/// moins une chose (`value`, `caption` ou une ligne).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewCard {
    /// Le titre de la carte (sinon, le `label` du manifeste).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// La donnée principale, en grand : « 8/10 », « 3 tasks ».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Une phrase sous la valeur : « Quantum basics, yesterday ».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    /// Quelques lignes (libellé, valeur).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<PreviewItem>,
    /// Une barre de progression, de 0 à 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<f64>,
    /// Le thème du widget (`ocean`, `taxi`…) : son fond et ses jetons de
    /// couleur (voir `widget::theme`). Sans lui, le fond neutre du bloc.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    /// Le décor derrière la vue (`waves`, `stars`…, `widget::SCENES`), dans
    /// les teintes du thème.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene: Option<String>,
    /// La police des textes qui n'en disent pas (`widget::FONTS`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// La vue du widget : un arbre de briques (voir `widget.rs`), pour
    /// toutes les tailles. Sans elle, le shell dessine la carte simple
    /// (titre, valeur, lignes…).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<Value>,
    /// Une vue par taille (`S`, `M`, `L`), à la place de `view` pour ces
    /// tailles : une plus grande taille ajoute une couche d'information.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub views: BTreeMap<String, Value>,
    /// Passé cette heure (ms depuis 1970), la carte est périmée : le shell
    /// la pâlit et dit depuis quand elle date. Sans elle, jamais.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_ms: Option<u64>,
    /// Les cartes à venir, calculées d'avance (`{at, …}` : à partir de
    /// `at`, ces champs remplacent ceux de la carte). Le shell passe de
    /// l'une à l'autre sans réveiller l'app : une porte d'embarquement qui
    /// devient « Boarding now », un match qui commence.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timeline: Vec<Value>,
    /// À quel point le widget compte maintenant (0 à 1), jusqu'à `until` :
    /// Hubio le lit pour ranger le Home (un vol dans 3 h monte en tête).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relevance: Option<Relevance>,
    /// La dernière mise à jour a échoué : la carte d'avant reste, avec
    /// cette ligne (« Can't reach the server »).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Les actions du widget (W3) : des boutons, ou des briques qui les
    /// nomment (`action`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<WidgetAction>,
}

/// L'importance d'un widget pour le rangement du Home.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Relevance {
    pub score: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<u64>,
}

/// L'importance d'un widget court au plus un jour après son envoi.
const RELEVANCE_MAX_MS: u64 = 24 * 3600 * 1000;
/// Au plus tant de cartes à venir.
const MAX_TIMELINE: usize = 24;
/// Une heure que JavaScript sait lire.
const MAX_TIME: u64 = 8_640_000_000_000_000;
/// Les champs qu'une carte à venir peut remplacer.
const TIMELINE_FIELDS: [&str; 10] = [
    "title", "value", "caption", "items", "progress", "view", "views", "theme", "scene", "font",
];

/// Une carte gardée, avec sa date.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredPreview {
    pub card: PreviewCard,
    pub updated_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AppPreviews(pub BTreeMap<ComponentId, StoredPreview>);

/// Un caractère qui change l'ordre d'affichage (U+202A–202E, U+2066–2069,
/// marques LRM/RLM) : une app pourrait maquiller le texte de sa carte.
fn bidi(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}' | '\u{061C}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Un texte d'une ligne, sans caractère de contrôle ni de sens, borné.
fn line(field: &str, text: &str, max: usize) -> anyhow::Result<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    anyhow::ensure!(
        !text.chars().any(|c| c.is_control() || bidi(c)),
        "{field}: no control or direction character"
    );
    anyhow::ensure!(
        !text.is_empty() && text.chars().count() <= max,
        "{field}: 1 to {max} characters"
    );
    Ok(text)
}

impl PreviewCard {
    /// Lit et normalise la carte (espaces, bornes) ; refuse une carte vide.
    pub fn parse(args: &Value) -> anyhow::Result<Self> {
        let c = Self::parse_card(args)?;
        // Une action se joue à n'importe quel moment de la `timeline` : la
        // carte d'après doit être juste à chacun (taille, contraste d'un
        // thème changé). Refusé dès l'envoi, plutôt qu'après l'écriture dans
        // le stockage.
        let times = std::iter::once(0).chain(c.timeline.iter().filter_map(|e| e["at"].as_u64()));
        for t in times {
            for a in &c.actions {
                if let Some(then) = &a.then {
                    Self::parse_card(&Self::patched(&c, then, t)?).map_err(|e| {
                        let when = if t == 0 {
                            String::new()
                        } else {
                            format!(" (once the timeline is at {t})")
                        };
                        anyhow::anyhow!("actions: the card after {:?}{when}: {e:#}", a.id)
                    })?;
                }
            }
        }
        Ok(c)
    }

    /// La carte et sa `timeline`, sans jouer ses actions.
    fn parse_card(args: &Value) -> anyhow::Result<Self> {
        let mut c = Self::parse_one(args, None)?;
        anyhow::ensure!(
            c.value.is_some()
                || c.caption.is_some()
                || !c.items.is_empty()
                || c.view.is_some()
                || !c.views.is_empty(),
            "an empty widget: give a view (bricks), or at least value, caption or items"
        );
        if let Some(t) = c.expires_ms {
            anyhow::ensure!(
                t <= MAX_TIME,
                "expires_ms: a time in milliseconds since 1970"
            );
        }
        if let Some(r) = &c.relevance {
            anyhow::ensure!(
                r.score.is_finite() && (0.0..=1.0).contains(&r.score),
                "relevance.score: a number from 0 to 1"
            );
            anyhow::ensure!(
                r.until.is_none_or(|t| t <= MAX_TIME),
                "relevance.until: a time in milliseconds since 1970"
            );
        }
        anyhow::ensure!(
            c.timeline.len() <= MAX_TIMELINE,
            "timeline: {MAX_TIMELINE} entries at most"
        );
        let mut last: Option<u64> = None;
        // Ce qui est montré juste avant chaque entrée : son thème, et la vue
        // qu'un nouveau thème doit garder lisible.
        let mut shown = json!({"theme": c.theme, "view": c.view, "views": c.views});
        let mut kept = Vec::with_capacity(c.timeline.len());
        for (i, e) in c.timeline.iter().enumerate() {
            let Some(obj) = e.as_object() else {
                anyhow::bail!("timeline[{i}]: an object {{at, …}}");
            };
            let at = obj
                .get("at")
                .and_then(Value::as_u64)
                .filter(|t| *t <= MAX_TIME)
                .ok_or_else(|| {
                    anyhow::anyhow!("timeline[{i}].at: required, a time in milliseconds since 1970")
                })?;
            anyhow::ensure!(
                last.is_none_or(|l| at > l),
                "timeline[{i}].at: after the entry before it"
            );
            last = Some(at);
            let mut rest = obj.clone();
            rest.remove("at");
            if let Some(k) = rest.keys().find(|k| !TIMELINE_FIELDS.contains(&k.as_str())) {
                anyhow::bail!(
                    "timeline[{i}].{k}: an entry changes only {}",
                    TIMELINE_FIELDS.join(", ")
                );
            }
            let mut v = Self::parse_change(&Value::Object(rest), &mut shown)
                .map_err(|e| anyhow::anyhow!("timeline[{i}]: {e:#}"))?;
            anyhow::ensure!(
                v.as_object().is_some_and(|o| !o.is_empty()),
                "timeline[{i}]: changes nothing"
            );
            v["at"] = Value::from(at);
            kept.push(v);
        }
        c.timeline = kept;
        Self::check_actions(&mut c)?;
        let bytes = serde_json::to_vec(&c)
            .map(|b| b.len())
            .unwrap_or(usize::MAX);
        anyhow::ensure!(
            bytes <= MAX_CARD,
            "the widget is {bytes} bytes, {MAX_CARD} at most: give fewer views or simpler bricks"
        );
        Ok(c)
    }

    /// Une entrée de `timeline` ou un `then` : lu avec le thème de ce qui est
    /// montré avant (`shown`), que l'entrée met à jour.
    fn parse_change(change: &Value, shown: &mut Value) -> anyhow::Result<Value> {
        let entry = Self::parse_one(change, shown["theme"].as_str())?;
        let v = serde_json::to_value(&entry)?;
        if entry.view.is_some() {
            shown["views"] = json!({});
        }
        for k in ["theme", "view", "views"] {
            if let Some(x) = v.get(k) {
                shown[k] = x.clone();
            }
        }
        if entry.theme.is_some() && entry.view.is_none() {
            Self::parse_one(shown, None)?;
        }
        Ok(v)
    }

    /// Les actions : bornées, chacune complète pour ce qu'elle fait ; et
    /// chaque brique qui en nomme une la trouve.
    fn check_actions(c: &mut Self) -> anyhow::Result<()> {
        anyhow::ensure!(
            c.actions.len() <= MAX_ACTIONS,
            "actions: {MAX_ACTIONS} at most"
        );
        let mut ids = Vec::new();
        let shown = json!({"theme": c.theme, "view": c.view, "views": c.views});
        for (i, a) in c.actions.iter_mut().enumerate() {
            let at = |f: &str| format!("actions[{i}].{f}");
            anyhow::ensure!(
                crate::widget::action_id(&a.id),
                "{}: 1 to 32 letters, digits, - or _",
                at("id")
            );
            anyhow::ensure!(!ids.contains(&a.id), "{}: {} twice", at("id"), a.id);
            ids.push(a.id.clone());
            a.label = line(&at("label"), &a.label, MAX_ACTION_LABEL)?;
            if let Some(icon) = &mut a.icon {
                *icon = crate::widget::icon_name(icon, false).ok_or_else(|| {
                    anyhow::anyhow!(
                        "{}: no icon {icon:?} in Lucide or Phosphor (docs/icons.md)",
                        at("icon")
                    )
                })?;
            }
            match a.kind {
                ActionKind::Open => {
                    anyhow::ensure!(
                        a.key.is_none() && a.value.is_none() && a.by.is_none() && a.then.is_none(),
                        "actions[{i}]: open takes only item"
                    );
                    if let Some(it) = &a.item {
                        anyhow::ensure!(
                            crate::widget::item_ref(it),
                            "{}: 1 to {} characters",
                            at("item"),
                            crate::widget::MAX_ITEM
                        );
                    }
                }
                ActionKind::Set | ActionKind::Add => {
                    anyhow::ensure!(a.item.is_none(), "actions[{i}]: item goes with open");
                    let key = a.key.as_deref().unwrap_or("");
                    anyhow::ensure!(
                        !key.is_empty() && key.len() <= 128 && !key.chars().any(char::is_control),
                        "{}: required, the key of the app's storage (128 bytes at most)",
                        at("key")
                    );
                    if a.kind == ActionKind::Set {
                        anyhow::ensure!(a.by.is_none(), "actions[{i}]: by goes with add");
                        let v = a.value.as_ref().ok_or_else(|| {
                            anyhow::anyhow!("{}: required (the value written)", at("value"))
                        })?;
                        anyhow::ensure!(
                            v.to_string().len() <= 1024,
                            "{}: 1 KB at most",
                            at("value")
                        );
                    } else {
                        anyhow::ensure!(a.value.is_none(), "actions[{i}]: value goes with set");
                        let by = a.by.unwrap_or(1.0);
                        anyhow::ensure!(
                            by.is_finite() && by.abs() <= 1e9,
                            "{}: a number from -1e9 to 1e9",
                            at("by")
                        );
                    }
                    if let Some(then) = &a.then {
                        let obj = then.as_object().ok_or_else(|| {
                            anyhow::anyhow!("{}: an object like a timeline entry", at("then"))
                        })?;
                        if let Some(k) = obj.keys().find(|k| !TIMELINE_FIELDS.contains(&k.as_str()))
                        {
                            anyhow::bail!(
                                "{}.{k}: then changes only {}",
                                at("then"),
                                TIMELINE_FIELDS.join(", ")
                            );
                        }
                        let v = Self::parse_change(then, &mut shown.clone())
                            .map_err(|e| anyhow::anyhow!("{}: {e:#}", at("then")))?;
                        anyhow::ensure!(
                            v.as_object().is_some_and(|o| !o.is_empty()),
                            "{}: changes nothing",
                            at("then")
                        );
                        a.then = Some(v);
                    }
                }
            }
        }
        // Les briques qui nomment une action, dans toutes les vues.
        let mut named = Vec::new();
        let mut views: Vec<&Value> = c.view.iter().chain(c.views.values()).collect();
        for e in &c.timeline {
            views.extend(e.get("view"));
            if let Some(Value::Object(m)) = e.get("views") {
                views.extend(m.values());
            }
        }
        for a in &c.actions {
            if let Some(t) = &a.then {
                views.extend(t.get("view"));
                if let Some(Value::Object(m)) = t.get("views") {
                    views.extend(m.values());
                }
            }
        }
        for v in views {
            crate::widget::actions_named(v, &mut named);
        }
        if let Some(n) = named.iter().find(|n| !ids.contains(n)) {
            anyhow::bail!("a brick names the action {n:?}, which is not in actions");
        }
        Ok(())
    }

    /// Une action jouée : la carte montre aussitôt `then`.
    /// Les entrées de `timeline` déjà passées sont fondues d'abord (sinon
    /// elles cacheraient `then`).
    fn apply(&mut self, patch: &Value, now: u64) -> anyhow::Result<()> {
        *self = Self::parse(&Self::patched(self, patch, now)?)?;
        Ok(())
    }

    /// La carte avec `then` posé dessus, sans la vérifier.
    fn patched(c: &Self, patch: &Value, now: u64) -> anyhow::Result<Value> {
        let mut base = serde_json::to_value(c)?;
        if let Some(b) = base.as_object_mut() {
            let timeline = match b.remove("timeline") {
                Some(Value::Array(t)) => t,
                _ => Vec::new(),
            };
            let mut patches = Vec::new();
            let mut ahead = Vec::new();
            for e in timeline {
                if e["at"].as_u64().is_some_and(|t| t <= now) {
                    let mut e = e;
                    if let Some(o) = e.as_object_mut() {
                        o.remove("at");
                    }
                    patches.push(e);
                } else {
                    ahead.push(e);
                }
            }
            patches.push(patch.clone());
            for p in patches {
                if let Some(p) = p.as_object() {
                    if p.contains_key("view") {
                        b.remove("views");
                    }
                    for (k, v) in p {
                        b.insert(k.clone(), v.clone());
                    }
                }
            }
            if !ahead.is_empty() {
                b.insert("timeline".into(), Value::Array(ahead));
            }
            b.remove("error");
        }
        Ok(base)
    }

    /// La carte seule (ou une entrée de `timeline`), sans ce qui relie les
    /// cartes entre elles. `inherited` : le thème d'avant, pour une entrée
    /// qui n'en donne pas.
    fn parse_one(args: &Value, inherited: Option<&str>) -> anyhow::Result<Self> {
        let mut c: PreviewCard = serde_json::from_value(args.clone())
            .map_err(|e| anyhow::anyhow!("preview card: {e}"))?;
        let opt =
            |f: &str, v: &Option<String>, max| v.as_deref().map(|t| line(f, t, max)).transpose();
        c.title = opt("title", &c.title, MAX_TITLE)?;
        c.value = opt("value", &c.value, MAX_VALUE)?;
        c.caption = opt("caption", &c.caption, MAX_CAPTION)?;
        c.error = opt("error", &c.error, MAX_CAPTION)?;
        anyhow::ensure!(c.items.len() <= MAX_ITEMS, "items: {MAX_ITEMS} at most");
        for i in &mut c.items {
            i.label = line("items.label", &i.label, MAX_LABEL)?;
            if let Some(it) = &i.item {
                anyhow::ensure!(
                    crate::widget::item_ref(it),
                    "items.item: 1 to {} characters, what the app opens",
                    crate::widget::MAX_ITEM
                );
            }
            i.value = opt("items.value", &i.value, MAX_VALUE)?;
        }
        if let Some(p) = c.progress {
            anyhow::ensure!(
                p.is_finite() && (0.0..=1.0).contains(&p),
                "progress: a number from 0 to 1"
            );
        }
        let mut faults = Vec::new();
        let theme = match c.theme.as_deref().or(inherited).map(crate::widget::theme) {
            Some(Ok(t)) => Some(t),
            Some(Err(f)) => {
                faults.push(f);
                None
            }
            None => None,
        };
        for (field, value, allowed) in [
            ("scene", &c.scene, crate::widget::SCENES),
            ("font", &c.font, crate::widget::FONTS),
        ] {
            if let Some(x) = value
                && !allowed.contains(&x.as_str())
            {
                faults.push(format!(
                    "{field}: no {field} {x:?}; one of {}",
                    allowed.join(", ")
                ));
            }
        }
        if let Some(v) = &c.view {
            match crate::widget::parse_view("view", v, theme) {
                Ok(v) => c.view = Some(v),
                Err(f) => faults.extend(f),
            }
        }
        for (size, v) in &mut c.views {
            if !matches!(size.as_str(), "S" | "M" | "L") {
                faults.push(format!("views.{size}: the sizes are S, M and L"));
                continue;
            }
            match crate::widget::parse_view(&format!("views.{size}"), v, theme) {
                Ok(n) => *v = n,
                Err(f) => faults.extend(f),
            }
        }
        anyhow::ensure!(faults.is_empty(), "{}", faults.join("\n"));
        Ok(c)
    }
}

/// Le résultat d'un outil de l'app, ou son erreur.
fn done(r: Response) -> anyhow::Result<Value> {
    if r.ok {
        Ok(r.result.unwrap_or(Value::Null))
    } else {
        anyhow::bail!(
            r.error
                .unwrap_or_else(|| "the app's storage refused".into())
        )
    }
}

impl Core {
    pub(crate) fn load_app_previews(&mut self, dir: &Path) {
        let path = dir.join(STATE_FILE);
        // Ce ne sont que des aperçus : illisibles, les apps les redonnent.
        let mut previews: AppPreviews = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        // Relue comme à l'envoi : un fichier retouché ou d'une version
        // d'avant ne passe pas outre la vérification des briques.
        previews.0.retain(|_, p| {
            serde_json::to_value(&p.card)
                .ok()
                .and_then(|v| PreviewCard::parse(&v).ok())
                .map(|c| p.card = c)
                .is_some()
        });
        self.app_previews = previews;
        self.app_previews_path = Some(path);
    }

    fn save_app_previews(&self) -> anyhow::Result<()> {
        let Some(path) = &self.app_previews_path else {
            return Ok(());
        };
        crate::files::write_atomic(path, &serde_json::to_vec_pretty(&self.app_previews)?)?;
        Ok(())
    }

    /// Un outil `preview_*` appelé par une app (voir `broker.rs`).
    pub(crate) fn app_preview(
        &mut self,
        app: &ComponentId,
        name: &str,
        args: Value,
    ) -> anyhow::Result<Response> {
        let declared = self
            .components
            .get(app)
            .is_some_and(|m| m.preview.is_some());
        anyhow::ensure!(
            declared,
            "{app} declares no widget: add a [widget] table (label) to its hubio.toml"
        );
        match name {
            "widget_set" | "preview_set" => {
                let now = now_ms();
                let before = self.app_previews.0.get(app);
                // `{error}` seul : la mise à jour a échoué, la carte d'avant
                // reste avec cette ligne, et sa date (celle des bonnes
                // données).
                let only_error = args
                    .as_object()
                    .is_some_and(|o| o.len() == 1 && o.contains_key("error"));
                let stored = if only_error {
                    let Some(before) = before else {
                        anyhow::bail!("error: no widget yet to keep; give a card");
                    };
                    let mut card = before.card.clone();
                    card.error = Some(line(
                        "error",
                        args["error"].as_str().unwrap_or(""),
                        MAX_CAPTION,
                    )?);
                    StoredPreview {
                        card,
                        updated_ms: before.updated_ms,
                    }
                } else {
                    let mut card = PreviewCard::parse(&args)?;
                    // L'importance ne court pas plus d'un jour : une app ne
                    // se met pas en tête du Home pour toujours.
                    if let Some(r) = &mut card.relevance {
                        r.until = Some(r.until.unwrap_or(u64::MAX).min(now + RELEVANCE_MAX_MS));
                    }
                    // Une carte en erreur garde la date des bonnes données.
                    let updated_ms = match (&card.error, before) {
                        (Some(_), Some(b)) => b.updated_ms,
                        _ => now,
                    };
                    StoredPreview { card, updated_ms }
                };
                // La même carte : rien à écrire (une app la redonne à chaque
                // lancement), sauf pour dire que ses données sont fraîches.
                let same = before.map(|s| &s.card) == Some(&stored.card);
                let fresh = same && stored.updated_ms > before.map_or(0, |b| b.updated_ms) + 60_000;
                if !same || fresh {
                    self.app_previews.0.insert(app.clone(), stored);
                    self.save_app_previews()?;
                }
                Ok(Response::ok(json!({"ok": true})))
            }
            "widget_clear" | "preview_clear" => {
                if self.app_previews.0.remove(app).is_some() {
                    self.save_app_previews()?;
                }
                Ok(Response::ok(json!({"ok": true})))
            }
            _ => anyhow::bail!("unknown preview tool {name}"),
        }
    }

    /// L'utilisateur touche une action du widget de `app` (méthode de
    /// l'interface `widget_action`). `open` rend ce que l'interface ouvre ;
    /// `set` / `add` écrivent dans le stockage de l'app, avec ses droits,
    /// puis la carte montre `then`.
    pub(crate) fn widget_action(&mut self, app: &str, action: &str) -> anyhow::Result<Value> {
        let id: ComponentId = app.parse()?;
        anyhow::ensure!(self.has_widget(app), "{app} shows no widget");
        let stored = self
            .app_previews
            .0
            .get(&id)
            .ok_or_else(|| anyhow::anyhow!("{app} has given no widget yet"))?;
        let a = stored
            .card
            .actions
            .iter()
            .find(|a| a.id == action)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("the widget of {app} has no action {action:?}"))?;
        let key = a.key.clone().unwrap_or_default();
        let value = match a.kind {
            ActionKind::Open => {
                self.audit(
                    app,
                    json!({"type": "widget_action", "action": a.id, "do": "open"}),
                )?;
                return Ok(json!({"open": true, "item": a.item}));
            }
            ActionKind::Set => a.value.clone().unwrap_or(Value::Null),
            ActionKind::Add => {
                let got = done(self.app_storage(&id, "storage_get", json!({"key": key}))?)?;
                let by = a.by.unwrap_or(1.0);
                let sum = match &got["value"] {
                    Value::Null if by.fract() == 0.0 => json!(by as i64),
                    Value::Null => json!(by),
                    Value::Number(n) => match (n.as_i64(), by.fract() == 0.0) {
                        // Deux entiers : un entier (2, pas 2.0).
                        (Some(i), true) => json!(i.saturating_add(by as i64)),
                        _ => json!(n.as_f64().unwrap_or(0.0) + by),
                    },
                    _ => anyhow::bail!("{key:?} in {app}'s storage is not a number: add refused"),
                };
                anyhow::ensure!(
                    sum.as_f64().is_some_and(f64::is_finite),
                    "the sum is not a finite number"
                );
                sum
            }
        };
        self.audit(
            app,
            json!({"type": "widget_action", "action": a.id, "do": a.kind, "key": key}),
        )?;
        done(self.app_storage(&id, "storage_set", json!({"key": key, "value": value}))?)?;
        // C'est écrit : la suite ne fait pas échouer l'action (un second
        // toucher l'appliquerait deux fois).
        if let Some(then) = &a.then
            && let Some(s) = self.app_previews.0.get_mut(&id)
        {
            let now = now_ms();
            match s.card.apply(then, now) {
                Ok(()) => {
                    s.updated_ms = now;
                    if let Err(e) = self.save_app_previews() {
                        eprintln!("hubiod: {STATE_FILE} not written: {e:#}");
                    }
                }
                Err(e) => eprintln!("hubiod: widget of {app}, then not shown: {e:#}"),
            }
        }
        Ok(json!({"done": true, "value": value}))
    }

    /// L'aperçu d'une app, pour l'interface : `{label, card, updated_ms,
    /// approved, resources}`, `card` nul tant que l'app n'en a pas donné. `None` : pas
    /// d'aperçu déclaré. Avec `hub` et `resources = true` : les ressources
    /// du hub que l'app ouvre (`[{kind, target}]`, les plus récentes
    /// d'abord), lues ici, donc à jour même app fermée.
    pub(crate) fn preview_view(&self, app: &str, hub: Option<&str>) -> Option<Value> {
        use crate::protocol::MemberKind;
        let id: ComponentId = app.parse().ok()?;
        let manifest = self.components.get(&id)?;
        let declared = manifest.preview.as_ref()?;
        let stored = self.app_previews.0.get(&id);
        let mut v = json!({
            "label": declared.label,
            "card": stored.map(|s| &s.card),
            "updated_ms": stored.map(|s| s.updated_ms),
            // An empty widget says what to do: approve the app, or open it.
            "approved": self.app_approved(manifest),
        });
        if let (true, Some(section), Some(c)) = (
            declared.resources,
            manifest.hub.as_ref(),
            hub.and_then(|h| self.hubs.hubs.get(h)),
        ) {
            let mut list: Vec<(u64, MemberKind, &str)> = Vec::new();
            if section.opens("doc") {
                list.extend(
                    c.docs
                        .iter()
                        .map(|n| (n.added_ms, MemberKind::Doc, n.path.as_str())),
                );
            }
            if section.opens("file") {
                // Seulement ce que l'app sait lire (Tables : ses .csv, pas
                // tous les fichiers du hub).
                let granted = self.app_granted(&id);
                let readable = |target: &str| {
                    hubio_tools::HomePath::parse(target)
                        .and_then(|h| h.capability("read"))
                        .is_ok_and(|cap| granted.iter().any(|g| g.covers(&cap)))
                };
                list.extend(
                    c.members
                        .iter()
                        .filter(|m| m.kind == MemberKind::File && readable(&m.target))
                        .map(|m| (m.added_ms, m.kind, m.target.as_str())),
                );
            }
            list.sort_by_key(|x| std::cmp::Reverse(x.0));
            v["resources"] = json!(
                list.iter()
                    .map(|(_, kind, target)| json!({"kind": kind, "target": target}))
                    .collect::<Vec<_>>()
            );
        }
        Some(v)
    }

    /// L'app `app` publie-t-elle un widget (table `[widget]`) ?
    /// Une app désactivée n'en montre pas.
    pub(crate) fn has_widget(&self, app: &str) -> bool {
        app.parse::<ComponentId>().ok().is_some_and(|id| {
            self.is_enabled(&id)
                && self
                    .components
                    .get(&id)
                    .is_some_and(|m| m.preview.is_some())
        })
    }

    /// L'app est supprimée : son aperçu aussi.
    pub(crate) fn forget_app_preview(&mut self, app: &ComponentId) {
        self.forget_app_context(app);
        if self.app_previews.0.remove(app).is_some()
            && let Err(e) = self.save_app_previews()
        {
            eprintln!("hubiod: {STATE_FILE} not written: {e:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card() {
        let c = PreviewCard::parse(&json!({"title": " Last  score ", "value": "8/10", "items": [{"label": "Quantum basics", "value": "8/10"}], "progress": 0.8})).unwrap();
        assert_eq!(c.title.as_deref(), Some("Last score"));
        assert!(PreviewCard::parse(&json!({})).is_err());
        assert!(PreviewCard::parse(&json!({"title": "x"})).is_err());
        assert!(PreviewCard::parse(&json!({"value": "x", "html": "<b>"})).is_err());
        assert!(PreviewCard::parse(&json!({"value": "x", "progress": 2})).is_err());
        assert!(PreviewCard::parse(&json!({"value": "x".repeat(41)})).is_err());
        assert!(PreviewCard::parse(&json!({"value": "a\u{202E}b"})).is_err());
        assert!(PreviewCard::parse(&json!({"value": "a\u{0000}b"})).is_err());
        let items: Vec<Value> = (0..7).map(|i| json!({"label": format!("{i}")})).collect();
        assert!(PreviewCard::parse(&json!({"items": items})).is_err());
    }

    /// Une action qui change le thème doit rester lisible à chaque moment de
    /// la `timeline`, sinon elle écrirait sans que la carte change.
    #[test]
    fn an_action_that_changes_the_theme_fits_the_whole_timeline() {
        let text = |c: &str| json!({"type": "text", "text": "Hello", "color": c});
        let card = |later: &str| {
            json!({"theme": "night", "view": text("text"),
                "timeline": [{"at": 1000, "view": text(later)}],
                "actions": [{"id": "done", "label": "Done", "do": "set", "key": "k", "value": 1,
                    "then": {"theme": "cream", "view": text("text")}}]})
        };
        PreviewCard::parse(&card("text")).unwrap();
        let e = PreviewCard::parse(&card("#ffffff"))
            .unwrap_err()
            .to_string();
        assert!(e.contains("the card after \"done\""), "{e}");
    }
}
