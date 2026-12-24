<script lang="ts">
	// Under the field the user clicked in a Web page, like a password manager:
	// what their profile puts there, and in the rest of the form
	// (docs/web.md). The home page draws it and the shell shows it over the
	// page, so the site cannot read it nor click in it; the page keeps the
	// keyboard (the shell passes Up, Down and Enter).
	import { onMount } from 'svelte';
	import { ink } from '#lib/palette.svelte.js';
	import { shell } from '#lib';
	import { count, type WebFormFiller } from '#lib/web-form.svelte.js';
	import IdCardIcon from '@lucide/svelte/icons/id-card';
	import TextCursorInputIcon from '@lucide/svelte/icons/text-cursor-input';
	import Undo2Icon from '@lucide/svelte/icons/undo-2';
	import WebForm from './WebForm.svelte';

	let {
		form,
		zone
	}: {
		form: WebFormFiller;
		/** Where the page is on screen, in CSS pixels of the home page. */
		zone: () => { x: number; y: number; width: number; height: number } | null;
	} = $props();

	const WIDTH = 304;
	const GAP = 6;
	const EDGE = 8;
	/** A click or Enter that was on its way to the page is not a choice. */
	const SETTLE_MS = 350;

	const popup = $derived(form.popup);
	/** Every field, with ticks and the choice for the site. */
	let details = $state(false);
	/** The line chosen with the keyboard; the pointer has its own look. */
	let line = $state(-1);
	let height = $state(0);
	/** When it reached the screen; Infinity: not yet. */
	let shownAt = Infinity;

	$effect(() => {
		// Another field, or closed: starts over.
		if (!popup) height = 0;
		details = false;
		line = -1;
		shownAt = Infinity;
	});

	const all = $derived(form.rows.length > 1);
	const only = $derived(popup?.item ? form.rows.find((r) => r.items.some((i) => i.i === popup.item?.i)) : undefined);
	const summary = $derived(form.rows.map((r) => r.value).join(' · '));
	const filled = $derived(!!popup?.back && !form.error);
	const full = $derived(!filled && (details || !popup?.item));

	interface Line {
		id: string;
		icon: typeof IdCardIcon;
		title: string;
		detail: string;
		run: () => void;
	}
	const lines: Line[] = $derived.by(() => {
		if (!popup || full) return [];
		if (filled) return [{ id: 'undo', icon: Undo2Icon, title: 'Undo', detail: 'Empty what was filled', run: undo }];
		const out: Line[] = [];
		if (all) out.push({ id: 'all', icon: IdCardIcon, title: `Fill ${count(form.rows.length, 'field')}`, detail: summary, run: () => form.fill() });
		const { item } = popup;
		if (item && only)
			out.push({ id: 'one', icon: TextCursorInputIcon, title: only.value, detail: all ? `Only ${only.label.toLowerCase()}` : only.label, run: () => form.fill({ only: item }) });
		return out;
	});

	async function undo() {
		await form.undo();
		if (!form.error) form.close();
	}
	async function never() {
		await form.setSite('never');
		if (!form.error) form.close();
	}

	const place = $derived.by(() => {
		const z = popup && zone();
		if (!z) return null;
		const width = Math.min(full ? WIDTH + 40 : WIDTH, z.width - 2 * EDGE);
		const at = popup.at;
		if (!at) return { x: z.x + (z.width - width) / 2, y: z.y + EDGE, width };
		// A page says where its fields are: kept inside the page's own place.
		const clamp = (v: number, low: number, high: number) => Math.max(low, Math.min(v, high));
		const x = clamp(z.x + at.x, z.x + EDGE, z.x + z.width - width - EDGE);
		const below = z.y + at.y + at.h + GAP;
		const above = z.y + at.y - GAP - height;
		const bottom = z.y + z.height - height - EDGE;
		const y = below <= bottom || above < z.y + EDGE ? below : above;
		return { x, y: clamp(y, z.y + EDGE, Math.max(bottom, z.y + EDGE)), width };
	});

	// The shell shows what is drawn here once it knows where.
	$effect(() => {
		const { view } = form;
		if (!popup || !place || !height || view === null) return;
		const p = { id: view, ...place, height, arrows: lines.length > 0 && popup.at?.tag !== 'textarea', enter: line >= 0 };
		// After this drawing, not before.
		const frame = requestAnimationFrame(() => {
			const of = form.popup;
			if (!of) return;
			shell
				.fieldPopup(p)
				.then(() => {
					if (form.popup === of && shownAt === Infinity) shownAt = Date.now();
				})
				.catch(() => {});
		});
		return () => cancelAnimationFrame(frame);
	});
	// Filled: Undo stays a moment, then the page is clear again.
	$effect(() => {
		if (!popup?.said || form.error) return;
		const t = setTimeout(() => form.close(), 6000);
		return () => clearTimeout(t);
	});
	$effect(() => {
		if (!popup) return;
		const first = setTimeout(() => form.follow(), 150);
		const t = setInterval(() => form.follow(), 600);
		return () => {
			clearTimeout(first);
			clearInterval(t);
		};
	});

	function key(k: 'up' | 'down' | 'enter') {
		if (k === 'enter') {
			if (settled()) lines[line]?.run();
		} else if (lines.length) line = line < 0 ? (k === 'down' ? 0 : lines.length - 1) : (line + (k === 'down' ? 1 : -1) + lines.length) % lines.length;
	}
	onMount(() => form.listen(key));

	const settled = () => Date.now() - shownAt > SETTLE_MS;
	function settle(e: MouseEvent) {
		if (settled()) return;
		e.stopPropagation();
		e.preventDefault();
	}
	/** Out of the sheet or the tab it belongs to: nothing clips it. */
	function toBody(node: HTMLElement) {
		document.body.appendChild(node);
		return { destroy: () => node.remove() };
	}
</script>

<svelte:window onresize={() => form.close()} />

{#if popup && place}
	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
	<div
		class="popup"
		use:toBody
		bind:offsetHeight={height}
		style:left="{Math.round(place.x)}px"
		style:top="{Math.round(place.y)}px"
		style:width="{Math.round(place.width)}px"
		onclickcapture={settle}
	>
		{#if full}
			<WebForm {form} plain />
		{:else}
			{#if filled && popup.said}
				<p class="said">Filled {count(popup.said, 'field')}. Check it, then send it yourself.</p>
			{/if}
			{#each lines as l, i (l.id)}
				<button class={['line', i === line && 'on']} disabled={form.busy} onclick={l.run}>
					<l.icon class="size-4" color={l.id === 'all' ? ink.accent : ink.muted} data-n="fp-{l.id}" />
					<span class="text">
						<span class="title">{l.title}</span>
						<span class="detail">{l.detail}</span>
					</span>
				</button>
			{/each}
			{#if form.error}<p class="said error">{form.error}</p>{/if}
			{#if !filled}
				<div class="foot">
					<button onclick={() => (details = true)}>More…</button>
					<span class="grow"></span>
					<button onclick={never}>Never on {form.match?.site}</button>
				</div>
			{/if}
		{/if}
	</div>
{/if}

<style>
	/* The shell rounds the corners (Popup::RADIUS, 12 px) and adds the
	   shadow: the background fills the whole rectangle. */
	.popup {
		--form-rows: 14rem;
		position: fixed;
		z-index: 90;
		box-sizing: border-box;
		padding: 0.3125rem;
		border: 1px solid var(--hb-line-strong);
		border-radius: 12px;
		background: var(--hb-menu);
		font-size: var(--hb-text-sm);
		line-height: 1.35;
		color: var(--hb-text-2);
		user-select: none;
	}
	.line {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		width: 100%;
		padding: 0.4375rem 0.5rem;
		border: 0;
		border-radius: 0.5rem;
		background: none;
		font: inherit;
		text-align: left;
		color: inherit;
		cursor: pointer;
	}
	.line:hover,
	.line.on {
		background: var(--hb-surface-strong);
	}
	.text {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-width: 0;
	}
	.title,
	.detail {
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
	}
	.title {
		font-weight: 500;
		color: var(--hb-text);
	}
	.detail {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.said {
		margin: 0;
		padding: 0.375rem 0.5rem 0.25rem;
		font-size: var(--hb-text-xs);
	}
	.error {
		color: var(--hb-danger);
	}
	.foot {
		display: flex;
		margin-top: 0.25rem;
		padding-top: 0.25rem;
		border-top: 1px solid var(--hb-line);
	}
	.grow {
		flex: 1;
	}
	.foot button {
		padding: 0.25rem 0.5rem;
		border: 0;
		border-radius: 0.375rem;
		background: none;
		font: inherit;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
		cursor: pointer;
	}
	.foot button:hover {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
</style>
