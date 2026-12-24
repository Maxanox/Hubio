<script lang="ts">
	// Top left of the bar: the Hubio logo ("Go anywhere" menu), then the
	// breadcrumb, "Hubs › Lisbon trip › Web" (docs/barre.md).
	//
	// The breadcrumb says where you are and is how you change place, hub or
	// tab:
	// - a click on a segment grows the menu of its siblings out of it
	//   (filter beyond 4);
	// - the wheel over a segment moves to the sibling (one step per 250 ms);
	// - Ctrl 1–9: the hub's tabs; Alt ↑: one level up.
	// Switching hub keeps the tab if the other hub has one with the same name.
	import { covered } from '#lib/over-app.svelte.js';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { tick, untrack } from 'svelte';
	import { memo } from '#lib/memo.js';
	import { windows } from '#lib/floating.svelte.js';
	import { findView, shell, type WindowInfo } from '#lib/shell.js';
	import { hubs } from '#lib/hubs.js';
	import { breadcrumb, FIXED_TABS, atTheRight, refOf, type BreadcrumbTab } from '#lib/breadcrumb.svelte.js';
	import { params } from '#lib/navigation.js';
	import { session } from '#lib/session.svelte.js';
	import { basePage } from '#lib/pages/base.js';
	import { hubIcon } from '../hub/HubIcon.svelte';
	import Segment, { type SegmentLabel } from './Segment.svelte';
	import GrowingMenu from './GrowingMenu.svelte';
	import MenuList, { type MenuRow } from './MenuList.svelte';
	import GoAnywhere from './GoAnywhere.svelte';
	import TabMenu from './TabMenu.svelte';
	import { drag } from '#lib/drag.svelte.js';
	import { actionOf, saving } from '#lib/shortcuts.svelte.js';
	import { PLACES, TOOLS } from './places.js';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
	import SearchIcon from '@lucide/svelte/icons/search';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import FileTextIcon from '@lucide/svelte/icons/file-text';
	import TableIcon from '@lucide/svelte/icons/table-2';
	import { iconOfPath } from '../files/FileIcon.svelte';
	import FolderIcon from '@lucide/svelte/icons/folder';
	import AppWindowIcon from '@lucide/svelte/icons/app-window';
	import MessagesSquareIcon from '@lucide/svelte/icons/messages-square';
	import HistoryIcon from '@lucide/svelte/icons/history';
	import GlobeIcon from '@lucide/svelte/icons/globe';
	import SunIcon from '@lucide/svelte/icons/sun';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import { ink } from '#lib/palette.svelte.js';

	const ICONS: Record<BreadcrumbTab['icon'], typeof LayersIcon> = {
		overview: LayersIcon,
		doc: FileTextIcon,
		file: FolderIcon,
		app: AppWindowIcon,
		threads: MessagesSquareIcon,
		activity: HistoryIcon,
		web: GlobeIcon
	};
	const FIXED_LABELS: Record<string, string> = {
		overview: 'Overview',
		threads: 'Threads',
		activity: 'Activity',
		web: 'Web'
	};

	type Level = SegmentLabel & { kind: 'place' | 'hub' | 'tab' | 'app' | 'hometab' | 'item' };

	/** Home's tabs (lot W6): Today (the Home page) and Web (pages without a hub). */
	const HOME_TABS = [
		{ key: 'today', route: '/' as const, label: 'Today', icon: SunIcon },
		{ key: 'web', route: '/web' as const, label: 'Web', icon: GlobeIcon }
	];
	const homeTab = (key: string): Level => {
		const t = HOME_TABS.find((x) => x.key === key) ?? HOME_TABS[0];
		return { kind: 'hometab', key: t.key, label: t.label, icon: t.icon };
	};

	const route = $derived(page.route.id ?? '/');
	const id = $derived(route === '/hub' || route === '/app' ? (params().get('id') ?? '') : '');

	/** The last tab shown, until the next hub's page sets its own. */
	let lastTab: SegmentLabel | null = null;

	/** The app on screen, when it says what it has open (Docs, Tables). */
	const inside = $derived.by((): WindowInfo | undefined => {
		let view: WindowInfo | undefined;
		if (route === '/app') view = findView(windows.list, id);
		else if (route === '/hub' && breadcrumb.hub?.id === id) {
			const [k, ...app] = breadcrumb.hub.tab.split(':');
			if (k === 'app') view = findView(windows.list, app.join(':'), { hub: id });
		}
		return view?.trail && !view.floating ? view : undefined;
	});
	/** Its own segment: "Apps › Tables › Lisbon trip". */
	const item = $derived.by((): Level[] => {
		const t = inside?.trail;
		return t?.title ? [{ kind: 'item', key: t.open ?? '', label: t.title }] : [];
	});

	const levels = $derived.by((): Level[] => {
		const base = basePage(route);
		const place = (pid: string): Level => {
			const p = PLACES.find((x) => x.id === pid) ?? PLACES[0];
			return { kind: 'place', key: p.id, label: p.label };
		};
		if (base) return base.section === 'home' ? [place('home'), homeTab('today')] : [place(base.section)];
		if (route === '/web') return [place('home'), homeTab('web')];
		if (route === '/app') {
			const name = memo.apps.find((a) => a.id === id)?.name ?? id;
			return [place('apps'), { kind: 'app', key: id, label: name, icon: AppWindowIcon }, ...item];
		}
		if (route === '/hub') {
			const h = breadcrumb.hub?.id === id ? breadcrumb.hub : null;
			const name = h?.name ?? hubList.find((x) => x.id === id)?.name ?? '…';
			const i = hubIcon(id, name);
			const out: Level[] = [place('hubs'), { kind: 'hub', key: id, label: name, icon: i.icon, color: i.color }];
			let t: SegmentLabel | null = null;
			if (h) {
				const tab = h.tabs.find((x) => x.key === h.tab) ?? h.tabs[0];
				if (tab) t = { key: tab.key, label: tab.label, icon: tab.key.startsWith('file:') ? (iconOfPath(tab.key.slice(5)) as unknown as typeof FolderIcon) : ICONS[tab.icon] };
			} else {
				// The next hub's page has not said its tabs yet: keep the one
				// asked for (it only rolls if it really changes).
				const k = params().get('tab') ?? 'overview';
				t = FIXED_LABELS[k]
					? { key: k, label: FIXED_LABELS[k], icon: ICONS[k as BreadcrumbTab['icon']] }
					: lastTab;
			}
			if (t) out.push({ ...t, kind: 'tab' }, ...item);
			return out;
		}
		const tool = TOOLS.find((x) => x.route === route);
		if (tool) return [{ kind: 'place', key: tool.id, label: tool.label, icon: tool.icon }];
		return [place('home')];
	});
	$effect(() => {
		const t = levels.find((n) => n.kind === 'tab');
		if (t) lastTab = t;
	});

	// A segment that appears after the first render slides into place.
	let shownCount = 0;
	let initial = $state(true);
	$effect(() => {
		const n = levels.length;
		untrack(() => {
			if (shownCount && n !== shownCount) initial = false;
			shownCount = n;
		});
	});

	// ---------------------------------------------------------------- Menus
	/** The hubs, read again when their menu opens. */
	let hubList = $state(memo.hubs);
	const segments: (HTMLElement | undefined)[] = $state([]);
	let logo: HTMLElement | undefined = $state();
	interface Shown {
		i: number;
		from: { x: number; y: number; width: number; height: number };
		radius: number;
	}
	let shown = $state<Shown | null>(null);
	let closing = $state(false);
	let q = $state('');
	let highlighted = $state(0);
	let field: HTMLInputElement | undefined = $state();

	let closeTimer: ReturnType<typeof setTimeout> | undefined;
	// The menu follows breadcrumb.menu; it closes by shrinking (180 ms).
	$effect(() => {
		// The machine's menu is the bar's (MachineMenu.svelte).
		const i = atTheRight(breadcrumb.menu) ? null : breadcrumb.menu;
		untrack(() => {
			if (i === null) {
				if (shown && !closing) {
					closing = true;
					clearTimeout(closeTimer);
					closeTimer = setTimeout(() => {
						if (breadcrumb.menu === null || atTheRight(breadcrumb.menu)) shown = null;
						closing = false;
					}, 180);
				}
				return;
			}
			const el = i === -1 ? logo : segments[i];
			if (!el) return;
			const r = el.getBoundingClientRect();
			clearTimeout(closeTimer);
			closing = false;
			q = '';
			shown = { i, from: { x: r.x, y: r.y, width: r.width, height: r.height }, radius: i === -1 ? 6 : 8 };
			highlighted = Math.max(0, rows.findIndex((l) => l.current));
			if (i >= 0 && filtered) setTimeout(() => breadcrumb.menu === i && field?.focus({ preventScroll: true }), 360);
			if (i >= 0 && levels[i]?.kind === 'hub')
				hubs.list().then(
					(h) => {
						memo.hubs = hubList = h;
						// The list may have changed: highlight the hub you are in again.
						if (breadcrumb.menu === i && !q) highlighted = Math.max(0, rows.findIndex((l) => l.current));
					},
					() => {}
				);
		});
	});

	/** A segment's siblings: what can take its place. */
	function siblings(i: number): MenuRow[] {
		const n = levels[i];
		if (!n) return [];
		if (n.kind === 'place')
			return PLACES.map((p) => ({ id: `p:${p.id}`, label: p.label, icon: p.icon, current: p.id === n.key }));
		if (n.kind === 'hub') {
			const list: MenuRow[] = hubList
				.filter((h) => !h.archived || h.id === n.key)
				.map((h) => {
					const ic = hubIcon(h.id, h.name);
					return {
						id: `h:${h.id}`,
						label: h.name,
						icon: ic.icon,
						color: ic.color,
						current: h.id === n.key,
						right: h.live_tasks ? `${h.live_tasks} working` : undefined
					};
				});
			list.push({ id: 'h+', label: 'New hub', icon: PlusIcon });
			return list;
		}
		if (n.kind === 'item') {
			const t = inside?.trail;
			const list: MenuRow[] = (t?.items ?? []).map((x) => ({ id: `i:${x.id}`, label: x.title, icon: inside?.app_id === 'org.hubio.tables' ? TableIcon : FileTextIcon, current: x.id === n.key }));
			if (t?.add) list.push({ id: 'i+', label: t.add, icon: PlusIcon });
			return list;
		}
		if (n.kind === 'hometab')
			return HOME_TABS.map((t) => ({ id: `r:${t.key}`, label: t.label, icon: t.icon, current: t.key === n.key }));
		if (n.kind === 'tab') {
			const h = breadcrumb.hub;
			if (!h) return [];
			// The menu itself is TabMenu ("Go to or add a tab"); these are
			// the neighbours for the wheel.
			return h.tabs.map((t) => ({ id: `t:${t.key}`, label: t.label, icon: ICONS[t.icon], ref: refOf(t), current: t.key === h.tab }));
		}
		return memo.apps.map((a) => ({ id: `a:${a.id}`, label: a.name, icon: AppWindowIcon, ref: `app:${a.id}`, current: a.id === n.key }));
	}

	/** The open menu is the hub's tab menu ("Go to or add a tab"). */
	const tabMenu = $derived(shown !== null && shown.i >= 0 && levels[shown.i]?.kind === 'tab' && breadcrumb.hub !== null);
	const all = $derived(shown && shown.i >= 0 && !tabMenu ? siblings(shown.i) : []);
	const filtered = $derived(all.length > 4 && shown !== null && levels[shown.i]?.kind !== 'place');
	const rows = $derived.by(() => {
		const t = q.trim().toLowerCase();
		return t ? all.filter((l) => l.label.toLowerCase().includes(t)).map((l) => ({ ...l, group: undefined })) : all;
	});
	$effect(() => {
		void q;
		untrack(() => {
			if (q) highlighted = 0;
		});
	});

	/** A hub's address, keeping the open tab if the other hub has the same one. */
	function hubUrl(hid: string): string {
		let url = `${resolve('/hub')}?id=${encodeURIComponent(hid)}`;
		const t = levels.find((x) => x.kind === 'tab');
		if (t) {
			url += `&tab=${encodeURIComponent(FIXED_TABS.includes(t.key) ? t.key : 'name')}`;
			if (!FIXED_TABS.includes(t.key)) url += `&name=${encodeURIComponent(t.label)}`;
		}
		return url;
	}

	async function choose(r: MenuRow) {
		const [k, ...rest] = r.id.split(':');
		const v = rest.join(':');
		// In the app itself: it stays in front, and shows that.
		const up = r.current && k === 'a' && item.length > 0;
		if (inside && (k === 'i' || k === 'i+' || up)) {
			if (!r.current || up) void shell.trail(inside.id, k === 'i' ? v : null, k === 'i+').catch(() => {});
			return breadcrumb.close();
		}
		// Its own place, from further inside it (an app, a hub): back to it.
		if (r.current && !(k === 'p' && levels.length > 1)) return breadcrumb.close();
		if (k === 't') {
			breadcrumb.close(false);
			breadcrumb.hub?.choose(v);
			return;
		}
		breadcrumb.close(false);
		if (k === 'p') await goto(resolve(PLACES.find((x) => x.id === v)?.route ?? '/'));
		else if (k === 'r') await goto(resolve(HOME_TABS.find((x) => x.key === v)?.route ?? '/'));
		else if (k === 'h') await goto(hubUrl(v));
		else if (k === 'h+') await goto(resolve('/hubs'));
		else if (k === 'a') await goto(`${resolve('/app')}?id=${encodeURIComponent(v)}`);
	}

	/** The wheel over a segment: the next or previous sibling. */
	function wheel(i: number, direction: 1 | -1) {
		if (session.modal || session.settingsModal || breadcrumb.menu !== null) return;
		// Not for apps: each notch would launch one.
		const list = siblings(i).filter(
			(l) => l.id.startsWith('p:') || l.id.startsWith('h:') || l.id.startsWith('t:') || l.id.startsWith('r:')
		);
		const k = list.findIndex((l) => l.current);
		const next = list[(k + direction + list.length) % list.length];
		if (next && !next.current) choose(next);
	}

	function keydown(e: KeyboardEvent) {
		// Outside the shell (which takes the key first): the hub's tab menu.
		if (!saving.active && actionOf(e) === 'add_tab') {
			e.preventDefault();
			addTab();
			return;
		}
		if (session.modal || session.settingsModal) return;
		if (breadcrumb.menu !== null && breadcrumb.menu >= 0) {
			// The tab menu has its own keys (TabMenu.svelte).
			if (tabMenu) return;
			if (e.key === 'Escape') {
				e.preventDefault();
				breadcrumb.close();
			} else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
				e.preventDefault();
				const n = rows.length;
				if (n) highlighted = (highlighted + (e.key === 'ArrowDown' ? 1 : -1) + n) % n;
			} else if (e.key === 'Enter') {
				e.preventDefault();
				const r = rows[highlighted];
				if (r) choose(r);
			}
			return;
		}
		if (breadcrumb.menu !== null) return;
		const target = e.target as HTMLElement | null;
		const typing = !!target && (target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName));
		// Ctrl 1–9: the hub's tab (by key position: AZERTY included).
		const digit = /^Digit([1-9])$/.exec(e.code) ?? /^([1-9])$/.exec(e.key);
		const h = breadcrumb.hub;
		if (e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey && digit && h && route === '/hub' && h.id === params().get('id')) {
			const t = h.tabs[Number(digit[1]) - 1];
			if (t) {
				e.preventDefault();
				h.choose(t.key);
			}
			return;
		}
		// Alt ↑: one level up.
		if (e.altKey && !e.ctrlKey && !e.metaKey && e.key === 'ArrowUp' && !typing) {
			if (route === '/hub' && h && h.tab !== 'overview') {
				e.preventDefault();
				h.choose('overview');
			} else if (route === '/hub') {
				e.preventDefault();
				goto(resolve('/hubs'));
			} else if (route === '/app') {
				e.preventDefault();
				goto(resolve('/apps'));
			}
		}
	}

	// The "Go anywhere" shortcut (Ctrl+Shift+Space, Super alone) comes through the shell.
	/** The "Go to or add a tab" shortcut (Ctrl+Shift+A): only in a hub. */
	async function addTab() {
		if (!(route === '/hub' && breadcrumb.hub && breadcrumb.hub.id === id)) return;
		if (session.modal) session.closeModal();
		if (session.settingsModal) session.closeSettings();
		await tick();
		breadcrumb.openTabMenu();
	}
	$effect(() => {
		const w = window as unknown as { __hubioAnywhere?: () => void; __hubioAddTab?: () => void; __hubioHome?: () => void };
		w.__hubioAddTab = addTab;
		// The Home shortcut: the shell brought the home page in front.
		w.__hubioHome = () => {
			if (session.modal) session.closeWithoutReturn();
			if (session.settingsModal) session.closeSettings();
			breadcrumb.close(false);
			if (page.route.id !== '/') void goto(resolve('/'));
		};
		w.__hubioAnywhere = async () => {
			if (session.modal) session.closeModal();
			if (session.settingsModal) session.closeSettings();
			await tick();
			breadcrumb.open(-1);
		};
		return () => {
			delete w.__hubioAnywhere;
			delete w.__hubioAddTab;
			delete w.__hubioHome;
		};
	});

	// Ctrl+Shift+A in a hub: the tab menu, "Go to or add a tab".
	let asked = breadcrumb.tabMenuAsked;
	$effect(() => {
		const n = breadcrumb.tabMenuAsked;
		untrack(() => {
			if (n === asked) return;
			asked = n;
			const i = levels.findIndex((x) => x.kind === 'tab');
			if (i >= 0 && breadcrumb.menu !== i) breadcrumb.open(i);
		});
	});

	// Something dragged onto the hub's segment goes into the hub.
	const hubIndex = $derived(levels.findIndex((x) => x.kind === 'hub'));
	$effect(() => {
		const i = hubIndex;
		if (i < 0) return;
		return drag.register('trail-hub', {
			element: () => segments[i],
			label: () => breadcrumb.hub?.name ?? '',
			accepts: (item) => !!breadcrumb.hub && breadcrumb.hub.id === id && !breadcrumb.hub.has(item.member),
			drop: (item) => {
				breadcrumb.hub?.add(item.member, 'drop');
			}
		});
	});

	// The hubs, read again when entering a hub: the segment's name and the
	// wheel (next, previous) need them before any menu opens.
	$effect(() => {
		if (route !== '/hub') return;
		void id;
		hubs.list().then((h) => (memo.hubs = hubList = h), () => {});
	});

	// Elsewhere, a page change closes the open menu.
	$effect(() => {
		void route;
		void id;
		untrack(() => breadcrumb.menu !== null && breadcrumb.close(false));
	});

	const currentPlace = $derived(levels[0]?.kind === 'place' ? levels[0].key : '');
	/** Something runs in the background: a green dot on the logo. */
	const busy = $derived(session.running.length > 0 || windows.list.some((w) => !w.home && !w.guest));
</script>

<svelte:window onkeydown={keydown} />

<div class="trail">
	<button
		bind:this={logo}
		class={['logo', breadcrumb.menu === -1 && 'open']}
		aria-label="Go anywhere"
		aria-haspopup="menu"
		aria-expanded={breadcrumb.menu === -1}
		title="Go anywhere"
		onclick={() => breadcrumb.open(-1)}
	>
		<SparklesIcon class="size-3" color="rgb(255, 255, 255)" strokeWidth={2} data-n="trail-logo" />
		{#if busy}<span class="busy"></span>{/if}
	</button>
	{#each levels as n, i (i)}
		{#if i > 0}<span class="sep"><ChevronRightIcon class="size-3.5" color={ink.faint} data-n="trail-sep-{i}" /></span>{/if}
		<span class={['slot', (n.kind === 'item' || n.kind === 'tab') && 'gives', n.kind === 'hub' && drag.over === 'trail-hub' && 'drop']} bind:this={segments[i]}>
			<Segment
				label={n}
				last={i === levels.length - 1}
				open={breadcrumb.menu === i}
				entering={!initial}
				onclick={() => breadcrumb.open(i)}
				onwheel={(d) => wheel(i, d)}
			/>
		</span>
	{/each}
</div>

{#if shown}
	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
	<div class={['scrim', !closing && 'on', covered() && 'clear']} onclick={() => breadcrumb.close()}></div>
	{#key shown.i + ':' + shown.from.x}
		<GrowingMenu from={shown.from} {closing} radius={shown.radius}>
			{#if shown.i === -1}
				<GoAnywhere current={currentPlace} />
			{:else if tabMenu && breadcrumb.hub}
				<TabMenu hub={breadcrumb.hub} />
			{:else}
				<div class="siblings">
					{#if filtered}
						<label class="search">
							<SearchIcon class="size-3.5" color={ink.faint} data-n="trail-search" />
							<span class="field">
								<input bind:this={field} bind:value={q} aria-label="Filter" autocomplete="off" spellcheck="false" />
								{#if !q}<span class="placeholder" aria-hidden="true">Find…</span>{/if}
							</span>
						</label>
					{/if}
					{#if levels[shown.i]?.kind === 'hub' && !q}<div class="title">Hubs</div>{/if}
					<MenuList {rows} {highlighted} onchoose={choose} onhover={(k) => (highlighted = k)} />
					{#if !rows.length}<p class="empty">Nothing matches.</p>{/if}
				</div>
			{/if}
		</GrowingMenu>
	{/key}
{/if}

<style>
	.trail {
		display: flex;
		align-items: center;
		gap: 0.125rem;
		min-width: 0;
		overflow: hidden;
		padding-right: 0.75rem;
	}
	.logo {
		position: relative;
		display: grid;
		place-items: center;
		flex: none;
		width: 1.25rem;
		height: 1.25rem;
		margin-right: 0.375rem;
		border: 0;
		border-radius: 0.375rem;
		background: var(--hb-mark);
		cursor: pointer;
		transition:
			transform var(--hb-motion-1) cubic-bezier(0.3, 1.18, 0.5, 1),
			box-shadow var(--hb-motion-1) var(--hb-ease-out);
	}
	.logo:hover {
		box-shadow: 0 0 0 4px var(--hb-accent-soft);
	}
	.logo.open {
		transform: rotate(45deg) scale(1.08);
	}
	.busy {
		position: absolute;
		right: -2px;
		top: -2px;
		width: 7px;
		height: 7px;
		border-radius: 50%;
		background: var(--hb-ok);
		box-shadow: 0 0 0 2px var(--hb-bg);
	}
	.sep {
		display: inline-flex;
		flex: none;
	}
	.slot {
		display: inline-flex;
		flex: none;
		border-radius: 0.5rem;
		transition:
			background-color var(--hb-motion-1) var(--hb-ease-out),
			box-shadow var(--hb-motion-1) var(--hb-ease-out);
	}
	/* A name of a file is as long as one wants. */
	.slot.gives {
		flex: 0 1 auto;
		min-width: 4rem;
		max-width: 20rem;
	}
	/* Something dragged over the hub: it lights up, it will take it. */
	.slot.drop {
		background: var(--hb-accent-soft);
		box-shadow: inset 0 0 0 1.5px var(--hb-accent);
	}
	.scrim {
		position: fixed;
		inset: 2.5rem 0 0 0;
		z-index: 39;
		background: var(--hb-scrim);
		opacity: 0;
		transition: opacity var(--hb-motion-out) var(--hb-ease-out);
	}
	.scrim.clear {
		background: none;
	}
	.scrim.on {
		opacity: 1;
		transition: opacity var(--hb-motion-2) var(--hb-ease-out);
	}
	.siblings {
		width: 18.75rem;
	}
	.search {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		height: 2.125rem;
		padding: 0 0.625rem;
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
	.title {
		padding: 0.5rem 0.625rem 0.2rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.empty {
		margin: 0;
		padding: 0.5rem 0.625rem;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
</style>
