// How a thread reads in a list (the Threads card of Super+K and of Home):
// a short title, one status line under it (the step in progress, what it
// waits for, or how it ended), its age, and a dot when there is something
// new since the user last opened it. Threads are grouped by state.

import { keptOffCloud } from './threads.js';
import { proposal } from './hubs.js';
import type { PendingRequest, Task } from './core.js';
import { enFile, session } from './session.svelte.js';

export type ThreadKind = 'waiting' | 'working' | 'queued' | 'paused' | 'done' | 'stopped';

/** The thread's state, as lists group it. `tasks`: all tasks, for the queue. */
export function threadKind(t: Task, tasks: Task[]): ThreadKind {
	if (t.state === 'suspended') return t.suspended === 'paused' ? 'paused' : 'waiting';
	// A folded thread: the queue is about its turn in progress.
	if (t.state === 'running') return enFile(tasks, { ...t, id: t.turn ?? t.id }) ? 'queued' : 'working';
	if (t.state === 'done') return 'done';
	return 'stopped';
}

/** Its title: the short one, or the request cut for an older core. */
export function threadTitle(t: Task): string {
	if (t.title) return t.title;
	const words = t.description.split(/\s+/).filter(Boolean);
	return words.length <= 6 ? t.description : `${words.slice(0, 6).join(' ')}…`;
}

/** The request the user (or Hubio) is waiting on, for the thread's last turn. */
export const pendingOf = (t: Task, pending: PendingRequest[]) =>
	pending.find((p) => p.task === (t.turn ?? t.id));

/** The line under the title. */
export function statusLine(t: Task, kind: ThreadKind, pending: PendingRequest[]): string {
	switch (kind) {
		case 'waiting': {
			const p = pendingOf(t, pending);
			if (p) return proposal(p, session.hubName);
			if (t.suspended === 'budget') return 'Paused at its limit';
			const q = t.questions?.find((x) => x.choice === undefined);
			return q ? q.question : 'Needs your approval';
		}
		case 'working': {
			const step = t.todo?.find((i) => i.status === 'in_progress')?.title;
			return step ?? 'Working…';
		}
		case 'queued':
			return 'Queued, starts when its agent is free';
		case 'paused':
			return 'Paused';
		case 'done':
			return t.outcome || 'Done';
		case 'stopped':
			// What the user asked for: nothing went wrong.
			if (keptOffCloud(t.outcome)) return 'Kept off the cloud, as you asked';
			return t.state === 'failed' ? t.outcome || 'Failed' : 'Stopped';
	}
}

/** Steps done out of the total, when the agent published a list. */
export function progress(t: Task): [number, number] | null {
	const items = t.todo;
	if (!items || items.length === 0) return null;
	return [items.filter((i) => i.status === 'done').length, items.length];
}

/** "now", "5m", "3h", "2d", "4w". */
export function age(ms: number | undefined, now: number): string {
	if (!ms) return '';
	const m = Math.max(0, Math.floor((now - ms) / 60000));
	if (m < 1) return 'now';
	if (m < 60) return `${m}m`;
	const h = Math.floor(m / 60);
	if (h < 24) return `${h}h`;
	const d = Math.floor(h / 24);
	return d < 7 ? `${d}d` : `${Math.floor(d / 7)}w`;
}

/** Older than this and never opened: not flagged as new (threads from before
 *  the core kept a "seen" mark would all light up otherwise). */
const NEW_FOR_MS = 24 * 3600 * 1000;

/** Something new since the user last opened it: an answer, an end, a request. */
export function isUnread(t: Task, kind: ThreadKind, now: number): boolean {
	if (kind !== 'done' && kind !== 'stopped' && kind !== 'waiting') return false;
	const newest = t.newest ?? t.last;
	if (t.seen !== undefined) return newest > t.seen;
	return !!t.updated_ms && now - t.updated_ms < NEW_FOR_MS;
}

export interface ThreadGroup {
	key: 'waiting' | 'working' | 'done';
	label: string;
	items: { t: Task; kind: ThreadKind }[];
}

const ORDER: Record<ThreadKind, number> = { waiting: 0, working: 1, paused: 2, queued: 3, done: 4, stopped: 4 };

/** Most recent first: by last activity, then by number. */
const recent = (a: Task, b: Task) => (b.updated_ms ?? 0) - (a.updated_ms ?? 0) || b.id - a.id;

/** The threads, with their state, sorted (needs you, working, ended; recent first). */
export function withKinds(threads: Task[], tasks: Task[]) {
	return threads
		.map((t) => ({ t, kind: threadKind(t, tasks) }))
		.sort((a, b) => ORDER[a.kind] - ORDER[b.kind] || recent(a.t, b.t));
}

/** Grouped like Claude's list: Needs you, Working (with queued and paused), Done. */
export function groupByState(items: { t: Task; kind: ThreadKind }[]): ThreadGroup[] {
	const groups: ThreadGroup[] = [
		{ key: 'waiting', label: 'Needs you', items: [] },
		{ key: 'working', label: 'Working', items: [] },
		{ key: 'done', label: 'Done', items: [] }
	];
	for (const x of items) {
		const g = x.kind === 'waiting' ? 0 : x.kind === 'done' || x.kind === 'stopped' ? 2 : 1;
		groups[g].items.push(x);
	}
	return groups.filter((g) => g.items.length > 0);
}
