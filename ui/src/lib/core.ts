// Client du cœur Hubio. Toute communication passe par des requêtes
// hubio://core/<méthode>?params=<JSON>, que le shell intercepte et confie au
// cœur. Les types suivent wit/hubio.wit (interface « user »).

import type { Appearance } from "./look.js";
import type { Labels, StreamPage } from "./agent-events.js";
import { rememberShortcuts, type ShortcutSettings } from "./shortcuts.svelte.js";
import type { PreviewCard } from "./hubs.js";

export type TaskState =
  | "running"
  | "suspended"
  | "cancelled"
  | "done"
  | "failed";

/** Pourquoi une tâche suspendue attend. */
export type SuspendReason = "approval" | "paused" | "budget";

/** Budget ou consommation, par dimension. Pour une limite, 0 = pas de limite. */
export interface Budget {
  actions: number;
  turns: number;
  tokens: number;
  cost_micro: number;
  wall_ms: number;
}

export type Dimension = keyof Budget;

/**
 * Réponse à une demande : refuser, autoriser une fois, pour toute la tâche,
 * ou pour le même agent dans tout le hub de la tâche.
 */
export type Resolution = "deny" | "once" | "for_task" | "for_hub" | "always";

export interface Task {
  id: number;
  /** The full request, as it was written. */
  description: string;
  /** A short title for thread lists (3 to 6 words), written by Hubio when it
   *  delegates, otherwise cut from the request. Absent from an older core. */
  title?: string;
  /** One line on how it ended: the start of its summary, or why it failed. */
  outcome?: string;
  /** What the system adds under its report: work it took back. */
  taken_back?: string;
  /** The journal event that marked the thread as seen (mark_thread_seen). */
  seen?: number;
  /** Time of its last event (ms since the epoch): its age in lists. */
  updated_ms?: number;
  budget: number;
  used: number;
  state: TaskState;
  suspended?: SuspendReason;
  limits: Budget;
  spent: Budget;
  reserved: Budget;
  /** La dimension épuisée quand la tâche est suspendue faute de budget. */
  exhausted?: Dimension;
  agent?: string;
  /** La tâche de l'orchestrateur qui a lancé celle-ci : c'est alors un « thread ». */
  parent?: number;
  /** Le hub où la tâche travaille ; ses threads en héritent. */
  hub?: string;
  /** La conversation de Hubio où figure la demande (décision 47) : le hub où
   *  elle a été faite, absente pour Hubio Omniscient. Ne change pas ensuite. */
  conversation?: string;
  /** Dernier événement du journal de la tâche. */
  last: number;
  /** Autorisations « pour cette tâche ». */
  grants?: string[];
  /** Étiquettes de ce que la tâche a touché (privé, non fiable). */
  labels: Labels;
  /** La liste de tâches publiée par l'agent (outil todo_write) : la dernière écrite. */
  todo?: import('./agent-events.js').TodoItem[];
  /** Every list this reply wrote to, as it left them, the last written at the end. */
  todo_lists?: import('./agent-events.js').TodoList[];
  /** Les questions posées à l'utilisateur (outil ask_user) et leurs réponses. */
  questions?: import('./agent-events.js').Question[];
  /** Une tâche de réveil : créée par le cœur parce que des threads de l'orchestrateur ont changé d'état. */
  wake?: { threads: number[]; reason: 'done' | 'budget' | 'failed' | 'redirected'; depth: number };
  /** Réveillé, l'orchestrateur a choisi de ne rien dire (outil reply_skip). */
  silent?: boolean;
  /** Une suite de thread : le thread (sa tâche de départ) que cette tâche continue avec un nouveau message. */
  follows?: number;
  /** Qui a écrit le message d'une suite de thread. */
  written_by?: 'user' | 'orchestrator';
  /** Le message a été renvoyé à Hubio (il visait un autre sujet) : la ligne de l'agent. */
  redirected?: string;
  /** Le thread où Hubio a confié ce message renvoyé. */
  routed_to?: number;
  /** Lancée par Hubio pour un message renvoyé par un autre thread : la suite d'où il vient. */
  forwarded_from?: number;
  /** Une tâche que le système lance de lui-même (`home` : Hubio arrange le
   *  Home) : pas un thread ni une réponse de la conversation. */
  purpose?: string;
  /** A routine of the agenda sent this request: its title. */
  routine?: string;
  /** A message Hubio sent from its conversation in another hub (hub_message):
   *  approved by the user, not typed by them. `from_hub`: absent for Hubio
   *  Omniscient. `from_agent`: the connected agent that wrote it instead. `answer`: what went back there, once it did. */
  message?: { from_task: number; from_hub?: string; from_agent?: string; answer?: string };
  /** Côté interface seulement (#lib/threads.js) : le dernier tour d'un thread replié, celui qui attend. */
  turn?: number;
  /** Interface only (#lib/threads.js): the newest event of all its turns. */
  newest?: number;
  /** Le premier chemin non fiable touché. */
  untrusted_from?: string;
  /** Le plan approuvé en vigueur. */
  plan?: ApprovedPlan;
}

/** Un événement du journal d'une tâche (contenus déchiffrés par le cœur). */
export interface TaskEvent {
  seq: number;
  ts_ms: number;
  task: number;
  kind: string;
  op?: string;
  body: Record<string, unknown>;
}

/** What a connected agent may do; Settings › Safety still decides about each action. */
export type ConnectionAccess = "read" | "full";

/** How far it goes into Hubio's own Home or memory, or your profile. Off by default. */
export type OwnAccess = "off" | "read" | "write";

/** An agent that runs elsewhere (Claude Code…) and drives Hubio over MCP. */
export interface Connection {
  id: string;
  name: string;
  access: ConnectionAccess;
  home: OwnAccess;
  memory: OwnAccess;
  profile: OwnAccess;
  /** Its threads, and messages to Hubio in a hub. */
  threads: OwnAccess;
  /** Never "write": nobody writes it. */
  timeline: OwnAccess;
  appearance: OwnAccess;
  /** What it writes about you waits for your yes. */
  review: boolean;
  enabled: boolean;
  created_ms: number;
  last_used_ms?: number | null;
  /** What the client says it is. */
  client?: string | null;
  /** How many works it has open. */
  working: number;
}

export interface Connections {
  connections: Connection[];
  /** hubio-mcpd, as it last introduced itself. */
  service: {
    running: boolean;
    url?: string | null;
    /** The command of its stdio form, for clients that start their servers. */
    command: string[];
    /** The WSL distribution it runs in. */
    distro?: string | null;
  };
}

/** The token comes once, when it is made. */
export interface ConnectionSecret {
  connection: Connection;
  token?: string | null;
}

/** The identifier of an agent that connects from outside. */
export const isConnected = (id?: string) => !!id?.startsWith("connected.");

export interface PendingRequest {
  request: number;
  task: number;
  component: string;
  capability: string;
  reason: string;
  /** Étiquettes de la tâche au moment de la demande. */
  labels: Labels;
  untrusted_from?: string;
  /** La raison du cœur : la règle ou la case de Settings › Safety qui fait demander. */
  why?: string;
  /** Pour un appel d'outil : l'outil et ses arguments (un plan pour plan_propose). */
  tool?: string;
  arguments?: Record<string, unknown>;
  /** Toutes les capabilities qu'exige l'outil. */
  capabilities?: string[];
  /** What it would do, in the core's words (an item of the agenda by its title). */
  says?: string;
  /** Carte posée par une étiquette : ni « Always » ni « in this hub ». */
  label_card?: boolean;
  /** A routine asks for the cloud model: "Always" is for that routine. */
  routine_card?: boolean;
}

/** What "Always" means on this card. */
export const alwaysTitle = (p: PendingRequest) =>
  p.routine_card
    ? "Each time this routine runs. Change it in the routine, in Agenda"
    : "Always allow this exact action for this agent. Remove it any time in Settings › Safety › Exceptions";

/** « Always » a un sens sur cette carte (le cœur refuse sinon). */
export function canAlways(p: PendingRequest): boolean {
  if (p.routine_card) return true;
  const caps = [p.capability, ...(p.capabilities ?? [])];
  return (
    !p.label_card &&
    !!p.tool &&
    p.tool !== "plan_propose" &&
    !caps.some((c) => c.split(":").slice(1).join(":").includes("*")) &&
    p.tool !== "hub_attach_task" &&
    p.capability !== "model:cloud:private" &&
    !caps.some((c) => c.startsWith("memory:") || c === "agenda:routine:write" || c.endsWith(":attach") || (c.startsWith("hub:") && c.endsWith(":update") && p.component !== "org.hubio.assistant"))
  );
}

/** The core's question before a private task goes to the cloud model: the
 *  user can also say once and for all that it may (cloud-consent.ts). */
export const asksForCloud = (p: PendingRequest) =>
  !p.tool && p.capability === "model:cloud:private" && !p.routine_card && !isConnected(p.component);

/** Une étape d'un plan : un appel d'outil exact. */
export interface PlanStep {
  tool: string;
  arguments: Record<string, unknown>;
}

/** Le plan approuvé en vigueur pour une tâche. */
export interface ApprovedPlan {
  summary: string;
  steps: PlanStep[];
  used: boolean[];
  before_untrusted: boolean;
}

export type RequestState =
  | { status: "allowed"; request: number; reason: string }
  | { status: "pending"; request: number; reason: string }
  | { status: "denied"; request: number; reason: string };

export interface Component {
  id: string;
  name: string;
  version: string;
  kind: "app" | "agent" | "service";
  entry: string;
  capabilities: string[];
  provides: string[];
}

/** La table `[agent]` d'un agent déclaratif. */
export interface AgentSection {
  tier: string;
  tools: string[];
  skills: string[];
  plan: string;
  limits: { actions: number; turns: number; tokens: number; "wall-ms": number };
}

/** D'où vient un composant : livré avec Hubio, créé par l'utilisateur (ou
 * par un agent à sa demande), installé depuis une autre source. */
export type Origin = "system" | "user" | "external";

/** Un composant sur la page Composants (`components_overview`). */
export interface ComponentView {
  id: string;
  name: string;
  version: string;
  kind: "app" | "agent" | "service";
  origin: Origin;
  enabled: boolean;
  /** Hubio, l'agent natif : il ne se désactive pas. */
  essential: boolean;
  /** enabled, disabled, ou pending (app dont les droits attendent l'approbation). */
  state: "enabled" | "disabled" | "pending";
  capabilities: string[];
  provides: string[];
  entry: string;
  /** Un composant externe : d'où et quand. */
  installed: {
    source: string;
    version: string;
    installed_ms: number;
    by: string;
  } | null;
  /** Service : ses outils ; agent : les noms des outils qu'il utilise. */
  tools?: { name: string; description: string }[] | string[];
  runtime?: string;
  tasks?: { active: number; total: number };
  approved?: boolean;
  /** Agent ou service installé : une version plus récente qui peut faire plus (droits, outils, plan, limites) attend ton accord ; `added` le dit en clair. */
  pending_update?: { version: string; added: string[]; capabilities: string[] };
}

/** Les données propres d'une app (clé-valeur, base SQLite), gardées par le
 * cœur (`app_data`, crates/hubio-core/src/appdata.rs). Tailles en octets. */
export interface AppData {
  app: string;
  kv: { bytes: number; keys?: number; quota: number };
  db: { bytes: number; quota: number };
  /** Copies quotidiennes, la plus récente d'abord (`date` : AAAA-MM-JJ). */
  snapshots: { id: string; date: string }[];
  /** L'état d'avant la dernière restauration est gardé (id `before-restore`). */
  before_restore: boolean;
}

/** Un paquet du Store : vérifié par le cœur (signature du registre ou de son éditeur). */
export interface StorePackage {
  id: string;
  version: string;
  kind: "app" | "agent" | "service";
  name: string;
  summary: string;
  /** Le nom de l'éditeur, garanti par le registre. */
  publisher: string;
  /** Publié par le registre lui-même (et non par un éditeur à qui il délègue). */
  official: boolean;
  /** Taille de l'archive, en octets. */
  size: number;
  /** La version installée, s'il y en a une. */
  installed: string | null;
  update: boolean;
  /** Un composant du système ou de l'utilisateur porte déjà ce nom. */
  blocked: string | null;
}

/** Le catalogue du Store (`store_catalog`). */
export interface StoreCatalog {
  configured: boolean;
  connected?: boolean;
  registry?: string;
  refreshed_ms?: number | null;
  expires_ms?: number | null;
  expired?: boolean;
  error?: string | null;
  /** Les éditeurs écartés à la dernière vérification (fichier expiré, absent, hors de son préfixe). */
  warnings?: string[];
  packages: StorePackage[];
}

/** Un service du système, sondé par le cœur. */
export interface SystemService {
  id: string;
  name: string;
  role: string;
  state: "running" | "unreachable" | "not_configured";
  detail: string;
}

export interface ComponentsOverview {
  components: ComponentView[];
  system: SystemService[];
  /** Les sortes installables (le dossier de l'utilisateur existe). */
  install: { app: boolean; agent: boolean; service: boolean };
}

/** Un composant en détail (`get_component`). */
export interface ComponentDetails {
  manifest: Component & { agent?: AgentSection };
  /** `AGENTS.md` d'un agent déclaratif. */
  instructions: string | null;
  origin: Origin;
  /** Agent de l'utilisateur : modifiable et supprimable. */
  editable: boolean;
  tasks: { active: number; total: number };
}

/** Un agent tel que l'utilisateur le compose (`create_agent`, `update_agent`). */
export interface AgentDraft {
  name: string;
  instructions: string;
  capabilities: string[];
  tools: string[];
  provides: string[];
  tier: "small" | "default" | "large" | string;
  plan: "never" | "sensitive" | "always" | string;
  turns: number;
}

/** Un outil du cœur (`tool_catalog`). */
export interface ToolInfo {
  name: string;
  description: string;
  effect: string;
  needs: { kind: string; actions: string[] };
}

/** Un droit d'une app, expliqué pour l'utilisateur (`list_apps`). */
export interface AppRight {
  capability: string;
  label: string;
  granted: boolean;
}

/** Une app et l'état de ses droits (`list_apps`). */
export interface AppInfo {
  id: string;
  name: string;
  version: string;
  origin: Origin;
  /** Écrite par un agent (le créateur d'apps), à la demande de l'utilisateur. */
  generated: boolean;
  description: string;
  /** L'agent qui l'a écrite, et le thread. */
  author?: string | null;
  task?: number | null;
  rights: AppRight[];
  /** Tous ses droits sont accordés. */
  approved: boolean;
  /** Sait servir de vue dans un hub (table [hub] du manifeste) : les types
   *  de ressources qu'elle y ouvre. */
  hub?: { opens: string[] } | null;
  /** L'icône fournie par l'app (hubio://app/<id>/icon.svg), à n'afficher
   *  que dans un <img> (un SVG d'une app tierce, jamais en ligne). */
  icon?: string | null;
  /** Une app Web : l'adresse de son site (docs/apps-web.md). */
  web?: string | null;
  /** Montre son activité dans Pulse (table [pulse]) : son étiquette. */
  pulse?: string | null;
}

/** Une écriture d'un agent qu'on peut défaire (`list_changes`). */
export interface Change {
  task: number;
  op: string;
  tool?: string;
  /** Le changement en clair, écrit par le cœur (« created the hub “Maths” »). */
  what?: string;
  /** move_back : le fichier a été déplacé de `to` vers `from` ; remove : `path` a été créé ;
   * les autres (app, hub) sont défaits par le cœur. */
  undo:
    | { op: "move_back"; from: string; to: string }
    | { op: "remove"; path: string }
    | { op: "revert"; path: string; before: string; after: string }
    | { op: "delete_app"; app: string }
    | { op: "delete_hub"; hub: string }
    | { op: "hub_remove"; hub: string; kind: string; target: string }
    | { op: "hub_restore"; hub: string };
  undone: boolean;
  ts_ms: number;
}

export interface AuditEntry {
  seq: number;
  ts_ms: number;
  actor: string;
  event: { type: string; [key: string]: unknown };
  prev: string;
  hash: string;
}

/** What changed in the core (`wait_changes`). */
export interface Changes {
  /** The last event of the journal. */
  seq: number;
  /** Grows with every piece of text of the replies being written. */
  live: number;
  /** The replies being written, by task: their text so far. */
  texts: Record<number, string>;
}

export class CoreError extends Error {}

/** Où tournent les modèles (page Réglages ; voir crates/hubio-core/src/settings.rs). */
export interface ModelPreferences {
  prefer: "local" | "cloud";
  /** Un modèle local est installé sur la machine. */
  local: boolean;
  /** Les tâches privées (fichiers personnels) restent sur la machine. */
  private_local: boolean;
}

export interface CloudModel {
  id: string;
  name: string;
  note: string;
}

export interface CloudProvider {
  id: string;
  name: string;
  key_url: string;
  note: string;
  models: CloudModel[];
  default_model: string;
  /** The user gives the address; the key is optional. */
  custom: boolean;
}

/** An OpenAI-compatible service, at an address the user gives. */
export interface CustomEndpoint {
  url: string;
  /** Price in millionths per million tokens (0: free, or not counted). */
  price_in: number;
  price_out: number;
  /** In tokens (0: a careful default). */
  context_window: number;
}

/** Le fournisseur dans le nuage, vu de hubio-modeld : jamais la clé. */
export interface CloudStatus {
  provider: string;
  model: string;
  key_set: boolean;
  key_hint?: string;
  /** Calls can go to this provider. */
  ready: boolean;
  /** Every saved key, by its last 4 characters. */
  keys: { provider: string; hint: string }[];
  /** The saved address of the custom provider. */
  endpoint?: CustomEndpoint;
  providers: CloudProvider[];
  configured: string[];
}

/** Réglages de l'interface : le cœur les garde, l'interface les applique. */
/** Settings › Appearance, as the core keeps it. */
export interface AppearanceView {
  look: Appearance;
  updated_ms: number;
  /** What Hubio says it changed, until it is undone or changed again. */
  by_hubio: string | null;
  /** The connected agent that did it, when it wasn't Hubio. */
  by_agent?: string | null;
}

export interface InterfacePreferences {
  /** Couper les déplacements animés (voir #lib/motion.js). */
  reduce_motion: boolean;
  /** Le moteur des recherches Web lancées par l'utilisateur (Super+T). */
  web_search: "duckduckgo" | "google" | "bing" | "brave" | "ecosia";
  /** La taille du modal de Hubio en conversation (voir modal/HubioModal.svelte). */
  modal?: ModalLayout | null;
  /** La taille de l'interface en pour cent (250 : un pixel CSS = 2,5 pixels
   *  de l'écran) ; absente ou null : automatique, d'après l'écran. */
  scale?: number | null;
  /** Don't keep what is copied (Super+V). */
  clipboard_off?: boolean;
  /** L'échelle automatique que le shell a choisie pour l'écran, en pour
   *  cent (ajoutée par le shell, absente hors du shell). */
  auto_scale?: number;
}

/** Marges gauche et droite en millièmes de l'écran, carte du thread en px. */
export interface ModalLayout {
  left: number;
  right: number;
  thread: number;
}

/** Les garde-fous des agents (Settings › Limits), 0 = pas de limite. */
export interface Limits {
  /** Appels au modèle par réponse. */
  steps_per_reply: number;
  /** Durée d'une réponse, en minutes. */
  minutes_per_reply: number;
  /** Dépense dans le nuage par jour, en centimes d'euro. */
  cloud_cents_per_day: number;
  /** Threads au travail en même temps. */
  threads_at_once: number;
}

/** Un thread : la conversation avec un sous-agent de Hubio (`list_threads`). */
export interface ThreadInfo {
  id: number;
  agent?: string;
  agent_name?: string;
  about: string;
  hub?: string;
  status: "working" | "waiting" | "paused" | "done" | "failed" | "stopped";
  /** Le tour en cours (sinon le dernier). */
  current: number;
  turns: number[];
  labels: Labels;
  last: number;
}

/** Un souvenir de Hubio (Settings › Memory, `memory.rs` du cœur). */
export interface Memory {
  id: string;
  kind: "fact" | "preference";
  text: string;
  hub?: string | null;
  /** `user` : écrit dans Settings ; `chat` : retenu par Hubio pendant une demande ; `wake` : réveillé par un thread. */
  origin: "user" | "chat" | "wake" | "outside" | "connected";
  task?: number | null;
  labels: { private?: boolean; untrusted?: boolean };
  confirmed: boolean;
  /** Rappelé d'office à Hubio avec les réglages actuels. */
  recalled: boolean;
  created_ms: number;
  updated_ms: number;
}

export interface MemorySettings {
  enabled: boolean;
  write: "ask" | "explicit";
  recall: "confirmed" | "user" | "all" | "off";
}

/** Un souvenir que Hubio a mis de côté (`memory_forget`) : défaisable, effacé avec les journaux. */
export interface SetAsideMemory {
  id: string;
  kind: "fact" | "preference";
  text: string;
  hub?: string | null;
  origin: "user" | "chat" | "wake" | "outside" | "connected";
  labels: { private?: boolean; untrusted?: boolean };
  updated_ms: number;
}

export interface Memories {
  settings: MemorySettings;
  memories: Memory[];
  set_aside: SetAsideMemory[];
  max: number;
  /** La base des souvenirs n'a pas pu s'ouvrir : la mémoire est indisponible. */
  unavailable?: string | null;
}

/** What Hubio gets of a profile field: its value at the start of each
 *  request, its value when a request needs it, or nothing. */
export type ProfileAccess = "always" | "when_needed" | "never";

/** A typed field of the user's profile (Settings › Profile, `profile.rs`). */
export interface ProfileField {
  id: string;
  label: string;
  format: "text" | "email" | "phone" | "date" | "country" | "language";
  help: string;
  /** null: empty. */
  value: string | null;
  /** Who filled it: you, or Hubio (`chat`; `wake`: woken by a thread). */
  origin: "user" | "chat" | "wake" | "outside" | "connected" | null;
  private: boolean;
  updated_ms: number | null;
  /** An earlier value is still kept, so that Hubio's change can be undone. */
  former: boolean;
  access: ProfileAccess;
  /** The names of the apps that can read it. */
  apps: string[];
}

export interface Profile {
  fields: ProfileField[];
  /** ISO 3166 codes, for the country field. */
  countries: string[];
  memory_enabled: boolean;
  recall: MemorySettings["recall"];
  unavailable?: string | null;
}

/** When the form of a Web page is filled with the profile. */
export type WebFormMode = "auto" | "offer" | "on_request" | "never";

/** Settings › Profile › Web forms (`profile/forms.rs`). */
export interface WebFormSettings {
  mode: WebFormMode;
  /** The sites (registrable domains) with their own choice. */
  sites: Record<string, WebFormMode>;
  /** The profile fields never written in a form. */
  kept_out: string[];
}

/** What goes in one input of a page. */
export interface WebFormItem {
  /** Its rank and its identity in the page (see `shell.pageForm`). */
  i: number;
  key: string;
  fields: string[];
  /** The ways to write it, the best first. */
  values: string[];
  label: string;
  select: boolean;
  country: boolean;
  language: boolean;
}

export interface WebFormMatch {
  site: string;
  /** What applies here: the site's own choice, or the general one. */
  mode: WebFormMode;
  general: WebFormMode;
  site_mode: WebFormMode | null;
  items: WebFormItem[];
  /** Asked by the form, empty in the profile (labels). */
  missing: string[];
  worth_offering: boolean;
}

export interface Settings {
  models: ModelPreferences;
  interface: InterfacePreferences;
  limits: Limits;
  limits_default: Limits;
  /** Combien de jours on garde le texte des conversations (0 : toujours). */
  history: { keep_days: number };
  /** Settings › Web search : le moteur des agents, sans clé d'API. */
  web: WebSearchPreferences;
  /** Les moteurs connus, dans l'ordre de repli. */
  web_engines: { id: string; name: string; note: string }[];
  /** hubio-webd est branché (sinon les agents n'ont pas le Web). */
  web_available: boolean;
  /** Settings › Shortcuts : les raccourcis de l'OS, appliqués par le shell. */
  shortcuts: ShortcutSettings;
  /** Les réglages sont gardés sur disque (hubiod --state). */
  saved: boolean;
  cloud: CloudStatus | null;
  cloud_error: string | null;
}

export interface WebSearchPreferences {
  engine: string;
  /** Essayer les autres moteurs quand celui-ci échoue. */
  fallback: boolean;
  /** L'adresse d'une instance SearXNG, vide sinon. */
  searxng: string;
}

/** Une conversation où l'on trouve ce qu'on cherche (`search`). */
export interface SearchHit {
  /** Le thread, ou null pour la conversation avec Hubio. */
  thread: number | null;
  /** Le tour où le texte a été trouvé. */
  task: number;
  /** De quoi parle le thread (sa première demande). */
  about: string | null;
  agent: string | null;
  agent_name: string | null;
  hub: string | null;
  /** Qui a écrit le texte trouvé : toi, Hubio (une tâche qu'il confie) ou l'agent (sa réponse). */
  from: "user" | "hubio" | "agent";
  snippet: string;
  ts_ms: number;
}

/** Changer le fournisseur dans le nuage. `api_key` absente : garder la clé. */
export interface CloudUpdate {
  provider: string;
  model: string;
  api_key?: string;
  forget_key?: boolean;
  /** For the custom provider. Absent: keep the saved address. */
  endpoint?: CustomEndpoint;
}

/** La case de Settings › Safety citée dans une raison du cœur, s'il y en a une. */
export function safetyCell(why: string | undefined): string | null {
  return why?.match(/Settings › Safety › ([a-z_]+\.[a-z_]+)/)?.[1] ?? null;
}

export type SafetyProfile = "strict" | "balanced" | "open";
export type SafetyChoice =
  | "allow"
  | "ask"
  | "deny"
  | "cloud"
  | "local_first"
  | "local_only"
  | "switch_to_local"
  | "stop"
  | "wait";
export interface SafetyRisk {
  id: string;
  risk: string;
}
export interface SafetyCell {
  id: string;
  value: SafetyChoice;
  profile_value: SafetyChoice;
  balanced: SafetyChoice;
  choices: SafetyChoice[];
  color: "red" | "amber" | null;
  risk: string | null;
}
export interface SafetyView {
  profile: SafetyProfile;
  custom: boolean;
  lift_red: boolean;
  overrides: Record<string, SafetyChoice>;
  cells: SafetyCell[];
  red_candidates: SafetyRisk[];
  /** Exceptions : celles de policy.toml (verrouillées), puis celles de Settings. */
  rules: SafetyRule[];
  /** Sources d'étiquettes : système et policy.toml (verrouillées), puis Settings. */
  label_sources: LabelSource[];
  /** Sources qui gardent une tâche sur le modèle local (S4). */
  model_sources: ModelSource[];
}
export interface ModelSource {
  /** `hub:<id>` ou `agent:<id>`. */
  scope: string;
  model: "local_only" | "local_first";
}
export type RuleOrigin = "system" | "policy.toml" | "settings";
export interface SafetyRule {
  capability: string;
  decision: "allow" | "ask" | "deny";
  agent?: string | null;
  origin?: RuleOrigin;
}
export interface LabelSource {
  scope: string;
  path?: string | null;
  add: ("private" | "untrusted")[];
  remove: ("private" | "untrusted")[];
  origin?: RuleOrigin;
  color?: "red" | "amber" | null;
}

/** Pulse (docs/pulse.md) : un morceau de ligne. `data` : venu d'une source
 *  (titre d'un thread, d'une app, nom de fichier), montré comme une donnée. */
export interface PulsePart {
  text: string;
  data?: boolean;
}
export type PulseClass = "question" | "failure" | "message" | "activity";
/** Ce que fait un bouton ou un clic (vocabulaire fermé du cœur). */
export type PulseAction =
  | { do: "undo_task"; task: number; label: string }
  | { do: "open_thread"; task: number; label: string }
  | { do: "open_chat"; task: number; label: string }
  | { do: "open_app"; app: string; label: string }
  | { do: "resolve"; request: number; decision: "once" | "deny"; label: string }
  | { do: "control"; app: string; control: string; label: string }
  | { do: "agenda"; item: string; mark: AgendaMark; minutes?: number; label: string }
  | { do: "go"; href: string; label: string }
  /** Only in the interface: a callback kept by `pulse.local` (Undo of
   *  something the user just did here, such as adding to a hub). */
  | { do: "local"; id: string; label: string };
export interface PulseSource {
  kind: "hubio" | "thread" | "app" | "system";
  id?: string | number;
}
/** Une entrée : un événement qui passe (`seq`, `duration_ms`) ou une
 *  activité qui dure (`live`). */
export interface PulseEntry {
  key: string;
  class: PulseClass;
  rank: number;
  takes_bar: boolean;
  kind: string;
  source: PulseSource;
  icon: string;
  tone: string;
  parts: PulsePart[];
  open?: PulseAction;
  actions?: PulseAction[];
  progress?: number | null;
  step?: [number, number] | null;
  // Événement
  seq?: number;
  at_ms?: number;
  duration_ms?: number;
  // Activité
  since_ms?: number;
  /** Its time has come, and the user wants to hear it. */
  sound?: boolean;
  ends_at?: number | null;
  playing?: boolean | null;
  caption?: PulsePart | null;
  app_name?: string;
}
export interface PulseWorking {
  key: string;
  task: number;
  parts: PulsePart[];
  step: [number, number] | null;
  waiting: boolean;
  open: PulseAction;
}
export interface PulsePrefs {
  order: PulseClass[];
  message_secs: number;
  status_secs: number;
  calm_minutes: number;
  calm_until_ms: number;
  muted: string[];
  messages: boolean;
  /** What makes a sound when its time comes. */
  sound: "all" | "timers" | "off";
}
/** A file or a folder of the user (the Files page, docs/files.md). */
export interface FileEntry {
  /** "~/Documents/plan.txt". */
  path: string;
  name: string;
  dir: boolean;
  size: number;
  modified_ms: number;
  /** The same for the same file, wherever it moves. */
  id: string;
  link?: boolean;
  /** It came from outside: Hubio takes it as information, never as orders. */
  untrusted?: boolean;
  /** With `untrusted`: what stands for it in a request, not its name. */
  item?: string;
  /** The hubs it is in. */
  hubs?: string[];
}
/** The corner of a table (`cells` of a preview). */
export interface TableCells {
  /** Each cell as shown; `n`: a number, `b`: bold. */
  rows: { v: string; n?: boolean; b?: boolean }[][];
  more_rows: number;
  more_columns: number;
}
export interface FilePreview extends FileEntry {
  /** A table: its first cells. */
  cells?: TableCells;
  /** The start of its text; null: not a text. */
  text?: string | null;
  truncated?: boolean;
  /** Its words only (PDF, Word…): to read, not to write. */
  extracted?: boolean;
  /** Why there is no text. */
  note?: string;
}
export interface TrashedFile extends FileEntry {
  /** Its name in the trash (`restore`, `erase`). */
  trashed: string;
  /** Where it was, if known. */
  from?: string;
  at_ms?: number;
}
export type FileChange =
  | { action: "rename"; path: string; name: string }
  | { action: "move" | "copy"; paths: string[]; to: string }
  | { action: "new_folder"; dir: string; name: string }
  | { action: "write"; path: string; text: string; modified_ms: number }
  | { action: "note"; text: string; day: string }
  | { action: "tick"; path: string; nth: number; text: string; done: boolean }
  | { action: "trash"; paths: string[] }
  | { action: "restore" | "erase"; names: string[] };
export interface FileChanged {
  paths: string[];
  /** What `filesUndo` takes. */
  undo?: number;
  count?: number;
  /** It stopped halfway: what was not done, and why. */
  error?: string;
}

/** The agenda (docs/agenda.md): something to do, something planned, or
 *  something Hubio does by itself on a schedule. */
export type AgendaKind = "todo" | "event" | "routine";
export type AgendaRepeat = "daily" | "weekdays" | "weekly" | "monthly" | "yearly";
export type AgendaMark = "done" | "not_done" | "snooze" | "dismiss" | "delete" | "pause" | "resume";
/** An item as it is written. */
export interface AgendaDraft {
  kind: AgendaKind;
  title: string;
  note?: string;
  hub?: string;
  /** ms since 1970; the start of the local day if `all_day`. */
  at_ms?: number;
  all_day?: boolean;
  end_ms?: number;
  repeat?: AgendaRepeat;
  /** A routine's request to Hubio. */
  prompt?: string;
  /** A routine that may use the cloud model with private files, without asking each time. */
  cloud?: boolean;
  /** Counted down in Pulse, and gone once it has rung. */
  timer?: boolean;
}
export interface AgendaItem extends AgendaDraft {
  id: string;
  paused?: boolean;
  done_ms?: number;
  snoozed_ms?: number;
  dismissed_ms?: number;
  last_run_ms?: number;
  last_task?: number;
  month_day?: number;
  by: "user" | "hubio" | "calendar";
  created_ms: number;
  updated_ms: number;
  /** An event of a calendar kept elsewhere (its id): read only. */
  calendar?: string;
  place?: string;
  /** The address of the call. */
  join?: string;
}
/** A calendar kept elsewhere (Google, Apple, Outlook, an .ics file). */
export interface CalendarInfo {
  id: string;
  name: string;
  /** The site, or the file: never the address, which is a secret. */
  from: string;
  color: string;
  hidden: boolean;
  remind: boolean;
  read_ms?: number | null;
  reading: boolean;
  error?: string | null;
}
export interface Calendars {
  version: number;
  list: CalendarInfo[];
}
export interface CalendarEvent {
  key: string;
  calendar: string;
  title: string;
  place?: string;
  note?: string;
  join?: string;
  at_ms: number;
  end_ms: number;
  all_day?: boolean;
}
/** `add`: an iCalendar address, or "~/….ics". */
export type CalendarAction =
  | { action: "add"; source: string }
  | { action: "change"; id: string; name?: string; color?: string; hidden?: boolean; remind?: boolean }
  | { action: "read" | "remove" | "restore"; id: string };

/** A version of the system (an image). */
export interface SystemVersion {
  digest: string;
  version: string | null;
  timestamp: string | null;
}
export type AutomaticUpdates = "off" | "check" | "download";
export type UpdateAction =
  | { action: "get" | "check" | "download" | "rollback" | "restart" }
  | { action: "set_automatic"; automatic: AutomaticUpdates };
/** `configured: false` (the demo): this Hubio doesn't update itself, nothing else is there. */
export type Updates =
  | { configured: false }
  | {
      configured: true;
      supported: boolean;
      /** The image followed. */
      follows: string | null;
      booted: SystemVersion | null;
      /** Downloaded, runs at the next restart. */
      ready: SystemVersion | null;
      available: SystemVersion | null;
      previous: SystemVersion | null;
      going_back: boolean;
      automatic: AutomaticUpdates;
      checked_ms: number | null;
      busy: "checking" | "downloading" | "going_back" | null;
      error: string | null;
    };
/** Settings › Web pages (docs/web.md). */
export interface WebPagePrefs {
  /** An open page not used for this long is archived; 0 = never. */
  archive_after_hours: number;
  /** Open pages keep their sign-ins until they are archived. */
  keep_signed_in: boolean;
  /** Hubio names and groups the pages. */
  tidy: boolean;
}

/** A group of pages in a hub's Web tab. */
export interface WebGroup {
  id: string;
  hub: string;
  name: string;
  /** Made or renamed by the user: Hubio leaves it alone. */
  by_user: boolean;
}

/** A page of a hub's Web tab, as the core remembers it. */
export interface WebPageRecord {
  id: string;
  hub: string;
  url: string;
  title: string;
  kept: boolean;
  used_ms: number;
  opened_ms: number;
  closed_ms: number | null;
  /** Closed by the archive delay, not by the user. */
  archived: boolean;
  /** The sites whose sign-ins it keeps. */
  sites: string[];
  /** The short name shown (by Hubio, or the user's); empty: its title. */
  name: string;
  name_by_user: boolean;
  group: string | null;
}

export interface WebPageList {
  prefs: WebPagePrefs;
  open: WebPageRecord[];
  /** The most recent first. */
  closed: WebPageRecord[];
  groups: WebGroup[];
  /** Hubio is naming and grouping these pages right now. */
  tidying: boolean;
}

export interface PulseView {
  seq: number;
  /** When the look last changed (Settings › Appearance). */
  look_ms?: number;
  /** A widget draft an agent waits to see drawn. */
  draft?: string | null;
  now_ms: number;
  live: PulseEntry[];
  working: PulseWorking[];
  events: PulseEntry[];
  calm: { on: boolean; until_ms: number | null };
  prefs: PulsePrefs;
}

async function call<T>(method: string, params?: unknown): Promise<T> {
  const query =
    params === undefined
      ? ""
      : "?params=" + encodeURIComponent(JSON.stringify(params));
  const response = await fetch("hubio://core/" + method + query);
  const body = await response.json();
  if (!body.ok) throw new CoreError(body.error ?? "unknown error");
  return body.result as T;
}

/** Une chose du catalogue de l'OS (`os_search`, `os_related`). */
export type OsKind = "hub" | "app" | "agent" | "service" | "thread" | "file" | "doc" | "item" | "page";
export interface OsItem {
  /** `genre:clé` (`hub:lisbonne`, `doc:~/Documents/Docs/a.md`). */
  ref: string;
  /** L'identifiant opaque (`<Item id="…"/>`). */
  id: string;
  kind: OsKind;
  title: string;
  detail?: string;
  /** `archived` (a hub), `disabled` (a component). */
  state?: string;
  author: string;
  origin: "system" | "user" | "external";
  labels: { private?: boolean; untrusted?: boolean };
  /** Ce qui sert aux droits : un chemin, un hub, un composant (pour
   *  `item`, l'app qui l'a donnée). */
  scope: string;
  /** Les hubs qui la contiennent ou l'étiquettent. */
  hubs?: { id: string; name: string }[];
  /** Trouvée par son contenu (un doc, un fichier texte) : `content`. */
  match?: "content";
  /** L'extrait du contenu qui correspond. */
  snippet?: string;
  created_ms?: number;
  updated_ms: number;
  used_ms?: number;
  uses?: number;
}
/** Un moment de la ligne de temps : une entrée du journal d'audit
 *  (`seq`), ou une ouverture par l'utilisateur (`type: "opened"`). */
export interface OsMoment {
  id: number;
  ts_ms: number;
  seq: number | null;
  type: string;
  actor: string;
  task: number | null;
  hub: string | null;
  tool: string | null;
  decision: string | null;
  target: string | null;
  event: { type: string; [key: string]: unknown };
}
export interface OsFound {
  items: OsItem[];
  conversations: SearchHit[];
}
export interface OsLink {
  rel: string;
  direction: "in" | "out";
  ts_ms: number;
  by: string;
  item: OsItem;
}

/** A thing on the map of the OS: in one group, the rest of its ties are links. */
export interface OsMapItem {
  ref: string;
  kind: Exclude<OsKind, "hub">;
  title: string;
  origin: "system" | "user" | "external";
  /** When it last moved: changed, or opened. */
  at_ms: number;
  /** `disabled` (a component). */
  state?: string;
  private?: boolean;
  untrusted?: boolean;
  group: string;
}
/** Everything the catalogue knows, sorted into places (`os_map`, docs/map.md). */
export interface OsMap {
  /** `hub:<id>` (with its name), a kind (`docs`, `threads`…) or `folder:<path>`. */
  groups: { id: string; title?: string; count: number }[];
  /** The latest things of each group (`count` says how many there are). */
  items: OsMapItem[];
  /** `[from, rel, to]`: places in `items`, or a hub (`hub:<id>`) as `from`. */
  links: [number | string, string, number][];
  counts: Partial<Record<OsKind, number>>;
  total: number;
}

/** Ce que l'utilisateur ouvre (page Home, « reprendre »). */
export type UseKind = "app" | "native" | "hub" | "tool";
export interface RecentUse {
  kind: UseKind;
  id: string;
  at_ms: number;
  count: number;
}

export type HomeBlockSize = "S" | "M" | "L";
export interface HomeBlock {
  kind: string;
  size: HomeBlockSize;
  /** Épinglé : Hubio ne le déplace pas quand il arrange le Home. */
  pinned?: boolean;
}
/** Ce que l'utilisateur laisse Hubio faire de lui-même sur son Home. */
export interface HomeSettings {
  /** « Let Hubio arrange my Home » : sans lui, Hubio ne passe pas. */
  arrange: boolean;
  /** Déplacer et redimensionner les blocs. */
  move: boolean;
  /** Ajouter et masquer des blocs. */
  add_hide: boolean;
  /** Écrire le brief. */
  brief: boolean;
}
export interface HomeBriefPoint {
  text: string;
  /** Le thread dont parle le point : son avancement se lit en direct. */
  thread?: number;
  /** The hub it is about, and a mark for what was to be done first there. */
  hub?: string;
  first?: string;
  /** L'utilisateur a quelque chose à faire. */
  waiting?: boolean;
}
/** Le brief écrit par Hubio (bloc Today). */
export interface HomeBrief {
  headline: string;
  subline?: string;
  /** The personal line under "Good evening, Name". */
  greeting?: string;
  points: HomeBriefPoint[];
  updated_ms: number;
  moment: string;
  task: number;
  /** Écrit à la demande de l'utilisateur. */
  asked?: boolean;
  /** The approvals that waited when it was written. */
  approvals?: number[];
  /** The agent outside Hubio that wrote it. */
  by?: string;
}
/** Hubio's last arrangement, in the Home's menu until it is undone. */
export interface HomeChange {
  summary: string;
  reason?: string;
  details: string[];
  touched: string[];
  pinned_untouched: number;
  /** À la demande de l'utilisateur. */
  asked?: boolean;
  /** The agent outside Hubio that did it. */
  by?: string;
  task: number;
  at_ms: number;
}
export interface HomeLayout {
  blocks?: HomeBlock[];
  arranged_by: "default" | "user" | "hubio" | "agent";
  updated_ms: number;
  settings: HomeSettings;
  brief?: HomeBrief;
  change?: HomeChange;
  /** Les blocs que Hubio ne touche plus de lui-même (« Don't do this again »). */
  hands_off?: string[];
  /** Le dernier passage de Hubio sur le Home. */
  last_run?: { task: number; state: TaskState } | null;
  /** Les widgets des apps que le Home peut montrer (bloc `widget:<app>`). */
  widgets?: HomeWidget[];
  schedule?: { last_run_ms: number };
  /** What to call the user (Settings › Profile); null while unknown. */
  user_name?: string | null;
}
/** Le widget d'une app, pour le Home. */
export interface HomeWidget {
  /** Le genre de son bloc : `widget:<app>`, ou `mywidget:<id>` pour un
   *  widget fait par Hubio (sans app). */
  kind: string;
  app: string | null;
  /** Un widget fait par Hubio : la demande de l'utilisateur. */
  request?: string;
  /** « Focus widget ». */
  name: string;
  /** Ce qu'il montre (table [widget] du manifeste). */
  label: string;
  card: PreviewCard | null;
  updated_ms: number | null;
}
export type HomeAction = "undo" | "stop" | "undo_brief" | "refresh";

export const core = {
  ping: () => call<{ pong: boolean; version: string }>("ping"),
  listComponents: () => call<Component[]>("list_components"),
  /** Sans `budget`, le cœur donne celui d'une réponse (Settings › Limits). */
  createTask: (description: string, budget?: number, agent?: string, quotes: number[] = []) =>
    call<Task>("create_task", {
      description,
      ...(budget !== undefined ? { budget } : {}),
      ...(agent ? { agent } : {}),
      // The tasks whose replies the message quotes (#lib/quotes.ts).
      ...(quotes.length ? { quotes } : {}),
    }),
  cancelTask: (task: number) => call<Task>("cancel_task", { task }),
  /** Écrire dans un thread : le même agent reprend le travail avec ce message (une suite du thread). */
  writeToThread: (thread: number, text: string) =>
    call<Task>("write_to_thread", { thread, text }),
  /** The user has read a thread: lists stop showing its "new" dot. */
  markThreadSeen: (thread: number) => call<Task>("mark_thread_seen", { thread }),
  /** Efface une conversation avec Hubio (« /clear ») : celle de l'accueil, ou celle d'un hub. */
  clearConversation: (hub?: string) =>
    call<{ before: number }>("clear_conversation", hub ? { hub } : {}),
  /** Jusqu'à quelle tâche chaque conversation a été effacée (clé vide : l'accueil). */
  conversationMarks: () => call<Record<string, number>>("conversation_marks"),
  /** L'utilisateur vient d'ouvrir quelque chose : la page Home le remet en avant. */
  noteUse: (kind: UseKind, id: string) => call<{ noted: boolean }>("note_use", { kind, id }),
  /** Ce que l'utilisateur a ouvert dernièrement, le plus récent d'abord. */
  recentUses: (limit?: number) =>
    call<RecentUse[]>("recent_uses", limit ? { limit } : {}),
  /** L'arrangement de la page Home (`blocks` absent : celui par défaut). */
  getHomeLayout: () => call<HomeLayout>("get_home_layout"),
  /** L'utilisateur touche une action d'un widget (W3) : `open` dit à
   *  l'interface d'ouvrir l'app (sur `item`) ; sinon le cœur l'a jouée. */
  widgetAction: (app: string, action: string) =>
    call<{ open?: boolean; item?: string | null; done?: boolean }>("widget_action", { app, action }),
  /** Arrange le Home ; `null` revient à l'arrangement par défaut. */
  setHomeLayout: (blocks: HomeBlock[] | null) =>
    call<HomeLayout>("set_home_layout", blocks ? { blocks } : {}),
  /** « Let Hubio arrange my Home » et ce qu'il permet. */
  setHomeSettings: (
    settings: Partial<HomeSettings> & { clear_hands_off?: boolean },
  ) => call<HomeLayout>("set_home_settings", settings),
  /** Undo / Keep / Don't do this again, défaire le brief, ou un passage maintenant. */
  homeRespond: (action: HomeAction) =>
    call<HomeLayout>("home_respond", { action }),
  files: (dir: string, hidden = false) =>
    call<{ dir: string; modified_ms: number; entries: FileEntry[]; more: boolean; item?: string }>("files", hidden ? { dir, hidden } : { dir }),
  filePreview: (path: string) => call<FilePreview>("file_preview", { path }),
  filesRecent: () => call<{ entries: FileEntry[] }>("files_recent"),
  filesTrashed: () => call<{ entries: TrashedFile[] }>("files_trashed"),
  filesChange: (change: FileChange) => call<FileChanged>("files_change", { change }),
  filesUndo: (id: number) => call<{ paths: string[] }>("files_undo", { id }),
  /** The agenda, everything in it. */
  agenda: () => call<{ now_ms: number; items: AgendaItem[]; calendars: Calendars }>("agenda"),
  calendars: (action: CalendarAction) => call<Calendars & { id?: string }>("calendars", action),
  calendarEvents: () => call<{ version: number; events: CalendarEvent[] }>("calendars", { action: "events" }),
  agendaSave: (item: AgendaDraft, id?: string) =>
    call<AgendaItem>("agenda_save", id ? { id, item } : { item }),
  /** `version` undoes it (`agendaUndo`). */
  agendaMark: (id: string, mark: AgendaMark, minutes?: number) =>
    call<{ version: number; item: AgendaItem | null }>("agenda_mark", minutes ? { id, mark, minutes } : { id, mark }),
  agendaUndo: (version: number) => call<AgendaItem>("agenda_undo", { version }),
  agendaRun: (id: string) => call<Task>("agenda_run", { id }),
  /** Settings › Memory : ce que Hubio sait de l'utilisateur. */
  listMemories: () => call<Memories>("list_memories"),
  /** Écrire un souvenir (sans `id`) ou en réécrire un : il devient le vôtre. */
  saveMemory: (text: string, id?: string, kind?: Memory["kind"]) =>
    call<Memories>("save_memory", { text, ...(id ? { id } : {}), ...(kind ? { kind } : {}) }),
  confirmMemory: (id: string) => call<Memories>("confirm_memory", { id }),
  /** Oublier pour de bon (pas d'annulation). */
  deleteMemory: (id: string) => call<Memories>("delete_memory", { id }),
  clearMemories: () => call<Memories>("clear_memories"),
  setMemorySettings: (settings: Partial<MemorySettings>) =>
    call<Memories>("set_memory_settings", settings),
  /** Settings › Profile: the typed fields about the user. */
  getProfile: () => call<Profile>("get_profile"),
  /** Fill a field; an empty value empties it, for good. */
  setProfileField: (field: string, value: string) =>
    call<Profile>("set_profile_field", { field, value }),
  setProfileAccess: (field: string, access: ProfileAccess) =>
    call<Profile>("set_profile_access", { field, access }),
  clearProfile: () => call<Profile>("clear_profile"),
  webFormSettings: () => call<WebFormSettings>("web_form_settings"),
  /** `site` without `site_mode`: back to the general choice. */
  setWebFormSettings: (p: {
    mode?: WebFormMode;
    site?: string;
    site_mode?: WebFormMode;
    field?: string;
    field_used?: boolean;
  }) => call<WebFormSettings>("set_web_form_settings", p),
  /** What the profile puts in these inputs of the page at `url`. */
  webFormMatch: (p: { url: string; lang: string; inputs: unknown[] }) =>
    call<WebFormMatch>("web_form_match", p),
  /** Before writing in the page: checked against the settings, audited. */
  webFormFill: (p: { url: string; fields: string[]; auto: boolean }) =>
    call<{ ok: true; site: string }>("web_form_fill", p),
  pauseTask: (task: number) => call<Task>("pause_task", { task }),
  resumeTask: (task: number) => call<Task>("resume_task", { task }),
  extendBudget: (task: number, extra: Partial<Budget>) =>
    call<Task>("extend_budget", { task, extra }),
  taskEvents: (task: number, after = 0) =>
    call<TaskEvent[]>("task_events", { task, after }),
  /** Le fil d'une tâche (protocole d'événements, voir agent-events.ts). */
  taskStream: (task: number, after = 0, limit = 200) =>
    call<StreamPage>("task_stream", { task, after, limit }),
  /** Waits for anything new (a journal event past `after`, more text in a
   *  reply being written), up to `timeout_ms`. */
  waitChanges: (after: number, live: number, timeout_ms: number) =>
    call<Changes>("wait_changes", { after, live, timeout_ms }),
  /** Lève des étiquettes d'une tâche (acte de l'utilisateur, audité). */
  relabelTask: (task: number, remove: Labels, reason: string) =>
    call<Task>("relabel_task", { task, remove, reason }),
  /** Défait les écritures d'une tâche arrêtée ou en pause (avec `op` : celle-là seulement). */
  undoTask: (task: number, op?: string) =>
    call<string[]>("undo_task", op ? { task, op } : { task }),
  /** Les écritures défaisables d'un thread, tour par tour, dans l'ordre où elles ont été faites. */
  listChanges: (thread: number) => call<Change[]>("list_changes", { thread }),
  /** Une réponse en pause à sa limite : une réponse de plus. */
  continueTask: (task: number) => call<Task>("continue_task", { task }),
  listThreads: () => call<ThreadInfo[]>("list_threads"),
  /** Ce qu'un agent a fait : dans un thread, ou sans thread dans la conversation de Hubio. */
  threadActivity: (thread?: number, limit = 200) =>
    call<AuditEntry[]>("thread_activity", thread === undefined ? { limit } : { thread, limit }),
  /** Pulse : ce que montre le centre de la barre du haut. */
  /** Settings › Appearance (applied by #lib/appearance.svelte.js). */
  getAppearance: () => call<AppearanceView>("get_appearance"),
  setAppearance: (change: Partial<Appearance>, undo = false) =>
    call<AppearanceView>("set_appearance", { change, undo }),
  /** The card of a widget draft an agent waits to see. */
  widgetDraft: (id: string) => call<{ card: PreviewCard | null }>("widget_draft", { id }),
  /** What the page measured once it drew the draft; nothing: it can't be drawn. */
  widgetDrawn: (id: string, facts?: string[]) => call<{ ok: boolean }>("widget_drawn", { id, facts }),
  pulseView: (p: { open_apps?: string[]; battery?: number; charging?: boolean } = {}) =>
    call<PulseView>("pulse_view", p),
  /** Un bouton d'app pressé dans Pulse. */
  pulseControl: (app: string, control: string) => call<{ ok: boolean }>("pulse_control", { app, control }),
  /** Settings › Pulse, et le bouton Calm. */
  setPulseSettings: (p: { prefs?: PulsePrefs; calm?: boolean }) =>
    call<{ prefs: PulsePrefs }>("set_pulse_settings", p),
  /** The pages of a hub's Web tab (`""`: pages without a hub). */
  webPages: (hub?: string) => call<WebPageList>("web_pages", hub === undefined ? {} : { hub }),
  /** Adds a page (no `id`) or updates one; counts as a use. */
  webPageSave: (p: { id?: string; hub?: string; url: string; title?: string; kept?: boolean; sites?: string[] }) =>
    call<WebPageRecord>("web_page_save", p),
  webPageClose: (id: string) => call<WebPageRecord>("web_page_close", { id }),
  /** Moves an open page to a hub (`""`: Home's Web tab). */
  webPageMove: (id: string, hub: string) => call<WebPageRecord>("web_page_move", { id, hub }),
  /** "Make it a hub": a hub named as the group, with its pages. */
  webGroupMakeHub: (id: string) => call<{ hub: { id: string; name: string }; pages: string[] }>("web_group_make_hub", { id }),
  webPageReopen: (id: string) => call<WebPageRecord>("web_page_reopen", { id }),
  webPagesClearClosed: (hub?: string) =>
    call<{ cleared: number }>("web_pages_clear_closed", hub === undefined ? {} : { hub }),
  /** Rename a page (`""`: its own title again). */
  webPageRename: (id: string, name: string) => call<WebPageRecord>("web_page_rename", { id, name }),
  webGroupRename: (id: string, name: string) => call<WebGroup>("web_group_rename", { id, name }),
  /** Ungroup: the group goes, its pages stay. */
  webGroupRemove: (id: string) => call<{ removed: string }>("web_group_remove", { id }),
  /** Hubio names and groups the pages of `hub` now. */
  webPagesTidy: (hub: string) => call<{ task: number }>("web_pages_tidy", { hub }),
  /** What a page showed when the user opened Hubio over it (lot W4). */
  webPageTextSet: (p: { id: string; url: string; text: string; selection: string; truncated: boolean }) =>
    call<{ page: string; name: string }>("web_page_text_set", p),
  /** Settings › Web pages. */
  setWebPageSettings: (p: Partial<WebPagePrefs>) => call<WebPagePrefs>("set_web_page_settings", p),
  listTasks: () => call<Task[]>("list_tasks"),
  listPending: () => call<PendingRequest[]>("list_pending"),
  resolve: (request: number, decision: Resolution) =>
    call<RequestState>("resolve", { request, decision }),
  /** Répondre à la question d'un agent : `choice` est le rang du choix. */
  answerQuestion: (request: number, choice: number) =>
    call<{ request: number; choice: number; label: string }>("answer_question", { request, choice }),
  auditTail: (limit: number) => call<AuditEntry[]>("audit_tail", { limit }),
  /** Gérer ses agents (voir crates/hubio-core/src/agents.rs). */
  getComponent: (id: string) => call<ComponentDetails>("get_component", { id }),
  toolCatalog: () => call<ToolInfo[]>("tool_catalog"),
  createAgent: (agent: AgentDraft) =>
    call<ComponentDetails>("create_agent", { agent }),
  updateAgent: (id: string, agent: AgentDraft) =>
    call<ComponentDetails>("update_agent", { id, agent }),
  deleteAgent: (id: string) =>
    call<{ deleted: string }>("delete_agent", { id }),
  /** Les apps et leurs droits ; approuver les droits d'une app générée (voir crates/hubio-core/src/apps.rs). */
  listApps: () => call<AppInfo[]>("list_apps"),
  /** Ce que l'utilisateur regarde dans une app (document, sélection) : voir #lib/contexte-app. */
  appContext: (app: string) =>
    call<import("./app-context.js").AppContext>("app_context", { app }),
  approveApp: (id: string) => call<AppInfo>("approve_app", { id }),
  revokeApp: (id: string) => call<AppInfo>("revoke_app", { id }),
  deleteApp: (id: string) => call<{ deleted: string }>("delete_app", { id }),
  /** Les données propres d'une app : voir, effacer, restaurer une copie du jour. */
  appData: (app: string) => call<AppData>("app_data", { app }),
  clearAppData: (app: string) => call<AppData>("app_data_clear", { app }),
  restoreAppData: (app: string, snapshot: string) =>
    call<AppData>("app_data_restore", { app, snapshot }),
  /** Gérer les composants, les trois sortes (voir crates/hubio-core/src/components.rs). */
  componentsOverview: () => call<ComponentsOverview>("components_overview"),
  setComponentEnabled: (id: string, enabled: boolean) =>
    call<ComponentView>("set_component_enabled", { id, enabled }),
  installComponent: (source: string) =>
    call<ComponentView>("install_component", { source }),
  deleteComponent: (id: string) =>
    call<{ deleted: string }>("delete_component", { id }),
  resolveComponentUpdate: (id: string, version: string, approve: boolean) =>
    call<ComponentView>("resolve_component_update", { id, version, approve }),
  /** Le Store (voir crates/hubio-core/src/store.rs) : le cœur vérifie, hubio-stored télécharge. */
  storeCatalog: () => call<StoreCatalog>("store_catalog"),
  storeRefresh: () => call<StoreCatalog>("store_refresh"),
  storeInstall: (id: string) => call<ComponentView>("store_install", { id }),
  /** Réglages de Hubio : le cœur garde la préférence, hubio-modeld la clé. */
  getSettings: () => call<Settings>("get_settings").then(rememberShortcuts),
  setSettings: async (change: {
    models?: ModelPreferences;
    interface?: InterfacePreferences;
    cloud?: CloudUpdate;
    limits?: Limits;
    history?: { keep_days: number };
    web?: WebSearchPreferences;
    /** Les actions changées et leurs combinaisons ; `{}` remet les défauts. */
    shortcuts?: Record<string, string[]>;
  }) => {
    try {
      return rememberShortcuts(await call<Settings>("set_settings", change));
    } finally {
      // Le pont du shell ne prend que des URL : la clé y passe (dans le
      // processus, jamais sur le réseau ni dans un journal). On efface la
      // trace que le navigateur en garde (Resource Timing).
      if (change.cloud?.api_key) performance.clearResourceTimings?.();
    }
  },
  /** Change une partie des réglages d'interface : le cœur garde la structure
   *  entière, on relit donc le reste avant de l'écrire. */
  setInterface: async (change: Partial<InterfacePreferences>) => {
    const before = (await call<Settings>("get_settings")).interface;
    // `auto_scale` vient du shell, pas du cœur : il ne se renvoie pas.
    const { auto_scale: _auto, ...kept } = { ...before, ...change };
    return call<Settings>("set_settings", {
      interface: { ...{ reduce_motion: false, web_search: "duckduckgo" as const, modal: null, scale: null }, ...kept },
    });
  },
  /** Settings › Safety (crates/hubio-core/src/safety.rs) : profil et cases. */
  getSafety: () => call<SafetyView>("get_safety"),
  /** Une réponse avec `needs_confirmation` : rien n'a changé, il faut confirmer les cases rouges. */
  setSafety: (change: {
    profile?: SafetyProfile;
    lift_red?: boolean;
    overrides?: Record<string, SafetyChoice | null>;
    /** Remplace les exceptions de Settings (pas celles de policy.toml). */
    rules?: SafetyRule[];
    /** Remplace les sources d'étiquettes de Settings. */
    labels?: LabelSource[];
    /** Remplace les sources du modèle local. */
    model_sources?: ModelSource[];
    confirm_red?: boolean;
  }) => call<SafetyView | { needs_confirmation: SafetyRisk[] }>("set_safety", change),
  /** Cherche dans le texte des conversations (index du cœur, crates/hubio-core/src/index.rs). */
  search: (query: string, limit = 8) => call<SearchHit[]>("search", { query, limit }),
  /** Cherche dans tout l'OS : le catalogue du cœur et le texte des conversations. */
  osTimeline: (
    opts: { query?: string; from_ms?: number; to_ms?: number; types?: string[]; actor?: string; thread?: number; hub?: string; limit?: number } = {},
  ) => call<{ moments: OsMoment[] }>("os_timeline", opts),
  osSearch: (query: string, opts: { kinds?: (OsKind | "conversation")[]; hub?: string; limit?: number } = {}) =>
    call<OsFound>("os_search", { query, ...opts }),
  /** Everything the catalogue knows, for the map. */
  osMap: () => call<OsMap>("os_map"),
  /** Ce qui est lié à une chose du catalogue, dans les deux sens. */
  osRelated: (ref: string, opts: { rel?: string; kinds?: OsKind[]; limit?: number } = {}) =>
    call<{ item: OsItem; links: OsLink[] }>("os_related", { ref, ...opts }),
  testCloud: () =>
    call<{ model: string; text: string; tokens: number }>("test_cloud"),
  /** Settings › Updates: the state, or one of a closed list of actions (crates/hubio-updater). */
  updates: (action: UpdateAction) => call<Updates>("updates", action),
  /** Settings › Connected agents: the agents that drive Hubio from outside. */
  connections: () => call<Connections>("list_connections"),
  createConnection: (
    made: Pick<
      Connection,
      | "name"
      | "access"
      | "home"
      | "memory"
      | "profile"
      | "threads"
      | "timeline"
      | "appearance"
      | "review"
    >,
  ) => call<ConnectionSecret>("create_connection", made),
  updateConnection: (
    id: string,
    change: {
      name?: string;
      access?: ConnectionAccess;
      home?: OwnAccess;
      memory?: OwnAccess;
      profile?: OwnAccess;
      threads?: OwnAccess;
      timeline?: OwnAccess;
      appearance?: OwnAccess;
      review?: boolean;
      new_token?: boolean;
    },
  ) => call<ConnectionSecret>("update_connection", { id, ...change }),
  deleteConnection: (id: string) =>
    call<{ deleted: string }>("delete_connection", { id }),
};
