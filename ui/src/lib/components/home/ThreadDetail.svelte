<script lang="ts">
	// Le fil d'un thread, ouvert par-dessus l'accueil : ce que l'agent a fait,
	// les accords qu'il attend, et de quoi le mettre en pause ou l'arrêter.
	import { core, type PendingRequest, type Task } from '#lib';
	import AppIcon from './AppIcon.svelte';
	import TaskThread from '#lib/components/TaskThread.svelte';
	import Pending from '#lib/components/Pending.svelte';
	import XIcon from '@lucide/svelte/icons/x';
	import { ink } from '#lib/palette.js';

	let {
		task,
		pending,
		agentName,
		onclose,
		onchange
	}: {
		task: Task;
		pending: PendingRequest[];
		agentName: (id?: string) => string | undefined;
		onclose: () => void;
		onchange: () => void;
	} = $props();

	const vivant = $derived(task.state === 'running' || task.state === 'suspended');
	const demandes = $derived(pending.filter((p) => p.task === task.id));
	let erreur = $state('');

	async function agir(action: () => Promise<unknown>) {
		erreur = '';
		try {
			await action();
		} catch (e) {
			erreur = (e as Error).message;
		}
		onchange();
	}
</script>

<div class="voile hb-scrim-in" role="presentation" data-garde-conversation onclick={onclose}></div>
<aside class="panneau hb-panel-in" data-garde-conversation aria-label="Thread {task.id}">
	<header class="entete">
		<AppIcon id={task.agent ?? ''} kind="agent" size="sm" />
		<div class="min-w-0 flex-1">
			<p class="origine">{agentName(task.agent) ?? 'Sans agent'} · thread #{task.id}</p>
			<h2>{task.description}</h2>
		</div>
		<button class="fermer" onclick={onclose} aria-label="Fermer">
			<XIcon class="size-4" color={ink.muted} />
		</button>
	</header>

	<div class="flex flex-wrap gap-2">
		{#if vivant}
			{#if task.suspended === 'paused'}
				<button class="action" onclick={() => agir(() => core.resumeTask(task.id))}>Reprendre</button>
			{:else}
				<button class="action" onclick={() => agir(() => core.pauseTask(task.id))}>Mettre en pause</button>
			{/if}
			<button class="action danger" onclick={() => agir(() => core.cancelTask(task.id))}>Arrêter</button>
		{/if}
		{#if !vivant || task.suspended === 'paused'}
			<button
				class="action"
				title="Défaire les écritures de ce thread, de la plus récente à la plus ancienne"
				onclick={() => agir(() => core.undoTask(task.id))}>Annuler ses écritures</button
			>
		{/if}
	</div>
	{#if erreur}<p class="erreur">{erreur}</p>{/if}

	{#if demandes.length > 0}
		<Pending pending={demandes} {agentName} {onchange} />
	{/if}

	<div class="flex flex-col gap-3">
		<h3 class="titre">Fil</h3>
		<TaskThread task={task.id} />
	</div>
</aside>

<style>
	.voile {
		position: fixed;
		inset: 0;
		background: rgb(5 6 9 / 0.6);
		z-index: 25;
	}
	.panneau {
		position: fixed;
		top: 0;
		right: 0;
		bottom: 0;
		width: min(34rem, 100vw);
		z-index: 26;
		display: flex;
		flex-direction: column;
		gap: 1.25rem;
		padding: 1.5rem;
		overflow-y: auto;
		color: var(--hb-text);
		background: var(--hb-panel);
		border-left: 1px solid var(--hb-line-strong);
	}
	/* Le panneau défile : aucun bloc ne doit se tasser pour tenir dans la hauteur. */
	.panneau > :global(*) {
		flex: none;
	}
	.entete {
		display: flex;
		align-items: flex-start;
		gap: 0.75rem;
	}
	.entete h2 {
		font-size: 1.0625rem;
		font-weight: 600;
		line-height: 1.35;
		letter-spacing: -0.01em;
	}
	.origine {
		margin-bottom: 0.125rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.titre {
		font-size: var(--hb-text-xs);
		font-weight: 500;
		color: var(--hb-text-2);
	}
	.erreur {
		font-size: var(--hb-text-sm);
		color: var(--hb-danger);
	}
	.fermer {
		display: inline-flex;
		padding: 0.4rem;
		margin: -0.25rem -0.4rem 0 0;
		border-radius: var(--hb-radius-sm);
		cursor: pointer;
	}
	.fermer:hover {
		background: var(--hb-surface-hover);
	}
	.action {
		height: 1.875rem;
		padding: 0 0.75rem;
		border-radius: var(--hb-radius-sm);
		font-size: var(--hb-text-sm);
		font-weight: 500;
		border: 1px solid var(--hb-line-strong);
		color: var(--hb-text);
		cursor: pointer;
	}
	.action:hover {
		background: var(--hb-surface-hover);
	}
	.action.danger {
		border-color: transparent;
		background: var(--hb-danger-soft);
		color: var(--hb-danger);
	}
	.action.danger:hover {
		background: rgb(240 128 128 / 0.22);
	}
</style>
