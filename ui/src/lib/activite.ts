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
	hub_history: 'Rereading the hub conversation'
};

/** L'activité en cours d'une tâche vivante, en quelques mots. */
export function activite(fil: Thread | undefined, nom = 'Hubio'): string {
	if (fil) {
		// Le dernier élément du fil dit ce qui est en cours.
		for (let i = fil.items.length - 1; i >= 0; i--) {
			const it = fil.items[i];
			if (it.item === 'tool_call') {
				const appel = fil.toolCalls[it.id];
				if (appel && !appel.status) return OUTILS[appel.tool] ?? `Using ${appel.tool}`;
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
				if (e.type === 'step_started' || e.type === 'step_finished') break;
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
