// The agenda, shared by everything that shows it (its page, the Home, the
// bar, Super+K): read from the core while something on screen needs it, and
// at once after a change made here.
import { core, type AgendaDraft, type AgendaItem, type AgendaMark } from './core.js';
import { pulse } from './pulse.svelte.js';
import { session } from './session.svelte.js';
import { whenText } from './agenda.js';

const EVERY = 4000;

class AgendaStore {
	items: AgendaItem[] = $state([]);
	loaded = $state(false);
	#seen = '';
	#users = 0;
	#timer: ReturnType<typeof setInterval> | undefined;

	async read() {
		try {
			const { items } = await core.agenda();
			const json = JSON.stringify(items);
			if (json !== this.#seen) {
				this.#seen = json;
				this.items = items;
			}
			this.loaded = true;
		} catch {
			// The core is restarting: what we have stays.
		}
	}

	/** Keeps the agenda up to date until the returned function is called. */
	follow = () => {
		if (this.#users++ === 0) this.#timer = setInterval(() => this.read(), EVERY);
		void this.read();
		return () => {
			if (--this.#users === 0) clearInterval(this.#timer);
		};
	};

	async save(draft: AgendaDraft, id?: string): Promise<AgendaItem> {
		const item = await core.agendaSave(draft, id);
		await this.read();
		return item;
	}

	/** Adds an item and says so in the bar, with Undo. */
	async add(draft: AgendaDraft): Promise<AgendaItem> {
		const item = await this.save(draft);
		const at = item.at_ms === undefined ? '' : whenText(new Date(item.at_ms), !!item.all_day, null, session.now);
		this.#say(
			'agenda:added',
			[{ text: item.title, data: true }, { text: at ? ` · ${at}` : ' is in your agenda' }],
			async () => {
				await core.agendaMark(item.id, 'delete');
				await this.read();
			}
		);
		return item;
	}

	/** Marks an item; "Done" and "Deleted" can be undone from the bar. */
	async mark(id: string, mark: AgendaMark, minutes?: number, say = false) {
		const title = this.items.find((i) => i.id === id)?.title ?? 'It';
		const { version } = await core.agendaMark(id, mark, minutes);
		await this.read();
		if (say && (mark === 'delete' || mark === 'done'))
			this.#say(`agenda:${mark}`, [{ text: title, data: true }, { text: mark === 'done' ? ' is done' : ' is deleted' }], async () => {
				await core.agendaUndo(version);
				await this.read();
			});
	}

	#say(key: string, parts: { text: string; data?: boolean }[], undo: () => Promise<void>) {
		pulse.say({
			key,
			class: 'message',
			rank: pulse.rank('message'),
			takes_bar: true,
			kind: 'result',
			source: { kind: 'system', id: 'agenda' },
			icon: 'calendar',
			tone: 'accent',
			parts,
			actions: [{ do: 'local', id: pulse.local(undo), label: 'Undo' }],
			duration_ms: 5000
		});
	}
}

export const agenda = new AgendaStore();
