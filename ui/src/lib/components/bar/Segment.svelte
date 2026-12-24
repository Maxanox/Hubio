<script lang="ts" module>
	/** What a breadcrumb segment shows: a label, an icon (Lucide component)
	 *  and, for a hub, its tint (tinted square like HubIcon). */
	export interface SegmentLabel {
		key: string;
		label: string;
		icon?: typeof import('@lucide/svelte/icons/layers').default;
		color?: string;
	}
	let count = 0;
</script>

<script lang="ts">
	// A breadcrumb segment. When its label changes (another hub or tab), it
	// rolls: the old one leaves upwards in 160 ms, the new one rises (rule 5:
	// only what changes moves); the width follows, with a slight overshoot
	// when growing, never when shrinking.
	import { untrack } from 'svelte';
	import { ink } from '#lib/palette.svelte.js';

	let {
		label,
		last,
		open,
		entering,
		onclick,
		onwheel
	}: {
		label: SegmentLabel;
		last: boolean;
		open: boolean;
		/** The segment just appeared (it slides into place). */
		entering: boolean;
		onclick: (e: MouseEvent) => void;
		onwheel: (direction: 1 | -1) => void;
	} = $props();

	interface Layer {
		id: number;
		l: SegmentLabel;
		leaving: boolean;
	}
	// Several identical SVGs on screen: each its own data-n (Servo).
	let n = 0;
	let layers: Layer[] = $state([{ id: n, l: untrack(() => label), leaving: false }]);
	const keyOf = (l: SegmentLabel) => `${l.key}|${l.label}|${l.color ?? ''}`;

	$effect.pre(() => {
		const l = label;
		const previous = layers[layers.length - 1];
		if (keyOf(l) === keyOf(previous.l)) return;
		const leaving = { ...previous, leaving: true };
		layers = [...layers.slice(0, -1), leaving, { id: ++n, l, leaving: false }];
		setTimeout(() => (layers = layers.filter((c) => c.id !== leaving.id)), 180);
	});

	// The width: that of the current label, measured on a hidden double, plus
	// a pixel, since the measure is rounded.
	let measured = $state(0);
	let before = 0;
	let shrinking = $state(false);
	$effect(() => {
		shrinking = measured < before;
		before = measured;
	});
	const uid = ++count;
	/** The hub's tint, as a light background (`rgb(…)` → `rgba(…, 0.16)`). */
	const tint = (c: string) => c.replace('rgb(', 'rgba(').replace(')', ', 0.16)');

	let lastWheel = 0;
	function wheel(e: WheelEvent) {
		e.preventDefault();
		const t = performance.now();
		// One step every 250 ms at most, like Dia between its Spaces.
		if (t - lastWheel < 250 || e.deltaY === 0) return;
		lastWheel = t;
		onwheel(e.deltaY > 0 ? 1 : -1);
	}
</script>

{#snippet text(l: SegmentLabel, k: number)}
	{#if l.icon}
		{@const Icon = l.icon}
		{#if l.color}
			<span class="tint" style:background={tint(l.color)}>
				<Icon class="size-3" color={l.color} strokeWidth={2} data-n="seg-{uid}-{k}" />
			</span>
		{:else}
			<Icon class="size-3.5" color={last ? ink.text : ink.muted} data-n="seg-{uid}-{k}" />
		{/if}
	{/if}
	<span class="word">{l.label}</span>
{/snippet}

<button
	class={['seg', last && 'last', open && 'open', entering && 'entering', shrinking && 'shrinking']}
	style:width={measured ? `${measured + 17}px` : undefined}
	aria-haspopup="menu"
	aria-expanded={open}
	{onclick}
	onwheel={wheel}
>
	<span class="double" aria-hidden="true" bind:offsetWidth={measured}>{@render text(label, -1)}</span>
	{#each layers as c (c.id)}
		<span class={['lab', c.leaving ? 'leaving' : c.id !== 0 && 'arriving']}>{@render text(c.l, c.id)}</span>
	{/each}
</button>

<style>
	.seg {
		--grow: cubic-bezier(0.3, 1.18, 0.5, 1);
		position: relative;
		display: inline-flex;
		align-items: center;
		flex: none;
		/* Little room (a long name, Pulse open): the word is cut short. */
		max-width: 100%;
		height: 1.75rem;
		padding: 0 0.5rem;
		border: 0;
		border-radius: 0.5rem;
		background: none;
		color: var(--hb-text-2);
		font: inherit;
		white-space: nowrap;
		overflow: hidden;
		cursor: pointer;
		transition:
			width var(--hb-motion-2) var(--grow),
			background-color var(--hb-motion-1) var(--hb-ease-out),
			color var(--hb-motion-1) var(--hb-ease-out);
	}
	.seg.shrinking {
		transition:
			width var(--hb-motion-2) var(--hb-ease-out),
			background-color var(--hb-motion-1) var(--hb-ease-out),
			color var(--hb-motion-1) var(--hb-ease-out);
	}
	.seg:hover {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.seg.last {
		color: var(--hb-text);
		font-weight: 500;
	}
	.seg.open {
		background: var(--hb-surface-strong);
		color: var(--hb-text);
	}
	.seg.entering {
		animation: seg-in var(--hb-motion-2) var(--hb-ease-out) both;
		animation-delay: 110ms;
	}
	@keyframes seg-in {
		from {
			opacity: 0;
			transform: translateX(-8px);
		}
		to {
			opacity: 1;
			transform: none;
		}
	}
	.double {
		position: absolute;
		visibility: hidden;
		display: inline-flex;
		align-items: center;
		gap: 0.375rem;
		white-space: nowrap;
	}
	.lab {
		position: absolute;
		left: 0.5rem;
		top: 0;
		max-width: calc(100% - 1rem);
		height: 1.75rem;
		display: inline-flex;
		align-items: center;
		gap: 0.375rem;
	}
	.lab.arriving {
		animation: roll-in var(--hb-motion-1) var(--hb-ease-out) both;
		animation-delay: 60ms;
	}
	.lab.leaving {
		animation: roll-out var(--hb-motion-out) var(--hb-ease-out) both;
	}
	@keyframes roll-in {
		from {
			transform: translateY(70%);
			opacity: 0;
		}
		to {
			transform: none;
			opacity: 1;
		}
	}
	@keyframes roll-out {
		to {
			transform: translateY(-70%);
			opacity: 0;
		}
	}
	.tint {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 1.125rem;
		height: 1.125rem;
		border-radius: 0.375rem;
		flex: none;
	}
	.word {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		line-height: 1.25rem;
	}
	:global(html.hb-reduce-motion) .lab.arriving,
	:global(html.hb-reduce-motion) .lab.leaving,
	:global(html.hb-reduce-motion) .seg.entering {
		animation-duration: 1ms;
		animation-delay: 0ms;
	}
</style>
