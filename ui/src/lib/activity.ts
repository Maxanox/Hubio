// Ce qu'un agent est en train de faire, tiré du fil d'événements de sa tâche
// (agent-events.ts) : l'outil qu'il utilise, ou sa réflexion. Affiché par
// `Activity.svelte` sous une conversation.

import type { Thread } from './agent-events.js';
import { readable } from './rights.js';

const TOOLS: Record<string, string> = {
	fs_list: 'Browsing a folder',
	fs_read: 'Reading a file',
	fs_stat: 'Looking at a file',
	fs_search: 'Searching your files',
	fs_write: 'Writing a file',
	fs_save: 'Saving a file',
	doc_read: 'Reading a document',
	doc_edit: 'Editing a document',
	doc_export: 'Making a Word file',
	fs_mkdir: 'Creating a folder',
	fs_move: 'Moving a file',
	fs_trash: 'Moving a file to the trash',
	fs_delete: 'Deleting a file',
	shell_exec: 'Running a command',
	task_delegate: 'Handing the work to an agent',
	hub_message: 'Writing to another hub',
	agents_list: 'Looking at the available agents',
	agent_create: 'Creating an agent',
	agent_update: 'Editing an agent',
	agent_delete: 'Deleting an agent',
	hub_history: 'Rereading the hub conversation',
	memory_save: 'Remembering',
	memory_update: 'Correcting a memory',
	memory_forget: 'Forgetting a memory',
	memory_read: 'Looking at what it remembers',
	profile_set: 'Updating your profile',
	profile_read: 'Reading your profile',
	web_form_offer: 'Looking at the form',
	web_search: 'Searching the Web',
	web_read: 'Reading a web page',
	agenda_list: 'Looking at your agenda',
	agenda_add: 'Adding to your agenda',
	agenda_change: 'Changing your agenda',
	os_search: 'Searching everywhere',
	os_open: 'Opening what it found',
	os_related: 'Looking at what is related',
	os_timeline: 'Looking at what happened',
	hub_list: 'Looking at your hubs',
	hub_get: 'Looking at a hub',
	hub_create: 'Creating a hub',
	hub_add: 'Adding to a hub',
	hub_remove: 'Taking something out of a hub',
	hub_update: 'Arranging a hub',
	threads_list: 'Looking at your threads',
	thread_forward: 'Passing your message to a thread',
	thread_redirect: 'Changing what a thread does',
	home_get: 'Looking at your Home',
	home_arrange: 'Arranging your Home',
	home_brief: 'Writing your brief',
	overview_get: 'Looking at a hub',
	overview_set: 'Composing the overview of a hub',
	sheet_create: 'Creating a table',
	sheet_read: 'Reading a table',
	sheet_view: 'Reading a table',
	sheet_edit: 'Editing a table',
	sheet_save: 'Saving a table',
	doc_blocks: 'Reading a document',
	doc_save: 'Saving a document',
	doc_versions: "Looking at a document's versions",
	changes_list: 'Looking at the latest changes',
	changes_undo: 'Undoing a change',
	widget_check: 'Checking a widget',
	widget_save: 'Saving a widget',
	widget_delete: 'Deleting a widget',
	app_catalog: 'Looking at the apps',
	app_read: 'Reading the app',
	app_create: 'Writing the app',
	component_list: 'Looking at what is installed',
	component_install: 'Installing',
	web_pages_get: 'Looking at your web pages',
	web_pages_arrange: 'Arranging your web pages'
};

/** L'activité en cours d'une tâche vivante, en quelques mots. */
export function activity(feed: Thread | undefined, name = 'Hubio'): string {
	if (feed) {
		// Le dernier élément du fil dit ce qui est en cours.
		for (let i = feed.items.length - 1; i >= 0; i--) {
			const it = feed.items[i];
			if (it.item === 'tool_call') {
				const call = feed.toolCalls[it.id];
				if (call && !call.status) {
					const what = TOOLS[call.tool] ?? `Using ${call.tool}`;
					const on = target(call.tool, call.arguments);
					return on ? `${what} · ${on}` : what;
				}
				if (call) return 'Thinking';
				break;
			}
			if (it.item === 'message') {
				const m = feed.messages[it.id];
				if (m && !m.done) return m.role === 'reasoning' ? 'Thinking' : 'Writing';
				break;
			}
			if (it.item === 'event') {
				// Un appel de résumé de la conversation (op `<tâche>.<tour>.compact<n>`) :
				// Hubio reprend et répond une fois qu'il est fini.
				const e = it.event;
				if (e.type === 'step_started' && /^model:\d+\.\d+\.compact/.test(e.step)) {
					return 'Summarizing the conversation to keep it in memory';
				}
				// Un appel au modèle en cours, sans texte qui arrive (modèle qui
				// ne diffuse pas) : il réfléchit à la suite.
				if (e.type === 'step_started' && e.step.startsWith('model:')) return 'Thinking';
				if (e.type === 'step_started') break;
				continue;
			}
			if (it.item === 'approval') {
				if (feed.approvals[it.request]?.approved === undefined) return 'Waiting for your approval';
				break;
			}
		}
	}
	return `${name} is working`;
}

/** Une durée courte : « 12 s », « 1 min 05 s ». */
export function duration(ms: number): string {
	const s = Math.max(0, Math.floor(ms / 1000));
	if (s < 60) return `${s} s`;
	return `${Math.floor(s / 60)} min ${String(s % 60).padStart(2, '0')} s`;
}

// ---- Les étapes d'une demande (la trace montrée sous la conversation) ------

export type StepState = 'running' | 'done' | 'error' | 'waiting';

/** Une étape de ce qu'a fait l'agent : un outil, une réflexion, un accord. */
export interface StepInfo {
	key: string;
	kind: 'thought' | 'note' | 'tool' | 'approval' | 'summary';
	/** Ce qu'il fait ou a fait, en quelques mots (« Reading a file »). */
	what: string;
	/** Sur quoi (« ~/Documents/plan.md », « Folder notes: … »). */
	detail?: string;
	status: StepState;
	/** L'outil, pour une étape d'outil. */
	tool?: string;
	/** The call was refused for its form: nothing was tried. */
	malformed?: boolean;
	/** memory_save réussi : rappelé d'office ou non, ou déjà retenu (tiré du résultat de l'outil). */
	memory?: 'recalled' | 'not_recalled' | 'known';
	/** profile_set succeeded: the field and the value it saved. */
	profile?: string;
	/** web_form_offer succeeded: the page (`p3`) whose form can be filled. */
	form?: string;
}

/** Ce que dit le résultat de memory_save (JSON du cœur, memory.rs). */
function memory(result?: string): StepInfo['memory'] {
	if (!result) return undefined;
	try {
		const r = JSON.parse(result);
		if (r?.note === 'Already remembered.') return 'known';
		return r?.recalled === false ? 'not_recalled' : 'recalled';
	} catch {
		return undefined;
	}
}

const PAST: Record<string, string> = {
	fs_list: 'Browsed a folder',
	fs_read: 'Read a file',
	fs_stat: 'Looked at a file',
	fs_search: 'Searched your files',
	fs_write: 'Wrote a file',
	fs_save: 'Saved a file',
	doc_read: 'Read a document',
	doc_edit: 'Edited a document',
	doc_export: 'Made a Word file',
	fs_mkdir: 'Created a folder',
	fs_move: 'Moved a file',
	fs_trash: 'Moved a file to the trash',
	fs_delete: 'Deleted a file',
	shell_exec: 'Ran a command',
	task_delegate: 'Started a thread',
	hub_message: 'Wrote to another hub',
	agents_list: 'Looked at the available agents',
	agent_create: 'Created an agent',
	agent_update: 'Edited an agent',
	agent_delete: 'Deleted an agent',
	hub_history: 'Reread the hub conversation',
	todo_write: 'Updated the plan',
	ask_user: 'Asked you a question',
	memory_save: 'Noted',
	memory_update: 'Corrected a memory',
	memory_forget: 'Forgot a memory',
	memory_read: 'Looked at what it remembers',
	profile_set: 'Updated your profile',
	profile_read: 'Read your profile',
	web_form_offer: 'Offered to fill the form',
	web_search: 'Searched the Web',
	web_read: 'Read a web page',
	agenda_list: 'Looked at your agenda',
	agenda_add: 'Added to your agenda',
	agenda_change: 'Changed your agenda',
	os_search: 'Searched everywhere',
	os_open: 'Opened what it found',
	os_related: 'Looked at what is related',
	os_timeline: 'Looked at what happened',
	hub_list: 'Looked at your hubs',
	hub_get: 'Looked at a hub',
	hub_create: 'Created a hub',
	hub_add: 'Added to a hub',
	hub_remove: 'Took something out of a hub',
	hub_update: 'Arranged a hub',
	threads_list: 'Looked at your threads',
	thread_forward: 'Passed your message to a thread',
	thread_redirect: 'Changed what a thread does',
	home_get: 'Looked at your Home',
	home_arrange: 'Arranged your Home',
	home_brief: 'Wrote your brief',
	overview_get: 'Looked at a hub',
	overview_set: 'Composed the overview of a hub',
	sheet_create: 'Created a table',
	sheet_read: 'Read a table',
	sheet_view: 'Read a table',
	sheet_edit: 'Edited a table',
	sheet_save: 'Saved a table',
	doc_blocks: 'Read a document',
	doc_save: 'Saved a document',
	doc_versions: "Looked at a document's versions",
	changes_list: 'Looked at the latest changes',
	changes_undo: 'Undid a change',
	widget_check: 'Checked a widget',
	widget_save: 'Saved a widget',
	widget_delete: 'Deleted a widget',
	app_catalog: 'Looked at the apps',
	app_read: 'Read the app',
	app_create: 'Wrote the app',
	component_list: 'Looked at what is installed',
	component_install: 'Installed',
	web_pages_get: 'Looked at your web pages',
	web_pages_arrange: 'Arranged your web pages'
};

/** Les arguments qui disent sur quoi porte un appel, dans l'ordre où les chercher. */
const KEYS = ['title', 'path', 'dir', 'from', 'query', 'url', 'command', 'name', 'hub', 'id', 'goal', 'description', 'text'];

function court(s: string, n = 90): string {
	const t = s.replace(/\s+/g, ' ').trim();
	return t.length > n ? t.slice(0, n - 1) + '…' : t;
}

function parseArgs(raw: string): Record<string, unknown> | null {
	try {
		const v = JSON.parse(raw);
		return v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : null;
	} catch {
		return null; // Arguments encore en train d'arriver.
	}
}

/** `birth_date` → "birth date". */
const fieldName = (id: string) => id.replace(/_/g, ' ');
/** What profile_set saved, from its result: the value as the core keeps it;
 *  nothing when nothing changed. */
function savedInProfile(result?: string): string | undefined {
	try {
		const r = JSON.parse(result ?? '');
		return r?.ok && 'value' in r ? profileChange(r) : undefined;
	} catch {
		return undefined;
	}
}
/** The page web_form_offer is about, from its result. */
function offeredForm(result?: string): string | undefined {
	try {
		const r = JSON.parse(result ?? '');
		return r?.ok && typeof r.page === 'string' ? r.page.replace(/^page:/, '') : undefined;
	} catch {
		return undefined;
	}
}
/** What a profile_set call writes: "phone +33…", or "phone emptied". */
function profileChange(a: Record<string, unknown>): string | undefined {
	if (typeof a.field !== 'string') return undefined;
	const field = fieldName(a.field);
	return typeof a.value === 'string' ? court(`${field} ${a.value}`, 160) : `${field} emptied`;
}

/** Sur quoi porte un appel d'outil, tiré de ses arguments. */
export function target(
	tool: string,
	raw: string,
	name: (id?: string) => string | undefined = (id) => id,
	/** The name of a hub, for the calls that give its id. */
	hubName: (id: string) => string = (id) => id
): string | undefined {
	const a = parseArgs(raw);
	if (!a) return undefined;
	if (tool === 'task_delegate') {
		const who = typeof a.agent === 'string' ? name(a.agent) : undefined;
		const what = typeof a.goal === 'string' ? a.goal : typeof a.description === 'string' ? a.description : '';
		return court([who, what].filter(Boolean).join(': '));
	}
	// An opaque reference says nothing to anyone.
	if (tool === 'todo_write' || tool === 'web_form_offer' || tool === 'os_open' || tool === 'os_related') return undefined;
	if (tool === 'hub_message' && typeof a.message === 'string') return court(a.message);
	// Ce que Hubio retient : le texte du souvenir, entier ou presque.
	if ((tool === 'memory_save' || tool === 'memory_update') && typeof a.text === 'string') return court(a.text, 160);
	if (tool === 'profile_set') return profileChange(a);
	if (tool === 'profile_read' && Array.isArray(a.fields)) return a.fields.map((f) => fieldName(String(f))).join(', ');
	for (const k of KEYS) {
		const v = a[k];
		if (typeof v === 'string' && v.trim()) return court(k === 'hub' || k === 'query' || k === 'id' ? hubName(v) : v);
	}
	return undefined;
}

/**
 * Ce qu'a fait l'agent pour une demande, dans l'ordre : ses réflexions, ce
 * qu'il annonce avant d'agir, chaque outil (sur quoi, en cours ou fini), les
 * accords demandés, le résumé de la conversation. Sa réponse n'en fait pas
 * partie (elle s'affiche à part).
 */
export function steps(
	feed: Thread | undefined,
	name?: (id?: string) => string | undefined,
	/** La tâche est encore vivante : sinon rien n'est plus « en cours ». */
	liveList = true,
	hubName?: (id: string) => string
): StepInfo[] {
	if (!feed) return [];
	const out: StepInfo[] = [];
	// La réponse finale (le dernier message de l'agent) n'est pas une étape.
	let last = -1;
	for (let i = feed.items.length - 1; i >= 0; i--) {
		const it = feed.items[i];
		if (it.item === 'message' && feed.messages[it.id]?.role === 'assistant') {
			last = i;
			break;
		}
	}
	feed.items.forEach((it, i) => {
		if (it.item === 'message') {
			const m = feed.messages[it.id];
			if (!m || m.role === 'user') return;
			if (m.role === 'reasoning') {
				const t = m.text.trim();
				const finished = m.done || !liveList;
				out.push({
					key: 'm' + it.id,
					kind: 'thought',
					what: finished ? 'Thought' : 'Thinking',
					detail: t ? court(finished ? t : t.slice(-160), 160) : undefined,
					status: finished ? 'done' : 'running'
				});
			} else if (i !== last && m.text.trim()) {
				out.push({ key: 'm' + it.id, kind: 'note', what: court(m.text, 160), status: 'done' });
			}
		} else if (it.item === 'tool_call') {
			const c = feed.toolCalls[it.id];
			if (!c) return;
			const present = TOOLS[c.tool] ?? `Using ${c.tool}`;
			const status: StepState = !c.status
				? liveList
					? 'running'
					: 'error'
				: c.status === 'done'
					? 'done'
					: 'error';
			// Seul un appel réussi se dit au passé : un refus ou un échec ne
			// doit pas faire croire que c'est fait.
			const what =
				c.status === 'done'
					? (PAST[c.tool] ?? `Used ${c.tool}`)
					: c.status === 'denied'
						? `Denied: ${present}`
						: c.status === 'error'
							? `Failed: ${present}`
							: c.status || !liveList
								? `Didn't finish: ${present}`
								: present;
			// Un échec dit pourquoi (outil inventé par le modèle, arguments
			// invalides, fichier absent…) : sinon « trop d'erreurs » tombe
			// sans que l'on sache lesquelles.
			const on = target(c.tool, c.arguments, name, hubName);
			const why = c.status === 'error' && c.result ? court(c.result, 120) : undefined;
			out.push({
				key: 't' + it.id,
				kind: 'tool',
				what,
				detail: [on, why].filter(Boolean).join(' · ') || undefined,
				status,
				tool: c.tool,
				...(c.status === 'error' && c.result?.startsWith('invalid arguments') ? { malformed: true } : {}),
				...(c.tool === 'profile_set' && c.status === 'done' ? { profile: savedInProfile(c.result) } : {}),
				...(c.tool === 'web_form_offer' && c.status === 'done' ? { form: offeredForm(c.result) } : {}),
				...(c.tool === 'memory_save' && c.status === 'done' ? { memory: memory(c.result) } : {})
			});
		} else if (it.item === 'approval') {
			const a = feed.approvals[it.request];
			if (!a) return;
			out.push({
				key: 'a' + it.request,
				kind: 'approval',
				what:
					a.approved === undefined
						? 'Waiting for your approval'
						: a.approved
							? 'You approved'
							: 'You declined',
				// Never the bare right ("hub:new:create"): the step above and the card say it.
				detail: a.reason ? court(readable(a.reason)) : undefined,
				status: a.approved === undefined ? 'waiting' : a.approved ? 'done' : 'error'
			});
		} else if (it.item === 'event') {
			const e = it.event;
			if (e.type === 'step_started' && /^model:\d+\.\d+\.compact/.test(e.step)) {
				out.push({
					key: 'c' + e.seq,
					kind: 'summary',
					what: liveList ? 'Summarizing the conversation' : 'Summarized the conversation',
					status: liveList ? 'running' : 'done'
				});
			} else if (e.type === 'step_finished' && /^model:\d+\.\d+\.compact/.test(e.step)) {
				const s = [...out].reverse().find((x) => x.kind === 'summary' && x.status === 'running');
				if (s) {
					s.what = 'Summarized the conversation';
					s.status = 'done';
				}
			}
		}
	});
	// A call the core refused for its form, then made again: nothing ran the
	// first time, and the second says it all.
	return out.filter(
		(s, i) => !(s.malformed && out.slice(i + 1).some((next) => next.kind === 'tool' && next.tool === s.tool))
	);
}
