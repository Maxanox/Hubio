<script lang="ts">
	// Un thread lancé par Hubio, noté sous sa réponse : un trait coudé, le
	// titre du thread, puis son état (des points tant qu'il travaille). Un
	// clic l'ouvre.
	import type { Task } from '#lib';

	let {
		task,
		waiting = false,
		agent,
		onopen
	}: {
		task: Task;
		/** Le thread attend un accord. */
		waiting?: boolean;
		/** Le nom de l'agent, en infobulle. */
		agent?: string;
		onopen: (id: number) => void;
	} = $props();

	const vivant = $derived(task.state === 'running' || task.state === 'suspended');
	const attend = $derived(waiting || (task.state === 'suspended' && task.suspended === 'approval'));
	const etat = $derived(
		attend
			? 'attend ton accord'
			: task.state === 'done'
				? 'terminé'
				: task.state === 'failed'
					? 'échec'
					: task.state === 'cancelled'
						? 'arrêté'
						: task.suspended === 'paused'
							? 'en pause'
							: task.suspended === 'budget'
								? 'budget épuisé'
								: ''
	);
</script>

<button class={['note', attend && 'attend']} onclick={() => onopen(task.id)} title={agent ? `Ouvrir le thread (${agent})` : 'Ouvrir le thread'}>
	<span class="coude" aria-hidden="true"></span>
	<span class="titre">{task.description}</span>
	{#if attend}
		<span class="point" aria-hidden="true"></span>
	{:else if vivant && !task.suspended}
		<span class="hb-dots" aria-hidden="true"><i></i><i></i><i></i></span>
	{/if}
	{#if etat}<span class="etat">{etat}</span>{/if}
</button>

<style>
	.note {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		max-width: 100%;
		min-width: 0;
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
	/* Le trait coudé : il part de la réponse et mène au thread. */
	.coude {
		flex: none;
		width: 0.75rem;
		height: 0.625rem;
		margin: 0 0.125rem 0.5rem 0.25rem;
		border-left: 1.5px solid var(--hb-text-3);
		border-bottom: 1.5px solid var(--hb-text-3);
		border-bottom-left-radius: 0.5rem;
	}
	.titre {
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
	.point {
		flex: none;
		width: 0.4375rem;
		height: 0.4375rem;
		border-radius: 50%;
		background: var(--hb-warn);
	}
	.attend .etat {
		color: var(--hb-warn);
	}
</style>
