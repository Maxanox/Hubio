// Les hubs vus de l'interface : les types que rend le cœur (voir
// crates/hubio-core/src/hubs.rs et docs/hubs.md), le client, puis ce que
// l'accueil et la page d'un hub en tirent (gabarit de la vue d'ensemble,
// accords placés sur la ressource qu'ils touchent).

import type { WidgetNode, WidgetSize } from './components/widget/widget.js';
import { core, CoreError, type PendingRequest, type Task } from './core.js';
import { replier } from './threads.js';

export type MemberKind = 'file' | 'note' | 'app' | 'view' | 'agent';

export interface HubMember {
	kind: MemberKind;
	target: string;
}

export interface Member extends HubMember {
	added_ms: number;
	/** `user` ou l'identifiant de l'agent. */
	added_by: string;
}

export type BlockKind = 'member' | 'resources' | 'threads' | 'agents' | 'apps';
export type BlockSize = 'small' | 'wide' | 'tall' | 'large';

/** Un bloc de la vue d'ensemble : une donnée, que le cadre sait dessiner. */
export interface HubBlock {
	kind: BlockKind;
	member?: HubMember;
	size: BlockSize;
}

export interface HubGrant {
	component: string;
	capability: string;
	granted_ms: number;
	request?: number;
}

/** Un hub dans la liste (`list_hubs`). */
export interface HubSummary {
	id: string;
	name: string;
	description: string;
	archived: boolean;
	created_ms: number;
	updated_ms: number;
	members: number;
	notes?: number;
	tasks: number;
	live_tasks: number;
	grants: number;
}

/** Un hub en entier (`get_hub`). */
export interface Hub {
	id: string;
	name: string;
	description: string;
	archived: boolean;
	created_ms: number;
	updated_ms: number;
	created_by: string;
	members: Member[];
	grants: HubGrant[];
	/** Les notes qui portent l'étiquette du hub (pas des membres : la vue
	 *  Notes du hub les montre ; une note peut être dans plusieurs hubs). */
	notes?: { path: string; added_ms: number; added_by: string }[];
	/** Absente : l'interface propose un gabarit (`gabarit`). */
	blocks?: HubBlock[];
	agent_written?: boolean;
	tasks: { id: number; description: string; state: string; agent?: string; parent?: number }[];
	/** Les aperçus des apps du hub qui en déclarent un ([preview]) ; `card`
	 *  nul tant que l'app n'a pas donné le sien. */
	previews?: Record<string, AppPreview>;
}

/** Le widget qu'une app donne (`widget.set` du SDK) : la carte simple
 *  (du texte) ou une vue en briques, que le shell dessine (docs/widgets.md). */
export interface PreviewCard {
	title?: string;
	value?: string;
	caption?: string;
	items?: { label: string; value?: string; item?: string }[];
	progress?: number;
	/** La vue en briques, pour toutes les tailles. */
	view?: WidgetNode;
	/** Une vue par taille, à la place de `view`. */
	views?: Partial<Record<WidgetSize, WidgetNode>>;
	/** Passé cette heure, la carte est périmée (pâlie, « Out of date »). */
	expires_ms?: number;
	/** Les cartes à venir : à partir de `at`, ces champs remplacent ceux
	 *  de la carte (les entrées passées s'appliquent dans l'ordre). */
	timeline?: (Omit<PreviewCard, 'timeline' | 'expires_ms' | 'relevance' | 'error'> & { at: number })[];
	/** L'importance du widget maintenant (lue par Hubio pour ranger le Home). */
	relevance?: { score: number; until?: number };
	/** La dernière mise à jour a échoué : la carte d'avant reste, avec cette ligne. */
	error?: string;
	/** Les actions du widget (W3). */
	actions?: WidgetAction[];
}

/** Une action d'un widget : ouvrir l'app, écrire ou ajouter dans son
 *  stockage, toujours au toucher, verbe visible. */
export interface WidgetAction {
	id: string;
	label: string;
	icon?: string;
	do: 'open' | 'set' | 'add';
	item?: string;
	confirm?: boolean;
}

export interface AppPreview {
	/** Ce que montre l'aperçu (table [preview] du manifeste). */
	label: string;
	card: PreviewCard | null;
	updated_ms: number | null;
	/** `[preview] resources = true` : les ressources du hub que l'app
	 *  ouvre (les plus récentes d'abord), chacune s'ouvre dans l'app. */
	resources?: HubMember[];
}

/** L'aperçu d'un fichier ou d'une note (`preview_hub_member`). */
export interface Preview {
	target: string;
	exists: boolean;
	dir?: boolean;
	size?: number;
	modified_ms?: number;
	/** Le début du texte ; null pour un fichier binaire. */
	text?: string | null;
	truncated?: boolean;
	entries?: { name: string; dir: boolean; size: number; modified_ms: number }[];
	total?: number;
	/** Le dossier a plus d'entrées que le cœur n'en parcourt. */
	more?: boolean;
	/** La lecture a échoué (droits, fichier spécial) : le fichier existe peut-être. */
	error?: string;
}

async function call<T>(method: string, params?: unknown): Promise<T> {
	const query = params === undefined ? '' : '?params=' + encodeURIComponent(JSON.stringify(params));
	const response = await fetch('hubio://core/' + method + query);
	const body = await response.json();
	if (!body.ok) throw new CoreError(body.error ?? 'unknown error');
	return body.result as T;
}

export const hubs = {
	list: (archived = false) => call<HubSummary[]>('list_hubs', { archived }),
	get: (id: string) => call<Hub>('get_hub', { id }),
	create: (name: string, description = '') => call<Hub>('create_hub', { name, description }),
	update: (
		id: string,
		change: { name?: string; description?: string; archived?: boolean; blocks?: HubBlock[] }
	) => call<Hub>('update_hub', { id, ...change }),
	remove: (id: string) => call<{ deleted: string }>('delete_hub', { id }),
	add: (id: string, member: HubMember) => call<Hub>('add_to_hub', { id, member }),
	take: (id: string, member: HubMember) => call<Hub>('remove_from_hub', { id, member }),
	preview: (id: string, member: HubMember) => call<Preview>('preview_hub_member', { id, member }),
	setTaskHub: (task: number, hub?: string) =>
		call<unknown>('set_task_hub', hub ? { task, hub } : { task }),
	/** Une demande à Hubio dans un hub : la conversation continue du hub. */
	/** Le budget d'une réponse vient de Settings › Limits (décision 31). */
	ask: (hub: string, agent: string, description: string) =>
		call<Task>('create_task', { description, agent, hub })
};

// ---- Ce que l'on en montre ------------------------------------------------

/** Le nom lisible d'un membre : le nom du fichier sans `.md`, ou celui du composant. */
export function memberName(m: HubMember, componentName: (id: string) => string | undefined): string {
	if (m.kind === 'file' || m.kind === 'note') {
		const base = m.target.split('/').filter(Boolean).pop() ?? m.target;
		return m.kind === 'note' ? base.replace(/\.md$/i, '') : base;
	}
	if (m.kind === 'view') {
		const [app, view] = m.target.split('#');
		return `${componentName(app) ?? app} · ${view}`;
	}
	return componentName(m.target) ?? m.target;
}

/** L'app qui ouvre un membre (une note s'ouvre dans Notes). */
export function memberApp(m: HubMember): string | null {
	if (m.kind === 'app') return m.target;
	if (m.kind === 'view') return m.target.split('#')[0];
	if (m.kind === 'note') return 'org.hubio.notes';
	return null;
}

/** Vrai si la capability `fs:<portée>:<action>` couvre `action` sur `path`
 *  (même règle que le cœur : la portée, ou dessous en coupant sur `/`). */
export function fsCovers(capability: string, path: string, action: string): boolean {
	if (!capability.startsWith('fs:')) return false;
	const fin = capability.lastIndexOf(':');
	const scope = capability.slice(3, fin);
	const act = capability.slice(fin + 1);
	if (act !== '*' && act !== action) return false;
	if (scope === '*' || scope === path) return true;
	const base = scope.replace(/\/+$/, '');
	return path.startsWith(base + '/');
}

/** L'app qui ouvre cette ressource (note, fichier) comme vue d'un hub : une
 *  app dont la table [hub] du manifeste cite son type. Notes d'abord pour
 *  une note. `null` : le cadre la montre lui-même (aperçu). */
export function hubViewer(
	m: HubMember,
	apps: { id: string; hub?: { opens: string[] } | null; rights?: { capability: string; granted: boolean }[] }[]
): string | null {
	if (m.kind !== 'note' && m.kind !== 'file') return null;
	// Seulement une app qui peut lire la ressource (ses droits accordés) :
	// sinon le cadre la montre lui-même.
	const lit = (a: (typeof apps)[number]) =>
		(a.rights ?? []).some((r) => r.granted && fsCovers(r.capability, m.target, 'read'));
	const capables = apps.filter((a) => a.hub?.opens.includes(m.kind) && lit(a));
	return (capables.find((a) => a.id === 'org.hubio.notes') ?? capables[0])?.id ?? null;
}

export const sameMember = (a?: HubMember, b?: HubMember) =>
	!!a && !!b && a.kind === b.kind && a.target === b.target;

export const memberKey = (m: HubMember) => `${m.kind}:${m.target}`;

/** Les notes étiquetées par le hub, vues comme des membres `note` (pour
 *  les blocs et l'ouverture ; elles n'ont pas d'onglet à elles). */
export const tagged = (hub: Hub): HubMember[] =>
	(hub.notes ?? []).map((n) => ({ kind: 'note', target: n.path }));

/** Les ressources : ce qui a un onglet (pas les agents, qui travaillent). */
export const isResource = (m: HubMember) => m.kind !== 'agent';

/**
 * Le gabarit de la vue d'ensemble, quand personne ne l'a encore rangée :
 * un bloc par fichier ou note étiquetée (trois au plus, sinon une liste), les threads,
 * un bloc par app qui publie un widget (trois au plus), puis les autres apps
 * et les agents s'il y en a. À garder égal à `overview_template` du cœur.
 */
export function gabarit(hub: Hub): HubBlock[] {
	const fichiers = [...tagged(hub), ...hub.members.filter((m) => m.kind === 'file')];
	const apps = hub.members.filter((m) => m.kind === 'app' || m.kind === 'view');
	const agents = hub.members.filter((m) => m.kind === 'agent');
	const blocks: HubBlock[] = [];
	if (fichiers.length > 0 && fichiers.length <= 3) {
		for (const m of fichiers) {
			blocks.push({
				kind: 'member',
				member: { kind: m.kind, target: m.target },
				size: m.kind === 'note' ? 'tall' : 'small'
			});
		}
	} else if (fichiers.length > 3) {
		blocks.push({ kind: 'resources', size: 'wide' });
	}
	blocks.push({ kind: 'threads', size: blocks.length === 0 ? 'wide' : 'small' });
	// Une app qui publie un widget a son bloc (trois au plus) ; les autres
	// vont dans le bloc Apps.
	const avecWidget = apps.filter((m) => m.kind === 'app' && hub.previews?.[m.target]).slice(0, 3);
	for (const m of avecWidget) blocks.push({ kind: 'member', member: { kind: m.kind, target: m.target }, size: 'small' });
	if (apps.some((m) => !avecWidget.includes(m))) blocks.push({ kind: 'apps', size: 'small' });
	if (agents.length > 0) blocks.push({ kind: 'agents', size: 'small' });
	return blocks;
}

/** La vue d'ensemble à dessiner : celle du hub, sinon le gabarit. */
export const blocksOf = (hub: Hub): HubBlock[] =>
	hub.blocks && hub.blocks.length > 0 ? hub.blocks : gabarit(hub);

// ---- Les accords, sur place -----------------------------------------------

/** Les chemins `~/…` qu'une demande touche (arguments, étapes d'un plan). */
export function touchedPaths(p: PendingRequest): string[] {
	const out: string[] = [];
	const walk = (v: unknown, depth: number) => {
		if (depth > 4) return;
		if (typeof v === 'string') {
			if (v === '~' || v.startsWith('~/')) out.push(v.replace(/\/+$/, ''));
		} else if (Array.isArray(v)) {
			for (const x of v) walk(x, depth + 1);
		} else if (v && typeof v === 'object') {
			for (const x of Object.values(v)) walk(x, depth + 1);
		}
	};
	walk(p.arguments, 0);
	// La capability fs:<chemin>:<action> dit aussi le chemin.
	const fs = /^fs:(~[^:]*):/.exec(p.capability);
	if (fs) out.push(fs[1].replace(/\/+$/, ''));
	return [...new Set(out)];
}

/** Le chemin est-il le membre, ou dedans (dossier) ? */
export function under(path: string, target: string): boolean {
	return path === target || path.startsWith(target.replace(/\/+$/, '') + '/');
}

/** La demande touche-t-elle ce fichier ou cette note ? */
export function touches(p: PendingRequest, m: HubMember): boolean {
	if (m.kind !== 'file' && m.kind !== 'note') return false;
	return touchedPaths(p).some((path) => under(path, m.target));
}

/** Les demandes d'accord qui concernent un hub : celles de ses tâches, et
 *  celles d'un agent qui veut y écrire ou y rattacher une tâche. */
export function pendingOf(hubId: string, tasks: Task[], pending: PendingRequest[]): PendingRequest[] {
	const ids = new Set(tasks.filter((t) => t.hub === hubId).map((t) => t.id));
	return pending.filter(
		(p) =>
			ids.has(p.task) ||
			(typeof p.arguments?.hub === 'string' && p.arguments.hub === hubId && p.tool?.startsWith('hub_'))
	);
}

const nom = (path: string) => path.split('/').filter(Boolean).pop() ?? path;

/** Ce que la demande ferait, en quelques mots, vu depuis la ressource. */
export function proposal(p: PendingRequest): string {
	const a = p.arguments ?? {};
	const s = (k: string) => (typeof a[k] === 'string' ? (a[k] as string) : '');
	switch (p.tool) {
		case 'fs_write':
		case 'fs_save':
			return `${s('path') ? 'Write ' + nom(s('path')) : 'Write a file'}`;
		case 'doc_edit':
			return s('path') ? `Edit ${nom(s('path'))}` : 'Edit a document';
		case 'fs_move':
			return s('from') ? `Move ${nom(s('from'))}` : 'Move a file';
		case 'fs_mkdir':
			return s('path') ? `Create the folder ${nom(s('path'))}` : 'Create a folder';
		case 'fs_trash':
		case 'fs_delete':
			return s('path') ? `Move ${nom(s('path'))} to the trash` : 'Move to the trash';
		case 'plan_propose': {
			const n = Array.isArray(a.steps) ? a.steps.length : 0;
			return `A plan of ${n} action${n > 1 ? 's' : ''}`;
		}
		case 'hub_add':
			return `Put ${nom(s('target'))} in this hub`;
		case 'hub_remove':
			return `Remove ${nom(s('target'))} from this hub`;
		case 'hub_update':
			return Array.isArray(a.add_blocks)
				? 'Add to the overview'
				: Array.isArray(a.blocks)
					? 'Arrange the overview'
					: 'Edit this hub';
		case 'hub_attach_task':
			return 'Attach a task to this hub';
		case 'task_delegate':
			return s('description') || 'Start a thread';
		// Sans ces cas, la carte montrait la prose du modèle (la raison), coupée.
		case 'hub_create':
			return s('name') ? `Create the hub ${s('name')}` : 'Create a hub';
		case 'agent_create':
			return s('name') ? `Create the agent ${s('name')}` : 'Create an agent';
		case 'agent_update':
			return 'Change an agent';
		case 'agent_delete':
			return 'Delete an agent';
		case 'app_create':
			return s('name') ? `Create the app ${s('name')}` : 'Create an app';
		case 'component_install':
			return 'Install a component';
		case 'component_delete':
			return 'Remove a component';
		case 'component_enable':
			return 'Turn on a component';
		case 'component_disable':
			return 'Turn off a component';
		default:
			// Une tâche privée sans modèle local : l'envoyer dans le nuage ?
			if (!p.tool && p.capability === 'model:cloud:private') return 'Send this task to the cloud model';
			return p.reason;
	}
}

/** Une durée relative courte : « 14:36 », « hier », « 3 déc. ». */
export function quand(ms: number | undefined, now = new Date()): string {
	if (!ms) return '';
	const d = new Date(ms);
	const jour = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
	const ecart = Math.round((jour(now) - jour(d)) / 86_400_000);
	if (ecart === 0) return d.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });
	if (ecart === 1) return 'yesterday';
	return d.toLocaleDateString('en-GB', { day: 'numeric', month: 'short' });
}

/** Les lignes d'une note à montrer dans un bloc : sans la mise en forme Markdown. */
export function noteLines(text: string, max = 14): { titre: boolean; texte: string }[] {
	const out: { titre: boolean; texte: string }[] = [];
	for (const brut of text.split('\n')) {
		const ligne = brut.trim();
		if (!ligne || /^(-{3,}|\*{3,}|```)/.test(ligne)) continue;
		const titre = /^#{1,6}\s/.test(ligne);
		const texte = ligne
			.replace(/^#{1,6}\s+/, '')
			.replace(/^[-*+]\s+(\[[ xX]\]\s+)?/, '')
			.replace(/^\d+[.)]\s+/, '')
			.replace(/\*\*|__|`/g, '')
			.replace(/\[([^\]]*)\]\([^)]*\)/g, '$1');
		if (texte) out.push({ titre, texte });
		if (out.length >= max) break;
	}
	return out;
}

/** Qui a fait la demande, sous forme d'un nom. */
export type NameOf = (id?: string) => string | undefined;

/** Les tâches d'un hub, avec la conversation de Hubio à part. */
export function splitHubTasks(hubId: string, tasks: Task[], hubio?: string) {
	const dans = tasks.filter((t) => t.hub === hubId);
	const conversation = dans
		.filter((t) => t.agent === hubio && t.parent === undefined)
		.sort((a, b) => a.id - b.id);
	const threads = replier(dans).filter((t) => !(t.agent === hubio && t.parent === undefined));
	return { dans, conversation, threads };
}

export { core };
