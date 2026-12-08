<script lang="ts">
	import { core, type Component, type Task } from '#lib';

	let { tasks, agents, onchange }: { tasks: Task[]; agents: Component[]; onchange: () => void } =
		$props();

	let description = $state('');
	let budget = $state(20);
	let agent = $state('');
	let error = $state('');

	// Choisit le premier agent dès que la liste arrive.
	$effect(() => {
		if (agent === '' && agents.length > 0) agent = agents[0].id;
	});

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
</script>

<section>
	<h2>Tâches</h2>
	<form onsubmit={create}>
		<input bind:value={description} placeholder="Ranger mes téléchargements" required />
		<input bind:value={budget} type="number" min="1" title="Budget d'actions" class="budget" />
		<select bind:value={agent}>
			<option value="">(sans agent)</option>
			{#each agents as a (a.id)}
				<option value={a.id}>{a.name}</option>
			{/each}
		</select>
		<button>Créer</button>
	</form>
	{#if error}<p class="error">{error}</p>{/if}
	<ul>
		{#each tasks as t (t.id)}
			<li>
				{#if t.state === 'running'}
					<button onclick={() => cancel(t)}>Arrêter</button>
				{/if}
				#{t.id} {t.description}{t.agent ? ` → ${t.agent}` : ''}
				<span class="state {t.state}">({t.used}/{t.budget}, {t.state})</span>
			</li>
		{/each}
	</ul>
</section>

<style>
	.budget {
		width: 4rem;
	}
	.error {
		color: #c33;
	}
	.state.done {
		color: #2a7;
	}
	.state.cancelled {
		color: #999;
	}
</style>
