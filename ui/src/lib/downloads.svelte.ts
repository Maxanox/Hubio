// The files the pages of the Web gave (crates/hubio-shell/src/downloads.rs):
// said once in Pulse when they are there, and listed at the right of the bar.

import { goto } from '$app/navigation';
import { resolve } from '$app/paths';
import { appFor, nameOf } from './files.js';
import { files } from './files.svelte.js';
import { pulse } from './pulse.svelte.js';
import { session } from './session.svelte.js';
import { shell, type Download } from './shell.js';
import { windows } from './floating.svelte.js';

class Downloads {
	list: Download[] = $state([]);
	/** The ones on their way. */
	coming = $derived(this.list.filter((d) => d.state === 'coming'));
	/** How far they are together, 0 to 1; null when a size is unknown. */
	progress: number | null = $derived.by(() => {
		if (!this.coming.length || this.coming.some((d) => !d.total)) return null;
		const sum = (f: (d: Download) => number) => this.coming.reduce((n, d) => n + f(d), 0);
		return Math.min(1, sum((d) => d.received) / sum((d) => d.total!));
	});
	#states = new Map<number, string>();

	/** What the shell says now. */
	follow(list: Download[]) {
		if (JSON.stringify(list) === JSON.stringify(this.list)) return;
		this.list = list;
		for (const d of list) {
			const before = this.#states.get(d.id);
			if (before === d.state) continue;
			this.#states.set(d.id, d.state);
			if (d.state === 'coming') this.#say(d, [{ text: 'Downloading ' }, { text: d.name, data: true }], []);
			else if (d.state === 'done') this.#arrived(d);
			else if (d.state === 'failed')
				this.#say(d, [{ text: d.name, data: true }, { text: ' didn’t download' }], [], true);
		}
	}

	#arrived(d: Download) {
		// A document to read, and nothing over the page it was asked from.
		if (d.read && !windows.visit && !session.modal) return void this.open(d);
		this.#say(d, [{ text: nameOf(d.path!), data: true }, { text: ' is in Downloads' }], [
			{ do: 'local', id: pulse.local(() => this.open(d)), label: d.read ? 'Read' : 'Open' }
		]);
	}

	#say(d: Download, parts: { text: string; data?: boolean }[], actions: { do: 'local'; id: string; label: string }[], bad = false) {
		pulse.arrive({
			key: `download:${d.id}`,
			class: bad ? 'failure' : 'message',
			rank: pulse.rank(bad ? 'failure' : 'message'),
			takes_bar: true,
			kind: 'result',
			source: { kind: 'system', id: 'files' },
			icon: bad ? 'alert' : 'download',
			tone: bad ? 'danger' : 'accent',
			parts,
			actions,
			duration_ms: actions.length ? 8000 : 4000
		});
	}

	/** Reads it, or shows it in its folder. */
	async open(d: Download) {
		if (!d.path) return;
		if (session.modal) session.closeWithoutReturn();
		if (windows.visit) await windows.closeVisit();
		const app = appFor(d.path);
		if (app) await goto(resolve('/app') + '?id=' + app + '&item=' + encodeURIComponent(d.path));
		else await files.show(d.path, true);
	}

	async stop(d: Download) {
		await shell.downloadStop(d.id).catch(() => {});
		await windows.refresh();
	}

	async forget(d?: Download) {
		await shell.downloadForget(d?.id).catch(() => {});
		await windows.refresh();
	}
}

export const downloads = new Downloads();
