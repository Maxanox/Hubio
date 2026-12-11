// Ce qu'un agent est en train de faire, tiré du fil d'événements de sa tâche
// (agent-events.ts) : l'outil qu'il utilise, ou sa réflexion. Affiché par
// `Activite.svelte` sous une conversation.

import type { Thread } from './agent-events.js';

const OUTILS: Record<string, string> = {
	fs_list: 'Parcourt un dossier',
	fs_read: 'Lit un fichier',
	fs_stat: 'Regarde un fichier',
	fs_search: 'Cherche dans tes fichiers',
	fs_write: 'Écrit un fichier',
	fs_save: 'Enregistre un fichier',
	fs_mkdir: 'Crée un dossier',
	fs_move: 'Déplace un fichier',
	fs_trash: 'Met un fichier à la corbeille',
	fs_delete: 'Supprime un fichier',
	shell_exec: 'Lance une commande',
	task_delegate: 'Confie le travail à un agent',
	agents_list: 'Regarde les agents disponibles',
	agent_create: 'Crée un agent',
	agent_update: 'Modifie un agent',
	agent_delete: 'Supprime un agent',
	hub_history: 'Relit la conversation du hub'
};

/** L'activité en cours d'une tâche vivante, en quelques mots. */
export function activite(fil: Thread | undefined, nom = 'Hubio'): string {
	if (fil) {
		// Le dernier élément du fil dit ce qui est en cours.
		for (let i = fil.items.length - 1; i >= 0; i--) {
			const it = fil.items[i];
			if (it.item === 'tool_call') {
				const appel = fil.toolCalls[it.id];
				if (appel && !appel.status) return OUTILS[appel.tool] ?? `Utilise ${appel.tool}`;
				break;
			}
			if (it.item === 'message') {
				const m = fil.messages[it.id];
				if (m && !m.done) return m.role === 'reasoning' ? 'Réfléchit' : 'Écrit';
				break;
			}
			if (it.item === 'approval') {
				if (fil.approvals[it.request]?.approved === undefined) return 'Attend ton accord';
				break;
			}
		}
	}
	return `${nom} travaille`;
}

/** Une durée courte : « 12 s », « 1 min 05 s ». */
export function duree(ms: number): string {
	const s = Math.max(0, Math.floor(ms / 1000));
	if (s < 60) return `${s} s`;
	return `${Math.floor(s / 60)} min ${String(s % 60).padStart(2, '0')} s`;
}
