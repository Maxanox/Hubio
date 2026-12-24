//! Appels de modèle : les messages échangés entre un agent, le cœur et
//! `hubio-modeld` (spec : `wit/hubio.wit`, section modèle, et
//! `wit/modeld.wit`).
//!
//! Trois tronçons, mêmes types :
//!
//! - l'agent demande au cœur `invoke_model` ([`ModelRequest`]) : un palier
//!   (`small`, `default`, `large`), jamais un fournisseur ;
//! - le cœur décide du lieu, ajoute les outils de la tâche et envoie à
//!   `hubio-modeld` une [`ChatRequest`], **sans identité d'agent ni
//!   description de tâche** ;
//! - `hubio-modeld` traduit vers le fournisseur et rend une [`ChatReply`].
//!
//! La traduction vers le format d'un fournisseur ne se fait que dans
//! `hubio-models`.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::protocol::{RequestId, Response, TaskId};

/// Qui parle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    System,
    User,
    Assistant,
    /// Résultats d'outils.
    Tool,
}

/// Un morceau de message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Part {
    Text {
        text: String,
    },
    /// Le modèle demande un outil. `arguments` est du JSON (tel que le
    /// modèle l'a écrit : il peut être invalide, la boucle le vérifie).
    ToolCall {
        id: String,
        name: String,
        arguments: String,
    },
    /// Le résultat d'un outil, renvoyé au modèle.
    ToolResult {
        id: String,
        content: String,
        #[serde(default)]
        is_error: bool,
    },
    /// Bloc propre au fournisseur (raisonnement signé…), à renvoyer tel quel.
    Opaque {
        data: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub parts: Vec<Part>,
}

impl Message {
    /// Un message fait d'un seul texte.
    pub fn text(role: Role, text: impl Into<String>) -> Self {
        Self {
            role,
            parts: vec![Part::Text { text: text.into() }],
        }
    }

    /// Les textes du message, mis bout à bout.
    pub fn joined_text(&self) -> String {
        self.parts
            .iter()
            .filter_map(|p| match p {
                Part::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }

    /// Nombre de caractères, pour estimer les tokens.
    pub fn chars(&self) -> usize {
        self.parts
            .iter()
            .map(|p| match p {
                Part::Text { text } => text.chars().count(),
                Part::ToolCall {
                    name, arguments, ..
                } => name.len() + arguments.chars().count(),
                Part::ToolResult { content, .. } => content.chars().count(),
                Part::Opaque { data } => data.len(),
            })
            .sum()
    }
}

/// Palier de modèle demandé par l'agent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Small,
    #[default]
    Default,
    Large,
}

/// Où tourne le modèle. Décidé par le cœur, jamais par l'agent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Location {
    #[default]
    Local,
    Cloud,
}

impl Location {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Cloud => "cloud",
        }
    }
}

/// Pourquoi l'agent appelle le modèle.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    #[default]
    Turn,
    Compaction,
    Extraction,
}

/// Pourquoi le modèle s'est arrêté.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    End,
    ToolCalls,
    MaxTokens,
    Refused,
}

/// Tokens comptés par le fournisseur (ou estimés s'il ne dit rien).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Millionièmes d'euro, estimés avec le prix du modèle.
    #[serde(default)]
    pub cost_micro: u64,
}

impl Usage {
    pub fn total(&self) -> u64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }
}

/// Un outil tel que le modèle le voit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    /// JSON Schema des arguments.
    pub input_schema: Value,
}

/// Ce que l'agent demande au cœur (`invoke_model`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRequest {
    /// Clé d'idempotence : rejouer le même `op` rend la même réponse, sans
    /// nouvel appel ni nouveau débit.
    pub op: String,
    pub task: TaskId,
    #[serde(default)]
    pub tier: Tier,
    pub messages: Vec<Message>,
    /// Le cœur ajoute les outils de la tâche (liste figée).
    #[serde(default = "yes")]
    pub with_tools: bool,
    #[serde(default = "default_max_output")]
    pub max_output_tokens: u32,
    #[serde(default)]
    pub purpose: Purpose,
}

fn yes() -> bool {
    true
}

fn default_max_output() -> u32 {
    1024
}

/// Ce que le cœur envoie à `hubio-modeld`. Ni agent, ni tâche.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatRequest {
    /// Numéro d'appel opaque, pour les journaux de modeld.
    pub call: String,
    pub tier: Tier,
    pub location: Location,
    pub messages: Vec<Message>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolDef>,
    pub max_output_tokens: u32,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u32,
    /// The pictures the tools gave, put there by the core at the last moment:
    /// never by an agent, never in the journal.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<Picture>,
}

/// A picture for the model to look at, with the result of a tool.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    /// The call whose result it is ([`Part::ToolResult`]).
    pub result: String,
    /// A JPEG, in base64.
    pub jpeg: String,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({}, {} bytes)", self.result, self.jpeg.len())
    }
}

fn default_timeout() -> u32 {
    120_000
}

/// About what a picture counts for, at most.
pub const PICTURE_TOKENS: u64 = 1600;

impl ChatRequest {
    /// The pictures of this result.
    pub fn pictures_of<'a>(&'a self, result: &'a str) -> impl Iterator<Item = &'a str> {
        self.pictures
            .iter()
            .filter(move |p| p.result == result)
            .map(|p| p.jpeg.as_str())
    }

    /// Estimation grossière des tokens d'entrée : caractères / 3.
    pub fn estimated_input(&self) -> u64 {
        let chars: usize = self.messages.iter().map(Message::chars).sum::<usize>()
            + self
                .tools
                .iter()
                .map(|t| t.name.len() + t.description.len() + t.input_schema.to_string().len())
                .sum::<usize>();
        (chars as u64).div_ceil(3) + PICTURE_TOKENS * self.pictures.len() as u64
    }
}

/// La réponse du modèle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatReply {
    pub message: Message,
    pub stop: StopReason,
    pub usage: Usage,
    /// Pour l'audit ; l'agent n'en fait rien.
    pub model: String,
    pub location: Location,
    /// La fenêtre du modèle qui a servi l'appel, remplie par `hubio-modeld` :
    /// la boucle s'en sert pour savoir quand compacter.
    #[serde(default)]
    pub context: ContextLimits,
}

/// La fenêtre de contexte d'un modèle, telle que la boucle la voit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContextLimits {
    /// Taille de la fenêtre, en tokens (0 = inconnue : pas de compaction).
    pub window: u64,
    /// Seuil de compaction réglé pour ce modèle, en tokens (0 = le seuil
    /// par défaut de la boucle, une part de la fenêtre).
    pub compact_at: u64,
}

/// Un appel qui a échoué.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{detail}")]
pub struct ModelError {
    /// Réessayer a une chance de marcher (délai, surcharge).
    pub retryable: bool,
    pub detail: String,
    /// La demande est partie chez le fournisseur : elle a pu coûter.
    #[serde(default)]
    pub sent: bool,
    /// Ce que le fournisseur a compté, s'il l'a dit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    /// Le fournisseur a refusé la demande parce qu'elle dépasse la fenêtre
    /// du modèle : la boucle compacte puis réessaie.
    #[serde(default, skip_serializing_if = "is_false")]
    pub context_exceeded: bool,
    /// Le fournisseur a refusé pour quota ou débit (HTTP 429) : Settings ›
    /// Safety › model.quota décide (attendre, passer au local, arrêter).
    #[serde(default, skip_serializing_if = "is_false")]
    pub quota: bool,
    /// Le cœur a passé la tâche au modèle local (Settings › Safety ›
    /// model.quota / model.offline) : la boucle refait l'appel aussitôt,
    /// sans compter un essai.
    #[serde(default, skip_serializing_if = "is_false")]
    pub fallback: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl ModelError {
    pub fn before_send(detail: impl Into<String>) -> Self {
        Self {
            retryable: false,
            detail: detail.into(),
            sent: false,
            usage: None,
            context_exceeded: false,
            quota: false,
            fallback: false,
        }
    }
}

/// Réponse du cœur à `invoke_model`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ModelState {
    Done {
        reply: ChatReply,
    },
    /// Refusé : capability absente, budget, tâche arrêtée. `request` vaut 0
    /// pour un refus temporaire non enregistré.
    Denied {
        request: RequestId,
        reason: String,
    },
    Failed {
        error: ModelError,
    },
    /// En attente de l'accord de l'utilisateur (demande `request`) : la même
    /// op se refait une fois la demande résolue.
    Pending {
        request: RequestId,
        reason: String,
    },
}

/// Un modèle que `hubio-modeld` sait servir.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub provider: String,
    pub tiers: Vec<Tier>,
    pub location: Location,
    /// Taille de la fenêtre, en tokens (0 = inconnue).
    #[serde(default)]
    pub context_window: u64,
    /// Seuil de compaction, en tokens (0 = défaut de la boucle). Comme les
    /// 400k de Claude Code : se règle par fournisseur dans `models.toml`.
    #[serde(default)]
    pub compact_at: u64,
    /// Sait appeler des outils.
    #[serde(default)]
    pub tools: bool,
    /// Prix en millionièmes d'euro par million de tokens (entrée, sortie).
    #[serde(default)]
    pub price_in: u64,
    #[serde(default)]
    pub price_out: u64,
}

/// Où en est une tâche de la liste d'un agent (`todo_write`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TodoStatus {
    #[default]
    Pending,
    InProgress,
    Done,
}

/// Une ligne de la liste de tâches qu'un agent publie pour dire où il en
/// est. Du texte de l'agent : montré tel quel, il ne donne aucun droit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoItem {
    pub title: String,
    #[serde(default)]
    pub status: TodoStatus,
}

/// One of an agent's task lists. A conversation can hold several at once,
/// and a later reply can pick one up again: each reply that writes to a list
/// keeps its own state of it, and the most recent one (`updated`) is the
/// list as it stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoList {
    /// Unique across the OS: the task that created it, then `.2`, `.3`… for
    /// the next lists of that same task.
    pub id: String,
    /// What the list is about, when the agent says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub items: Vec<TodoItem>,
    /// The journal event that last wrote it.
    #[serde(default)]
    pub updated: u64,
}

impl TodoList {
    pub fn done(&self) -> usize {
        self.items
            .iter()
            .filter(|i| i.status == TodoStatus::Done)
            .count()
    }
    /// Something is left to do.
    pub fn is_open(&self) -> bool {
        self.done() < self.items.len()
    }
}

/// Un choix proposé à l'utilisateur dans une question d'agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionOption {
    pub label: String,
    /// Ce qui se passe si l'utilisateur le choisit.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

/// Une question qu'un agent pose à l'utilisateur (`ask_user`), avec ses
/// choix. Du texte de l'agent : montré tel quel, il ne donne aucun droit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    /// Son numéro, dans la même suite que les demandes d'accord.
    pub request: u64,
    /// L'appel d'outil qui l'a posée.
    pub op: String,
    pub question: String,
    pub options: Vec<QuestionOption>,
    /// Le choix que l'agent conseille (rang dans `options`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended: Option<u32>,
    /// Le choix de l'utilisateur, une fois fait.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<u32>,
}

/// Pourquoi un thread réveille l'orchestrateur qui l'a lancé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WakeReason {
    /// Le thread a fini, avec son résultat.
    Done,
    /// Le thread est arrêté faute de budget.
    Budget,
    /// Le thread a échoué (l'agent a renoncé).
    Failed,
    /// L'utilisateur a écrit dans le thread un message qui vise un autre
    /// sujet ; l'agent du thread le renvoie à l'orchestrateur.
    Redirected,
}

/// Ce qui a créé une tâche de réveil : le cœur, parce que des threads de
/// l'orchestrateur ont changé d'état (voir `docs/accueil.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wake {
    /// Les threads qui réveillent.
    pub threads: Vec<u64>,
    pub reason: WakeReason,
    /// 1 pour un réveil par un thread d'une demande de l'utilisateur, 2
    /// pour un réveil par un thread lancé pendant un réveil, etc.
    pub depth: u32,
}

/// Réglages de l'interface (page Réglages). Le cœur ne fait que les garder :
/// c'est l'interface qui les applique.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InterfacePreferences {
    /// Couper les déplacements animés de l'interface (les fondus courts
    /// restent). Servo ne connaît pas `prefers-reduced-motion`.
    pub reduce_motion: bool,
    /// La taille du modal de Hubio (Super+K) en conversation, choisie à la
    /// souris. Absente : la taille par défaut.
    pub modal: Option<ModalLayout>,
    /// Le moteur des recherches Web que l'utilisateur lance lui-même
    /// (Super+T, « Search the Web » de Super+K).
    pub web_search: WebSearch,
    /// La taille de l'interface, en pour cent (250 : un pixel CSS fait 2,5
    /// pixels de l'écran). Absente : automatique, d'après l'écran (le shell
    /// la choisit). Entre [`SCALE_MIN`] et [`SCALE_MAX`].
    pub scale: Option<u16>,
    /// Dark, light, or light by day.
    pub theme: Theme,
    /// The one colour of links, choices and focus.
    pub accent: Accent,
    /// What is drawn behind the pages.
    pub backdrop: Backdrop,
    /// Don't keep what is copied (Super+V then shows nothing).
    pub clipboard_off: bool,
}

/// Settings › Appearance. The home page applies them; the apps follow.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
    /// Light by day, dark in the evening.
    Auto,
}

/// Amber is missing on purpose: it means "waits for you".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    #[default]
    Periwinkle,
    Sky,
    Teal,
    Green,
    Rose,
    Violet,
    Coral,
    Graphite,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backdrop {
    #[default]
    Glow,
    Plain,
    Aurora,
    Dusk,
    Meadow,
    Paper,
}

/// La plus petite taille d'interface réglable, en pour cent.
pub const SCALE_MIN: u16 = 50;
/// La plus grande taille d'interface réglable, en pour cent.
pub const SCALE_MAX: u16 = 400;

/// La place du modal de Hubio en conversation : ses marges à gauche et à
/// droite en millièmes de la largeur de l'écran (il peut donc être décentré),
/// et la largeur de la carte d'un thread ouvert, en pixels CSS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModalLayout {
    pub left: u16,
    pub right: u16,
    pub thread: u16,
}

/// Un moteur de recherche Web : la page de ses résultats s'ouvre en visite.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WebSearch {
    #[default]
    Duckduckgo,
    Google,
    Bing,
    Brave,
    Ecosia,
}

/// Settings › Web search : le moteur que les agents utilisent (sans clé
/// d'API : `hubio-webd` lit sa page de résultats), et ceux à essayer
/// ensuite quand il échoue (captcha, page changée).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebSearchPreferences {
    /// L'identifiant du moteur (voir [`WEB_ENGINES`]).
    pub engine: String,
    /// Essayer les autres moteurs, dans l'ordre de [`WEB_ENGINES`], quand
    /// celui-ci ne donne rien.
    pub fallback: bool,
    /// L'adresse d'une instance SearXNG (moteur `searxng`), vide sinon.
    pub searxng: String,
}

impl Default for WebSearchPreferences {
    fn default() -> Self {
        Self {
            engine: WEB_ENGINES[0].0.into(),
            fallback: true,
            searxng: String::new(),
        }
    }
}

/// Les moteurs connus, dans l'ordre où les essayer : identifiant, nom, et
/// ce qu'il faut en savoir (affiché dans Settings). Les mêmes que
/// `hubio_web::Engine::ALL`.
pub const WEB_ENGINES: [(&str, &str, &str); 9] = [
    (
        "duckduckgo",
        "DuckDuckGo",
        "Default. Simple results page, rarely blocked.",
    ),
    ("bing", "Bing", ""),
    ("brave", "Brave Search", "Its links go through Brave first."),
    (
        "mojeek",
        "Mojeek",
        "Independent index; sometimes asks for a captcha.",
    ),
    (
        "startpage",
        "Startpage",
        "Google results; often blocks automated searches.",
    ),
    ("qwant", "Qwant", "Often blocks automated searches."),
    ("ecosia", "Ecosia", ""),
    (
        "google",
        "Google",
        "Usually asks for JavaScript or a captcha: last resort.",
    ),
    (
        "searxng",
        "SearXNG",
        "Your own or a public instance: set its address.",
    ),
];

impl WebSearchPreferences {
    /// Les moteurs à essayer, dans l'ordre : le choisi, puis (avec
    /// `fallback`) les autres. SearXNG seulement si son adresse est posée.
    pub fn engines(&self) -> Vec<String> {
        let known = |id: &str| WEB_ENGINES.iter().any(|(e, _, _)| *e == id);
        let usable = |id: &str| id != "searxng" || !self.searxng.trim().is_empty();
        let first = if known(&self.engine) && usable(&self.engine) {
            self.engine.as_str()
        } else {
            WEB_ENGINES[0].0
        };
        let mut out = vec![first.to_owned()];
        if self.fallback {
            out.extend(
                WEB_ENGINES
                    .iter()
                    .map(|(id, _, _)| *id)
                    .filter(|id| *id != first && usable(id))
                    .map(str::to_owned),
            );
        }
        out
    }

    /// Une valeur reçue de l'interface, vérifiée : moteur connu, adresse
    /// SearXNG en http(s) si elle est posée.
    pub fn check(&self) -> Result<(), String> {
        if !WEB_ENGINES.iter().any(|(e, _, _)| *e == self.engine) {
            return Err(format!("unknown search engine: {}", self.engine));
        }
        let s = self.searxng.trim();
        if !s.is_empty() {
            let rest = s
                .strip_prefix("https://")
                .or_else(|| s.strip_prefix("http://"))
                .ok_or("the SearXNG address must start with https:// or http://")?;
            let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
            if authority.is_empty()
                || authority.contains(['@', '\\', ' '])
                || s.chars().any(char::is_whitespace)
            {
                return Err(
                    "the SearXNG address needs a host, without a user name or password".into(),
                );
            }
        }
        if self.engine == "searxng" && s.is_empty() {
            return Err("set the SearXNG address to use it".into());
        }
        Ok(())
    }
}

/// L'historique des conversations (Settings › Privacy) : combien de jours
/// on garde le texte des demandes, des réponses et des résultats d'outils
/// (les blocs du journal, et l'index de recherche). 0 : toujours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    pub keep_days: u32,
}

impl Default for History {
    fn default() -> Self {
        Self { keep_days: 30 }
    }
}

impl History {
    /// La durée de conservation ; `Duration::MAX` pour « toujours ».
    pub fn retention(self) -> std::time::Duration {
        if self.keep_days == 0 {
            std::time::Duration::MAX
        } else {
            std::time::Duration::from_secs(u64::from(self.keep_days) * 24 * 3600)
        }
    }
}

/// Actions (appels d'outils) permises par pas, pour le plafond d'actions
/// d'une réponse : `max_tool_calls` de la boucle d'agent.
pub const ACTIONS_PER_STEP: u32 = 16;

/// Les garde-fous des agents (Settings › Limits). Ils valent pour chaque
/// réponse d'un agent, Hubio ou un thread : l'utilisateur ne choisit plus de
/// budget par tâche (décision 31). 0 = pas de limite.
///
/// Défauts tirés des pratiques des SDK d'agents : une limite de tours de
/// modèle par réponse (OpenAI Agents SDK : 10 ; Claude Agent SDK : aucune,
/// mais un budget conseillé en production) et un plafond de dépense.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    /// Appels au modèle par réponse. Atteint, l'agent fait une pause et
    /// l'utilisateur peut le laisser continuer.
    pub steps_per_reply: u32,
    /// Durée de travail d'une réponse, en minutes.
    pub minutes_per_reply: u32,
    /// Dépense dans le nuage par jour (UTC), en centimes d'euro (l'unité
    /// des coûts du cœur, `cost_micro`). Ne compte que chez un fournisseur
    /// dont `models.toml` donne les prix ; une offre gratuite coûte 0.
    pub cloud_cents_per_day: u32,
    /// Threads qui travaillent en même temps.
    pub threads_at_once: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            steps_per_reply: 30,
            minutes_per_reply: 15,
            cloud_cents_per_day: 200,
            threads_at_once: 8,
        }
    }
}

impl Limits {
    /// Le budget d'une réponse : tours de modèle, durée, et un plafond
    /// d'actions tiré des tours (un tour de la boucle appelle au plus
    /// [`ACTIONS_PER_STEP`] outils), pour qu'un agent qui ne passe pas par
    /// le modèle du cœur reste borné aussi.
    pub fn reply_budget(&self) -> crate::protocol::Budget {
        crate::protocol::Budget {
            turns: self.steps_per_reply,
            wall_ms: u64::from(self.minutes_per_reply) * 60_000,
            actions: self.steps_per_reply.saturating_mul(ACTIONS_PER_STEP),
            ..Default::default()
        }
    }
}

/// Où tournent les modèles : le choix de l'utilisateur (page Réglages, ou
/// `[models]` dans `policy.toml`). Le cœur l'applique à chaque appel, après
/// les étiquettes : une tâche `private` reste en local quoi qu'il arrive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelPreferences {
    /// Où envoyer une tâche que rien n'oblige à garder en local. Défaut :
    /// local. Le nuage exige aussi `model:cloud:invoke` dans le manifeste.
    pub prefer: Location,
    /// La machine a-t-elle un modèle local utilisable ? Sans lui, une tâche
    /// `private` ne peut appeler aucun modèle tant que l'utilisateur n'a pas
    /// levé l'étiquette.
    pub local: bool,
    /// Une tâche `private` (elle a touché aux fichiers personnels) reste sur
    /// la machine. Défaut : oui. Désactivé par l'utilisateur, elle suit la
    /// préférence comme les autres (le reste des étiquettes s'applique).
    pub private_local: bool,
}

impl Default for ModelPreferences {
    fn default() -> Self {
        Self {
            prefer: Location::Local,
            local: true,
            private_local: true,
        }
    }
}

/// Une clé d'API. Jamais affichée : `Debug` la masque, pour qu'aucun
/// journal ne la recopie par mégarde. Elle va de l'interface à
/// `hubio-modeld` en passant par le cœur, qui ne la garde pas.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ApiKey(pub String);

impl std::fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ApiKey(***)")
    }
}

/// Changer le fournisseur dans le nuage (page Réglages).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CloudUpdate {
    /// Un fournisseur du catalogue ([`CloudStatus::providers`]), ou `""`
    /// pour n'en avoir aucun.
    pub provider: String,
    /// Le modèle, tel que le fournisseur le nomme (`mistral-small-latest`).
    #[serde(default)]
    pub model: String,
    /// Une nouvelle clé. Absente : garder celle qui est enregistrée.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<ApiKey>,
    /// Oublier la clé enregistrée.
    #[serde(default)]
    pub forget_key: bool,
    /// For the provider whose address the user gives
    /// ([`CloudProvider::custom`]). Absent: keep the saved one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<CustomEndpoint>,
}

/// An OpenAI-compatible service the user gives the address of.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CustomEndpoint {
    /// The base address, as the service documents it
    /// (`https://api.example.com/v1`).
    pub url: String,
    /// Price in millionths per million tokens, for the daily spending limit.
    /// 0: free, or not counted.
    pub price_in: u64,
    pub price_out: u64,
    /// The model's context window, in tokens (0: a careful default).
    pub context_window: u64,
}

/// A saved key, recognizable but never shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudKey {
    pub provider: String,
    /// Its last 4 characters.
    pub hint: String,
}

/// Un modèle proposé pour un fournisseur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudModel {
    pub id: String,
    pub name: String,
    /// Une phrase pour aider à choisir.
    pub note: String,
}

/// Un fournisseur dans le nuage que `hubio-modeld` sait joindre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudProvider {
    pub id: String,
    pub name: String,
    /// Où créer une clé.
    pub key_url: String,
    /// Ce que l'offre gratuite permet, et ce qu'elle coûte en confidentialité.
    pub note: String,
    pub models: Vec<CloudModel>,
    /// Le modèle proposé d'office.
    pub default_model: String,
    /// The user gives the address ([`CustomEndpoint`]); the key is optional.
    #[serde(default)]
    pub custom: bool,
}

/// Le fournisseur dans le nuage choisi, tel que `hubio-modeld` le voit. La
/// clé n'en sort jamais : seulement si elle existe, et ses 4 derniers
/// caractères pour la reconnaître.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudStatus {
    /// `""` : aucun.
    pub provider: String,
    pub model: String,
    pub key_set: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_hint: Option<String>,
    /// Everything needed is there: calls can go to this provider.
    #[serde(default)]
    pub ready: bool,
    /// Every saved key, one per provider at most.
    #[serde(default)]
    pub keys: Vec<CloudKey>,
    /// The saved address of the custom provider, kept while another
    /// provider is in use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<CustomEndpoint>,
    /// Les fournisseurs du catalogue.
    pub providers: Vec<CloudProvider>,
    /// Les modèles dans le nuage écrits dans `/etc/hubio/models.toml`, en
    /// plus du réglage (identifiants).
    #[serde(default)]
    pub configured: Vec<String>,
}

/// Ce que le cœur peut demander à `hubio-modeld` (JSON ligne à ligne, même
/// forme que le protocole du cœur).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum ModeldRequest {
    ListModels,
    /// Estimation des tokens d'entrée.
    Count(ChatRequest),
    Chat(ChatRequest),
    /// The same call, its text sent as it is written: any number of
    /// `{"delta": "…"}` lines ([`Delta`]), then the usual response line.
    ChatStream(ChatRequest),
    /// Le fournisseur dans le nuage choisi par l'utilisateur.
    GetCloud,
    /// Le changer (clé comprise) ; rend le nouveau [`CloudStatus`].
    SetCloud(CloudUpdate),
    /// Un tout petit appel au modèle dans le nuage, pour vérifier la clé.
    TestCloud,
}

/// A piece of a reply being written (`chat_stream`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delta {
    pub delta: String,
}

/// Pourquoi modeld ne répond pas, en clair : sans socket, il n'est pas
/// lancé (ou un autre processus l'a effacée) ; refusée, il s'est arrêté.
fn unreachable(socket: &Path, e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => format!(
            "hubio-modeld unreachable: no socket at {} (is it running?)",
            socket.display()
        ),
        std::io::ErrorKind::ConnectionRefused => {
            format!("hubio-modeld unreachable: it stopped ({e})")
        }
        _ => format!("hubio-modeld unreachable: {e}"),
    }
}

/// Client synchrone de `hubio-modeld`, pour le cœur. Une connexion par
/// appel : rien à garder entre deux appels, et un démon relancé ne casse
/// rien.
pub struct ModeldClient {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

impl ModeldClient {
    pub fn connect(socket: impl AsRef<Path>, timeout: Duration) -> std::io::Result<Self> {
        let stream = UnixStream::connect(socket)?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        Ok(Self {
            writer: stream.try_clone()?,
            reader: BufReader::new(stream),
        })
    }

    pub fn call(&mut self, request: &ModeldRequest) -> anyhow::Result<Response> {
        self.call_streaming(request, &mut |_| {})
    }

    /// Like [`Self::call`]; `on_delta` gets each piece of text that comes
    /// before the response.
    pub fn call_streaming(
        &mut self,
        request: &ModeldRequest,
        on_delta: &mut dyn FnMut(&str),
    ) -> anyhow::Result<Response> {
        let mut line = serde_json::to_vec(request)?;
        line.push(b'\n');
        self.writer.write_all(&line)?;
        loop {
            let mut answer = String::new();
            anyhow::ensure!(
                self.reader.read_line(&mut answer)? > 0,
                "hubio-modeld closed the connection"
            );
            match serde_json::from_str::<Delta>(&answer) {
                Ok(piece) => on_delta(&piece.delta),
                Err(_) => return Ok(serde_json::from_str(&answer)?),
            }
        }
    }

    /// Une requête de réglage (`get_cloud`, `set_cloud`, `test_cloud`) :
    /// le résultat, ou l'erreur que rend modeld.
    pub fn request<T: serde::de::DeserializeOwned>(
        socket: impl AsRef<Path>,
        request: &ModeldRequest,
        timeout: Duration,
    ) -> anyhow::Result<T> {
        let socket = socket.as_ref();
        let mut client = Self::connect(socket, timeout)
            .map_err(|e| anyhow::anyhow!("{}", unreachable(socket, &e)))?;
        let response = client.call(request)?;
        if !response.ok {
            anyhow::bail!(
                "{}",
                response.error.unwrap_or_else(|| "unknown error".into())
            );
        }
        Ok(serde_json::from_value(
            response.result.unwrap_or(Value::Null),
        )?)
    }

    /// Un appel de modèle. Toute panne devient une [`ModelError`] : partie
    /// ou non chez le fournisseur, c'est modeld qui le dit.
    pub fn chat(socket: impl AsRef<Path>, request: &ChatRequest) -> Result<ChatReply, ModelError> {
        Self::chat_streaming(socket, request, &mut |_| {})
    }

    /// Like [`Self::chat`]; `on_delta` gets the text as the model writes it.
    pub fn chat_streaming(
        socket: impl AsRef<Path>,
        request: &ChatRequest,
        on_delta: &mut dyn FnMut(&str),
    ) -> Result<ChatReply, ModelError> {
        let timeout = Duration::from_millis(u64::from(request.timeout_ms) + 5_000);
        let socket = socket.as_ref();
        let mut client = Self::connect(socket, timeout)
            .map_err(|e| ModelError::before_send(unreachable(socket, &e)))?;
        let response = client
            .call_streaming(&ModeldRequest::ChatStream(request.clone()), on_delta)
            .map_err(|e| ModelError {
                retryable: true,
                detail: format!("exchange with hubio-modeld interrupted: {e}"),
                // On ne sait pas : compter comme envoyé, par prudence.
                sent: true,
                usage: None,
                context_exceeded: false,
                quota: false,
                fallback: false,
            })?;
        let result = response.result.unwrap_or(Value::Null);
        if response.ok {
            serde_json::from_value(result)
                .map_err(|e| ModelError::before_send(format!("unreadable answer: {e}")))
        } else {
            Err(serde_json::from_value(result).unwrap_or_else(|_| {
                ModelError::before_send(response.error.unwrap_or_else(|| "unknown error".into()))
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn wire_format() {
        let req = ModeldRequest::Chat(ChatRequest {
            call: "c1".into(),
            tier: Tier::Default,
            location: Location::Local,
            messages: vec![Message::text(Role::User, "bonjour")],
            tools: vec![],
            max_output_tokens: 10,
            timeout_ms: 1000,
            pictures: vec![],
        });
        let v = serde_json::to_value(&req).unwrap();
        assert_eq!(v["method"], "chat");
        assert_eq!(
            v["params"]["messages"][0],
            json!({"role": "user", "parts": [{"type": "text", "text": "bonjour"}]})
        );
        let back: ModeldRequest = serde_json::from_value(v).unwrap();
        assert_eq!(back, req);

        let invoke: ModelRequest = serde_json::from_value(json!({
            "op": "1.0", "task": 1, "messages": [{"role": "user", "parts": [{"type": "text", "text": "x"}]}]
        }))
        .unwrap();
        assert_eq!(invoke.tier, Tier::Default);
        assert!(invoke.with_tools);
        assert_eq!(invoke.max_output_tokens, 1024);
    }

    #[test]
    fn estimate_counts_tools_too() {
        let mut req = ChatRequest {
            call: String::new(),
            tier: Tier::Small,
            location: Location::Local,
            messages: vec![Message::text(Role::User, "abcdef")],
            tools: vec![],
            max_output_tokens: 1,
            timeout_ms: 1,
            pictures: vec![],
        };
        assert_eq!(req.estimated_input(), 2);
        req.tools.push(ToolDef {
            name: "fs_list".into(),
            description: "liste".into(),
            input_schema: json!({}),
        });
        assert!(req.estimated_input() > 2);
    }
}
