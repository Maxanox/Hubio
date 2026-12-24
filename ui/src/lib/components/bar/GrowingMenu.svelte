<script lang="ts">
	// A menu that grows from what was clicked in the bar (continuity of
	// shape, rule 4): it starts from the segment's or the logo's rectangle,
	// then takes its size under the bar with a slight overshoot (360 ms). It
	// closes in 160 ms, without overshoot. The content comes in late,
	// staggered (the items carry their animation-delay).
	//
	// The parent mounts it when the menu opens and unmounts it after
	// `closing` (180 ms), the time to shrink.
	import { onMount, type Snippet } from 'svelte';
	import { breadcrumb } from '#lib/breadcrumb.svelte.js';

	let {
		from,
		closing,
		radius = 8,
		children
	}: {
		/** The rectangle it starts from (the segment, the logo). */
		from: { x: number; y: number; width: number; height: number };
		/** It is closing (shrinks back towards where it started). */
		closing: boolean;
		/** The starting radius (that of what was clicked). */
		radius?: number;
		children: Snippet;
	} = $props();

	let body: HTMLElement | undefined = $state();
	let opened = $state(false);
	let width = $state(0);
	let height = $state(0);
	/** The window's width: a menu on the right opens towards the left. */
	let screen = $state(0);

	onMount(() => {
		// Two frames: the first sets the starting shape, the second starts
		// the transition to the content's size.
		let a = requestAnimationFrame(() => {
			a = requestAnimationFrame(() => (opened = true));
		});
		return () => cancelAnimationFrame(a);
	});
	$effect(() => {
		if (!body) return;
		const el = body;
		const measure = () => {
			width = el.offsetWidth;
			height = el.offsetHeight;
		};
		measure();
		// The filter changes the height: the shape follows.
		const observer = new ResizeObserver(measure);
		observer.observe(el);
		return () => observer.disconnect();
	});

	const grown = $derived(opened && !closing);
</script>

<svelte:window bind:innerWidth={screen} />

<div
	{@attach breadcrumb.over.place}
	class={['menu', grown && 'grown', closing && 'closing']}
	role="menu"
	tabindex="-1"
	style:left="{grown ? Math.max(8, Math.min(from.x, screen - width - 10)) : from.x}px"
	style:top={grown ? '2.75rem' : `${from.y}px`}
	style:width="{grown ? width : from.width}px"
	style:height="{grown ? height : closing ? 0 : from.height}px"
	style:border-radius="{grown ? 14 : radius}px"
>
	<div class="body" bind:this={body}>
		{@render children()}
	</div>
</div>

<style>
	.menu {
		--grow: cubic-bezier(0.3, 1.18, 0.5, 1);
		position: fixed;
		z-index: 40;
		overflow: hidden;
		background: var(--hb-menu);
		border: 1px solid var(--hb-line-strong);
		box-shadow: 0 24px 60px var(--hb-shadow);
		transition:
			width var(--hb-motion-2) var(--grow),
			height var(--hb-motion-2) var(--grow),
			top var(--hb-motion-2) var(--hb-ease-out),
			left var(--hb-motion-2) var(--grow),
			border-radius var(--hb-motion-2) var(--hb-ease-out),
			opacity var(--hb-motion-out) var(--hb-ease-out);
	}
	.menu.closing {
		opacity: 0;
		transition:
			width var(--hb-motion-out) var(--hb-ease-out),
			height var(--hb-motion-out) var(--hb-ease-out),
			top var(--hb-motion-out) var(--hb-ease-out),
			opacity var(--hb-motion-out) var(--hb-ease-out);
	}
	.body {
		position: absolute;
		top: 0;
		left: 0;
		padding: 0.375rem;
	}
</style>
