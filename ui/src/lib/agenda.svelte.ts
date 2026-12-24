// The agenda, shared by everything that shows it (its page, the Home, the
// bar, Super+K): read from the core while something on screen needs it, and
// at once after a change made here.
import { core, type AgendaDraft, type AgendaItem, type AgendaMark, type CalendarAction, type CalendarInfo, type Calendars } from './core.js';
import { pulse } from './pulse.svelte.js';
import { session } from './session.svelte.js';
import { whenText } from './agenda.js';

const EVERY = 4000;

class AgendaStore {
	items: AgendaItem[] = $state([]);
	/** The calendars kept elsewhere, and what takes place in them. */
	calendars: CalendarInfo[] = $state([]);
	events: AgendaItem[] = $state.raw([]);
	/** All but the timers: they live in Pulse only. */
	all: AgendaItem[] = $derived([...this.items.filter((i) => !i.timer), ...this.events]);
	loaded = $state(false);
	/** One to open on its page (found in the search). */
	shown: string | null = $state(null);
	#seen = '';
	#seenCalendars = '';
	/** The version of the events held. */
	#version = -1;
	#users = 0;
	#timer: ReturnType<typeof setInterval> | undefined;

	async read() {
		try {
			const { items, calendars } = await core.agenda();
			const json = JSON.stringify(items);
			if (json !== this.#seen) {
				this.#seen = json;
				this.items = items;
			}
			await this.#calendars(calendars);
			this.loaded = true;
		} catch {
			// The core is restarting: what we have stays.
		}
	}

	async #calendars({ version, list }: Calendars) {
		const json = JSON.stringify(list);
		if (json !== this.#seenCalendars) {
			this.#seenCalendars = json;
			this.calendars = list;
		}
		if (version === this.#version) return;
		const read = list.length ? await core.calendarEvents() : { version, events: [] };
		this.#version = read.version;
		this.events = read.events.map(({ key, ...e }) => ({
			...e,
			id: `${e.calendar}:${key}`,
			kind: 'event',
			by: 'calendar',
			created_ms: 0,
			updated_ms: 0
		}));
	}

	/** Adds, changes or takes off a calendar. Taken off, it can come back. */
	async calendar(action: CalendarAction): Promise<string | undefined> {
		const name = action.action === 'remove' ? this.calendars.find((c) => c.id === action.id)?.name : undefined;
		const done = await core.calendars(action);
		await this.#calendars(done);
		if (action.action === 'add') void this.#soon();
		if (name)
			this.say('agenda:calendar', [{ text: name, data: true }, { text: ' is off the agenda' }], async () => {
				await this.#calendars(await core.calendars({ action: 'restore', id: action.action === 'remove' ? action.id : '' }));
			});
		return done.id;
	}

	/** A calendar is being read: what it holds is waited for closely. */
	async #soon() {
		for (let n = 0; n < 20; n++) {
			await new Promise((r) => setTimeout(r, 700));
			await this.read();
			if (!this.calendars.some((c) => c.reading)) return;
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
		// Its countdown says it.
		if (draft.timer) {
			await pulse.read();
			return item;
		}
		const at = item.at_ms === undefined ? '' : whenText(new Date(item.at_ms), !!item.all_day, null, session.now);
		this.say(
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
			this.say(`agenda:${mark}`, [{ text: title, data: true }, { text: mark === 'done' ? ' is done' : ' is deleted' }], async () => {
				await core.agendaUndo(version);
				await this.read();
			});
	}

	/** In the bar, with Undo. */
	say(key: string, parts: { text: string; data?: boolean }[], undo: () => Promise<void>) {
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
