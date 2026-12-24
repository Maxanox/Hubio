// The task lists of a conversation (Hubio's, or a thread's). There can be
// several at once, and a later reply can pick up one left unfinished. Each
// reply keeps the lists it wrote to as it left them; the most recent state is
// the list as it stands. A list shows in full in one place only: under the
// last reply that worked on it. The earlier ones keep a line that leads there.

import type { Task } from './core.js';
import type { TodoList } from './agent-events.js';

export interface ShownList {
	list: TodoList;
	/** A later reply went on with it: only a line stays here. */
	moved: boolean;
	/** This reply picked it up from an earlier one. */
	resumed: boolean;
}

/** For each reply of a conversation (in order), the lists to show under it. */
export function listsByTask(tasks: Task[]): Map<number, ShownList[]> {
	const first = new Map<string, number>();
	const latest = new Map<string, { task: number; list: TodoList }>();
	for (const t of tasks) {
		for (const list of t.todo_lists ?? []) {
			if (!first.has(list.id)) first.set(list.id, t.id);
			const known = latest.get(list.id);
			if (!known || known.list.updated < list.updated) latest.set(list.id, { task: t.id, list });
		}
	}
	return new Map(
		tasks.map((t) => [
			t.id,
			(t.todo_lists ?? [])
				.filter((l) => l.items.length > 0)
				.map((l) => {
					const now = latest.get(l.id)!;
					const moved = now.task !== t.id;
					return { list: moved ? now.list : l, moved, resumed: first.get(l.id) !== t.id };
				})
				// In the order they were started, not last written: a card must
				// not change place while one watches it.
				.sort((a, b) => a.list.id.localeCompare(b.list.id, undefined, { numeric: true }))
		])
	);
}

export const doneCount = (l: TodoList) => l.items.filter((i) => i.status === 'done').length;

/** What a list is about, in a few words. */
export const listTitle = (l: TodoList) => l.title ?? l.items[0]?.title ?? 'Task list';

/** Where the agent is, for the pill above the message field. */
export interface CurrentWork {
	/** The list's id, to scroll to its card. */
	id: string;
	/** The task in progress. */
	step: string;
	done: number;
	total: number;
	/** Other unfinished lists of the same reply. */
	others: number;
}

/** The list a reply is on: the last one it wrote to, if something is left. */
export function currentWork(lists: ShownList[]): CurrentWork | undefined {
	const open = lists
		.filter((l) => !l.moved && doneCount(l.list) < l.list.items.length)
		.sort((a, b) => b.list.updated - a.list.updated);
	const list = open[0]?.list;
	if (!list) return undefined;
	const step = list.items.find((i) => i.status === 'in_progress') ?? list.items.find((i) => i.status === 'pending')!;
	return { id: list.id, step: step.title, done: doneCount(list), total: list.items.length, others: open.length - 1 };
}

/** Brings a list's card into view, in this conversation. */
export function showList(feed: HTMLElement | undefined, id: string) {
	feed?.querySelector(`[data-list="${id}"]`)?.scrollIntoView({ block: 'center' });
}
