<script lang="ts">
	// Au-dessus d'une réponse de Hubio : les threads dont l'activité l'a
	// réveillé (le cœur crée alors une tâche de réveil). Un seul thread : son
	// titre. Plusieurs : « 2 threads », et la liste au survol, chacun avec
	// son état.
	import type { Task } from '#lib';
	import { threadTitle } from '#lib/thread-list.js';

	let { threads, onopen }: { threads: Task[]; onopen: (id: number) => void } = $props();

	let survol = $state(false);
	const seul = $derived(threads.length === 1 ? threads[0] : undefined);
	const etat = (t: Task) =>
		t.state === 'done'
			? 'done'
			: t.state === 'failed'
				? 'failed'
				: t.state === 'cancelled'
					? 'stopped'
					: t.suspended === 'budget'
						? 'paused at its limit'
						: t.suspended === 'paused'
							? 'paused'
							: t.suspended === 'approval'
								? 'needs you'
								: 'running';
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="reveil" onmouseenter={() => (survol = true)} onmouseleave={() => (survol = false)}>
	<button
		class="note"
		onclick={() => (seul ? onopen(seul.id) : (survol = !survol))}
		onfocus={() => (survol = true)}
		onblur={() => (survol = false)}
		title={seul ? 'Open the thread' : undefined}
	>
		<span class="coude" aria-hidden="true"></span>
		<span class="titre">{seul ? seul.description : `${threads.length} threads`}</span>
	</button>
	{#if survol && threads.length > 0}
		<div class="carte hb-pop-in">
			{#each threads as t (t.id)}
				<button class="ligne" onmousedown={(e) => e.preventDefault()} onclick={() => onopen(t.id)}>
					<span class={['signe', t.state, t.suspended]} aria-hidden="true"></span>
					<span class="nom">{threadTitle(t)}</span>
					<span class="etat">{etat(t)}</span>
				</button>
			{/each}
		</div>
	{/if}
</div>

<style>
	.reveil {
		position: relative;
		align-self: flex-start;
		max-width: 100%;
	}
	.note {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		max-width: 100%;
		margin: 0;
		padding: 0.125rem 0.375rem 0.125rem 0;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		font-family: inherit;
		font-size: var(--hb-text-sm);
		line-height: 1.5;
		color: var(--hb-text-2);
		text-align: left;
		cursor: pointer;
		transition: color var(--hb-motion-1) var(--hb-ease-out);
	}
	.note:hover,
	.note:focus-visible {
		color: var(--hb-text);
		outline: none;
	}
	/* Le trait coudé : il vient du thread et descend vers la réponse. */
	.coude {
		flex: none;
		width: 0.75rem;
		height: 0.625rem;
		margin: 0.5rem 0.125rem 0 0.25rem;
		border-left: 1.5px solid var(--hb-text-3);
		border-top: 1.5px solid var(--hb-text-3);
		border-top-left-radius: 0.5rem;
	}
	.titre {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.carte {
		position: absolute;
		z-index: 5;
		top: 100%;
		left: 1rem;
		display: flex;
		flex-direction: column;
		min-width: 16rem;
		max-width: 26rem;
		padding: 0.25rem;
		border-radius: var(--hb-radius-md);
		background: var(--hb-menu);
		border: 1px solid var(--hb-line-strong);
		box-shadow: 0 0.75rem 2rem rgb(0 0 0 / 0.45);
		transform-origin: top left;
	}
	.ligne {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		margin: 0;
		padding: 0.375rem 0.5rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		font-family: inherit;
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
		text-align: left;
		cursor: pointer;
	}
	.ligne:hover {
		background: var(--hb-surface-hover);
	}
	.nom {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.etat {
		flex: none;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	/* L'état du thread : plein s'il est fini, ambre s'il t'attend, accent s'il travaille. */
	.signe {
		flex: none;
		width: 0.5rem;
		height: 0.5rem;
		border-radius: 50%;
		background: var(--hb-accent);
	}
	.signe.done {
		background: var(--hb-text-2);
	}
	.signe.failed,
	.signe.cancelled {
		background: var(--hb-danger);
	}
	.signe.approval,
	.signe.budget {
		background: var(--hb-warn);
	}
</style>
