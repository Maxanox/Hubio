<script lang="ts">
	// Words to find in the page of the Web in front (Ctrl+F). The shell looks
	// for them in the page and marks them there (engine/find.js); this is the
	// bar, drawn over the page's top right corner. The page stays usable: the
	// shell gives this part of the screen only to the home page.
	import { onMount, tick } from 'svelte';
	import { shell } from '#lib';
	import { session } from '#lib/session.svelte.js';
	import { windows } from '#lib/floating.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import SearchIcon from '@lucide/svelte/icons/search';
	import ChevronUpIcon from '@lucide/svelte/icons/chevron-up';
	import ChevronDownIcon from '@lucide/svelte/icons/chevron-down';
	import XIcon from '@lucide/svelte/icons/x';

	type Place = { x: number; y: number; width: number; height: number };

	/** The page searched, and where it is on screen. */
	let view: number | null = $state(null);
	let place: Place = $state({ x: 0, y: 0, width: 0, height: 0 });
	let words = $state('');
	/** How many there are, and the one shown; null before the answer. */
	let found = $state<{ count: number; at: number } | null>(null);
	let field: HTMLInputElement | undefined = $state();
	let bar: HTMLElement | undefined = $state();

	const WIDTH = 340;
	const HEIGHT = 44;
	const at = $derived({
		x: Math.round(Math.max(8, place.x + place.width - WIDTH - 20)),
		y: Math.round(place.y + 12)
	});

	/** The page in front: the visit, or the page or Web app shown. */
	const front = $derived(windows.visit?.id ?? windows.list.find((w) => w.focused && !w.home)?.id ?? null);
	/** Its address: another page, another search. */
	const address = $derived(
		windows.visit ? windows.visit.url : (windows.list.find((w) => w.id === view)?.web?.url ?? '')
	);

	let last = '';
	function look(go: '' | 'next' | 'prev' = '') {
		if (view === null) return;
		last = words;
		if (!words.trim()) found = null;
		shell.find(view, words, go).catch(() => {});
	}
	let timer: ReturnType<typeof setTimeout> | undefined;
	function typed() {
		clearTimeout(timer);
		timer = setTimeout(() => look(), words.length < 3 ? 220 : 90);
	}

	function close() {
		clearTimeout(timer);
		if (view === null) return;
		shell.find(view, '', 'close').catch(() => {});
		shell.findBar(null).catch(() => {});
		view = null;
		found = null;
	}

	async function open(asked: { view: number; words: string; place: Place } | null) {
		if (!asked) return close();
		if (session.modal || session.settingsModal) return;
		if (view !== null && view !== asked.view) close();
		const again = view !== null;
		view = asked.view;
		place = asked.place;
		if (asked.words) words = asked.words;
		await tick();
		field?.focus({ preventScroll: true });
		field?.select();
		if (!again || asked.words) look();
	}

	function answered(a: { view: number; count: number; at: number; place: Place }) {
		if (a.view !== view) return;
		place = a.place;
		found = a.count < 0 || !words.trim() ? null : { count: a.count, at: a.at };
	}

	function key(e: KeyboardEvent) {
		const go = e.key === 'Enter' ? (e.shiftKey ? 'prev' : 'next') : e.key === 'ArrowDown' ? 'next' : e.key === 'ArrowUp' ? 'prev' : null;
		if (e.key === 'Escape') close();
		else if (!go) return;
		else if (words !== last) {
			clearTimeout(timer);
			look();
		} else look(go);
		e.preventDefault();
		e.stopPropagation();
	}

	onMount(() => {
		const w = window as unknown as { __hubioFind?: typeof open; __hubioFound?: typeof answered };
		w.__hubioFind = open;
		w.__hubioFound = answered;
		return () => {
			delete w.__hubioFind;
			delete w.__hubioFound;
			shell.findBar(null).catch(() => {});
		};
	});

	// Where it is drawn, told to the shell.
	$effect(() => {
		if (view !== null && bar) shell.findBar({ ...at, width: WIDTH, height: HEIGHT }).catch(() => {});
	});
	// Something else is in front: the search is over.
	$effect(() => {
		if (view !== null && (session.modal || session.settingsModal || (front !== null && front !== view))) close();
	});
	// Its page went, or another came in its place.
	let searched = '';
	$effect(() => {
		const url = address.split('#')[0];
		if (view === null) searched = '';
		else if (searched && url && url !== searched) {
			found = null;
			const t = setTimeout(() => look(), 700);
			searched = url;
			return () => clearTimeout(t);
		} else searched = url;
	});

	const count = $derived(
		!found ? '' : found.count === 0 ? 'None' : `${found.at + 1} of ${found.count >= 1000 ? '1000+' : found.count}`
	);
</script>

<svelte:window onresize={() => view !== null && look()} />

{#if view !== null}
	<div bind:this={bar} class="bar" role="search" style:left="{at.x}px" style:top="{at.y}px" style:width="{WIDTH}px" style:height="{HEIGHT}px">
		<SearchIcon class="size-4" color={ink.faint} data-n="find-lens" />
		<!-- The placeholder is drawn by the page (Servo selects an input's own). -->
		<span class="wrap">
			<input
				bind:this={field}
				bind:value={words}
				oninput={typed}
				onkeydown={key}
				aria-label="Find in the page"
				autocomplete="off"
				spellcheck="false"
			/>
			{#if !words}<span class="placeholder" aria-hidden="true">Find in the page</span>{/if}
		</span>
		<span class={['count', found?.count === 0 && 'none']} aria-live="polite">{count}</span>
		<button title="Previous (Shift+Enter)" aria-label="Previous" disabled={!found?.count} onclick={() => look('prev')}>
			<ChevronUpIcon class="size-4" color={found?.count ? ink.muted : ink.faint} data-n="find-up" />
		</button>
		<button title="Next (Enter)" aria-label="Next" disabled={!found?.count} onclick={() => look('next')}>
			<ChevronDownIcon class="size-4" color={found?.count ? ink.muted : ink.faint} data-n="find-down" />
		</button>
		<button title="Close (Esc)" aria-label="Close" onclick={close}>
			<XIcon class="size-4" color={ink.muted} data-n="find-close" />
		</button>
	</div>
{/if}

<style>
	.bar {
		position: fixed;
		z-index: 80;
		display: flex;
		align-items: center;
		gap: 0.375rem;
		box-sizing: border-box;
		padding: 0 0.375rem 0 0.75rem;
		border: 1px solid var(--hb-line-strong);
		border-radius: var(--hb-radius-md);
		background: var(--hb-menu);
		color: var(--hb-text);
		font-size: var(--hb-text-sm);
	}
	.wrap {
		position: relative;
		flex: 1;
		min-width: 0;
	}
	input {
		width: 100%;
		border: 0;
		outline: none;
		background: none;
		color: inherit;
		font: inherit;
	}
	.placeholder {
		position: absolute;
		inset: 0;
		display: flex;
		align-items: center;
		color: var(--hb-text-3);
		pointer-events: none;
	}
	.count {
		flex: none;
		color: var(--hb-text-3);
		font-size: var(--hb-text-xs);
		font-variant-numeric: tabular-nums;
	}
	.count.none {
		color: var(--hb-text-2);
	}
	button {
		display: grid;
		place-items: center;
		flex: none;
		width: 1.75rem;
		height: 1.75rem;
		border: 0;
		border-radius: 0.5rem;
		background: none;
		cursor: pointer;
	}
	button:hover:not(:disabled) {
		background: var(--hb-surface-strong);
	}
	button:disabled {
		cursor: default;
	}
</style>
