// Les hubs vus de l'interface : les types que rend le cœur (voir
// crates/hubio-core/src/hubs.rs et docs/hubs.md), le client, puis ce que
// l'accueil et la page d'un hub en tirent (gabarit de la vue d'ensemble,
// accords placés sur la ressource qu'ils touchent).

import { remember } from './hub-about.js';
import { readable } from './rights.js';
import type { WidgetNode, WidgetSize } from './components/widget/widget.js';
import { core, CoreError, isConnected, type PendingRequest, type TableCells, type Task } from './core.js';
import { fold } from './threads.js';

export type MemberKind = 'file' | 'doc' | 'app' | 'view' | 'agent';

export interface HubMember {
	kind: MemberKind;
	target: string;
}

export interface Member extends HubMember {
	added_ms: number;
	/** `user` ou l'identifiant de l'agent. */
	added_by: string;
}

export type BlockKind =
	| 'member'
	| 'resources'
	| 'threads'
	| 'agents'
	| 'apps'
	| 'agenda'
	| 'web'
	// Made by the core of what the hub holds (#lib/board.ts).
	| 'steps'
	| 'figures'
	| 'states'
	| 'trend'
	| 'offers'
	| 'next'
	| 'card';
export type BlockSize = 'small' | 'wide' | 'tall' | 'large';

/** Un bloc de la vue d'ensemble : une donnée, que le cadre sait dessiner. */
export interface HubBlock {
	kind: BlockKind;
	member?: HubMember;
	/** For `card`: which widget of Hubio. */
	card?: string;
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
	docs?: number;
	tasks: number;
	live_tasks: number;
	grants: number;
	/** The last things put in it, the newest first. */
	inside?: HubMember[];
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
	/** Les docs qui portent l'étiquette du hub (pas des membres : la vue
	 *  Docs du hub les montre ; un doc peut être dans plusieurs hubs). */
	docs?: { path: string; added_ms: number; added_by: string }[];
	/** Arranged by someone; absent: `overview` is a template. */
	blocks?: HubBlock[];
	/** What the overview shows. */
	overview?: HubBlock[];
	agent_written?: boolean;
	tasks: { id: number; description: string; state: string; agent?: string; parent?: number }[];
	/** Les aperçus des apps du hub qui en déclarent un ([preview]) ; `card`
	 *  nul tant que l'app n'a pas donné le sien. */
	previews?: Record<string, AppPreview>;
	/** Those of its files that are folders. */
	folders?: string[];
}

/** Le widget qu'une app donne (`widget.set` du SDK) : la carte simple
 *  (du texte) ou une vue en briques, que le shell dessine (docs/widgets.md). */
export interface PreviewCard {
	title?: string;
	value?: string;
	caption?: string;
	items?: { label: string; value?: string; item?: string }[];
	progress?: number;
	/** Le thème de couleurs (ui/theme/widget-themes.json), le décor posé
	 *  derrière la vue et la police des textes. */
	theme?: string;
	scene?: string;
	font?: string;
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

/** L'aperçu d'un fichier ou d'un doc (`preview_hub_member`). */
export interface Preview {
	target: string;
	exists: boolean;
	dir?: boolean;
	size?: number;
	modified_ms?: number;
	/** Le début du texte ; null pour un fichier binaire. */
	text?: string | null;
	/** A table: its first cells. */
	cells?: TableCells;
	truncated?: boolean;
	entries?: { name: string; dir: boolean; size: number; modified_ms: number }[];
	total?: number;
	/** Le dossier a plus d'entrées que le cœur n'en parcourt. */
	more?: boolean;
	/** La lecture a échoué (droits, fichier spécial) : le fichier existe peut-être. */
	error?: string;
}

export async function call<T>(method: string, params?: unknown): Promise<T> {
	const query = params === undefined ? '' : '?params=' + encodeURIComponent(JSON.stringify(params));
	const response = await fetch('hubio://core/' + method + query);
	const body = await response.json();
	if (!body.ok) throw new CoreError(body.error ?? 'unknown error');
	return body.result as T;
}

export const hubs = {
	list: (archived = false) => call<HubSummary[]>('list_hubs', { archived }).then((all) => all.map(remember)),
	get: (id: string) => call<Hub>('get_hub', { id }).then(remember),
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
	ask: (hub: string, agent: string, description: string, quotes: number[] = []) =>
		call<Task>('create_task', { description, agent, hub, ...(quotes.length ? { quotes } : {}) })
};

// ---- Ce que l'on en montre ------------------------------------------------

/** Le nom lisible d'un membre : le nom du fichier sans `.md`, ou celui du composant. */
export function memberName(m: HubMember, componentName: (id: string) => string | undefined): string {
	if (m.kind === 'file' || m.kind === 'doc') {
		const base = m.target.split('/').filter(Boolean).pop() ?? m.target;
		return m.kind === 'doc' ? base.replace(/\.md$/i, '') : base;
	}
	if (m.kind === 'view') {
		const [app, view] = m.target.split('#');
		return `${componentName(app) ?? app} · ${view}`;
	}
	return componentName(m.target) ?? m.target;
}

/** L'app qui ouvre un membre (un doc s'ouvre dans Docs). */
export function memberApp(m: HubMember): string | null {
	if (m.kind === 'app') return m.target;
	if (m.kind === 'view') return m.target.split('#')[0];
	if (m.kind === 'doc') return 'org.hubio.docs';
	return null;
}

/** Vrai si la capability `fs:<portée>:<action>` couvre `action` sur `path`
 *  (même règle que le cœur : la portée, ou dessous en coupant sur `/`). */
export function fsCovers(capability: string, path: string, action: string): boolean {
	if (!capability.startsWith('fs:')) return false;
	const end = capability.lastIndexOf(':');
	const scope = capability.slice(3, end);
	const act = capability.slice(end + 1);
	if (act !== '*' && act !== action) return false;
	if (scope === '*' || scope === path) return true;
	const base = scope.replace(/\/+$/, '');
	return path.startsWith(base + '/');
}

/** L'app qui ouvre cette ressource (doc, fichier) comme vue d'un hub : une
 *  app dont la table [hub] du manifeste cite son type. Docs d'abord pour
 *  un doc. `null` : le cadre la montre lui-même (aperçu). */
export function hubViewer(
	m: HubMember,
	apps: { id: string; hub?: { opens: string[] } | null; rights?: { capability: string; granted: boolean }[] }[]
): string | null {
	if (m.kind !== 'doc' && m.kind !== 'file') return null;
	// Seulement une app qui peut lire la ressource (ses droits accordés) :
	// sinon le cadre la montre lui-même.
	const lit = (a: (typeof apps)[number]) =>
		(a.rights ?? []).some((r) => r.granted && fsCovers(r.capability, m.target, 'read'));
	const capable = apps.filter((a) => a.hub?.opens.includes(m.kind) && lit(a));
	return (capable.find((a) => a.id === 'org.hubio.docs') ?? capable[0])?.id ?? null;
}

export const sameMember = (a?: HubMember, b?: HubMember) =>
	!!a && !!b && a.kind === b.kind && a.target === b.target;

export const memberKey = (m: HubMember) => `${m.kind}:${m.target}`;

/** Les docs étiquetés par le hub, vues comme des membres `doc` (pour
 *  les blocs et l'ouverture ; elles n'ont pas d'onglet à elles). */
export const tagged = (hub: Hub): HubMember[] =>
	(hub.docs ?? []).map((n) => ({ kind: 'doc', target: n.path }));

/** Les ressources : ce qui a un onglet (pas les agents, qui travaillent). */
export const isResource = (m: HubMember) => m.kind !== 'agent';

/** The overview to draw: as arranged, else the core's template. */
export const blocksOf = (hub: Hub): HubBlock[] =>
	hub.blocks && hub.blocks.length > 0 ? hub.blocks : (hub.overview ?? []);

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

/** La demande touche-t-elle ce fichier ou ce doc ? */
export function touches(p: PendingRequest, m: HubMember): boolean {
	if (m.kind !== 'file' && m.kind !== 'doc') return false;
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

/** A doc by its title, any other file with its extension. */
const name = (path: string) => {
	const last = path.split('/').filter(Boolean).pop() ?? path;
	return path.startsWith('~/Documents/Docs/') ? last.replace(/\.md$/, '') : last;
};

/**
 * What the request would do, in a few words. A hub it touches is named: the
 * card is also read far from that hub (Home, Pulse, a thread elsewhere).
 */
export function proposal(p: PendingRequest, hubName: (id: string) => string = (id) => id): string {
	if (p.says) return p.says;
	const a = p.arguments ?? {};
	const s = (k: string) => (typeof a[k] === 'string' ? (a[k] as string) : '');
	const hub = s('hub') ? `the hub ${hubName(s('hub'))}` : 'a hub';
	switch (p.tool) {
		case 'fs_write':
		case 'fs_save':
			return `${s('path') ? 'Write ' + name(s('path')) : 'Write a file'}`;
		case 'doc_edit':
			return s('path') ? `Edit ${name(s('path'))}` : 'Edit a document';
		case 'doc_export':
			return s('path') ? `Make a Word file of ${name(s('path'))}` : 'Make a Word file';
		case 'fs_move':
			return s('from') ? `Move ${name(s('from'))}` : 'Move a file';
		case 'fs_mkdir':
			return s('path') ? `Create the folder ${name(s('path'))}` : 'Create a folder';
		case 'fs_trash':
		case 'fs_delete':
			return s('path') ? `Move ${name(s('path'))} to the trash` : 'Move to the trash';
		case 'plan_propose': {
			const n = Array.isArray(a.steps) ? a.steps.length : 0;
			return `A plan of ${n} action${n > 1 ? 's' : ''}`;
		}
		case 'hub_add':
			return `Put ${name(s('target'))} in ${hub}`;
		case 'hub_remove':
			return `Remove ${name(s('target'))} from ${hub}`;
		case 'hub_update':
			return Array.isArray(a.add_blocks)
				? `Add to the overview of ${hub}`
				: Array.isArray(a.blocks)
					? `Arrange the overview of ${hub}`
					: `Edit ${hub}`;
		case 'hub_attach_task':
			return `Put a thread and the files it made in ${hub}`;
		case 'hub_message':
			return `Send a message to ${hub}`;
		case 'task_delegate':
			return s('description') || 'Start a thread';
		case 'thread_forward':
			return s('message') ? `Write in thread ${a.thread}: “${s('message')}”` : 'Write in a thread';
		case 'appearance_set':
			return s('summary') ? `Change how Hubio looks: ${s('summary')}` : 'Change how Hubio looks';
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
		case 'agenda_add': {
			if (a.kind !== 'routine') return s('title') ? `Add “${s('title')}” to your agenda` : 'Add to your agenda';
			const often: Record<string, string> = {
				daily: 'Every day',
				weekdays: 'Every weekday',
				weekly: 'Every week',
				monthly: 'Every month',
				yearly: 'Every year'
			};
			const hour = /\d{1,2}:\d{2}/.exec(s('when'))?.[0];
			// The whole request is shown: this is what will run without asking.
			return `${often[s('repeat')] ?? `Once, on ${s('when')}`}${often[s('repeat')] && hour ? ` at ${hour}` : ''}, Hubio will: ${s('prompt') || s('title')}`;
		}
		case 'sheet_create':
			return s('path') ? `Create the table ${name(s('path'))}` : 'Create a table';
		case 'sheet_edit':
			return s('path') ? `Edit ${name(s('path'))}` : 'Edit a table';
		case 'shell_exec':
			return s('command') ? `Run “${s('command')}”` : 'Run a command';
		case 'web_read':
			return s('url') ? `Read ${s('url')}` : 'Read a web page';
		case 'web_search':
			return s('query') ? `Search the Web for “${s('query')}”` : 'Search the Web';
		case 'memory_save':
			return s('text') ? `Remember “${s('text')}”` : 'Remember something about you';
		case 'memory_update':
			return s('text') ? `Correct a memory: “${s('text')}”` : 'Correct a memory';
		case 'memory_forget':
			return 'Set a memory aside';
		case 'changes_undo':
			return 'Undo a change';
		case 'widget_save':
			return s('name') ? `Save the widget ${s('name')}` : 'Save a widget';
		case 'widget_delete':
			return 'Delete a widget';
		case 'home_arrange':
			return 'Arrange your Home';
		case 'home_brief':
			return 'Write the brief of your Home';
		case 'overview_set':
			return `Compose the overview of ${hub}`;
		case 'web_pages_arrange':
			return 'Arrange your web pages';
		case 'thread_forward':
			return 'Pass a message to a thread';
		case 'agenda_change':
			return s('prompt') ? `Change a routine to: ${s('prompt')}` : 'Change a routine';
		case 'profile_set': {
			const field = s('field').replace(/_/g, ' ');
			return s('value') ? `Set the ${field} in your profile to “${s('value')}”` : `Empty the ${field} in your profile`;
		}
		default:
			// Une tâche privée sans modèle local : l'envoyer dans le nuage ?
			if (!p.tool && p.capability === 'model:cloud:private')
				return isConnected(p.component)
					? 'Send it what it read'
					: 'Let the cloud model read what this task found in your files';
			return readable(p.reason || p.capability);
	}
}

/** Une durée relative courte : « 14:36 », « hier », « 3 déc. ». */
export function when(ms: number | undefined, now = new Date()): string {
	if (!ms) return '';
	const d = new Date(ms);
	const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
	const gap = Math.round((day(now) - day(d)) / 86_400_000);
	if (gap === 0) return d.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });
	if (gap === 1) return 'yesterday';
	return d.toLocaleDateString('en-GB', { day: 'numeric', month: 'short' });
}

/** Les lignes d'un doc à montrer dans un bloc : sans la mise en forme Markdown. */
export function docLines(text: string, max = 14): { title: boolean; text: string }[] {
	const out: { title: boolean; text: string }[] = [];
	for (const raw of text.split('\n')) {
		const row = raw.trim();
		if (!row || /^(-{3,}|\*{3,}|```)/.test(row)) continue;
		const title = /^#{1,6}\s/.test(row);
		const text = row
			.replace(/^#{1,6}\s+/, '')
			.replace(/^[-*+]\s+(\[[ xX]\]\s+)?/, '')
			.replace(/^\d+[.)]\s+/, '')
			.replace(/\*\*|__|`/g, '')
			.replace(/\[([^\]]*)\]\([^)]*\)/g, '$1');
		if (text) out.push({ title, text });
		if (out.length >= max) break;
	}
	return out;
}

/** Qui a fait la demande, sous forme d'un nom. */
export type NameOf = (id?: string) => string | undefined;

/** Les tâches d'un hub, avec la conversation de Hubio à part. */
export function splitHubTasks(hubId: string, tasks: Task[], hubio?: string) {
	const inside = tasks.filter((t) => t.hub === hubId);
	const conversation = inside
		.filter((t) => t.agent === hubio && t.parent === undefined)
		.sort((a, b) => a.id - b.id);
	const threads = fold(inside).filter((t) => !(t.agent === hubio && t.parent === undefined));
	return { inside, conversation, threads };
}

export { core };
