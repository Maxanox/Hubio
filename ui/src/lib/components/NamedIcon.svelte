<script lang="ts" module>
	let count = 0;
</script>

<script lang="ts">
	// An icon named by data, Lucide or Phosphor (#lib/icon.ts). Its place is
	// kept while the drawing arrives. Colours are written in the SVG: Servo
	// draws it outside the page's cascade.
	import { drawing, type Drawing, type IconWeight } from '#lib/icon.js';

	let {
		name,
		weight = 'regular',
		size = 20,
		color = 'currentColor',
		second
	}: {
		name: string;
		weight?: IconWeight;
		size?: number;
		color?: string;
		/** The inside of a Lucide icon, or the pale layer of a duotone one. */
		second?: string;
	} = $props();

	const n = ++count;
	let found = $state.raw<Drawing | null>(null);
	$effect(() => {
		let here = true;
		drawing(name, weight).then((d) => here && (found = d));
		return () => (here = false);
	});
	const inner = $derived.by(() => {
		if (!found) return '';
		const own = found.inner.replaceAll('currentColor', color);
		return found.phosphor && second ? own.replace('opacity="0.2"', `fill="${second}"`) : own;
	});
</script>

{#if found}
	<svg
		width={size}
		height={size}
		viewBox="0 0 {found.box} {found.box}"
		fill={found.phosphor ? color : (second ?? 'none')}
		stroke={found.phosphor ? undefined : color}
		stroke-width={found.phosphor ? undefined : 2}
		stroke-linecap="round"
		stroke-linejoin="round"
		aria-hidden="true"
		data-n="named-{n}">{@html inner}</svg
	>
{:else}
	<span style="display: inline-block; width: {size}px; height: {size}px"></span>
{/if}
