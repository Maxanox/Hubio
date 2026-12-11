<script lang="ts">
	// La liste de tâches qu'un agent publie (outil todo_write) : où il en
	// est d'un travail long. Trois états : à faire (cercle en pointillé), en
	// cours (anneau qui tourne), fait (coché, titre barré).
	import type { TodoItem } from '#lib';

	let {
		items,
		/** Une carte restée dans l'historique : plus rien n'y tourne. */
		frozen = false
	}: { items: TodoItem[]; frozen?: boolean } = $props();

	const faites = $derived(items.filter((i) => i.status === 'done').length);
</script>

<section class="todo" aria-label="Tâches de l'agent : {faites} sur {items.length} faites">
	<ul>
		{#each items as item, i (i)}
			<li class={item.status}>
				{#if item.status === 'done'}
					<span class="marque faite" aria-hidden="true">
						<svg viewBox="0 0 12 12" data-n="todo-{i}"><path d="M3 6.2 5.2 8.4 9 4.2" /></svg>
					</span>
				{:else if item.status === 'in_progress'}
					<span class={['marque', 'cours', !frozen && 'hb-spin']} aria-hidden="true"></span>
				{:else}
					<span class="marque" aria-hidden="true"></span>
				{/if}
				<span class="titre">{item.title}</span>
			</li>
		{/each}
	</ul>
</section>

<style>
	.todo {
		align-self: stretch;
		padding: 0.625rem 0.875rem;
		border-radius: var(--hb-radius-md);
		background: var(--hb-surface);
		border: 1px solid var(--hb-line);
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
	li.done .titre {
		text-decoration: line-through;
	}
	.titre {
		min-width: 0;
	}
	.marque {
		flex: none;
		width: 0.875rem;
		height: 0.875rem;
		margin-top: 0.1875rem;
		border-radius: 50%;
		border: 1.5px dotted var(--hb-text-3);
	}
	.marque.cours {
		border-style: solid;
		border-color: var(--hb-accent);
		border-right-color: transparent;
	}
	.marque.faite {
		display: grid;
		place-items: center;
		border: 0;
		background: var(--hb-text-3);
	}
	.marque svg {
		width: 0.625rem;
		height: 0.625rem;
		fill: none;
		stroke: var(--hb-bg);
		stroke-width: 1.75;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
</style>
