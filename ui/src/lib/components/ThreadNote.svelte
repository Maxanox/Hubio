<script lang="ts">
	// Un thread lancé par Hubio, noté sous sa réponse : un trait coudé, le
	// titre du thread, puis son état (des points tant qu'il travaille). Un
	// clic l'ouvre.
	import type { Task } from '#lib';
	import { threadTitle } from '#lib/thread-list.js';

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

	const live = $derived(task.state === 'running' || task.state === 'suspended');
	const awaiting = $derived(waiting || (task.state === 'suspended' && task.suspended === 'approval'));
	const question = $derived(task.questions?.some((q) => q.choice === undefined) ?? false);
	const doneCount = $derived(task.todo?.filter((t) => t.status === 'done').length ?? 0);
	const status = $derived(
		awaiting
			? question
				? 'needs your answer'
				: 'needs your approval'
			: task.state === 'done'
				? 'done'
				: task.state === 'failed'
					? 'failed'
					: task.state === 'cancelled'
						? 'stopped'
						: task.suspended === 'paused'
							? 'paused'
							: task.suspended === 'budget'
								? 'paused at its limit'
								: ''
	);
</script>

<button class={['note', awaiting && 'awaiting']} onclick={() => onopen(task.id)} title={agent ? `Open the thread (${agent})` : 'Open the thread'}>
	<span class="elbow" aria-hidden="true"></span>
	<span class="title">{threadTitle(task)}</span>
	{#if live && task.todo?.length}
		<!-- Un point par tâche du thread : faites, en cours (il sautille), à venir. -->
		<span class="tasks" title="{doneCount} of {task.todo.length} task(s)">
			{#each task.todo as t, i (i)}
				<i class={[t.status, t.status === 'in_progress' && !task.suspended && 'hb-hop']}></i>
			{/each}
		</span>
	{:else if live && !task.suspended}
		<span class="hb-dots" aria-hidden="true"><i></i><i></i><i></i></span>
	{/if}
	{#if awaiting}<span class="point" aria-hidden="true"></span>{/if}
	{#if status}<span class="status">{status}</span>{/if}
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
	.elbow {
		flex: none;
		width: 0.75rem;
		height: 0.625rem;
		margin: 0 0.125rem 0.5rem 0.25rem;
		border-left: 1.5px solid var(--hb-text-3);
		border-bottom: 1.5px solid var(--hb-text-3);
		border-bottom-left-radius: 0.5rem;
	}
	.title {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.status {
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
	.tasks {
		display: inline-flex;
		align-items: center;
		gap: 0.1875rem;
		flex: none;
		padding: 0.1875rem 0;
	}
	.tasks > i {
		width: 0.25rem;
		height: 0.25rem;
		border-radius: 50%;
		background: var(--hb-text-3);
		opacity: 0.45;
	}
	.tasks > i.done {
		opacity: 1;
		background: var(--hb-text-2);
	}
	.tasks > i.in_progress {
		opacity: 1;
		background: var(--hb-accent);
	}
	.awaiting .status {
		color: var(--hb-warn);
	}
</style>
