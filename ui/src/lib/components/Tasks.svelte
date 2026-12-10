<script lang="ts">
	import { core, type Component, type Task } from '#lib';
	import { ink } from '#lib/palette.js';
	import AppIcon from '#lib/components/home/AppIcon.svelte';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import TaskThread from '#lib/components/TaskThread.svelte';

	let {
		tasks,
		agents,
		initial = '',
		onchange
	}: { tasks: Task[]; agents: Component[]; initial?: string; onchange: () => void } = $props();

	// svelte-ignore state_referenced_locally
	let description = $state(initial);
	let budget = $state(20);
	let agent = $state('');
	let error = $state('');
	/** La tâche dont le fil est ouvert. */
	let open = $state<number | null>(null);

	// Choisit le premier agent dès que la liste arrive.
	$effect(() => {
		if (agent === '' && agents.length > 0) agent = agents[0].id;
	});

	const stateLabel = {
		running: 'en cours',
		suspended: 'suspendue',
		done: 'terminée',
		cancelled: 'arrêtée',
		failed: 'en échec'
	} as const;
	const suspendLabel = {
		approval: 'attend ton accord',
		paused: 'en pause',
		budget: 'budget épuisé'
	} as const;
	const stateTone = {
		running: 'accent',
		suspended: '',
		done: '',
		cancelled: '',
		failed: 'danger'
	} as const;
	const agentName = (id?: string) => agents.find((a) => a.id === id)?.name ?? id;

	const live = (t: Task) => t.state === 'running' || t.state === 'suspended';

	async function create(event: SubmitEvent) {
		event.preventDefault();
		error = '';
		try {
			await core.createTask(description, budget, agent || undefined);
			description = '';
			onchange();
		} catch (e) {
			error = (e as Error).message;
		}
	}

	async function cancel(task: Task) {
		await core.cancelTask(task.id);
		onchange();
	}

	/** Défait les écritures de la tâche (arrêtée ou en pause). */
	async function undo(task: Task) {
		try {
			const done = await core.undoTask(task.id);
			error = done.length ? '' : 'Rien à annuler.';
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
		onchange();
	}

	/** Lève l'étiquette « non fiable » : acte explicite, journalisé et audité. */
	async function lift(task: Task) {
		await core.relabelTask(task.id, { untrusted: true }, "contenu vérifié par l'utilisateur depuis l'interface");
		onchange();
	}

	/** Prolonge la dimension épuisée : 10 actions, ou 10 minutes. */
	async function extend(task: Task) {
		const extra =
			task.exhausted === 'wall_ms'
				? { wall_ms: 600_000 }
				: task.exhausted === 'actions' || !task.exhausted
					? { actions: 10 }
					: { [task.exhausted]: task.limits[task.exhausted] };
		await core.extendBudget(task.id, extra);
		onchange();
	}

	async function togglePause(task: Task) {
		if (task.suspended === 'paused') await core.resumeTask(task.id);
		else await core.pauseTask(task.id);
		onchange();
	}
</script>

<section class="flex flex-col gap-3">
	<div>
		<h2 class="hb-heading">Tâches</h2>
		<p class="hb-hint">Une tâche est toujours créée par toi, avec un budget d'actions.</p>
	</div>

	<form onsubmit={create} class="nouvelle">
		<input
			class="hb-input description"
			bind:value={description}
			placeholder="Ranger mes téléchargements"
			aria-label="Description de la tâche"
			autocomplete="off"
			required
		/>
		<input class="hb-input budget" bind:value={budget} type="number" min="1" title="Budget d'actions" aria-label="Budget d'actions" />
		<select class="hb-input agent" bind:value={agent} title="Agent chargé de la tâche" aria-label="Agent">
			<option value="">(sans agent)</option>
			{#each agents as a (a.id)}
				<option value={a.id}>{a.name}</option>
			{/each}
		</select>
		<button type="submit" class="hb-btn primary creer">
			<PlusIcon class="size-3.5" color={ink.onLight} strokeWidth={2.25} /> Créer
		</button>
	</form>
	{#if error}<p class="hb-error">{error}</p>{/if}

	<ul class="flex flex-col">
		{#each tasks as t (t.id)}
			<li class="tache">
				<div class="flex items-center gap-2.5">
					<AppIcon id={t.agent ?? ''} kind="agent" size="sm" />
					<div class="min-w-0 flex-1">
						<span class="hb-row-title">{t.description}</span>
						<span class="hb-row-meta">
							#{t.id} · {agentName(t.agent) ?? 'sans agent'} ·
							<span title="Actions consommées ou réservées / limite">{t.used}/{t.budget || '∞'}</span>
						</span>
					</div>
					{#if t.plan}
						<span class="hb-chip" title={t.plan.summary}>plan {t.plan.used.filter(Boolean).length}/{t.plan.steps.length}</span>
					{/if}
					{#if t.labels?.private}
						<span class="hb-chip" title="La tâche a touché des données privées : rien ne sort de la machine sans toi">privé</span>
					{/if}
					{#if t.labels?.untrusted}
						<span class="hb-chip danger" title={'Contenu non fiable lu : ' + (t.untrusted_from ?? '?') + '. Les écritures demandent ton accord.'}>non fiable</span>
					{/if}
					<span class={['hb-chip', t.suspended === 'approval' || t.suspended === 'budget' ? 'warn' : stateTone[t.state]]}>
						{t.suspended ? suspendLabel[t.suspended] : stateLabel[t.state]}
					</span>
				</div>
				<div class="actions">
					<button class="hb-btn quiet" onclick={() => (open = open === t.id ? null : t.id)}>
						{open === t.id ? 'Masquer le fil' : 'Fil'}
					</button>
					{#if t.labels?.untrusted && live(t)}
						<button class="hb-btn quiet" title="J'ai vérifié ce contenu : la tâche redevient fiable (audité)" onclick={() => lift(t)}>Lever « non fiable »</button>
					{/if}
					{#if !live(t) || t.suspended === 'paused'}
						<button class="hb-btn quiet" title="Défaire les écritures de cette tâche, de la plus récente à la plus ancienne" onclick={() => undo(t)}>Annuler ses écritures</button>
					{/if}
					{#if live(t)}
						<span class="flex-1"></span>
						{#if t.suspended === 'budget'}
							<button class="hb-btn primary" onclick={() => extend(t)}>Prolonger</button>
						{/if}
						{#if t.suspended === 'paused'}
							<button class="hb-btn" onclick={() => togglePause(t)}>Reprendre</button>
						{:else}
							<button class="hb-btn" onclick={() => togglePause(t)}>Mettre en pause</button>
						{/if}
						<button class="hb-btn danger" onclick={() => cancel(t)}>Arrêter</button>
					{/if}
				</div>
				{#if open === t.id}<div class="fil"><TaskThread task={t.id} /></div>{/if}
			</li>
		{:else}
			<li class="hb-hint py-2">Aucune tâche pour l'instant.</li>
		{/each}
	</ul>
</section>

<style>
	.nouvelle {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
	}
	.description {
		flex: 1 1 14rem;
		width: auto;
	}
	.budget {
		flex: none;
		width: 4.5rem;
	}
	.agent {
		flex: none;
		width: 12rem;
	}
	.creer {
		height: 2.25rem;
	}
	.tache {
		display: flex;
		flex-direction: column;
		gap: 0.375rem;
		padding: 0.75rem 0 0.625rem;
		border-top: 1px solid var(--hb-line);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.25rem 0.5rem;
		/* Aligné sur le texte, après l'icône ; les boutons discrets débordent de leur marge. */
		margin-left: 1.625rem;
	}
	.fil {
		margin: 0.25rem 0 0.25rem 2.375rem;
	}
</style>
