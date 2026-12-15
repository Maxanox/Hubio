// Ce qu'un agent est en train de faire, tiré du fil d'événements de sa tâche
// (agent-events.ts) : l'outil qu'il utilise, ou sa réflexion. Affiché par
// `Activite.svelte` sous une conversation.

import type { Thread } from './agent-events.js';

const OUTILS: Record<string, string> = {
	fs_list: 'Browsing a folder',
	fs_read: 'Reading a file',
	fs_stat: 'Looking at a file',
	fs_search: 'Searching your files',
	fs_write: 'Writing a file',
	fs_save: 'Saving a file',
	doc_read: 'Reading a document',
	doc_edit: 'Editing a document',
	fs_mkdir: 'Creating a folder',
	fs_move: 'Moving a file',
	fs_trash: 'Moving a file to the trash',
	fs_delete: 'Deleting a file',
	shell_exec: 'Running a command',
	task_delegate: 'Handing the work to an agent',
	agents_list: 'Looking at the available agents',
	agent_create: 'Creating an agent',
	agent_update: 'Editing an agent',
	agent_delete: 'Deleting an agent',
	hub_history: 'Rereading the hub conversation',
	memory_save: 'Remembering',
	memory_update: 'Correcting a memory',
	memory_forget: 'Forgetting a memory',
	memory_read: 'Looking at what it remembers',
	web_search: 'Searching the Web',
	web_read: 'Reading a web page'
};

/** L'activité en cours d'une tâche vivante, en quelques mots. */
export function activite(fil: Thread | undefined, nom = 'Hubio'): string {
	if (fil) {
		// Le dernier élément du fil dit ce qui est en cours.
		for (let i = fil.items.length - 1; i >= 0; i--) {
			const it = fil.items[i];
			if (it.item === 'tool_call') {
				const appel = fil.toolCalls[it.id];
				if (appel && !appel.status) {
					const quoi = OUTILS[appel.tool] ?? `Using ${appel.tool}`;
					const sur = cible(appel.tool, appel.arguments);
					return sur ? `${quoi} · ${sur}` : quoi;
				}
				if (appel) return 'Thinking';
				break;
			}
			if (it.item === 'message') {
				const m = fil.messages[it.id];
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
				if (fil.approvals[it.request]?.approved === undefined) return 'Waiting for your approval';
				break;
			}
		}
	}
	return `${nom} is working`;
}

/** Une durée courte : « 12 s », « 1 min 05 s ». */
export function duree(ms: number): string {
	const s = Math.max(0, Math.floor(ms / 1000));
	if (s < 60) return `${s} s`;
	return `${Math.floor(s / 60)} min ${String(s % 60).padStart(2, '0')} s`;
}

// ---- Les étapes d'une demande (la trace montrée sous la conversation) ------

export type EtatEtape = 'running' | 'done' | 'error' | 'waiting';

/** Une étape de ce qu'a fait l'agent : un outil, une réflexion, un accord. */
export interface Etape {
	cle: string;
	sorte: 'thought' | 'note' | 'tool' | 'approval' | 'summary';
	/** Ce qu'il fait ou a fait, en quelques mots (« Reading a file »). */
	quoi: string;
	/** Sur quoi (« ~/Documents/plan.md », « Folder notes: … »). */
	detail?: string;
	etat: EtatEtape;
	/** L'outil, pour une étape d'outil. */
	outil?: string;
	/** memory_save réussi : rappelé d'office ou non, ou déjà retenu (tiré du résultat de l'outil). */
	souvenir?: 'recalled' | 'not_recalled' | 'known';
}

/** Ce que dit le résultat de memory_save (JSON du cœur, memory.rs). */
function souvenir(result?: string): Etape['souvenir'] {
	if (!result) return undefined;
	try {
		const r = JSON.parse(result);
		if (r?.note === 'Already remembered.') return 'known';
		return r?.recalled === false ? 'not_recalled' : 'recalled';
	} catch {
		return undefined;
	}
}

const PASSE: Record<string, string> = {
	fs_list: 'Browsed a folder',
	fs_read: 'Read a file',
	fs_stat: 'Looked at a file',
	fs_search: 'Searched your files',
	fs_write: 'Wrote a file',
	fs_save: 'Saved a file',
	doc_read: 'Read a document',
	doc_edit: 'Edited a document',
	fs_mkdir: 'Created a folder',
	fs_move: 'Moved a file',
	fs_trash: 'Moved a file to the trash',
	fs_delete: 'Deleted a file',
	shell_exec: 'Ran a command',
	task_delegate: 'Started a thread',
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
	web_search: 'Searched the Web',
	web_read: 'Read a web page'
};

/** Les arguments qui disent sur quoi porte un appel, dans l'ordre où les chercher. */
const CLES = ['path', 'dir', 'from', 'query', 'url', 'command', 'name', 'hub', 'id', 'goal', 'description', 'text'];

function court(s: string, n = 90): string {
	const t = s.replace(/\s+/g, ' ').trim();
	return t.length > n ? t.slice(0, n - 1) + '…' : t;
}

function lireArgs(brut: string): Record<string, unknown> | null {
	try {
		const v = JSON.parse(brut);
		return v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : null;
	} catch {
		return null; // Arguments encore en train d'arriver.
	}
}

/** Sur quoi porte un appel d'outil, tiré de ses arguments. */
export function cible(outil: string, brut: string, nom: (id?: string) => string | undefined = (id) => id): string | undefined {
	const a = lireArgs(brut);
	if (!a) return undefined;
	if (outil === 'task_delegate') {
		const qui = typeof a.agent === 'string' ? nom(a.agent) : undefined;
		const quoi = typeof a.goal === 'string' ? a.goal : typeof a.description === 'string' ? a.description : '';
		return court([qui, quoi].filter(Boolean).join(': '));
	}
	if (outil === 'todo_write') return undefined;
	// Ce que Hubio retient : le texte du souvenir, entier ou presque.
	if ((outil === 'memory_save' || outil === 'memory_update') && typeof a.text === 'string') return court(a.text, 160);
	for (const k of CLES) {
		const v = a[k];
		if (typeof v === 'string' && v.trim()) return court(v);
	}
	return undefined;
}

/**
 * Ce qu'a fait l'agent pour une demande, dans l'ordre : ses réflexions, ce
 * qu'il annonce avant d'agir, chaque outil (sur quoi, en cours ou fini), les
 * accords demandés, le résumé de la conversation. Sa réponse n'en fait pas
 * partie (elle s'affiche à part).
 */
export function etapes(
	fil: Thread | undefined,
	nom?: (id?: string) => string | undefined,
	/** La tâche est encore vivante : sinon rien n'est plus « en cours ». */
	vivante = true
): Etape[] {
	if (!fil) return [];
	const out: Etape[] = [];
	// La réponse finale (le dernier message de l'agent) n'est pas une étape.
	let derniere = -1;
	for (let i = fil.items.length - 1; i >= 0; i--) {
		const it = fil.items[i];
		if (it.item === 'message' && fil.messages[it.id]?.role === 'assistant') {
			derniere = i;
			break;
		}
	}
	fil.items.forEach((it, i) => {
		if (it.item === 'message') {
			const m = fil.messages[it.id];
			if (!m || m.role === 'user') return;
			if (m.role === 'reasoning') {
				const t = m.text.trim();
				const fini = m.done || !vivante;
				out.push({
					cle: 'm' + it.id,
					sorte: 'thought',
					quoi: fini ? 'Thought' : 'Thinking',
					detail: t ? court(fini ? t : t.slice(-160), 160) : undefined,
					etat: fini ? 'done' : 'running'
				});
			} else if (i !== derniere && m.text.trim()) {
				out.push({ cle: 'm' + it.id, sorte: 'note', quoi: court(m.text, 160), etat: 'done' });
			}
		} else if (it.item === 'tool_call') {
			const c = fil.toolCalls[it.id];
			if (!c) return;
			const present = OUTILS[c.tool] ?? `Using ${c.tool}`;
			const etat: EtatEtape = !c.status
				? vivante
					? 'running'
					: 'error'
				: c.status === 'done'
					? 'done'
					: 'error';
			// Seul un appel réussi se dit au passé : un refus ou un échec ne
			// doit pas faire croire que c'est fait.
			const quoi =
				c.status === 'done'
					? (PASSE[c.tool] ?? `Used ${c.tool}`)
					: c.status === 'denied'
						? `Denied: ${present}`
						: c.status === 'error'
							? `Failed: ${present}`
							: c.status || !vivante
								? `Didn't finish: ${present}`
								: present;
			// Un échec dit pourquoi (outil inventé par le modèle, arguments
			// invalides, fichier absent…) : sinon « trop d'erreurs » tombe
			// sans que l'on sache lesquelles.
			const sur = cible(c.tool, c.arguments, nom);
			const pourquoi = c.status === 'error' && c.result ? court(c.result, 120) : undefined;
			out.push({
				cle: 't' + it.id,
				sorte: 'tool',
				quoi,
				detail: [sur, pourquoi].filter(Boolean).join(' · ') || undefined,
				etat,
				outil: c.tool,
				...(c.tool === 'memory_save' && c.status === 'done' ? { souvenir: souvenir(c.result) } : {})
			});
		} else if (it.item === 'approval') {
			const a = fil.approvals[it.request];
			if (!a) return;
			out.push({
				cle: 'a' + it.request,
				sorte: 'approval',
				quoi:
					a.approved === undefined
						? 'Waiting for your approval'
						: a.approved
							? 'You approved'
							: 'You declined',
				detail: a.reason ? court(a.reason) : a.capabilities[0],
				etat: a.approved === undefined ? 'waiting' : a.approved ? 'done' : 'error'
			});
		} else if (it.item === 'event') {
			const e = it.event;
			if (e.type === 'step_started' && /^model:\d+\.\d+\.compact/.test(e.step)) {
				out.push({
					cle: 'c' + e.seq,
					sorte: 'summary',
					quoi: vivante ? 'Summarizing the conversation' : 'Summarized the conversation',
					etat: vivante ? 'running' : 'done'
				});
			} else if (e.type === 'step_finished' && /^model:\d+\.\d+\.compact/.test(e.step)) {
				const s = [...out].reverse().find((x) => x.sorte === 'summary' && x.etat === 'running');
				if (s) {
					s.quoi = 'Summarized the conversation';
					s.etat = 'done';
				}
			}
		}
	});
	return out;
}
