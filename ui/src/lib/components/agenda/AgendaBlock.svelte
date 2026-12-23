<script lang="ts">
	// The agenda on the Home: what is late, today and next, and a line to add
	// something.
	import { session } from '#lib/session.svelte.js';
	import { agenda } from '#lib/agenda.svelte.js';
	import { sections, startOfDay } from '#lib/agenda.js';
	import AgendaRow from './AgendaRow.svelte';
	import QuickAdd from './QuickAdd.svelte';

	let { rows = 4, wide = false }: { rows?: number; wide?: boolean } = $props();

	const next = $derived(
		sections(agenda.items, session.now)
			.filter((s) => s.id !== 'done')
			.flatMap((s) => s.items)
			.slice(0, rows)
	);
</script>

{#if next.length === 0}
	<p class="empty">Nothing planned. Write what you don't want to forget.</p>
{:else}
	<ul>
		{#each next as i (i.id)}<AgendaRow item={i} plain day={startOfDay(session.now)} />{/each}
	</ul>
{/if}
<div class="add"><QuickAdd compact placeholder={wide ? 'Call mum tomorrow at 5pm…' : 'Add something…'} /></div>

<style>
	ul {
		margin: 0 -0.5rem;
		padding: 0;
		list-style: none;
	}
	.empty {
		margin: 0;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
	.add {
		margin-top: auto;
	}
</style>
