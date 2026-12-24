// The Files page's state (docs/files.md): the folder on screen, what is
// selected, and the changes, each of which can be undone. Kept here so that
// a file named anywhere (a message, a search, a hub) can be shown there.
import { goto } from '$app/navigation';
import { resolve } from '$app/paths';
import { core, type FileChange, type FileChanged, type FileEntry, type TrashedFile } from './core.js';
import { howMany, matches, nameOf, parentOf, sorted, type Sort } from './files.js';
import { keep, readKept } from './kept.js';

const EVERY = 2500;
const KEPT = 'files-view';

export const TRASH = 'trash';
/** The files changed last, from every folder. */
export const RECENT = 'recent';

interface Said {
	text: string;
	undo?: number;
	bad?: boolean;
	n: number;
}

class FilesStore {
	/** The folder on screen, the latest files, or the trash. */
	dir = $state('~');
	entries: FileEntry[] = $state.raw([]);
	trashed: TrashedFile[] = $state.raw([]);
	more = $state(false);
	/** What stands for this folder when its name comes from outside. */
	item: string | undefined = $state();
	/** The entries are those of `dir`. */
	loaded = $state(false);
	/** Why the folder can't be shown. */
	error = $state('');
	/** What just happened, with Undo. */
	said: Said | null = $state(null);
	selected: string[] = $state([]);
	/** The one the arrows start from. */
	focus: string | null = $state(null);
	/** Shown whole, over the page. */
	open: string | null = $state(null);
	filter = $state('');
	sort: Sort = $state({ by: 'name', back: false });
	grid = $state(false);
	hidden = $state(false);
	/** The file whose name is being written. */
	renaming = $state<string | null>(null);
	/** Copied (or cut) here, for Paste. */
	held: { paths: string[]; cut: boolean } | null = $state(null);

	#past: string[] = $state([]);
	#next: string[] = $state([]);
	#seen = '';
	#asked = 0;
	#said = 0;
	#timer: ReturnType<typeof setTimeout> | undefined;

	constructor() {
		const kept = readKept<Partial<Pick<typeof this, 'grid' | 'hidden' | 'sort'>>>(KEPT) ?? {};
		if (typeof kept.grid === 'boolean') this.grid = kept.grid;
		if (typeof kept.hidden === 'boolean') this.hidden = kept.hidden;
		if (kept.sort && ['name', 'date', 'size', 'kind'].includes(kept.sort.by)) this.sort = { by: kept.sort.by, back: !!kept.sort.back };
	}
	/** Keeps how the folders are shown. */
	keepView() {
		keep(KEPT, { grid: this.grid, hidden: this.hidden, sort: this.sort });
	}

	get inTrash() {
		return this.dir === TRASH;
	}
	get inRecent() {
		return this.dir === RECENT;
	}
	/** A folder of the disk: things can be put in it. */
	get inFolder() {
		return this.dir !== TRASH && this.dir !== RECENT;
	}
	shown: FileEntry[] = $derived.by(() => {
		const all: FileEntry[] = this.dir === TRASH ? this.trashed : this.entries;
		const list = this.filter.trim() ? all.filter((e) => matches(e.name, this.filter)) : all;
		return this.dir === TRASH || this.dir === RECENT ? list : sorted(list, this.sort);
	});
	chosen: FileEntry[] = $derived(this.shown.filter((e) => this.selected.includes(e.path)));
	get canGoBack() {
		return this.#past.length > 0;
	}
	get canGoForward() {
		return this.#next.length > 0;
	}

	/** Reads that failed in a row. */
	#failed = 0;
	async read() {
		const dir = this.dir;
		const n = ++this.#asked;
		try {
			if (dir === TRASH) {
				const { entries } = await core.filesTrashed();
				if (n !== this.#asked) return;
				this.#set(dir, entries, () => (this.trashed = entries));
			} else if (dir === RECENT) {
				const { entries } = await core.filesRecent();
				if (n !== this.#asked) return;
				this.#set(dir, entries, () => (this.entries = entries));
			} else {
				const { entries, more, item } = await core.files(dir, this.hidden);
				if (n !== this.#asked) return;
				this.#set(dir, entries, () => (this.entries = entries));
				this.more = more;
				this.item = item;
			}
			this.error = '';
			this.#failed = 0;
			this.loaded = true;
		} catch (e) {
			if (n !== this.#asked) return;
			// The core restarting, a slow disk: what is on screen stays, and
			// what is being written in it. A file open keeps its folder.
			const shown = this.loaded && !this.error && this.#seen !== '';
			if (shown && (this.open !== null || this.renaming !== null || ++this.#failed < 4)) return;
			this.error = (e as Error).message;
			this.entries = [];
			this.#seen = '';
			this.loaded = true;
		}
	}
	#set(dir: string, entries: FileEntry[], put: () => void) {
		const json = dir + JSON.stringify(entries);
		if (json === this.#seen) return;
		this.#seen = json;
		put();
		const here = new Set(entries.map((e) => e.path));
		if (this.selected.some((p) => !here.has(p))) this.selected = this.selected.filter((p) => here.has(p));
		if (this.focus && !here.has(this.focus)) this.focus = null;
	}

	/** Keeps the folder up to date until the returned function is called. */
	follow = () => {
		void this.read();
		const timer = setInterval(() => this.read(), EVERY);
		return () => clearInterval(timer);
	};

	#show(dir: string, select?: string) {
		if (dir !== this.dir) {
			this.dir = dir;
			this.loaded = false;
			this.entries = [];
			this.more = false;
			this.item = undefined;
			this.#seen = '';
		}
		this.error = '';
		this.filter = '';
		this.selected = select ? [select] : [];
		this.focus = select ?? null;
		this.open = null;
		return this.read();
	}
	go(dir: string, select?: string) {
		if (dir !== this.dir) {
			this.#past = [...this.#past.slice(-49), this.dir];
			this.#next = [];
		}
		return this.#show(dir, select);
	}
	back() {
		const dir = this.#past.at(-1);
		if (dir === undefined) return;
		this.#past = this.#past.slice(0, -1);
		this.#next = [...this.#next, this.dir];
		void this.#show(dir);
	}
	forward() {
		const dir = this.#next.at(-1);
		if (dir === undefined) return;
		this.#next = this.#next.slice(0, -1);
		this.#past = [...this.#past, this.dir];
		void this.#show(dir);
	}
	up() {
		const parent = this.inFolder ? parentOf(this.dir) : '~';
		if (parent) void this.go(parent, this.inFolder ? this.dir : undefined);
	}

	/** Shows a file or a folder from anywhere in the OS; `open`: whole. */
	async show(path: string, open = false) {
		void goto(resolve('/files'));
		const parent = parentOf(path);
		let dir = false;
		try {
			dir = (await core.filePreview(path)).dir;
		} catch {
			// Gone: its folder says so better than nothing.
		}
		if (dir || !parent) return void this.go(path);
		await this.go(parent, path);
		if (!this.entries.some((e) => e.path === path) && !this.error)
			this.say(`${nameOf(path)} is no longer there`, undefined, true);
		else if (open) this.open = path;
	}

	say(text: string, undo?: number, bad = false) {
		clearTimeout(this.#timer);
		this.said = { text, undo, bad, n: ++this.#said };
		this.#timer = setTimeout(() => (this.said = null), undo || bad ? 12_000 : 4_000);
	}
	hush() {
		clearTimeout(this.#timer);
		this.said = null;
	}

	/** Makes a change, says it with Undo, and selects what came out of it. */
	async change(change: FileChange, text: (done: FileChanged) => string): Promise<FileChanged | null> {
		try {
			const done = await core.filesChange(change);
			await this.read();
			const here = done.paths.filter((p) => parentOf(p) === this.dir || this.inRecent);
			if (here.length) {
				this.selected = here;
				this.focus = here[0];
			}
			if (done.error) this.say(`${text(done)}. Then it stopped: ${done.error}`, done.undo, true);
			else if (done.undo || change.action === 'erase') this.say(text(done), done.undo);
			return done;
		} catch (e) {
			this.say((e as Error).message, undefined, true);
			void this.read();
			return null;
		}
	}
	/** Takes the last change back. */
	async undo(id = this.said?.undo) {
		if (id === undefined) return;
		try {
			const { paths } = await core.filesUndo(id);
			await this.read();
			const here = paths.filter((p) => parentOf(p) === this.dir);
			if (here.length) this.selected = here;
			this.say('Undone');
		} catch (e) {
			this.say((e as Error).message, undefined, true);
			void this.read();
		}
	}

	#named = (paths: string[]) => (paths.length === 1 ? nameOf(paths[0]) : howMany(paths.length));
	rename = (path: string, name: string) =>
		this.change({ action: 'rename', path, name }, (d) => `Renamed to ${nameOf(d.paths[0])}`);
	move = (paths: string[], to: string) =>
		this.change({ action: 'move', paths, to }, () => `${this.#named(paths)} moved to ${nameOf(to)}`);
	/** A copy of each, beside it. */
	duplicate = async (paths: string[]) => {
		const folders = [...new Set(paths.map((p) => parentOf(p) ?? '~'))];
		for (const to of folders) await this.copy(paths.filter((p) => (parentOf(p) ?? '~') === to), to);
	};
	copy = (paths: string[], to: string) =>
		this.change({ action: 'copy', paths, to }, () => `${this.#named(paths)} copied`);
	trash = (paths: string[]) =>
		this.change({ action: 'trash', paths }, () => `${this.#named(paths)} moved to the trash`);
	restore = (entries: TrashedFile[]) =>
		this.change({ action: 'restore', names: entries.map((e) => e.trashed) }, (d) =>
			d.paths.length === 1 ? `${nameOf(d.paths[0])} is back in ${nameOf(parentOf(d.paths[0]) ?? '~')}` : `${howMany(d.paths.length)} put back`
		);
	erase = (entries: TrashedFile[]) =>
		this.change({ action: 'erase', names: entries.map((e) => e.trashed) }, () => `${howMany(entries.length)} deleted for good`);
	newFolder = () =>
		this.change({ action: 'new_folder', dir: this.dir, name: 'New folder' }, () => 'New folder made');
	newText = () =>
		this.change({ action: 'write', path: `${this.dir}/New text.txt`, text: '', modified_ms: 0 }, () => 'New text made');
	hold(paths: string[], cut: boolean) {
		if (!paths.length) return;
		this.held = { paths, cut };
		this.say(`${this.#named(paths)} ${cut ? 'cut' : 'copied'}: paste ${paths.length === 1 ? 'it' : 'them'} in a folder`);
	}
	/** A new one here, its name ready to be written. */
	async make(kind: 'folder' | 'text') {
		const done = await (kind === 'folder' ? this.newFolder() : this.newText());
		if (done) this.renaming = done.paths[0];
	}
	async paste(to = this.dir) {
		const held = this.held;
		if (!held || to === TRASH || to === RECENT) return;
		if (held.cut) {
			this.held = null;
			await this.move(held.paths, to);
		} else await this.copy(held.paths, to);
	}
}

export const files = new FilesStore();
