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

	let {
		from,
		closing,
		radius = 8,
		align = 'left',
		children
	}: {
		/** The rectangle it starts from (the segment, the logo). */
		from: { x: number; y: number; width: number; height: number };
		/** It is closing (shrinks back towards where it started). */
		closing: boolean;
		/** The starting radius (that of what was clicked). */
		radius?: number;
		/** The edge that stays put: right for what sits at the right of the bar. */
		align?: 'left' | 'right';
		children: Snippet;
	} = $props();

	let body: HTMLElement | undefined = $state();
	let opened = $state(false);
	let width = $state(0);
	let height = $state(0);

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

	const right = $derived(document.documentElement.clientWidth - from.x - from.width);
	const grown = $derived(opened && !closing);
</script>

<div
	class={['menu', align, grown && 'grown', closing && 'closing']}
	role="menu"
	tabindex="-1"
	style:left={align === 'left' ? `${from.x}px` : undefined}
	style:right={align === 'right' ? `${right}px` : undefined}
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
	.menu.right .body {
		left: auto;
		right: 0;
	}
</style>
