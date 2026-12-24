<script lang="ts">
	// A widget draft in its three sizes, one under the other, as on the Home.
	// The shell loads this page out of sight when an agent checks a widget
	// (`widget_check`), takes its picture, and drops it. What the page
	// measures goes to the agent too: a model that does not see pictures
	// still learns that a text is cut.
	import { onMount, tick } from 'svelte';
	import { core, shell } from '#lib';
	import type { PreviewCard } from '#lib/hubs.js';
	import { appearance } from '#lib/appearance.svelte.js';
	import { params } from '#lib/navigation.js';
	import { iconColors } from '#lib/servo-compat.js';
	import Widget from '#lib/components/widget/Widget.svelte';
	import { measure } from '#lib/components/widget/measure.js';

	iconColors('foreground');
	appearance.tells = false;

	const SIZES = [
		{ size: 'S', width: 370, narrow: 290, height: 185 },
		{ size: 'M', width: 760, narrow: 600, height: 185 },
		{ size: 'L', width: 760, narrow: 600, height: 385 }
	] as const;

	let card: PreviewCard | null = $state(null);
	let narrow = $state(false);
	const boxes: Partial<Record<'S' | 'M' | 'L', HTMLElement>> = $state({});

	const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));
	/** Drawn, with its fonts. */
	async function settled() {
		await tick();
		await wait(60);
		await Promise.race([document.fonts?.ready ?? wait(0), wait(1500)]);
		await wait(60);
	}
	const measured = () => SIZES.flatMap(({ size }) => (boxes[size] ? measure(boxes[size], size) : []));

	onMount(() => {
		const id = params().get('id') ?? '';
		draw(id).catch((e) => {
			console.error('widget draft', e);
			core.widgetDrawn(id).catch(() => {});
		});
	});

	async function draw(id: string) {
		const [draft] = await Promise.all([core.widgetDraft(id), appearance.load().catch(() => {})]);
		if (!draft.card) return;
		card = draft.card;
		await settled();
		const facts = measured();
		// The widths of a small screen, then back for the picture.
		narrow = true;
		await settled();
		// What is already said at the usual width is not said again.
		const what = (f: string) => f.split(' (needs')[0].replace(/"[^"]*"|\d+/g, (m) => (m[0] === '"' ? m : '#'));
		const known = new Set(facts.map(what));
		for (const f of measured()) {
			if (!known.has(what(f))) facts.push(f.replace(/^(\w)/, '$1 on a small screen'));
		}
		narrow = false;
		await settled();
		await core.widgetDrawn(id, facts);
		await shell.draftReady(id);
	}
</script>

<div class="sheet">
	{#if card}
		{#each SIZES as s (s.size)}
			<div class="block" bind:this={boxes[s.size]} style="width: {narrow ? s.narrow : s.width}px; height: {s.height}px">
				<Widget {card} label="Widget" size={s.size} updated={Date.now()} openable={false} onopen={() => {}} />
			</div>
		{/each}
	{/if}
</div>

<style>
	.sheet {
		display: flex;
		flex-direction: column;
		gap: 16px;
		height: 100vh;
		padding: 16px;
		box-sizing: border-box;
		overflow: hidden;
	}
	/* As a block of the Home. */
	.block {
		display: flex;
		flex: none;
		border-radius: 1rem;
		background: var(--hb-panel);
		overflow: hidden;
	}
</style>
