// The map of the OS (docs/map.md): where each group and each thing goes.
// Pure: the page (pages/Map.svelte) draws, this decides the places.
//
// A place on a map is worth something only if it stays: groups are laid out
// in an order that does not depend on the day, with sizes that change by
// steps, and a thing keeps its slot from one refresh to the next.

import type { OsMap, OsMapItem } from './core.js';

/** The room of one thing, in map units. */
export const SLOT = 14;
/** Out of the hubs, things are closer together: a full folder must not hide the hubs. */
export const LOOSE = 0.7;
/** Room kept under a group for its name. */
const LABEL = 34;
const GAP = 16;
const GOLDEN = 2.399963;

export interface Circle {
	x: number;
	y: number;
	r: number;
}
export interface MapGroup extends Circle {
	id: string;
	title: string;
	/** Everything it holds; the map shows the latest. */
	count: number;
	hub: boolean;
}
export interface MapThing extends OsMapItem {
	/** Its room, in slots: 1 in a hub, less elsewhere. */
	room: number;
	x: number;
	y: number;
}
export interface MapLayout {
	groups: MapGroup[];
	things: MapThing[];
	/** The box around the groups and their names. */
	box: { x: number; y: number; width: number; height: number };
	/** Group id or thing ref → what it is tied to. */
	ties: Map<string, Set<string>>;
}

const NAMES: Record<string, string> = {
	docs: 'Docs',
	threads: 'Threads',
	pages: 'Web pages',
	items: 'In your apps',
	apps: 'Apps',
	agents: 'Agents',
	folders: 'Other folders',
	'folder:~': 'Home folder'
};
export const groupTitle = (id: string, title?: string) =>
	title ?? NAMES[id] ?? id.replace(/^folder:~\//, '');

/** A group's radius for `n` things: by steps, so that one more thing does not move the map. */
export function radius(n: number, room = 1): number {
	let step = 6;
	while (step < n) step = Math.ceil(step * 1.35);
	return SLOT * room * 0.56 * Math.sqrt(step) + SLOT * 0.9;
}

/** The place of slot `i` in a group: a sunflower, the first ones in the middle. */
export function slot(i: number, room = 1): { x: number; y: number } {
	const r = SLOT * room * 0.56 * Math.sqrt(i + 0.35);
	return { x: Math.cos(i * GOLDEN) * r, y: Math.sin(i * GOLDEN) * r };
}

/** Puts circles next to each other from the middle out, in their order,
 *  spread along `aspect` (width / height). */
export function pack(radii: number[], aspect: number): Circle[] {
	const out: Circle[] = [];
	const wide = Math.sqrt(aspect);
	for (const r of radii) {
		for (let t = 0; ; t++) {
			const d = 2.2 * Math.sqrt(t);
			const x = Math.cos(t * GOLDEN) * d * wide;
			const y = (Math.sin(t * GOLDEN) * d) / wide;
			const free = out.every((o) => {
				const dx = x - o.x;
				// The upper one has its name under it.
				const dy = Math.abs(y - o.y) - (Math.abs(dx) < o.r + r ? LABEL : 0);
				return dy > 0 && dx * dx + dy * dy > (o.r + r + GAP) ** 2;
			}) || out.length === 0;
			if (free) {
				out.push({ x, y, r });
				break;
			}
		}
	}
	return out;
}

/** Which slot each thing has, kept between two refreshes. */
export type Slots = Map<string, Map<string, number>>;

/** Gives a slot to each thing of a group: its own if it had one, otherwise
 *  the first free one. */
function assign(refs: string[], known: Map<string, number> | undefined): Map<string, number> {
	const out = new Map<string, number>();
	const taken = new Set<number>();
	for (const ref of refs) {
		const i = known?.get(ref);
		if (i !== undefined) {
			out.set(ref, i);
			taken.add(i);
		}
	}
	let next = 0;
	for (const ref of refs) {
		if (out.has(ref)) continue;
		while (taken.has(next)) next++;
		out.set(ref, next);
		taken.add(next);
	}
	return out;
}

export function layout(map: OsMap, aspect: number, slots: Slots): MapLayout {
	const inside = new Map<string, OsMapItem[]>();
	for (const item of map.items) {
		const list = inside.get(item.group);
		if (list) list.push(item);
		else inside.set(item.group, [item]);
	}
	const room = (id: string) => (id.startsWith('hub:') ? 1 : LOOSE);
	const sizes = map.groups.map((g) => {
		const given = assign((inside.get(g.id) ?? []).map((i) => i.ref), slots.get(g.id));
		slots.set(g.id, given);
		return radius(Math.max(0, ...given.values()) + 1, room(g.id));
	});
	// The hubs in the middle, by age; around them the rest, the largest
	// first, so that a full folder stays close.
	const order = map.groups
		.map((g, i) => ({ i, hub: g.id.startsWith('hub:') }))
		.sort((a, b) => Number(b.hub) - Number(a.hub) || (a.hub ? 0 : sizes[b.i] - sizes[a.i]) || a.i - b.i);
	const placed = pack(order.map((o) => sizes[o.i]), aspect);
	const circles: Circle[] = [];
	order.forEach((o, rank) => (circles[o.i] = placed[rank]));
	const things: MapThing[] = [];
	const groups = map.groups.map((g, i): MapGroup => {
		const c = circles[i];
		for (const item of inside.get(g.id) ?? []) {
			const s = slot(slots.get(g.id)?.get(item.ref) ?? 0, room(g.id));
			things.push({ ...item, room: room(g.id), x: c.x + s.x, y: c.y + s.y });
		}
		return { ...c, id: g.id, title: groupTitle(g.id, g.title), count: g.count, hub: g.id.startsWith('hub:') };
	});

	const ties = new Map<string, Set<string>>();
	const tie = (a: string, b: string) => {
		for (const [from, to] of [
			[a, b],
			[b, a]
		]) {
			const set = ties.get(from);
			if (set) set.add(to);
			else ties.set(from, new Set([to]));
		}
	};
	for (const [from, , to] of map.links) {
		const a = typeof from === 'string' ? from : map.items[from]?.ref;
		const b = map.items[to]?.ref;
		if (a && b) tie(a, b);
	}

	let [left, top, right, bottom] = [0, 0, 1, 1];
	groups.forEach((g, i) => {
		left = i ? Math.min(left, g.x - g.r) : g.x - g.r;
		right = i ? Math.max(right, g.x + g.r) : g.x + g.r;
		top = i ? Math.min(top, g.y - g.r) : g.y - g.r;
		bottom = i ? Math.max(bottom, g.y + g.r + LABEL) : g.y + g.r + LABEL;
	});
	return { groups, things, box: { x: left, y: top, width: right - left, height: bottom - top }, ties };
}

/** What the map looks at: `k` pixels per unit, and the unit in the middle. */
export interface View {
	k: number;
	x: number;
	y: number;
}

/** The view that shows a box whole, `margin` pixels around it. */
export function fit(box: MapLayout['box'], width: number, height: number, margin: number, max = 12): View {
	const k = Math.min((width - 2 * margin) / box.width, (height - 2 * margin) / box.height, max);
	return { k: Math.max(k, 0.05), x: box.x + box.width / 2, y: box.y + box.height / 2 };
}

const DAY = 86_400_000;
/** How bright a thing is: what moved lately shows more. */
export function glow(at: number, now: number): number {
	const age = now - at;
	if (at > 0 && age < DAY) return 1;
	if (at > 0 && age < 7 * DAY) return 0.78;
	if (at > 0 && age < 31 * DAY) return 0.56;
	return 0.36;
}
