// Un thread et ses suites. Écrire dans un thread crée une suite : une
// nouvelle tâche du même agent, qui `follows` la tâche de départ (voir
// docs/accueil.md, « Écrire dans un thread »). L'interface montre un seul
// thread : la tâche de départ, avec l'état de son dernier tour, et ses
// messages dans son fil.

import type { Task } from './core.js';

/** Une suite de thread (un message écrit dedans), pas un thread à part. */
export const estSuite = (t: Task) => t.follows !== undefined;

/** Le numéro du thread d'une tâche : elle-même, ou celle qu'elle suit. */
export const racine = (t: Task) => t.follows ?? t.id;

/** La tâche de départ et ses suites, dans l'ordre. */
export function tours(tasks: Task[], root: number): Task[] {
	return tasks.filter((t) => t.id === root || t.follows === root).sort((a, b) => a.id - b.id);
}

/**
 * Les threads tels que les listes les montrent : sans les suites, et chacun
 * avec l'état de son dernier tour (un message écrit dans un thread fini le
 * remet au travail).
 */
export function replier(tasks: Task[]): Task[] {
	const dernier = new Map<number, Task>();
	for (const t of tasks) {
		if (t.follows === undefined) continue;
		const d = dernier.get(t.follows);
		if (!d || d.id < t.id) dernier.set(t.follows, t);
	}
	return tasks
		.filter((t) => !estSuite(t))
		.map((t) => {
			const d = dernier.get(t.id);
			return d
				? { ...t, state: d.state, suspended: d.suspended, exhausted: d.exhausted, labels: d.labels, tour: d.id }
				: t;
		});
}
