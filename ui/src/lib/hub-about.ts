import { SvelteMap } from 'svelte/reactivity';

/** What each hub is for, as its description says it: a name like “La Clio”
 * is not enough to find its icon. Filled by whoever reads the hubs. */
export const abouts = new SvelteMap<string, string>();

export function remember<T extends { id: string; description?: string }>(hub: T): T {
	const about = hub.description ?? '';
	if (abouts.get(hub.id) !== about) abouts.set(hub.id, about);
	return hub;
}
