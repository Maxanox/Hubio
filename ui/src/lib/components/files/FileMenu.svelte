<script lang="ts" module>
	import type { Component } from 'svelte';
	export interface MenuEntry {
		label: string;
		icon: Component<Record<string, unknown>>;
		key?: string;
		danger?: boolean;
		/** A line above it. */
		apart?: boolean;
		run: () => void;
	}
</script>

<script lang="ts">
	// The menu under the pointer (right click): what can be done here, with
	// its key. Arrows and Enter work too.
	import { ink } from '#lib/palette.svelte.js';

	let { x, y, items, onclose }: { x: number; y: number; items: MenuEntry[]; onclose: () => void } = $props();

	let menu: HTMLElement | undefined = $state();
	let at = $state(-1);
	let place = $state({ x: 0, y: 0 });
	$effect(() => {
		if (!menu) return;
		// Whole on screen, whatever the corner.
		place = {
			x: Math.max(8, Math.min(x, window.innerWidth - menu.offsetWidth - 8)),
			y: Math.max(8, Math.min(y, window.innerHeight - menu.offsetHeight - 8))
		};
	});
	function choose(i: MenuEntry) {
		onclose();
		i.run();
	}
	function key(e: KeyboardEvent) {
		if (e.key === 'ArrowDown') at = (at + 1) % items.length;
		else if (e.key === 'ArrowUp') at = (at <= 0 ? items.length : at) - 1;
		else if (e.key === 'Enter' && at >= 0) choose(items[at]);
		else if (e.key !== 'Escape' && e.key !== 'Tab') return;
		else onclose();
		e.preventDefault();
		e.stopPropagation();
	}
	$effect(() => {
		const away = (e: MouseEvent) => {
			if (!menu?.contains(e.target as Node)) onclose();
		};
		window.addEventListener('mousedown', away, true);
		window.addEventListener('keydown', key, true);
		return () => {
			window.removeEventListener('mousedown', away, true);
			window.removeEventListener('keydown', key, true);
		};
	});
</script>

<div class="menu hb-pop-in" role="menu" tabindex="-1" bind:this={menu} style:left="{place.x}px" style:top="{place.y}px">
	{#each items as i, n (i.label)}
		{@const Icon = i.icon}
		{#if i.apart}<div class="apart"></div>{/if}
		<button role="menuitem" class={[at === n && 'at', i.danger && 'danger']} onmouseenter={() => (at = n)} onclick={() => choose(i)}>
			<Icon class="size-4" color={i.danger ? ink.danger : ink.muted} data-n="file-menu-{i.label}" />
			<span class="label">{i.label}</span>
			{#if i.key}<span class="key">{i.key}</span>{/if}
		</button>
	{/each}
</div>

<style>
	.menu {
		position: fixed;
		z-index: 60;
		min-width: 13rem;
		padding: 0.3125rem;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-md);
		background: var(--hb-menu);
		box-shadow: 0 0.75rem 2rem var(--hb-shadow);
	}
	button {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		width: 100%;
		height: 2rem;
		padding: 0 0.625rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-sm);
		text-align: left;
	}
	button.at {
		background: var(--hb-surface-hover);
	}
	button.danger {
		color: var(--hb-danger);
	}
	.label {
		flex: 1;
	}
	.key {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.apart {
		height: 1px;
		margin: 0.3125rem 0.375rem;
		background: var(--hb-line);
	}
</style>
