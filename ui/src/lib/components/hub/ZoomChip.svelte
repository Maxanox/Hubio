<script lang="ts">
	// A page of the Web shown bigger or smaller than its own size: says so,
	// and a click gives its own size back. Ctrl + and Ctrl - change it.
	import { shell } from '#lib';
	import { shortcutKey } from '#lib/shortcuts.svelte.js';

	let { view, zoom }: { view: number; zoom: number } = $props();
	const key = $derived(shortcutKey('zoom_reset'));
</script>

{#if zoom !== 100}
	<button title="This site at its own size{key ? ` (${key})` : ''}" onclick={() => shell.zoom(view, 'reset').catch(() => {})}>
		{zoom}%
	</button>
{/if}

<style>
	button {
		flex: none;
		height: 1.375rem;
		padding: 0 0.3125rem;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-full, 999px);
		background: none;
		color: var(--hb-text-2);
		font: inherit;
		font-size: var(--hb-text-xs);
		font-variant-numeric: tabular-nums;
		cursor: pointer;
	}
	button:hover {
		background: var(--hb-surface-strong);
	}
</style>
