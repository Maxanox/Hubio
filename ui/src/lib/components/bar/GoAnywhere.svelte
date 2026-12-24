<script lang="ts">
	// "Go anywhere": the Hubio logo's menu, far left of the bar (Ctrl+Shift+
	// Space, or Super alone). Places as tiles, what is running, where you
	// were, then the system (Settings, Calm). Typing filters everything:
	// places, hubs, apps, tools; when nothing matches → Hubio's search, with
	// what was typed.
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { onMount } from 'svelte';
	import { core, WEB_PAGE_APP, type RecentUse } from '#lib';
	import { memo } from '#lib/memo.js';
	import { hubs } from '#lib/hubs.js';
	import { breadcrumb } from '#lib/breadcrumb.svelte.js';
	import { shell } from '#lib/shell.js';
	import { agenda } from '#lib/agenda.svelte.js';
	import { lasting, readTimer } from '#lib/timer.js';
	import { windows } from '#lib/floating.svelte.js';
	import { pulse } from '#lib/pulse.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { shortcutKey } from '#lib/shortcuts.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import { hubIcon } from '../hub/HubIcon.svelte';
	import MenuList, { type MenuRow } from './MenuList.svelte';
	import { PLACES, TOOLS } from './places.js';
	import { findCommands } from '../modal/commands.js';
	import { webAddress } from '../modal/search.js';
	import { runCommand } from '../modal/run-command.js';
	import { appearance } from '#lib/appearance.svelte.js';
	import SearchIcon from '@lucide/svelte/icons/search';
	import AppWindowIcon from '@lucide/svelte/icons/app-window';
	import BotIcon from '@lucide/svelte/icons/bot';
	import TimerIcon from '@lucide/svelte/icons/timer';
	import SettingsIcon from '@lucide/svelte/icons/settings';
	import MapIcon from '@lucide/svelte/icons/map';
	import MoonIcon from '@lucide/svelte/icons/moon';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import GlobeIcon from '@lucide/svelte/icons/globe';

	let { current }: { /** The place you are in (an id from PLACES). */ current: string } = $props();

	let q = $state('');
	let field: HTMLInputElement | undefined = $state();
	let highlighted = $state(0);
	let recentUses: RecentUse[] = $state([]);
	let hubList = $state(memo.hubs);

	onMount(() => {
		core.recentUses(8).then((r) => (recentUses = r), () => {});
		hubs.list().then((h) => (memo.hubs = hubList = h), () => {});
		// The field takes the keyboard only once the menu is open (360 ms):
		// otherwise Servo scrolls the bar while it grows. Keys typed before
		// are kept (see `keydown`).
		const t = setTimeout(() => field?.focus({ preventScroll: true }), 360);
		return () => clearTimeout(t);
	});

	function ago(ms: number): string {
		const m = Math.round((Date.now() - ms) / 60000);
		if (m < 2) return 'now';
		if (m < 60) return `${m} min`;
		const h = Math.round(m / 60);
		if (h < 24) return `${h} h`;
		return h < 48 ? 'yesterday' : `${Math.round(h / 24)} days`;
	}
	function left(end: number): string {
		const s = Math.max(0, Math.round((end - Date.now()) / 1000));
		const h = Math.floor(s / 3600);
		const mm = Math.floor((s % 3600) / 60);
		const ss = String(s % 60).padStart(2, '0');
		return h ? `${h}:${String(mm).padStart(2, '0')}:${ss} left` : `${mm}:${ss} left`;
	}

	const appName = (id: string) => memo.apps.find((a) => a.id === id)?.name ?? memo.natives.find((a) => a.id === id)?.name ?? id;
	const hub = (id: string) => hubList.find((h) => h.id === id);

	/** What is running: open apps (with what Pulse says about them), and threads at work. */
	const running = $derived.by((): MenuRow[] => {
		const rows: MenuRow[] = [];
		const views = windows.list.filter((w) => !w.home);
		const seen = new Set<string>();
		for (const w of views) {
			// A hub's Web pages: one row for its Web tab.
			if (w.app_id === WEB_PAGE_APP) {
				const key = `web|${w.hub ?? ''}`;
				if (seen.has(key)) continue;
				seen.add(key);
				const n = views.filter((v) => v.app_id === WEB_PAGE_APP && v.hub === w.hub).length;
				rows.push({
					id: `wh:${w.hub ?? ''}`,
					label: `${(w.hub && hub(w.hub)?.name) || 'Home'} › Web`,
					icon: GlobeIcon,
					right: n === 1 ? '1 page' : `${n} pages`
				});
				continue;
			}
			if (w.guest) {
				rows.push({ id: `w:${w.id}`, label: w.title || w.app_id || 'Untitled', icon: AppWindowIcon, right: 'open' });
				continue;
			}
			const key = `${w.app_id}|${w.hub ?? ''}|${w.open ?? ''}`;
			if (seen.has(key)) continue;
			seen.add(key);
			const live = (pulse.view?.live ?? []).find((e) => e.source.kind === 'app' && String(e.source.id) === w.app_id);
			const h = w.hub ? hub(w.hub) : undefined;
			rows.push({
				id: `w:${w.id}`,
				label: h ? `${h.name} › ${appName(w.app_id)}` : appName(w.app_id),
				icon: AppWindowIcon,
				live: live?.ends_at ? left(live.ends_at) : live?.playing ? 'playing' : undefined,
				right: w.floating ? 'floating' : live ? undefined : 'open'
			});
		}
		const n = session.running.length;
		if (n) rows.push({ id: 'threads', label: n === 1 ? '1 thread at work' : `${n} threads at work`, icon: BotIcon, live: 'working' });
		if (rows.length) rows[0].group = 'Running';
		return rows;
	});

	/** Where you were (the core keeps what you open, Home page). */
	const recent = $derived.by((): MenuRow[] => {
		const rows: MenuRow[] = [];
		for (const r of recentUses) {
			if (r.kind === 'hub') {
				const h = hub(r.id);
				if (!h) continue;
				const i = hubIcon(h.id, h.name);
				rows.push({ id: `h:${h.id}`, label: h.name, icon: i.icon, color: i.color, right: ago(r.at_ms) });
			} else if (r.kind === 'app') {
				if (!memo.apps.some((a) => a.id === r.id)) continue;
				rows.push({ id: `a:${r.id}`, label: appName(r.id), icon: AppWindowIcon, ref: `app:${r.id}`, right: ago(r.at_ms) });
			} else if (r.kind === 'tool') {
				const t = TOOLS.find((x) => x.id === r.id);
				if (t) rows.push({ id: `o:${t.id}`, label: t.label, icon: t.icon, right: ago(r.at_ms) });
			}
			if (rows.length >= 5) break;
		}
		if (rows.length) rows[0].group = 'Recent';
		return rows;
	});

	/** Everything you can reach, for the filter. */
	const everything = $derived.by((): MenuRow[] => [
		...PLACES.map((p) => ({ id: `p:${p.id}`, label: p.label, icon: p.icon, right: 'place' })),
		...hubList
			.filter((h) => !h.archived)
			.map((h) => {
				const i = hubIcon(h.id, h.name);
				return { id: `h:${h.id}`, label: h.name, icon: i.icon, color: i.color, right: 'hub' };
			}),
		...(breadcrumb.hub?.tabs ?? []).slice(1).map((t) => ({
			id: `t:${t.key}`,
			label: `${breadcrumb.hub?.name} › ${t.label}`,
			icon: LayersIcon,
			right: 'tab'
		})),
		...memo.apps.map((a) => ({ id: `a:${a.id}`, label: a.name, icon: AppWindowIcon, ref: `app:${a.id}`, right: 'app' })),
		...TOOLS.map((t) => ({ id: `o:${t.id}`, label: t.label, icon: t.icon, right: 'tool' })),
		{ id: 'threads', label: 'Threads', icon: BotIcon, right: 'with Hubio' }
	]);

	/** Menus of the bar, and lists of Super+K: they don't open from here. */
	const ELSEWHERE = ['do:machine', 'do:wifi', 'do:clipboard'];

	/** « timer 8 min pasta »: started from here too. */
	const timer = $derived(readTimer(q));

	const address = $derived(webAddress(q));

	const matches = $derived.by((): MenuRow[] => {
		const t = q.trim().toLowerCase();
		if (!t) return [];
		// Those that begin so come first.
		const begins = (l: MenuRow) => Number(l.label.toLowerCase().startsWith(t));
		const r = everything
			.filter((l) => l.label.toLowerCase().includes(t))
			.sort((a, b) => begins(b) - begins(a))
			.slice(0, 7);
		// A page of Settings, a place by another name, a change of look.
		const orders = findCommands(q, { theme: appearance.now.theme, calm: pulse.isCalm, reducedMotion: document.documentElement.classList.contains('hb-reduce-motion') })
			.filter((c) => !ELSEWHERE.includes(c.id) && !r.some((l) => l.id === `p:${c.id.slice(6)}` || l.label === c.title))
			.slice(0, 7 - r.length)
			.map((c) => ({ id: `do:${c.id}`, label: c.title, icon: c.id.startsWith('place:') ? AppWindowIcon : SettingsIcon, right: c.sub ?? '' }));
		r.push(...orders);
		if (timer) r.unshift({ id: 'timer', label: timer.title || 'Timer', icon: TimerIcon, right: `Start · ${lasting(timer.ms)}` });
		// An address: visited from here too.
		if (address) r.unshift({ id: 'visit', label: `Visit ${new URL(address).hostname}`, icon: GlobeIcon, right: 'Web' });
		// Nothing here: Hubio searches everywhere (or answers), with what was typed.
		r.push({ id: 'ask', label: `Search everywhere or ask Hubio: “${q.trim()}”`, icon: SearchIcon, key: 'Tab', group: r.length ? undefined : 'Nothing here' });
		return r;
	});

	const rows = $derived(q.trim() ? matches : [...running, ...recent]);
	$effect(() => {
		void q;
		highlighted = 0;
	});

	function go(id: string) {
		const [k, ...rest] = id.split(':');
		const v = rest.join(':');
		if (k === 'ask') {
			const text = q.trim();
			breadcrumb.pass();
			session.pendingAskText = text;
			session.openModal('search');
			return;
		}
		if (k === 'visit' && address) {
			breadcrumb.close();
			void windows.visitUrl(address);
			return;
		}
		if (k === 'timer' && timer) {
			const { title, ms } = timer;
			const typed = q;
			breadcrumb.close();
			void agenda
				.add({ kind: 'todo', title: title || 'Timer', at_ms: Date.now() + ms, timer: true })
				.catch(() => {
					session.pendingAskText = typed;
					session.openModal('search');
				});
			return;
		}
		if (k === 'do') {
			const goes = v.startsWith('place:') || v === 'do:folder' || v === 'do:text';
			if (v.startsWith('settings:')) breadcrumb.pass();
			else breadcrumb.close(!goes);
			void runCommand(v);
			return;
		}
		if (k === 'threads') {
			breadcrumb.pass();
			session.openThread();
			return;
		}
		if (k === 't') {
			breadcrumb.close(v === breadcrumb.hub?.tab);
			if (v !== breadcrumb.hub?.tab) breadcrumb.hub?.choose(v);
			return;
		}
		// The hub on screen, on another of its tabs: its overview.
		if (k === 'h' && breadcrumb.hub?.id === v && breadcrumb.hub.tab !== 'overview') {
			breadcrumb.close(false);
			breadcrumb.hub.choose('overview');
			return;
		}
		if (k === 'wh') {
			// A hub's Web tab: chosen in place if that hub is on screen.
			// No hub: Home's Web tab (lot W6).
			if (!v) {
				const here = page.route.id === '/web';
				breadcrumb.close(here);
				if (!here) goto(resolve('/web'));
			} else if (breadcrumb.hub?.id === v) {
				breadcrumb.close(breadcrumb.hub.tab === 'web');
				if (breadcrumb.hub.tab !== 'web') breadcrumb.hub.choose('web');
			} else {
				breadcrumb.close(false);
				goto(`${resolve('/hub')}?id=${encodeURIComponent(v)}&tab=web`);
			}
			return;
		}
		if (k === 'o' && v === 'settings') {
			breadcrumb.pass();
			session.openSettings();
			return;
		}
		// A Linux app has its own window: the compositor brings it in front.
		const guest = k === 'w' && windows.list.find((x) => String(x.id) === v && x.guest);
		if (guest) {
			breadcrumb.close();
			shell.focus(guest.id).catch(() => {});
			return;
		}
		// Going where you already are: the hidden app comes back, and what
		// lay over it goes.
		const target =
			k === 'h' ? `${resolve('/hub')}?id=${encodeURIComponent(v)}`
			: k === 'a' ? `${resolve('/app')}?id=${encodeURIComponent(v)}`
			: k === 'w' ? (() => {
					const w = windows.list.find((x) => String(x.id) === v);
					return w?.hub ? `${resolve('/hub')}?id=${encodeURIComponent(w.hub)}` : w ? `${resolve('/app')}?id=${encodeURIComponent(w.app_id)}` : null;
				})()
			: null;
		if (target && (location.hash === target || location.hash.startsWith(target + '&'))) {
			if (windows.visit) void windows.closeVisit();
			breadcrumb.close();
			return;
		}
		breadcrumb.close(false);
		if (target) goto(target);
		else if (k === 'p') goto(resolve(PLACES.find((p) => p.id === v)?.route ?? '/'));
		else if (k === 'o') {
			const t = TOOLS.find((x) => x.id === v);
			if (t?.route) goto(resolve(t.route));
		}
	}

	function system(what: 'settings' | 'calm') {
		if (what === 'settings') {
			breadcrumb.pass();
			session.openSettings();
		} else {
			breadcrumb.close();
			pulse.calm(!pulse.isCalm);
		}
	}

	function keydown(e: KeyboardEvent) {
		if (breadcrumb.menu !== -1) return;
		// Typed before the field has the keyboard (360 ms): nothing is lost.
		if (field && document.activeElement !== field && e.key.length === 1 && !e.ctrlKey && !e.altKey && !e.metaKey) {
			e.preventDefault();
			q += e.key;
			return;
		}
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
			if (r) go(r.id);
		} else if (e.key === 'Tab' && q.trim()) {
			e.preventDefault();
			go('ask');
		}
	}
</script>

<svelte:window onkeydown={keydown} />

<div class="go">
	<label class="search">
		<SearchIcon class="size-3.5" color={ink.faint} data-n="go-search" />
		<!-- The placeholder is drawn by the page: Servo selects an input's own
		     placeholder when it focuses it, and the highlight stays. -->
		<span class="field">
			<input bind:this={field} bind:value={q} aria-label="Go anywhere" autocomplete="off" spellcheck="false" />
			{#if !q}<span class="placeholder" aria-hidden="true">Go anywhere…</span>{/if}
		</span>
		{#if shortcutKey('anywhere')}<span class="hb-kbd">{shortcutKey('anywhere')}</span>{/if}
	</label>
	{#if !q.trim()}
		<div class="tiles">
			{#each PLACES as p, i (p.id)}
				{@const Icon = p.icon}
				<button class={['tile', p.id === current && 'current']} style:animation-delay="{110 + 28 * i}ms" onclick={() => go(`p:${p.id}`)}>
					<span class="ic"><Icon class="size-4" color={p.id === current ? ink.text : ink.muted} data-n="go-t-{i}" /></span>
					{p.label}
				</button>
			{/each}
		</div>
	{/if}
	<div class="rows">
		<MenuList {rows} {highlighted} delay={q.trim() ? 0 : 160} onchoose={(r) => go(r.id)} onhover={(i) => (highlighted = i)} />
	</div>
	<div class="foot">
		<button style:animation-delay="272ms" title="Everything Hubio knows" onclick={() => go('o:map')}>
			<MapIcon class="size-3.5" color={ink.muted} data-n="go-f-0" /> Map
		</button>
		<button style:animation-delay="300ms" onclick={() => system('settings')}>
			<SettingsIcon class="size-3.5" color={ink.muted} data-n="go-f-1" /> Settings
			{#if shortcutKey('settings')}<span class="hb-kbd">{shortcutKey('settings')}</span>{/if}
		</button>
		<button style:animation-delay="328ms" class={[pulse.isCalm && 'on']} onclick={() => system('calm')}>
			<MoonIcon class="size-3.5" color={pulse.isCalm ? ink.accent : ink.muted} data-n="go-f-2" /> {pulse.isCalm ? 'Calm is on' : 'Calm'}
		</button>
	</div>
</div>

<style>
	.go {
		width: 27.5rem;
	}
	.search {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		height: 2.25rem;
		padding: 0 0.625rem;
		margin-bottom: 0.25rem;
		border-radius: 0.5625rem;
		background: var(--hb-surface);
	}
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
	.tiles {
		display: grid;
		grid-template-columns: repeat(5, 1fr);
		gap: 0.375rem;
		padding: 0.25rem 0.25rem 0.375rem;
	}
	.tile {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.375rem;
		padding: 0.625rem 0.25rem 0.5rem;
		border: 0;
		border-radius: 0.625rem;
		background: none;
		color: var(--hb-text-2);
		font: inherit;
		font-size: var(--hb-text-xs);
		cursor: pointer;
		animation: tile-in var(--hb-motion-1) var(--hb-ease-out) both;
	}
	.tile:hover {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.tile.current {
		background: var(--hb-surface);
		color: var(--hb-text);
	}
	.tile .ic {
		display: grid;
		place-items: center;
		width: 1.875rem;
		height: 1.875rem;
		border-radius: 0.5625rem;
		background: var(--hb-surface-hover);
	}
	.rows {
		max-height: 22rem;
		overflow: hidden;
	}
	.foot {
		display: flex;
		gap: 0.25rem;
		margin-top: 0.375rem;
		padding: 0.375rem 0.125rem 0;
		border-top: 1px solid var(--hb-line-strong);
	}
	.foot button {
		flex: 1;
		display: flex;
		align-items: center;
		justify-content: center;
		gap: 0.375rem;
		height: 2rem;
		border: 0;
		border-radius: 0.5rem;
		background: none;
		color: var(--hb-text-2);
		font: inherit;
		font-size: var(--hb-text-xs);
		cursor: pointer;
		animation: tile-in var(--hb-motion-1) var(--hb-ease-out) both;
	}
	.foot button:hover {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.foot button.on {
		color: var(--hb-accent);
	}
	@keyframes tile-in {
		from {
			opacity: 0;
			transform: translateY(4px);
		}
		to {
			opacity: 1;
			transform: none;
		}
	}
	:global(html.hb-reduce-motion) .tile,
	:global(html.hb-reduce-motion) .foot button {
		animation-duration: 1ms;
		animation-delay: 0ms !important;
	}
</style>
