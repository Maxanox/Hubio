<script lang="ts" module>
	/** The page last in front in each hub's Web tab, to bring back on return. */
	const lastPage: Record<string, number> = {};
	/** Focus mode (sidebar hidden), kept while Hubio runs. */
	let focusMode = false;
</script>

<script lang="ts">
	// A hub's Web tab (docs/web.md): the hub's Web pages, Dia-style. On the
	// left a 232 px sidebar (New tab, then the pages); on the right the page
	// on screen, drawn by the shell in the "stage" this component declares.
	// The site shows in Pulse at rest (its domain comes from the shell,
	// never from the page).
	//
	// Focus mode (Ctrl+S): the sidebar hides and the page takes the whole
	// width. Resting the pointer on the left edge for 150 ms brings the
	// sidebar back over the page (the shell draws the home page over that
	// part, see `shell.overlay`); it folds 250 ms after the pointer leaves.
	import { onMount, tick, untrack } from 'svelte';
	import { core, shell, WEB_PAGE_APP, type WindowInfo } from '#lib';
	import { adresseWeb, urlRecherche, MOTEURS, type Moteur } from '#lib/components/modal/recherche.js';
	import { pulse } from '#lib/pulse.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { touche } from '#lib/raccourcis.svelte.js';
	import { ink } from '#lib/palette.js';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import XIcon from '@lucide/svelte/icons/x';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import ArrowRightIcon from '@lucide/svelte/icons/arrow-right';
	import RotateCwIcon from '@lucide/svelte/icons/rotate-cw';
	import PanelLeftIcon from '@lucide/svelte/icons/panel-left';
	import GlobeIcon from '@lucide/svelte/icons/globe';

	let {
		hubId,
		hubName,
		stage = $bindable()
	}: {
		hubId: string;
		hubName: string;
		/** Where the page on screen is drawn (the parent declares it to the shell). */
		stage?: HTMLElement;
	} = $props();

	let windows: WindowInfo[] = $state([]);
	const pages = $derived(windows.filter((w) => w.app_id === WEB_PAGE_APP && w.hub === hubId));
	const front = $derived(pages.find((w) => w.focused));
	/** The page shown: the one in front, or the last one (behind a menu or Hubio). */
	const current = $derived(front ?? pages.find((w) => w.id === lastPage[hubId]));

	let engine = $state<Moteur>('duckduckgo');
	let field: HTMLInputElement | undefined = $state();
	let text = $state('');
	/** The field is open: a new tab, or (`editing`) another address for the page. */
	let typing = $state(false);
	let editing = $state(false);
	let error = $state('');
	let focus = $state(focusMode);
	let peek = $state(false);
	let sidebar: HTMLElement | undefined = $state();

	async function refresh() {
		try {
			const w = (await shell.windows()).windows;
			if (JSON.stringify(w) !== JSON.stringify(windows)) windows = w;
		} catch {
			// Outside the shell: no pages.
		}
	}

	onMount(() => {
		core.getSettings().then(
			(s) => {
				const m = s.interface?.web_search;
				if (m && m in MOTEURS) engine = m as Moteur;
			},
			() => {}
		);
		refresh().then(() => {
			// Back to the Web tab: its page comes back in front.
			const p = untrack(() => current ?? pages[pages.length - 1]);
			if (p && !p.focused) shell.focus(p.id).catch(() => {});
			if (!untrack(() => pages.length)) openField(false);
		});
		const poll = setInterval(refresh, 700);
		const w = window as unknown as { __hubioWebSidebar?: () => void };
		w.__hubioWebSidebar = toggleFocus;
		return () => {
			clearInterval(poll);
			delete w.__hubioWebSidebar;
			shell.overlay(null).catch(() => {});
			pulse.site = null;
		};
	});

	$effect(() => {
		if (front) lastPage[hubId] = front.id;
	});

	// The site in Pulse at rest: the page on screen's domain, said by the shell.
	$effect(() => {
		const p = current?.web;
		const site = p?.site ?? p?.host;
		pulse.site = p
			? {
					// Until a page shows, only the host asked for, and no lock.
					site: site ?? p.pending_host ?? '…',
					title: site ? (p.title ?? '') : '',
					secure: !!site,
					loading: p.loading,
					onclick: () => openField(true)
				}
			: null;
	});

	function initial(w: WindowInfo): string {
		const s = w.web?.site ?? w.web?.pending_host ?? w.title;
		return (s?.[0] ?? '?').toUpperCase();
	}
	/** A stable tint per site (the favicon is not read in W1). */
	function tint(w: WindowInfo): string {
		const s = w.web?.site ?? w.web?.pending_host ?? w.title ?? '';
		let h = 0;
		for (const c of s) h = (h * 31 + c.charCodeAt(0)) % 360;
		return `hsl(${h} 55% 46%)`;
	}
	function label(w: WindowInfo): string {
		return w.web?.title || w.web?.host || w.web?.pending_host || w.title;
	}

	async function openField(edit: boolean) {
		editing = edit && !!current;
		text = editing ? (current?.web?.url ?? '') : '';
		error = '';
		typing = true;
		if (focus) peekNow(true);
		await tick();
		field?.focus({ preventScroll: true });
		if (editing) field?.select();
	}
	function closeField() {
		typing = false;
		editing = false;
		text = '';
		error = '';
		// The keyboard goes back to the page.
		if (current) shell.focus(current.id).catch(() => {});
		sidebarLeave();
	}

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		const t = text.trim();
		if (!t) return;
		const url = adresseWeb(t) ?? urlRecherche(engine, t);
		try {
			if (editing && current) {
				await shell.pageLoad(current.id, url);
				await shell.focus(current.id);
			} else {
				const id = await shell.pageOpen(url, hubId);
				lastPage[hubId] = id;
				core.noteUse('hub', hubId).catch(() => {});
			}
			typing = false;
			editing = false;
			text = '';
			sidebarLeave();
			await refresh();
		} catch (err) {
			error = (err as Error).message;
		}
	}

	async function choose(w: WindowInfo) {
		typing = false;
		lastPage[hubId] = w.id;
		await shell.focus(w.id).catch(() => {});
		refresh();
	}

	async function close(w: WindowInfo) {
		const i = pages.findIndex((p) => p.id === w.id);
		const next = w.id === current?.id ? (pages[i + 1] ?? pages[i - 1]) : undefined;
		await shell.close(w.id).catch(() => {});
		if (next) await shell.focus(next.id).catch(() => {});
		else if (w.id === current?.id) {
			delete lastPage[hubId];
			openField(false);
		}
		refresh();
	}

	function nav(action: 'back' | 'forward' | 'reload') {
		if (current) shell.pageNav(current.id, action).catch(() => {});
	}

	// ---- Focus mode ---------------------------------------------------------
	function toggleFocus() {
		focus = focusMode = !focus;
		peek = false;
	}

	/** The left edge in focus mode, or the sidebar over the page when it peeks. */
	function declareOverlay() {
		if (!focus || !stage) {
			shell.overlay(null).catch(() => {});
			return;
		}
		const r = stage.getBoundingClientRect();
		const width = peek && sidebar ? sidebar.getBoundingClientRect().width : 6;
		shell.overlay({ x: r.x, y: r.y, width, height: r.height }).catch(() => {});
	}
	$effect(() => {
		void focus;
		void peek;
		void stage;
		// After the layout (and the sidebar's slide) settles.
		const t = setTimeout(declareOverlay, peek ? 0 : 260);
		declareOverlay();
		return () => clearTimeout(t);
	});
	$effect(() => {
		const onResize = () => declareOverlay();
		window.addEventListener('resize', onResize);
		return () => window.removeEventListener('resize', onResize);
	});

	let enterTimer: ReturnType<typeof setTimeout> | undefined;
	let leaveTimer: ReturnType<typeof setTimeout> | undefined;
	function edgeEnter() {
		clearTimeout(leaveTimer);
		// The pointer rests: the timer is not restarted by each move.
		if (enterTimer !== undefined) return;
		enterTimer = setTimeout(() => peekNow(true), 150);
	}
	function edgeLeave() {
		clearTimeout(enterTimer);
		enterTimer = undefined;
	}
	function peekNow(on: boolean) {
		clearTimeout(enterTimer);
		enterTimer = undefined;
		clearTimeout(leaveTimer);
		peek = on;
	}
	function sidebarLeave() {
		// Crossed the edge onto the page: no peek.
		clearTimeout(enterTimer);
		enterTimer = undefined;
		if (!focus || typing) return;
		clearTimeout(leaveTimer);
		leaveTimer = setTimeout(() => (peek = false), 250);
	}
	function sidebarEnter() {
		clearTimeout(leaveTimer);
	}
	// The pointer left the home page for the page: the shell says so
	// (Servo fires no mouseleave there).
	$effect(() => {
		const w = window as unknown as { __hubioPointerLeft?: () => void };
		w.__hubioPointerLeft = sidebarLeave;
		return () => {
			delete w.__hubioPointerLeft;
		};
	});

	function keydown(e: KeyboardEvent) {
		if (session.modal || session.modalReglages) return;
		const key = e.key.toLowerCase();
		// Ctrl+S here, when the home page has the keyboard (over a page, the
		// shell takes it and calls __hubioWebSidebar).
		if (e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey && key === 's') {
			e.preventDefault();
			toggleFocus();
		} else if (e.key === 'Escape' && typing) {
			e.preventDefault();
			closeField();
		}
	}
</script>

<svelte:window onkeydown={keydown} />

<div class={['web', focus && 'focus', peek && 'peek']}>
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<aside class="side" bind:this={sidebar} onmouseenter={sidebarEnter} onmouseleave={sidebarLeave}>
		<div class="top">
			<button class="ic" title="Back" aria-label="Back" disabled={!current?.web?.can_go_back} onclick={() => nav('back')}>
				<ArrowLeftIcon class="size-3.5" color={current?.web?.can_go_back ? ink.muted : ink.faint} data-n="web-back" />
			</button>
			<button class="ic" title="Forward" aria-label="Forward" disabled={!current?.web?.can_go_forward} onclick={() => nav('forward')}>
				<ArrowRightIcon class="size-3.5" color={current?.web?.can_go_forward ? ink.muted : ink.faint} data-n="web-fwd" />
			</button>
			<button class="ic" title="Reload" aria-label="Reload" disabled={!current} onclick={() => nav('reload')}>
				<RotateCwIcon class={['size-3.5', current?.web?.loading && 'spin']} color={current ? ink.muted : ink.faint} data-n="web-reload" />
			</button>
			<span class="grow"></span>
			<button class="ic" title="Focus ({touche('web_sidebar') || 'Ctrl S'})" aria-label="Hide the sidebar" onclick={toggleFocus}>
				<PanelLeftIcon class="size-3.5" color={ink.muted} data-n="web-panel" />
			</button>
		</div>

		{#if typing}
			<form class="field" onsubmit={submit}>
				<GlobeIcon class="size-3.5" color={ink.faint} data-n="web-field" />
				<!-- The placeholder is drawn by the page (Servo selects an input's own). -->
				<span class="wrap">
					<input bind:this={field} bind:value={text} aria-label="Address or search" autocomplete="off" spellcheck="false" onblur={() => !text.trim() && pages.length && closeField()} />
					{#if !text}<span class="placeholder" aria-hidden="true">Search or type an address</span>{/if}
				</span>
			</form>
			{#if error}<p class="error">{error}</p>{/if}
		{:else}
			<button class="row new" onclick={() => openField(false)}>
				<PlusIcon class="size-3.5" color={ink.muted} data-n="web-new" />
				<span class="name">New tab</span>
			</button>
		{/if}

		<div class="pages">
			{#each pages as w, i (w.id)}
				<div class={['row', 'page', w.id === current?.id && 'current']} style:animation-delay="{110 + 28 * Math.min(i, 10)}ms">
					<button class="pick" onclick={() => choose(w)} title={w.web?.url || w.web?.pending_url || ''}>
						<span class="fav" style:background={tint(w)}>{initial(w)}</span>
						<span class="name">{label(w)}</span>
					</button>
					<button class="x" title="Close" aria-label="Close {label(w)}" onclick={() => close(w)}>
						<XIcon class="size-3" color={ink.muted} data-n="web-x-{w.id}" />
					</button>
				</div>
			{/each}
		</div>
		<p class="foot">Pages here belong to “{hubName}”. They are forgotten when closed.</p>
	</aside>

	<div class="stage" bind:this={stage}>
		{#if !current}
			<div class="empty">
				<p class="hb-heading">The Web, in “{hubName}”</p>
				<p class="hb-hint">Type an address or a search on the left. Pages open here, as tabs of this hub.</p>
			</div>
		{/if}
		{#if focus && !peek}
			<!-- svelte-ignore a11y_no_static_element_interactions -->
			<div class="edge" onmousemove={edgeEnter} onmouseleave={edgeLeave}></div>
		{/if}
	</div>
</div>

<style>
	.web {
		--side: 232px;
		position: relative;
		display: flex;
		height: 100%;
		min-height: 0;
	}
	.side {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
		flex: none;
		width: var(--side);
		padding: 0.5rem 0.5rem 0.75rem;
		background: var(--hb-bg);
		border-right: 1px solid var(--hb-line);
		overflow: hidden;
		transition:
			margin-left var(--hb-motion-2) var(--hb-ease-out),
			transform var(--hb-motion-2) cubic-bezier(0.3, 1.18, 0.5, 1),
			box-shadow var(--hb-motion-2) var(--hb-ease-out);
	}
	/* Focus mode: the sidebar slides out, the page takes the width. */
	.web.focus .side {
		margin-left: calc(-1 * var(--side));
	}
	/* It comes back over the page (the shell draws this part of the home
	   page above the page). */
	.web.focus.peek .side {
		position: absolute;
		left: 0;
		top: 0;
		bottom: 0;
		z-index: 3;
		margin-left: 0;
		box-shadow: 12px 0 40px rgb(0 0 0 / 0.5);
		animation: side-in var(--hb-motion-2) var(--hb-ease-out) both;
	}
	@keyframes side-in {
		from {
			transform: translateX(-24px);
			opacity: 0;
		}
		to {
			transform: none;
			opacity: 1;
		}
	}
	.top {
		display: flex;
		align-items: center;
		gap: 0.125rem;
		height: 1.875rem;
	}
	.grow {
		flex: 1;
	}
	.ic {
		display: grid;
		place-items: center;
		width: 1.75rem;
		height: 1.75rem;
		border: 0;
		border-radius: 0.4375rem;
		background: none;
		cursor: pointer;
	}
	.ic:hover:not(:disabled) {
		background: var(--hb-surface-hover);
	}
	.ic:disabled {
		cursor: default;
	}
	.ic :global(.spin) {
		animation: spin 900ms linear infinite;
	}
	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}
	.field {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		height: 2.125rem;
		padding: 0 0.625rem;
		border-radius: 0.5625rem;
		background: var(--hb-surface);
		border: 1px solid var(--hb-accent);
	}
	.wrap {
		position: relative;
		flex: 1;
		min-width: 0;
		display: flex;
	}
	.wrap input {
		flex: 1;
		min-width: 0;
		border: 0;
		outline: 0;
		background: none;
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-sm);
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
	.error {
		margin: 0;
		padding: 0 0.625rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-danger);
	}
	.pages {
		display: flex;
		flex-direction: column;
		gap: 0.125rem;
		min-height: 0;
		overflow: auto;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		width: 100%;
		min-height: 2.125rem;
		border-radius: 0.5625rem;
		color: var(--hb-text-2);
		font-size: var(--hb-text-sm);
	}
	.row.new {
		padding: 0 0.625rem;
		border: 0;
		background: none;
		font: inherit;
		font-size: var(--hb-text-sm);
		text-align: left;
		cursor: pointer;
	}
	.row.new:hover,
	.row.page:hover {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.row.page {
		animation: row-in var(--hb-motion-1) var(--hb-ease-out) both;
	}
	.row.page.current {
		background: var(--hb-surface-strong);
		color: var(--hb-text);
	}
	@keyframes row-in {
		from {
			opacity: 0;
			transform: translateY(4px);
		}
		to {
			opacity: 1;
			transform: none;
		}
	}
	.pick {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		flex: 1;
		min-width: 0;
		height: 2.125rem;
		padding: 0 0 0 0.5rem;
		border: 0;
		background: none;
		color: inherit;
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.fav {
		display: grid;
		place-items: center;
		flex: none;
		width: 1.125rem;
		height: 1.125rem;
		border-radius: 0.3125rem;
		color: rgb(255 255 255);
		font-size: 0.625rem;
		font-weight: 600;
	}
	.name {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.x {
		display: grid;
		place-items: center;
		flex: none;
		width: 1.5rem;
		height: 1.5rem;
		margin-right: 0.25rem;
		border: 0;
		border-radius: 0.375rem;
		background: none;
		opacity: 0;
		cursor: pointer;
	}
	.row.page:hover .x,
	.row.page.current .x {
		opacity: 1;
	}
	.x:hover {
		background: var(--hb-surface-hover);
	}
	.foot {
		margin: auto 0 0;
		padding: 0.5rem 0.625rem 0;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.stage {
		position: relative;
		flex: 1;
		min-width: 0;
	}
	.empty {
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 0.5rem;
		height: 100%;
		text-align: center;
	}
	.edge {
		position: absolute;
		left: 0;
		top: 0;
		bottom: 0;
		width: 6px;
	}
	:global(html.hb-reduce-motion) .side,
	:global(html.hb-reduce-motion) .row.page {
		transition-duration: 1ms;
		animation-duration: 1ms;
		animation-delay: 0ms;
	}
</style>
