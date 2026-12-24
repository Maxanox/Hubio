<script lang="ts">
	// La liste de tâches qu'un agent publie (outil todo_write) : où il en
	// est d'un travail long. Trois états : à faire (cercle en pointillé), en
	// cours (anneau qui tourne), fait (coché, titre barré). Une conversation
	// peut en avoir plusieurs, chacune avec son titre (#lib/todo-lists.ts).
	import type { TodoList } from '#lib/agent-events.js';
	import { doneCount as countDone } from '#lib/todo-lists.js';

	let {
		list,
		/** Picked up from an earlier reply. */
		resumed = false,
		/** Une carte restée dans l'historique : plus rien n'y tourne. */
		frozen = false
	}: { list: TodoList; resumed?: boolean; frozen?: boolean } = $props();

	const items = $derived(list.items);
	const doneCount = $derived(countDone(list));
	/** Left unfinished: a later reply can go on with it. */
	const paused = $derived(frozen && doneCount < items.length);

	/** A long list folds to its first lines; it starts open. */
	const FOLDED = 5;
	let folded = $state(false);
	const foldable = $derived(items.length > FOLDED + 2);
	const shown = $derived(foldable && folded ? items.slice(0, FOLDED) : items);
</script>

<section class="todo" data-list={list.id} aria-label="{list.title ?? 'Agent tasks'}: {doneCount} of {items.length} done">
	{#if list.title || resumed || paused}
		<header>
			<span class="name">{list.title ?? 'Tasks'}</span>
			{#if paused}<span class="state">Paused</span>{:else if resumed && !frozen}<span class="state">Picked up again</span>{/if}
			<span class="count">{doneCount}/{items.length}</span>
		</header>
	{/if}
	<ul>
		{#each shown as item, i (i)}
			<li class={item.status}>
				{#if item.status === 'done'}
					<span class="mark done" aria-hidden="true">
						<svg viewBox="0 0 12 12" data-n="todo-{list.id}-{i}"><path d="M3 6.2 5.2 8.4 9 4.2" /></svg>
					</span>
				{:else if item.status === 'in_progress'}
					<span class={['mark', 'ongoing', frozen ? 'still' : 'hb-spin']} aria-hidden="true"></span>
				{:else}
					<span class="mark" aria-hidden="true"></span>
				{/if}
				<span class="title">{item.title}</span>
			</li>
		{/each}
	</ul>
	{#if foldable}
		<button class="fold" aria-expanded={!folded} onclick={() => (folded = !folded)}>{folded ? `Show all ${items.length}` : 'Show less'}</button>
	{/if}
</section>

<style>
	.todo {
		align-self: stretch;
		padding: 0.625rem 0.875rem;
		border-radius: var(--hb-radius-md);
		background: var(--hb-surface);
		border: 1px solid var(--hb-line);
	}
	header {
		display: flex;
		align-items: baseline;
		gap: 0.5rem;
		margin-bottom: 0.5rem;
		font-size: var(--hb-text-sm);
		line-height: 1.45;
	}
	.name {
		flex: 1;
		min-width: 0;
		font-weight: 500;
		color: var(--hb-text);
	}
	.state,
	.count {
		flex: none;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.count {
		font-variant-numeric: tabular-nums;
	}
	.fold {
		margin: 0.5rem 0 0 1.5rem;
		padding: 0;
		border: 0;
		background: none;
		font-family: inherit;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
		cursor: pointer;
		transition: color var(--hb-motion-1) var(--hb-ease-out);
	}
	.fold:hover,
	.fold:focus-visible {
		color: var(--hb-text);
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: 0.375rem;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		align-items: flex-start;
		gap: 0.625rem;
		font-size: var(--hb-text-sm);
		line-height: 1.45;
		color: var(--hb-text);
		transition: color var(--hb-motion-2) var(--hb-ease-out);
	}
	li.pending {
		color: var(--hb-text-2);
	}
	li.done {
		color: var(--hb-text-3);
	}
	li.done .title {
		text-decoration: line-through;
	}
	.title {
		min-width: 0;
	}
	.mark {
		flex: none;
		width: 0.875rem;
		height: 0.875rem;
		margin-top: 0.1875rem;
		border-radius: 50%;
		border: 1.5px dotted var(--hb-text-3);
	}
	.mark.ongoing {
		border-style: solid;
		border-color: var(--hb-accent);
		border-right-color: transparent;
	}
	/* Left where it was: no longer the accent of something under way. */
	.mark.still {
		border-color: var(--hb-text-3);
		border-right-color: transparent;
	}
	.mark.done {
		display: grid;
		place-items: center;
		border: 0;
		background: var(--hb-text-3);
	}
	.mark svg {
		width: 0.625rem;
		height: 0.625rem;
		fill: none;
		stroke: var(--hb-bg);
		stroke-width: 1.75;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
</style>
