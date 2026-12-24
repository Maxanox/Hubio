<script lang="ts">
	// The tab menu of a hub, "Go to or add a tab" (docs/barre.md): what
	// grows from the tab segment of the breadcrumb, and what Ctrl+Shift+A
	// (action `add_tab` of Settings › Shortcuts) opens in a hub. One field, one list:
	// - nothing typed: the hub's tabs, then "Add a tab" (a new Web page, what
	//   might belong here, what was worked on last), then "Arrange the overview";
	// - typed: the hub's tabs that match ("Go"), then what the OS catalog
	//   finds that is not in the hub yet ("Add"), then the Web (an address
	//   opens in the hub's Web tab, anything else is searched there).
	// Enter goes or adds and opens the tab; Alt+Enter adds without leaving
	// the menu, the line then says "Added" in place (rule 8 bis). Nothing is
	// ever typed as a path.
	import { onMount, untrack } from 'svelte';
	import { core, type OsItem } from '#lib';
	import { breadcrumb, refOf, type BreadcrumbHub, type BreadcrumbTab } from '#lib/breadcrumb.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { shortcutKey } from '#lib/shortcuts.svelte.js';
	import type { HubMember } from '#lib/hubs.js';
	import { webAddress, searchUrl, ENGINES, type SearchEngine } from '#lib/components/modal/search.js';
	import { newTab } from '#lib/components/hub/HubWeb.svelte';
	import { ink } from '#lib/palette.svelte.js';
	import MenuList, { type MenuRow } from './MenuList.svelte';
	import SearchIcon from '@lucide/svelte/icons/search';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import FileTextIcon from '@lucide/svelte/icons/file-text';
	import FolderIcon from '@lucide/svelte/icons/folder';
	import FileIcon from '@lucide/svelte/icons/file';
	import Table2Icon from '@lucide/svelte/icons/table-2';
	import AppWindowIcon from '@lucide/svelte/icons/app-window';
	import BotIcon from '@lucide/svelte/icons/bot';
	import MessagesSquareIcon from '@lucide/svelte/icons/messages-square';
	import HistoryIcon from '@lucide/svelte/icons/history';
	import GlobeIcon from '@lucide/svelte/icons/globe';
	import LayoutDashboardIcon from '@lucide/svelte/icons/layout-dashboard';

	let { hub }: { hub: BreadcrumbHub } = $props();

	const TAB_ICONS: Record<BreadcrumbTab['icon'], typeof LayersIcon> = {
		overview: LayersIcon,
		doc: FileTextIcon,
		file: FolderIcon,
		app: AppWindowIcon,
		threads: MessagesSquareIcon,
		activity: HistoryIcon,
		web: GlobeIcon
	};
	/** What a line needs to know of a thing. */
	type Thing = Pick<OsItem, 'ref' | 'kind' | 'title' | 'match' | 'hubs'>;
	/** What the catalog may add to a hub. */
	const KINDS = ['doc', 'file', 'app', 'agent'] as const;

	let q = $state('');
	let field: HTMLInputElement | undefined = $state();
	let highlighted = $state(0);
	let error = $state('');
	/** What the catalog found for the text typed (`q` it was asked for). */
	let found = $state<{ q: string; items: Thing[] }>({ q: '', items: [] });
	/** What might belong here (nothing typed), read once. */
	let suggested = $state<Thing[]>([]);
	/** What the user worked on last, not in this hub: likely what they came
	 *  to add. The ones in no hub first. */
	let recent = $state<Thing[]>([]);
	/** Added with Alt+Enter while the menu stays open: said in place. */
	let added = $state<Record<string, boolean>>({});
	let engine = $state<SearchEngine>('duckduckgo');
	/** An add or a page opening is under way: Enter again does nothing. */
	let busy = false;

	/** A catalog thing as a hub member, or null if a hub can't hold it. */
	function memberOf(c: Thing): HubMember | null {
		if (!(KINDS as readonly string[]).includes(c.kind)) return null;
		return { kind: c.kind as HubMember['kind'], target: c.ref.slice(c.kind.length + 1) };
	}
	function iconOf(c: Thing): typeof LayersIcon {
		if (c.kind === 'doc') return FileTextIcon;
		if (c.kind === 'app') return AppWindowIcon;
		if (c.kind === 'agent') return BotIcon;
		const name = c.ref.split('/').pop() ?? '';
		if (/\.(xlsx|csv)$/i.test(name)) return Table2Icon;
		return name.includes('.') ? FileIcon : FolderIcon;
	}
	/** What a line says on the right, before "Add". */
	function whereOf(c: Thing): string {
		const other = c.hubs?.find((h) => h.id !== hub.id);
		if (c.kind === 'file' && other) return `in ${other.name}`;
		if (c.kind === 'agent') return 'agent · no tab';
		if (c.kind === 'app') return 'app';
		if (c.kind === 'doc') return 'doc';
		const path = c.ref.slice(5);
		return path.slice(0, path.lastIndexOf('/')) || path;
	}

	onMount(() => {
		core.getSettings().then(
			(s) => {
				const m = s.interface?.web_search;
				if (m && m in ENGINES) engine = m as SearchEngine;
			},
			() => {}
		);
		// What mentions the hub's name and is not in it yet.
		core.osSearch(hub.name, { kinds: ['doc', 'file'], limit: 12 }).then(
			(r) => (suggested = r.items.filter((c) => keep(c)).slice(0, 2)),
			() => {}
		);
		core.filesRecent().then(
			(r) => {
				const things = r.entries
					.filter((e) => !e.dir && !e.untrusted)
					.map((e): Thing => {
						const doc = /^~\/Documents\/Docs\/.*\.md$/i.test(e.path);
						return {
							ref: `${doc ? 'doc' : 'file'}:${e.path}`,
							kind: doc ? 'doc' : 'file',
							title: doc ? e.name.replace(/\.md$/i, '') : e.name,
							hubs: e.hubs?.map((id) => ({ id, name: '' }))
						};
					})
					.filter(keep);
				recent = [...things.filter((c) => !c.hubs?.length), ...things.filter((c) => c.hubs?.length)].slice(0, 4);
			},
			() => {}
		);
		// The keyboard, once the menu has grown (as the other bar menus).
		const t = setTimeout(() => field?.focus({ preventScroll: true }), 360);
		return () => clearTimeout(t);
	});

	const keep = (c: Thing) => {
		const m = memberOf(c);
		return !!m && !hub.has(m);
	};

	// The catalog, 150 ms after the last key.
	$effect(() => {
		const t = q.trim();
		if (!t) return;
		const timer = setTimeout(() => {
			core.osSearch(t, { kinds: [...KINDS], limit: 12 }).then(
				(r) => {
					if (q.trim() === t) found = { q: t, items: r.items };
				},
				() => {}
			);
		}, 150);
		return () => clearTimeout(timer);
	});

	/** The rows, and what each does (by its id). */
	const model = $derived.by(() => {
		const t = q.trim();
		const low = t.toLowerCase();
		const rows: MenuRow[] = [];
		const acts = new Map<string, () => void | Promise<void>>();
		const items = new Map<string, Thing>();

		const tabs = hub.tabs.filter((x) => !low || x.label.toLowerCase().includes(low));
		tabs.forEach((x, k) => {
			const id = `t:${x.key}`;
			rows.push({
				id,
				label: x.label,
				icon: TAB_ICONS[x.icon],
				ref: refOf(x),
				current: x.key === hub.tab,
				waiting: x.waiting,
				right: t ? 'Go' : x.detail,
				key: !t && k < 9 ? `Ctrl ${k + 1}` : undefined,
				group: t && k === 0 ? 'In this hub' : undefined
			});
			acts.set(id, () => go(x.key));
		});

		const web = t ? webAddress(t) : null;
		const webRow = (group?: string) => {
			const id = 'w:' + t;
			rows.push({
				id,
				label: web ? `Open ${web.replace(/^https:\/\//, '').replace(/\/$/, '')}` : `Search the Web for “${t}”`,
				icon: GlobeIcon,
				right: 'Web tab',
				group
			});
			acts.set(id, () => openWeb(web ?? searchUrl(engine, t)));
		};

		if (!t) {
			rows.push({ id: 'new:web', label: 'New Web page', icon: GlobeIcon, right: 'Web tab', group: 'Add a tab' });
			acts.set('new:web', newWebPage);
			suggested.filter((c) => added[c.ref] || keep(c)).forEach((c, k) => {
				const id = `s:${c.ref}`;
				items.set(id, c);
				rows.push({
					id,
					label: c.title,
					icon: iconOf(c),
					ref: c.kind === 'agent' ? undefined : c.ref,
					right: added[c.ref] ? undefined : c.match === 'content' ? `mentions “${hub.name}”` : 'named like it',
					live: added[c.ref] ? 'Added' : undefined,
					group: k === 0 ? 'Might belong here' : undefined
				});
				acts.set(id, () => add(c, true));
			});
			recent.filter((c) => !suggested.some((x) => x.ref === c.ref) && (added[c.ref] || keep(c))).forEach((c, k) => {
				const id = `r:${c.ref}`;
				items.set(id, c);
				rows.push({
					id,
					label: c.title,
					icon: iconOf(c),
					ref: c.ref,
					right: added[c.ref] ? undefined : c.hubs?.length ? 'in another hub' : c.kind === 'doc' ? 'doc' : 'file',
					live: added[c.ref] ? 'Added' : undefined,
					group: k === 0 ? 'Recent, not in this hub' : undefined
				});
				acts.set(id, () => add(c, true));
			});
			hub.actions.forEach((a, k) => {
				const id = `x:${a.key}`;
				rows.push({ id, label: a.label, icon: LayoutDashboardIcon, group: k === 0 ? 'This hub' : undefined });
				acts.set(id, () => act(a.key));
			});
		} else {
			if (web) webRow(tabs.length ? undefined : 'Web');
			const list = found.q === t ? found.items.filter((c) => memberOf(c) && (added[c.ref] || keep(c))) : [];
			list.forEach((c, k) => {
				const id = `a:${c.ref}`;
				items.set(id, c);
				rows.push({
					id,
					label: c.title,
					icon: iconOf(c),
					ref: c.kind === 'agent' ? undefined : c.ref,
					right: added[c.ref] ? undefined : `${whereOf(c)} · Add`,
					live: added[c.ref] ? 'Added' : undefined,
					group: k === 0 ? `Add to ${hub.name}` : undefined
				});
				acts.set(id, () => add(c, true));
			});
			if (!web) webRow('Web');
		}
		return { rows, acts, items };
	});
	const rows = $derived(model.rows);

	// Typing puts the first line under the keyboard (the tab on screen when
	// nothing is typed).
	$effect(() => {
		const empty = !q.trim();
		untrack(() => {
			highlighted = empty ? Math.max(0, rows.findIndex((r) => r.current)) : 0;
		});
	});

	function go(key: string) {
		breadcrumb.close(false);
		if (key !== hub.tab) hub.choose(key);
	}
	function act(key: string) {
		// A hub action happens on Overview (the app stays open, hidden).
		breadcrumb.close(false);
		if (hub.tab !== 'overview') hub.choose('overview');
		hub.act(key);
	}
	async function openWeb(url: string) {
		if (busy) return;
		busy = true;
		error = '';
		const e = await hub.openWeb(url);
		busy = false;
		if (e) error = e;
		else breadcrumb.close(false);
	}
	function newWebPage() {
		breadcrumb.close(false);
		newTab.pending = true;
		hub.choose('web');
	}
	async function add(c: Thing, open: boolean) {
		const m = memberOf(c);
		if (!m || added[c.ref] || busy) return;
		error = '';
		// An agent has no tab: it is added, the menu stays.
		const leave = open && m.kind !== 'agent';
		busy = true;
		const e = await hub.add(m, leave ? 'open' : 'stay');
		busy = false;
		if (e) {
			error = e;
			return;
		}
		if (leave) breadcrumb.close(false);
		else added = { ...added, [c.ref]: true };
	}

	function choose(r: MenuRow, alt = false) {
		const c = model.items.get(r.id);
		if (alt && c) return add(c, false);
		if (r.current) return breadcrumb.close();
		model.acts.get(r.id)?.();
	}

	function keydown(e: KeyboardEvent) {
		// Closing (it shrinks for 180 ms), or Hubio or Settings on top.
		if (breadcrumb.menu === null || session.modal || session.settingsModal) return;
		// Typed before the field took the keyboard (the shortcut, then at once).
		if (field && document.activeElement !== field && e.key.length === 1 && !e.ctrlKey && !e.altKey && !e.metaKey) {
			e.preventDefault();
			q += e.key;
			field.focus({ preventScroll: true });
			return;
		}
		if (e.repeat && e.key === 'Enter') return;
		if (e.key === 'Escape') {
			e.preventDefault();
			breadcrumb.close();
		} else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
			e.preventDefault();
			const n = rows.length;
			if (n) highlighted = (highlighted + (e.key === 'ArrowDown' ? 1 : -1) + n) % n;
		} else if (e.key === 'Enter') {
			e.preventDefault();
			const r = rows[Math.min(highlighted, rows.length - 1)];
			if (r) choose(r, e.altKey);
		}
	}
</script>

<svelte:window onkeydown={keydown} />

<div class="tab-menu">
	<label class="search">
		<SearchIcon class="size-3.5" color={ink.faint} data-n="tab-menu-search" />
		<span class="field">
			<input bind:this={field} bind:value={q} aria-label="Go to or add a tab" autocomplete="off" spellcheck="false" />
			{#if !q}<span class="placeholder" aria-hidden="true">Go to or add a tab…</span>{/if}
		</span>
		<span class="hb-kbd">{shortcutKey('add_tab') || 'Ctrl Shift A'}</span>
	</label>
	<MenuList {rows} {highlighted} onchoose={(r) => choose(r)} onhover={(k) => (highlighted = k)} />
	{#if error}<p class="error">{error}</p>{/if}
	<p class="keys">
		<span><span class="hb-kbd">↵</span> Go or add</span>
		<span><span class="hb-kbd">Alt ↵</span> Add, stay here</span>
		<span class="drag-hint">or drag a search result onto the hub's name</span>
	</p>
</div>

<style>
	.tab-menu {
		width: 26rem;
	}
	.search {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		height: 2.25rem;
		padding: 0 0.375rem 0 0.625rem;
		margin-bottom: 0.25rem;
		border-radius: 0.5625rem;
		background: var(--hb-surface);
	}
	/* The placeholder is drawn by the page (see GoAnywhere.svelte). */
	.field {
		position: relative;
		flex: 1;
		min-width: 0;
		display: flex;
	}
	.placeholder {
		position: absolute;
		left: 0;
		top: 50%;
		transform: translateY(-50%);
		color: var(--hb-text-3);
		font-size: var(--hb-text-sm);
		pointer-events: none;
		white-space: nowrap;
	}
	.search input {
		flex: 1;
		min-width: 0;
		border: 0;
		outline: 0;
		background: none;
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-sm);
	}
	.error {
		margin: 0.25rem 0 0;
		padding: 0.375rem 0.625rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-danger);
	}
	.keys {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.25rem 0.875rem;
		margin: 0.25rem 0 0;
		padding: 0.5rem 0.625rem 0.25rem;
		border-top: 1px solid var(--hb-line);
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.drag-hint {
		margin-left: auto;
	}
</style>
