<script lang="ts" module>
	let count = 0;
</script>

<script lang="ts">
	// Folds the side column of a page (#lib/fold.svelte.ts).
	import type { Fold } from '#lib/fold.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import PanelLeftIcon from '@lucide/svelte/icons/panel-left';
	import PanelRightIcon from '@lucide/svelte/icons/panel-right';

	let { fold, side, what, keys = false }: { fold: Fold; side: 'left' | 'right'; what: string; keys?: boolean } = $props();
	const Icon = $derived(side === 'left' ? PanelLeftIcon : PanelRightIcon);
	const words = $derived(`${fold.on ? 'Show' : 'Hide'} ${what}`);
	const n = ++count;
</script>

<button class={[!fold.on && 'on']} title={words + (keys ? ' (Ctrl+Shift+L)' : '')} aria-label={words} aria-pressed={!fold.on} onclick={fold.toggle}>
	<Icon class="size-4" color={fold.on ? ink.faint : ink.muted} data-n="fold-{n}" />
</button>

<style>
	button {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 1.75rem;
		height: 1.75rem;
		padding: 0;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		cursor: pointer;
	}
	button:hover {
		background: var(--hb-surface-hover);
	}
</style>
