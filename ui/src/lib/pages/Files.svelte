<script lang="ts">
	// The user's files (docs/files.md): folders on the left, what is in the
	// folder, and what is selected on the right. Everything can be undone,
	// and Hubio is one click away from any file.
	import { Fold } from '#lib/fold.svelte.js';
	import FoldButton from '#lib/components/FoldButton.svelte';
	import { untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { core, type FileEntry, type OsItem, type TrashedFile } from '#lib';
	import { hubs as hubsApi, type HubSummary } from '#lib/hubs.js';
	import { agenda } from '#lib/agenda.svelte.js';
	import { files, RECENT, TRASH } from '#lib/files.svelte.js';
	import { appFor, howMany, nameOf, parentOf, sorted, trail, type SortKey } from '#lib/files.js';
	import { copyText } from '#lib/clipboard.js';
	import { drag } from '#lib/drag.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import FileItem from '#lib/components/files/FileItem.svelte';
	import FileMenu, { type MenuEntry } from '#lib/components/files/FileMenu.svelte';
	import FileIcon from '#lib/components/files/FileIcon.svelte';
	import Details from '#lib/components/files/Details.svelte';
	import Viewer from '#lib/components/files/Viewer.svelte';
	import ClockIcon from '@lucide/svelte/icons/clock';
	import FolderOpenIcon from '@lucide/svelte/icons/folder-open';
	import HouseIcon from '@lucide/svelte/icons/house';
	import FolderIcon from '@lucide/svelte/icons/folder';
	import DownloadIcon from '@lucide/svelte/icons/download';
	import NotebookTextIcon from '@lucide/svelte/icons/notebook-text';
	import ImageIcon from '@lucide/svelte/icons/image';
	import MusicIcon from '@lucide/svelte/icons/music';
	import FilmIcon from '@lucide/svelte/icons/film';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
	import ChevronLeftIcon from '@lucide/svelte/icons/chevron-left';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
	import SearchIcon from '@lucide/svelte/icons/search';
	import FolderPlusIcon from '@lucide/svelte/icons/folder-plus';
	import FilePlusIcon from '@lucide/svelte/icons/file-plus';
	import LayoutGridIcon from '@lucide/svelte/icons/layout-grid';
	import ListIcon from '@lucide/svelte/icons/list';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import PencilIcon from '@lucide/svelte/icons/pencil';
	import CopyIcon from '@lucide/svelte/icons/copy';
	import ScissorsIcon from '@lucide/svelte/icons/scissors';
	import ClipboardPasteIcon from '@lucide/svelte/icons/clipboard-paste';
	import Maximize2Icon from '@lucide/svelte/icons/maximize-2';
	import UndoIcon from '@lucide/svelte/icons/undo-2';
	import EyeIcon from '@lucide/svelte/icons/eye';
	import LinkIcon from '@lucide/svelte/icons/link';
	import CalendarIcon from '@lucide/svelte/icons/calendar';

	let { active = true }: { active?: boolean } = $props();

	let hubs: HubSummary[] = $state([]);
	const readHubs = () => void hubsApi.list().then((h) => (hubs = h), () => {});
	/** The folders of the home folder, on the left. */
	let roots: FileEntry[] = $state.raw([]);
	const readRoots = () =>
		void core.files('~').then(
			(r) => {
				const next = sorted(r.entries.filter((e) => e.dir), { by: 'name', back: false });
				if (JSON.stringify(next) !== JSON.stringify(roots)) roots = next;
			},
			() => {}
		);
	// A folder just made, moved or taken back shows on the left at once.
	$effect(() => {
		if (active && files.said) untrack(readRoots);
	});
	$effect(() => {
		if (!active) return;
		readHubs();
		readRoots();
		const timer = setInterval(readRoots, 5000);
		const stop = untrack(() => files.follow());
		return () => {
			clearInterval(timer);
			stop();
		};
	});

	const ROOT_ICONS: Record<string, typeof FolderIcon> = {
		Documents: NotebookTextIcon,
		Downloads: DownloadIcon,
		Pictures: ImageIcon,
		Music: MusicIcon,
		Videos: FilmIcon
	};
	const crumbs = $derived(files.inTrash ? [{ path: TRASH, name: 'Trash' }] : trail(files.dir));

	// ---- What is on screen --------------------------------------------------

	/** Lines drawn: a folder of thousands comes as one scrolls. */
	const STEP = 200;
	let drawn = $state(STEP);
	$effect(() => {
		void files.dir;
		void files.filter;
		drawn = STEP;
	});
	const shown = $derived(files.shown.slice(0, drawn));
	let list: HTMLElement | undefined = $state();
	function scrolled() {
		if (!list || drawn >= files.shown.length) return;
		if (list.scrollHeight - list.scrollTop - list.clientHeight < 800) drawn += STEP;
	}

	const SORTS: { by: SortKey; label: string }[] = [
		{ by: 'name', label: 'Name' },
		{ by: 'kind', label: 'Kind' },
		{ by: 'date', label: 'Changed' },
		{ by: 'size', label: 'Size' }
	];
	function sortBy(by: SortKey) {
		files.sort = { by, back: files.sort.by === by && !files.sort.back };
		files.keepView();
	}

	/** Found elsewhere than in this folder, by name or by what they say. */
	let found: OsItem[] = $state([]);
	$effect(() => {
		const q = files.filter.trim();
		if (!active || q.length < 2) return void (found = []);
		const timer = setTimeout(() => {
			core.osSearch(q, { kinds: ['doc', 'file'], limit: 12 }).then(
				(r) => {
					if (files.filter.trim() === q) found = r.items;
				},
				() => (found = [])
			);
		}, 180);
		return () => clearTimeout(timer);
	});
	const pathOf = (i: OsItem) => i.ref.slice(i.kind.length + 1);
	const elsewhere = $derived(found.filter((i) => !files.shown.some((e) => e.path === pathOf(i))));

	// ---- Selecting ----------------------------------------------------------

	let menu: { x: number; y: number; items: MenuEntry[] } | null = $state(null);
	let page: HTMLElement | undefined = $state();
	let search: HTMLInputElement | undefined = $state();

	function select(e: MouseEvent, entry: FileEntry) {
		page?.focus({ preventScroll: true });
		const all = files.shown.map((x) => x.path);
		if (e.shiftKey && files.focus) {
			const [a, b] = [all.indexOf(files.focus), all.indexOf(entry.path)].sort((x, y) => x - y);
			files.selected = all.slice(Math.max(a, 0), b + 1);
			return;
		}
		if (e.ctrlKey || e.metaKey)
			files.selected = files.selected.includes(entry.path)
				? files.selected.filter((p) => p !== entry.path)
				: [...files.selected, entry.path];
		else files.selected = [entry.path];
		files.focus = entry.path;
	}
	function moveTo(index: number, extend: boolean) {
		const all = files.shown;
		if (!all.length) return;
		const next = all[Math.max(0, Math.min(index, all.length - 1))].path;
		files.selected = extend ? [...new Set([...files.selected, next])] : [next];
		files.focus = next;
		if (index >= drawn) drawn = index + STEP;
		setTimeout(() => list?.querySelector(`[data-path="${CSS.escape(next)}"]`)?.scrollIntoView({ block: 'nearest' }), 0);
	}
	/** Tiles on a line, to go up and down. */
	function perRow(): number {
		const tiles = list?.querySelectorAll<HTMLElement>('.tile');
		if (!tiles?.length) return 1;
		const top = tiles[0].offsetTop;
		let n = 0;
		while (n < tiles.length && tiles[n].offsetTop === top) n++;
		return n;
	}

	function openEntry(e: FileEntry) {
		if (files.inTrash) return void (files.open = e.dir ? null : e.path);
		if (e.dir) return void files.go(e.path);
		const app = appFor(e.path);
		if (app) return void goto(`${resolve('/app')}?id=${app}&item=${encodeURIComponent(e.path)}`);
		files.open = e.path;
	}
	const opened = $derived(files.open ? files.shown.find((e) => e.path === files.open) : undefined);

	/** Hubio opens with the files already in the request. */
	function ask(paths: string[]) {
		const entries = files.shown.filter((e) => paths.includes(e.path));
		// A name that is not the user's never enters their request: Hubio gets
		// the reference.
		const itemOf = (p: string) => (p === files.dir ? files.item : entries.find((e) => e.path === p)?.item);
		const ref = paths.map((p) => (itemOf(p) ? `<Item id="${itemOf(p)}"/>` : p)).join(', ');
		let shown = paths.map((p) => (p === '~' ? p : `“${nameOf(p)}”`)).join(', ');
		if (paths.some(itemOf)) shown = shown.replace(/[<>]/g, '');
		const what = entries.length === 1 && entries[0].dir ? 'the folder' : paths.length > 1 ? 'these files' : entries.length ? 'the file' : 'the folder';
		// Before what was being written, in place of the file asked about before.
		const before = session.draft.replace(/^About (the file|the folder|these files) [^\n]*?”?: /, '');
		session.draft = `About ${what} ${shown}: ${before}`;
		session.pendingAskRef = { shown, ref };
		session.openModal('chat');
	}

	async function rename(path: string, name: string | null) {
		files.renaming = null;
		page?.focus({ preventScroll: true });
		if (name) await files.rename(path, name);
	}
	/** A calendar in a file: its events join the agenda. */
	async function toAgenda(path: string) {
		try {
			await agenda.calendar({ action: 'add', source: path });
			await goto(resolve('/agenda'));
		} catch (e) {
			files.say((e as Error).message);
		}
	}
	const chosenPaths = () => files.chosen.map((e) => e.path);

	// ---- The menu and the keys ----------------------------------------------

	function menuFor(e: MouseEvent, entry?: FileEntry) {
		e.preventDefault();
		e.stopPropagation();
		if (entry && !files.selected.includes(entry.path)) {
			files.selected = [entry.path];
			files.focus = entry.path;
		} else if (!entry) files.selected = [];
		const some = files.chosen;
		const items: MenuEntry[] = [];
		if (files.inTrash) {
			const trashed = some as TrashedFile[];
			if (some.length)
				items.push(
					{ label: 'Put back', icon: UndoIcon, run: () => void files.restore(trashed) },
					{ label: 'Delete for good', icon: Trash2Icon, danger: true, apart: true, run: () => void files.erase(trashed) }
				);
			else if (files.trashed.length)
				items.push({ label: 'Empty the trash', icon: Trash2Icon, danger: true, run: () => (emptying = true) });
			else return;
		} else if (entry) {
			const one = some.length === 1 ? some[0] : null;
			if (one) items.push({ label: 'Open', icon: Maximize2Icon, key: 'Enter', run: () => openEntry(one) });
			items.push({ label: 'Ask Hubio', icon: SparklesIcon, run: () => ask(chosenPaths()) });
			if (one && /\.ics$/i.test(one.name)) items.push({ label: 'Show in the agenda', icon: CalendarIcon, run: () => void toAgenda(one.path) });
			if (one) items.push({ label: 'Rename', icon: PencilIcon, key: 'F2', apart: true, run: () => (files.renaming = one.path) });
			items.push(
				{ label: 'Cut', icon: ScissorsIcon, key: 'Ctrl+X', apart: !one, run: () => files.hold(chosenPaths(), true) },
				{ label: 'Copy', icon: CopyIcon, key: 'Ctrl+C', run: () => files.hold(chosenPaths(), false) },
				{ label: 'Duplicate', icon: CopyIcon, key: 'Ctrl+D', run: () => void files.duplicate(chosenPaths()) }
			);
			if (one && files.inRecent) items.push({ label: 'Show in its folder', icon: FolderOpenIcon, run: () => void files.go(parentOf(one.path) ?? '~', one.path) });
			if (one?.dir && files.held) items.push({ label: 'Paste inside', icon: ClipboardPasteIcon, run: () => void files.paste(one.path) });
			if (one) items.push({ label: 'Copy its path', icon: LinkIcon, run: () => void copyText(one.path).then(() => files.say('Path copied')) });
			items.push({ label: 'Move to the trash', icon: Trash2Icon, key: 'Delete', danger: true, apart: true, run: () => void files.trash(chosenPaths()) });
		} else if (files.inRecent) return;
		else {
			items.push(
				{ label: 'New folder', icon: FolderPlusIcon, key: 'Ctrl+Shift+N', run: () => void files.make('folder') },
				{ label: 'New text', icon: FilePlusIcon, run: () => void files.make('text') }
			);
			if (files.held) items.push({ label: 'Paste', icon: ClipboardPasteIcon, key: 'Ctrl+V', apart: true, run: () => void files.paste() });
			items.push({
				label: files.hidden ? 'Hide hidden files' : 'Show hidden files',
				icon: EyeIcon,
				key: 'Ctrl+H',
				apart: true,
				run: toggleHidden
			});
		}
		menu = { x: e.clientX, y: e.clientY, items };
	}
	function toggleHidden() {
		files.hidden = !files.hidden;
		files.keepView();
		void files.read();
	}
	let emptying = $state(false);
	$effect(() => {
		if (!files.inTrash) emptying = false;
	});

	let typed = '';
	let typedAt = 0;
	function key(e: KeyboardEvent) {
		if (!active || session.modal || session.settingsModal || menu || opened || files.renaming) return;
		const el = e.target as HTMLElement | null;
		const inField = !!el?.closest('input, textarea, select');
		const ctrl = e.ctrlKey || e.metaKey;
		const k = e.key.toLowerCase();
		if (e.altKey && !ctrl) {
			if (e.key === 'ArrowLeft') files.back();
			else if (e.key === 'ArrowRight') files.forward();
			else if (e.key === 'ArrowUp') files.up();
			else return;
			return e.preventDefault();
		}
		if (ctrl && k === 'f') {
			search?.focus();
			search?.select();
			return e.preventDefault();
		}
		if (inField) return;
		// Enter and Space press the button that has the keyboard.
		if ((e.key === 'Enter' || e.key === ' ') && el?.closest('button, a, [role="menu"]')) return;
		// Words selected in the preview are what Ctrl+C copies.
		if (ctrl && k === 'c' && !window.getSelection()?.isCollapsed) return;
		const at = files.shown.findIndex((x) => x.path === files.focus);
		const row = files.grid ? perRow() : 1;
		if (ctrl) {
			if (k === 'a') files.selected = files.shown.map((x) => x.path);
			else if (k === 'c' && files.chosen.length && !files.inTrash) files.hold(chosenPaths(), false);
			else if (k === 'x' && files.chosen.length && !files.inTrash) files.hold(chosenPaths(), true);
			else if (k === 'v' && files.held && files.inFolder) void files.paste();
			else if (k === 'd' && files.chosen.length && !files.inTrash) void files.duplicate(chosenPaths());
			else if (k === 'z' && files.said?.undo !== undefined) void files.undo();
			else if (k === 'n' && e.shiftKey && files.inFolder) void files.make('folder');
			else if (k === 'h') toggleHidden();
			else return;
			return e.preventDefault();
		}
		if (e.key === 'ArrowDown') moveTo(at < 0 ? 0 : at + row, e.shiftKey);
		else if (e.key === 'ArrowUp') moveTo(at < 0 ? 0 : at - row, e.shiftKey);
		else if (e.key === 'ArrowRight' && files.grid) moveTo(at + 1, e.shiftKey);
		else if (e.key === 'ArrowLeft' && files.grid) moveTo(at - 1, e.shiftKey);
		else if (e.key === 'Home') moveTo(0, false);
		else if (e.key === 'End') moveTo(files.shown.length - 1, false);
		else if (e.key === 'Enter' && files.chosen.length === 1) openEntry(files.chosen[0]);
		else if (e.key === ' ' && files.chosen.length === 1 && !files.chosen[0].dir) files.open = files.chosen[0].path;
		else if (e.key === 'Backspace') files.up();
		else if (e.key === 'F2' && files.chosen.length === 1 && !files.inTrash) files.renaming = files.chosen[0].path;
		else if (e.key === 'Delete' && files.chosen.length && !files.inTrash) void files.trash(chosenPaths());
		else if (e.key === 'Escape' && files.selected.length) files.selected = [];
		else if (e.key.length === 1 && e.key !== ' ') {
			// The first letters of a name go to it.
			const now = Date.now();
			typed = now - typedAt < 900 ? typed + k : k;
			typedAt = now;
			const hit = files.shown.findIndex((x) => x.name.toLowerCase().startsWith(typed));
			if (hit >= 0) moveTo(hit, false);
		} else return;
		e.preventDefault();
	}
	$effect(() => {
		window.addEventListener('keydown', key);
		return () => window.removeEventListener('keydown', key);
	});
	$effect(() => {
		if (active) page?.focus({ preventScroll: true });
	});

	/** A place on the left, or in the trail, takes what is dragged onto it. */
	function takes(node: HTMLElement, path: string) {
		const register = (path: string) =>
			drag.register('files-place:' + path, {
				element: () => node,
				label: () => (path === TRASH ? 'the trash' : nameOf(path)),
				verb: 'to',
				accepts: (i) =>
					!!i.paths &&
					path !== RECENT &&
					(path === TRASH || !i.paths.some((p) => path === p || path.startsWith(p + '/') || parentOf(p) === path)),
				drop: (i) => void (path === TRASH ? files.trash(i.paths!) : files.move(i.paths!, path))
			});
		let stop = register(path);
		return {
			update(path: string) {
				stop();
				stop = register(path);
			},
			destroy: () => stop()
		};
	}
	/** The places at the left, what is known of the file at the right. */
	const places = new Fold('files-places');
	const details = new Fold('files-details');
	const targeted = (path: string) => drag.over === 'files-place:' + path;
</script>

{#snippet place(path: string, label: string, Icon: typeof FolderIcon)}
	{@const on = files.dir === path || (path !== '~' && path !== TRASH && path !== RECENT && files.dir.startsWith(path + '/'))}
	<button class={['place', on && 'on', targeted(path) && 'target']} use:takes={path} onclick={() => files.go(path)}>
		{#key on}<Icon class="size-4" color={on ? ink.accent : ink.muted} data-n="place-{path}-{on}" />{/key}
		<span>{label}</span>
	</button>
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<svelte:window onkeydown={(e) => active && places.key(e)} />
<div class={['files', places.on && 'no-places', details.on && 'no-details']} bind:this={page} tabindex="-1">
	{#if !places.on}
	<nav aria-label="Folders">
		{@render place(RECENT, 'Recent', ClockIcon)}
		{@render place('~', 'Home folder', HouseIcon)}
		{#each roots as r (r.path)}{@render place(r.path, r.name, ROOT_ICONS[r.name] ?? FolderIcon)}{/each}
		<span class="space"></span>
		{@render place(TRASH, 'Trash', Trash2Icon)}
	</nav>
	{/if}

	<main>
		<div class="tools">
			<FoldButton fold={places} side="left" what="the places" keys />
			<button class="step" aria-label="Back" disabled={!files.canGoBack} onclick={() => files.back()}>
				{#key files.canGoBack}<ChevronLeftIcon class="size-4" color={files.canGoBack ? ink.text : ink.faint} data-n="files-back-{files.canGoBack}" />{/key}
			</button>
			<button class="step" aria-label="Forward" disabled={!files.canGoForward} onclick={() => files.forward()}>
				{#key files.canGoForward}<ChevronRightIcon class="size-4" color={files.canGoForward ? ink.text : ink.faint} data-n="files-forward-{files.canGoForward}" />{/key}
			</button>
			<div class="trail">
				{#each crumbs as c, i (c.path)}
					{#if i}<span class="sep">/</span>{/if}
					<button class={[i === crumbs.length - 1 && 'last', targeted(c.path) && 'target']} use:takes={c.path} onclick={() => files.go(c.path)}>{c.name}</button>
				{/each}
			</div>
			<label class="search">
				<SearchIcon class="size-3.5" color={ink.faint} data-n="files-search" />
				<input
					bind:this={search}
					bind:value={files.filter}
					aria-label="Find a file"
					onkeydown={(e) => {
						if (e.key === 'Escape') {
							files.filter = '';
							page?.focus();
						} else if (e.key === 'ArrowDown') {
							page?.focus();
							moveTo(0, false);
							e.preventDefault();
							e.stopPropagation();
						}
					}}
				/>
				{#if !files.filter}<span class="placeholder">Find</span>{/if}
			</label>
			{#if files.inTrash}
				{#if files.trashed.length}
					{#if emptying}
						<button class="hb-btn danger" onclick={() => ((emptying = false), void files.erase(files.trashed))}>Delete {howMany(files.trashed.length)} for good</button>
						<button class="hb-btn quiet" onclick={() => (emptying = false)}>Cancel</button>
					{:else}
						<button class="hb-btn" onclick={() => (emptying = true)}>Empty the trash</button>
					{/if}
				{/if}
			{:else if files.inFolder}
				<button class="step" title="New folder" aria-label="New folder" onclick={() => files.make('folder')}><FolderPlusIcon class="size-4" color={ink.text} data-n="files-new" /></button>
			{/if}
			<button
				class="step"
				title={files.grid ? 'As a list' : 'As pictures'}
				aria-label={files.grid ? 'As a list' : 'As pictures'}
				onclick={() => ((files.grid = !files.grid), files.keepView())}
			>
				{#if files.grid}<ListIcon class="size-4" color={ink.text} data-n="files-list" />{:else}<LayoutGridIcon class="size-4" color={ink.text} data-n="files-grid" />{/if}
			</button>
			<FoldButton fold={details} side="right" what="the details" />
		</div>
		{#if !files.grid && files.inFolder && files.shown.length}
			<div class="heads">
				{#each SORTS as s (s.by)}
					<button class={['head', s.by]} onclick={() => sortBy(s.by)}>{s.label}{files.sort.by === s.by ? (files.sort.back ? ' ↑' : ' ↓') : ''}</button>
				{/each}
			</div>
		{/if}
		<!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
		<div
			class="list"
			bind:this={list}
			onscroll={scrolled}
			onclick={(e) => e.target === e.currentTarget && (files.selected = [])}
			oncontextmenu={(e) => menuFor(e)}
		>
			{#if files.error}
				<div class="empty">
					<p class="hb-heading">This folder can't be shown</p>
					<p class="hb-text">{files.error}</p>
				</div>
			{:else if files.loaded && !files.shown.length && !elsewhere.length}
				<div class="empty">
					<p class="hb-heading">{files.filter.trim() ? 'Nothing by that name' : files.inTrash ? 'The trash is empty' : files.inRecent ? 'Nothing yet' : 'An empty folder'}</p>
					<p class="hb-text">
						{files.filter.trim()
							? 'Hubio also looked inside your files.'
							: files.inTrash
								? 'What you or Hubio throw away comes here first.'
								: files.inRecent
									? 'The files you change show here, wherever they are.'
									: 'Drag something here, or make a folder.'}
					</p>
				</div>
			{/if}
			<div class={files.grid ? 'tiles' : 'lines'} role="listbox" aria-multiselectable="true" aria-label={nameOf(files.dir)}>
				{#each shown as e (e.path)}
					<FileItem entry={e} renaming={files.renaming === e.path} onselect={select} onopen={openEntry} onmenu={menuFor} onrenamed={(name) => rename(e.path, name)} />
				{/each}
			</div>
			{#if elsewhere.length}
				<h2 class="hb-label">Elsewhere</h2>
				{#each elsewhere as i (i.id)}
					{@const path = pathOf(i)}
					<button class="found" onclick={() => files.show(path)}>
						<FileIcon entry={{ path, name: nameOf(path), dir: i.detail === 'folder', size: 0, modified_ms: 0, id: i.id }} />
						<span class="name">{nameOf(path)}</span>
						<span class="where">{parentOf(path)}</span>
						{#if i.snippet}<span class="snippet">{i.snippet}</span>{/if}
					</button>
				{/each}
			{/if}
			{#if files.more}<p class="hb-hint more">This folder holds more than can be shown. Find a file by its name.</p>{/if}
		</div>
	</main>

	{#if !details.on}
		<aside class="hb-side">
			<Details {hubs} onask={ask} onopen={openEntry} onhubs={readHubs} />
		</aside>
	{/if}

	{#if opened}<Viewer entry={opened} onask={ask} onclose={() => ((files.open = null), page?.focus({ preventScroll: true }))} />{/if}
	{#if files.said}
		{#key files.said.n}
			<div class={['said hb-rise-in', files.said.bad && 'bad']} role="status">
				<span>{files.said.text}</span>
				{#if files.said.undo !== undefined}<button onclick={() => files.undo()}>Undo</button>{/if}
			</div>
		{/key}
	{/if}
	{#if menu}<FileMenu {...menu} onclose={() => (menu = null)} />{/if}
</div>

<style>
	.files {
		position: relative;
		box-sizing: border-box;
		display: grid;
		grid-template-columns: 13rem minmax(0, 1fr) 20rem;
		height: 100%;
		padding-top: var(--hb-topbar);
		color: var(--hb-text);
		background-color: var(--hb-bg);
		background-image: var(--hb-backdrop);
		outline: none;
	}
	.no-places {
		grid-template-columns: minmax(0, 1fr) 20rem;
	}
	.no-details {
		grid-template-columns: 13rem minmax(0, 1fr);
	}
	.no-places.no-details {
		grid-template-columns: minmax(0, 1fr);
	}
	nav {
		display: flex;
		flex-direction: column;
		gap: 0.125rem;
		min-height: 0;
		overflow-y: auto;
		padding: 1rem 0.75rem;
		border-right: 1px solid var(--hb-line);
		background: var(--hb-sunken);
	}
	.space {
		flex: 1;
	}
	.place {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		flex: none;
		height: 2rem;
		padding: 0 0.625rem;
		border: 1px solid transparent;
		border-radius: var(--hb-radius-sm);
		background: none;
		color: var(--hb-text-2);
		font: inherit;
		font-size: var(--hb-text-sm);
		text-align: left;
		cursor: pointer;
	}
	.place span {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.place:hover {
		background: var(--hb-surface);
	}
	.place.on {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
		font-weight: 500;
	}
	.place.target,
	.trail button.target {
		border-color: var(--hb-accent);
		background: var(--hb-accent-soft);
	}
	main {
		display: flex;
		flex-direction: column;
		min-width: 0;
		min-height: 0;
	}
	.tools {
		display: flex;
		align-items: center;
		gap: 0.25rem;
		flex: none;
		height: 2.75rem;
		padding: 0 0.5rem;
	}
	.step {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 2rem;
		height: 2rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		cursor: pointer;
	}
	.step:hover:not(:disabled) {
		background: var(--hb-surface-hover);
	}
	.step:disabled {
		cursor: default;
	}
	.trail {
		display: flex;
		align-items: center;
		flex: 1;
		min-width: 0;
		overflow: hidden;
	}
	.trail button {
		min-width: 0;
		padding: 0.25rem 0.375rem;
		border: 1px solid transparent;
		border-radius: var(--hb-radius-sm);
		background: none;
		color: var(--hb-text-2);
		font: inherit;
		font-size: var(--hb-text-sm);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		cursor: pointer;
	}
	.trail button:hover {
		background: var(--hb-surface-hover);
	}
	.trail .last {
		flex: none;
		color: var(--hb-text);
		font-weight: 600;
	}
	.sep {
		color: var(--hb-text-3);
	}
	.search {
		position: relative;
		display: flex;
		align-items: center;
		gap: 0.5rem;
		flex: none;
		width: 11rem;
		height: 2rem;
		box-sizing: border-box;
		margin-right: 0.25rem;
		padding: 0 0.625rem;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-sm);
		background: var(--hb-field);
	}
	.search input {
		flex: 1;
		min-width: 0;
		padding: 0;
		border: 0;
		outline: none;
		background: none;
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-sm);
	}
	.placeholder {
		position: absolute;
		left: 2rem;
		pointer-events: none;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
	.heads {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		flex: none;
		height: 1.75rem;
		padding: 0 1.6875rem 0 1.6875rem;
		border-bottom: 1px solid var(--hb-line);
	}
	.head {
		flex: none;
		width: 8rem;
		padding: 0;
		border: 0;
		background: none;
		color: var(--hb-text-3);
		font: inherit;
		font-size: var(--hb-text-xs);
		text-align: left;
		cursor: pointer;
	}
	.head.name {
		flex: 1 1 auto;
		width: auto;
	}
	.head.size {
		width: 4rem;
		text-align: right;
	}
	.head:hover {
		color: var(--hb-text);
	}
	.list {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		padding: 0.5rem 1rem 4rem;
	}
	.tiles {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
	}
	.empty {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.375rem;
		padding: 6rem 2rem 0;
		text-align: center;
	}
	h2 {
		margin: 0;
		padding: 1.25rem 0.625rem 0.25rem;
	}
	.found {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		width: 100%;
		height: 2.25rem;
		padding: 0 0.6875rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-sm);
		text-align: left;
		cursor: pointer;
	}
	.found:hover {
		background: var(--hb-surface);
	}
	.found .name {
		flex: none;
		max-width: 45%;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.where,
	.snippet {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.where {
		flex: none;
		max-width: 30%;
	}
	.more {
		padding: 1rem;
		text-align: center;
	}
	.said {
		position: absolute;
		left: 0;
		right: 0;
		bottom: 1.25rem;
		z-index: 30;
		display: flex;
		align-items: center;
		gap: 0.75rem;
		width: fit-content;
		max-width: 34rem;
		margin: 0 auto;
		padding: 0.5rem 0.875rem;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-md);
		background: var(--hb-menu);
		box-shadow: 0 0.5rem 1.5rem var(--hb-shadow);
		font-size: var(--hb-text-sm);
	}
	.said.bad {
		border-color: var(--hb-danger-line);
	}
	.said button {
		padding: 0;
		border: 0;
		background: none;
		color: var(--hb-accent);
		font: inherit;
		font-weight: 600;
		cursor: pointer;
	}

	/* Little room: what is known of the file goes under the list, its kind
	   (its icon says it) leaves. */
	:global(.is-tight) .files {
		grid-template-columns: 10.5rem minmax(0, 1fr);
		grid-template-rows: minmax(0, 1fr) auto;
	}
	:global(.is-tight) .files.no-places {
		grid-template-columns: minmax(0, 1fr);
	}
	:global(.is-tight) nav {
		grid-row: 1 / -1;
	}
	:global(.is-tight) aside {
		grid-column: -2;
		max-height: 17rem;
		border-left: 0;
		border-top: 1px solid var(--hb-line);
	}
	:global(.is-tight) .head.kind {
		display: none;
	}
	:global(.is-tight) .search {
		width: 8rem;
	}
</style>
