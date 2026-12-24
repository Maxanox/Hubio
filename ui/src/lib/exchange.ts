// Un échange avec Hubio, tel que la conversation le montre (#lib/session).
import type { Task } from './core.js';
import type { StepInfo } from './activity.js';
import type { ShownList } from './todo-lists.js';

/** Un échange avec Hubio : la demande (une tâche de l'orchestrateur), sa réponse, les threads lancés. */
export interface Exchange {
	task: Task;
	/** Le dernier message de Hubio ; vide tant qu'il n'a rien dit. */
	reply: string;
	/** That message is being written right now. */
	writing?: boolean;
	/** Hubio travaille encore sur cette demande. */
	working: boolean;
	/** Ce qu'il fait en ce moment (#lib/activity.js), tant qu'il travaille. */
	activity?: string;
	/** Ce qu'il a fait jusqu'ici (outils, réflexions, accords), dans l'ordre. */
	steps: StepInfo[];
	/** The task lists this reply worked on (#lib/todo-lists.ts). */
	lists: ShownList[];
	threads: Task[];
	/** Un réveil : les threads dont l'activité a fait parler Hubio (pas de demande de l'utilisateur). */
	wake?: Task[];
	/** The messages this request sent to other hubs (hub_message). */
	sent?: Task[];
	/** Quand l'activité en cours a commencé (heure du cœur, ms). */
	since?: number;
	/** Le modèle qui a répondu, et où il tourne. */
	model?: { model: string; location?: string };
	/** Pourquoi la demande a échoué. */
	error?: string;
	/** La conversation a été résumée pendant cette demande (fenêtre du modèle presque pleine). */
	compacted?: boolean;
	/** La demande attend que Hubio ait fini la précédente (il les prend une à la fois). */
	queued?: boolean;
}
