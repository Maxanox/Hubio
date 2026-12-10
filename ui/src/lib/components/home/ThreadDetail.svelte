<script lang="ts">
	// Le fil d'un thread, ouvert par-dessus l'accueil : ce que l'agent a fait,
	// les accords qu'il attend, et de quoi le mettre en pause ou l'arrêter.
	import { core, type PendingRequest, type Task } from '#lib';
	import AppIcon from './AppIcon.svelte';
	import TaskThread from '#lib/components/TaskThread.svelte';
	import Pending from '#lib/components/Pending.svelte';
	import XIcon from '@lucide/svelte/icons/x';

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

<div class="voile" role="presentation" onclick={onclose}></div>
<aside class="panneau" aria-label="Thread {task.id}">
	<header class="flex items-start gap-3">
		<AppIcon id={task.agent ?? ''} kind="agent" size="sm" />
		<div class="min-w-0 flex-1">
			<p class="text-xs text-white/50">Thread #{task.id} · {agentName(task.agent) ?? 'sans agent'}</p>
			<h2 class="font-medium">{task.description}</h2>
		</div>
		<button class="fermer" onclick={onclose} aria-label="Fermer">
			<XIcon class="size-4" color="rgb(230, 230, 240)" />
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
	{#if erreur}<p class="text-sm text-red-300">{erreur}</p>{/if}

	{#if demandes.length > 0}
		<Pending pending={demandes} {onchange} />
	{/if}

	<div class="flex flex-col gap-2">
		<h3 class="text-xs font-semibold tracking-wider text-white/55 uppercase">Fil</h3>
		<TaskThread task={task.id} />
	</div>
</aside>

<style>
	.voile {
		position: fixed;
		inset: 0;
		background: rgb(0 0 0 / 0.45);
		z-index: 10;
	}
	.panneau {
		position: fixed;
		top: 0;
		right: 0;
		bottom: 0;
		width: min(34rem, 100vw);
		z-index: 11;
		display: flex;
		flex-direction: column;
		gap: 1rem;
		padding: 1.25rem;
		overflow-y: auto;
		color: rgb(255 255 255);
		background: rgb(18 18 30);
		border-left: 1px solid rgb(255 255 255 / 0.1);
		box-shadow: -20px 0 50px rgb(0 0 0 / 0.4);
	}
	.fermer {
		display: inline-flex;
		padding: 0.4rem;
		border-radius: 0.5rem;
		cursor: pointer;
	}
	.fermer:hover {
		background: rgb(255 255 255 / 0.1);
	}
	.action {
		height: 2rem;
		padding: 0 0.8rem;
		border-radius: 0.6rem;
		font-size: 0.8125rem;
		background: rgb(255 255 255 / 0.1);
		border: 1px solid rgb(255 255 255 / 0.12);
		color: rgb(255 255 255);
		cursor: pointer;
	}
	.action:hover {
		background: rgb(255 255 255 / 0.16);
	}
	.action.danger {
		background: rgb(239 68 68 / 0.25);
		border-color: rgb(239 68 68 / 0.4);
	}
</style>
