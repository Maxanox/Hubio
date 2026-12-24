<script lang="ts">
	// A chart an agent put in its answer (`<Chart>` of #lib/view.ts): amounts
	// only, drawn by the OS as in Tables (ui/theme/charts.js).
	import '../../../theme/charts.css';
	import { onMount } from 'svelte';
	import { appearance } from '#lib/appearance.svelte.js';
	import { chartData, type ChartData } from '#lib/chart-data.js';
	import type { Tag } from '#lib/view.js';

	interface Charts {
		themeChanged(): void;
		kindFor(chart: ChartData): string;
		drawChart(
			host: HTMLElement,
			chart: ChartData,
			how: { kind: string; hidden: string[]; toggle: (name: string) => void; width: number }
		): void;
	}

	let { chart }: { chart: Tag } = $props();
	const data = $derived(chartData(chart));

	let charts: Charts | undefined = $state.raw();
	let host: HTMLElement | undefined = $state();
	let width = $state(0);
	let hidden: string[] = $state([]);

	onMount(() => {
		// A plain script, shared with the apps: it puts itself on the window.
		void import('../../../theme/charts.js').then(() => (charts = (window as unknown as { charts: Charts }).charts));
	});
	const toggle = (name: string) => {
		if (hidden.includes(name)) hidden = hidden.filter((n) => n !== name);
		else if (data && hidden.length < data.series.length - 1) hidden = [...hidden, name];
	};
	$effect(() => {
		void appearance.theme;
		if (!charts || !host || !data || width < 80) return;
		charts.themeChanged();
		charts.drawChart(host, data, {
			kind: String(chart.attributes.kind ?? charts.kindFor(data)),
			hidden,
			toggle,
			width: Math.floor(width)
		});
	});
</script>

{#if data}
	<figure>
		{#if chart.attributes.title}<figcaption>{chart.attributes.title}</figcaption>{/if}
		<div class="room" bind:clientWidth={width}><div bind:this={host}></div></div>
	</figure>
{/if}

<style>
	figure {
		margin: 0;
		padding: 0.875rem 1rem 0.75rem;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-md);
		background: var(--hb-surface);
		min-width: 0;
	}
	figcaption {
		margin-bottom: 0.75rem;
		font-weight: 600;
		color: var(--hb-text);
	}
	.room {
		overflow: hidden;
	}
</style>
