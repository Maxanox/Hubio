// Un thread et ses suites. Écrire dans un thread crée une suite : une
// nouvelle tâche du même agent, qui `follows` la tâche de départ (voir
// docs/accueil.md, « Écrire dans un thread »). L'interface montre un seul
// thread : la tâche de départ, avec l'état de son dernier tour, et ses
// messages dans son fil.

import type { Task } from './core.js';

/** Its title: the short one, or the request cut for an older core. */
export function threadTitle(t: Task): string {
	if (t.title) return t.title;
	const words = t.description.split(/\s+/).filter(Boolean);
	return words.length <= 6 ? t.description : `${words.slice(0, 6).join(' ')}…`;
}

/** Failed because the user denied sending it to the cloud model (the words
 *  of the core, `models.rs`). */
export const keptOffCloud = (error?: string | null) => !!error?.includes('chose to keep this private task off the cloud');

/** Une suite de thread (un message écrit dedans), pas un thread à part. */
export const isFollowUp = (t: Task) => t.follows !== undefined;

/** Le numéro du thread d'une tâche : elle-même, ou celle qu'elle suit. */
export const root = (t: Task) => t.follows ?? t.id;

/** La tâche de départ et ses suites, dans l'ordre. */
export function turns(tasks: Task[], root: number): Task[] {
	return tasks.filter((t) => t.id === root || t.follows === root).sort((a, b) => a.id - b.id);
}

const finished = (t: Task) => t.state === 'done' || t.state === 'failed' || t.state === 'cancelled';

/**
 * Le tour qui donne l'état du thread : le dernier qui travaille encore, sinon
 * le dernier (comme `current_turn` dans le cœur).
 */
export function running(turns: Task[]): Task | undefined {
	for (let i = turns.length - 1; i >= 0; i--) if (!finished(turns[i])) return turns[i];
	return turns[turns.length - 1];
}

/**
 * Les threads tels que les listes les montrent : sans les suites, et chacun
 * avec l'état de son tour en cours (un message écrit dans un thread fini le
 * remet au travail).
 */
export function fold(tasks: Task[]): Task[] {
	const followUps = new Map<number, Task[]>();
	for (const t of tasks) {
		if (t.follows === undefined) continue;
		const l = followUps.get(t.follows) ?? [];
		l.push(t);
		followUps.set(t.follows, l);
	}
	return tasks
		.filter((t) => !isFollowUp(t))
		.map((t) => {
			const l = followUps.get(t.id);
			if (!l) return { ...t, newest: t.last };
			const all = [t, ...l];
			const d = running(all.sort((a, b) => a.id - b.id))!;
			// The list shows the root's title, and the turn in progress for the rest.
			const newest = Math.max(...all.map((x) => x.last));
			const updated_ms = Math.max(...all.map((x) => x.updated_ms ?? 0)) || undefined;
			return d.id === t.id
				? { ...t, turn: t.id, newest, updated_ms }
				: {
						...t,
						state: d.state,
						suspended: d.suspended,
						exhausted: d.exhausted,
						labels: d.labels,
						todo: d.todo,
						questions: d.questions,
						outcome: d.outcome,
						turn: d.id,
						newest,
						updated_ms
					};
		});
}
