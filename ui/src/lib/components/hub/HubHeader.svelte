<script lang="ts">
	// The top of a hub's overview: whose place this is, and what one does
	// most often here. A click on the name or the description rewrites it.
	import type { Snippet } from 'svelte';
	import type { Hub } from '#lib/hubs.js';
	import { ink } from '#lib/palette.svelte.js';
	import HubIcon from './HubIcon.svelte';
	import HubioMark from '../home/HubioMark.svelte';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import LayoutGridIcon from '@lucide/svelte/icons/layout-grid';

	let {
		hub,
		facts,
		arranging,
		onask,
		onadd,
		onarrange,
		onchange,
		children
	}: {
		hub: Hub;
		/** What is in it, in a few words, when it has no description. */
		facts: string;
		arranging: boolean;
		onask: () => void;
		onadd: () => void;
		onarrange: () => void;
		onchange: (change: { name?: string; description?: string }) => Promise<unknown>;
		/** Under the header (the tools to arrange). */
		children?: Snippet;
	} = $props();

	let editing = $state<'name' | 'description' | null>(null);
	let draft = $state('');
	const focus = (el: HTMLInputElement) => {
		el.focus({ preventScroll: true });
		el.select();
	};
	function edit(what: 'name' | 'description') {
		draft = hub[what];
		editing = what;
	}
	function keep() {
		const what = editing;
		if (!what) return;
		editing = null;
		const text = draft.trim();
		if (text === hub[what] || (what === 'name' && !text)) return;
		void onchange({ [what]: text });
	}
	function key(e: KeyboardEvent) {
		if (e.key === 'Enter') keep();
		else if (e.key === 'Escape') editing = null;
		else return;
		e.preventDefault();
		e.stopPropagation();
	}
</script>

<header class="hub">
	{#key hub.name}<HubIcon id={hub.id} name={hub.name} />{/key}
	<div class="about">
		{#if editing === 'name'}
			<input class="hb-input name" bind:value={draft} {@attach focus} onkeydown={key} onblur={keep} maxlength="80" aria-label="Name of the hub" />
		{:else}
			<h1><button class="hb-title" title="Rename" onclick={() => edit('name')}>{hub.name}</button></h1>
		{/if}
		{#if editing === 'description'}
			<input class="hb-input" bind:value={draft} {@attach focus} onkeydown={key} onblur={keep} maxlength="300" aria-label="What this hub is for" />
		{:else}
			<button class="words" title="Say what this hub is for" onclick={() => edit('description')}>{hub.description || facts}</button>
		{/if}
	</div>
	<div class="acts">
		<button class="hb-btn quiet" class:on={arranging} onclick={onarrange}>
			<LayoutGridIcon class="size-3.5" color={ink.muted} data-n="hub-arrange" /> {arranging ? 'Done' : 'Arrange'}
		</button>
		<button class="hb-btn" onclick={onadd}><PlusIcon class="size-3.5" color={ink.muted} data-n="hub-add" /> Add</button>
		<button class="hb-btn ask" onclick={onask}><HubioMark size="sm" /> Ask Hubio</button>
	</div>
</header>
{@render children?.()}

<style>
	.hub {
		display: flex;
		align-items: center;
		gap: 0.875rem;
		margin-bottom: 1.25rem;
	}
	.about {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		align-items: flex-start;
	}
	h1 {
		margin: 0;
		max-width: 100%;
	}
	.about button {
		display: block;
		/* The negative margin is out of the box around it. */
		max-width: calc(100% + 0.375rem);
		padding: 0 0.375rem;
		margin-left: -0.375rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		font-family: inherit;
		text-align: left;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		cursor: text;
	}
	.about button:hover {
		background: var(--hb-surface-hover);
	}
	.words {
		font-size: var(--hb-text-sm);
		line-height: 1.6;
		color: var(--hb-text-2);
	}
	.about input {
		width: min(30rem, 100%);
		height: 1.75rem;
		margin-left: -0.375rem;
		padding: 0 0.375rem;
	}
	.about input.name {
		height: 2.125rem;
		font-size: 1.25rem;
		font-weight: 600;
	}
	.acts {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}
</style>
