<script lang="ts">
	import { couleurIcone } from '#lib/servo-compat.js';
	import { core, type Component, type Task } from '#lib';
	import * as Card from '#lib/components/ui/card/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import * as NativeSelect from '#lib/components/ui/native-select/index.js';
	import ListTodoIcon from '@lucide/svelte/icons/list-todo';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import Undo2Icon from '@lucide/svelte/icons/undo-2';
	import SquareIcon from '@lucide/svelte/icons/square';
	import PauseIcon from '@lucide/svelte/icons/pause';
	import PlayIcon from '@lucide/svelte/icons/play';
	import PlusCircleIcon from '@lucide/svelte/icons/circle-plus';
	import BotIcon from '@lucide/svelte/icons/bot';
	import ScrollTextIcon from '@lucide/svelte/icons/scroll-text';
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
		approval: 'attend votre accord',
		paused: 'en pause',
		budget: 'budget épuisé'
	} as const;
	const stateVariant = {
		running: 'default',
		suspended: 'secondary',
		done: 'secondary',
		cancelled: 'outline',
		failed: 'destructive'
	} as const;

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

<Card.Root>
	<Card.Header>
		<Card.Title class="flex items-center gap-2"><ListTodoIcon class="size-4" /> Tâches</Card.Title>
		<Card.Description>Une tâche est toujours créée par vous, avec un budget d'actions.</Card.Description>
	</Card.Header>
	<Card.Content class="flex flex-col gap-4">
		<form onsubmit={create} class="flex flex-wrap items-center gap-2">
			<Input bind:value={description} placeholder="Ranger mes téléchargements" required class="min-w-48 flex-1" />
			<Input bind:value={budget} type="number" min="1" title="Budget d'actions" class="w-20" />
			<NativeSelect.Root bind:value={agent} title="Agent chargé de la tâche">
				<NativeSelect.Option value="">(sans agent)</NativeSelect.Option>
				{#each agents as a (a.id)}
					<NativeSelect.Option value={a.id}>{a.name}</NativeSelect.Option>
				{/each}
			</NativeSelect.Root>
			<Button type="submit"><PlusIcon /> Créer</Button>
		</form>
		{#if error}<p class="text-destructive text-sm">{error}</p>{/if}
		<ul class="flex flex-col gap-2">
			{#each tasks as t (t.id)}
				<li class="flex flex-col gap-2 rounded-md border px-3 py-2 text-sm">
					<div class="flex items-baseline gap-2">
						<span class="text-muted-foreground">#{t.id}</span>
						<span class="min-w-0 flex-1 break-words">{t.description}</span>
					</div>
					<div class="flex flex-wrap items-center gap-2">
						{#if t.agent}
							<span class="text-muted-foreground flex items-center gap-1 text-xs"><BotIcon class="size-3" color={couleurIcone('muted-foreground')} />{t.agent}</span>
						{/if}
						<Badge variant="outline" title="Actions consommées ou réservées / limite">{t.used}/{t.budget || '∞'}</Badge>
						<Badge variant={stateVariant[t.state]}>
							{t.suspended ? suspendLabel[t.suspended] : stateLabel[t.state]}
						</Badge>
						{#if t.labels?.private}
							<Badge variant="secondary" title="La tâche a touché des données privées : rien ne sort de la machine sans vous">privé</Badge>
						{/if}
						{#if t.labels?.untrusted}
							<Badge variant="destructive" title={'Contenu non fiable lu : ' + (t.untrusted_from ?? '?') + '. Les écritures demandent votre accord.'}>non fiable</Badge>
							{#if live(t)}
								<Button variant="ghost" size="sm" title="J'ai vérifié ce contenu : la tâche redevient fiable (audité)" onclick={() => lift(t)}>Lever</Button>
							{/if}
						{/if}
						<Button variant="ghost" size="sm" onclick={() => (open = open === t.id ? null : t.id)}><ScrollTextIcon /> Fil</Button>
						{#if t.plan}
							<Badge variant="outline" title={t.plan.summary}>plan {t.plan.used.filter(Boolean).length}/{t.plan.steps.length}</Badge>
						{/if}
						{#if !live(t) || t.suspended === 'paused'}
							<Button variant="ghost" size="sm" title="Défaire les écritures de cette tâche, de la plus récente à la plus ancienne" onclick={() => undo(t)}><Undo2Icon /> Annuler</Button>
						{/if}
						{#if live(t)}
							<div class="ml-auto flex gap-2">
								{#if t.suspended === 'budget'}
									<Button size="sm" onclick={() => extend(t)}><PlusCircleIcon /> Prolonger</Button>
								{/if}
								{#if t.suspended === 'paused'}
									<Button variant="outline" size="sm" onclick={() => togglePause(t)}><PlayIcon /> Reprendre</Button>
								{:else}
									<Button variant="outline" size="sm" onclick={() => togglePause(t)}><PauseIcon /> Pause</Button>
								{/if}
								<Button variant="destructive" size="sm" onclick={() => cancel(t)}><SquareIcon /> Arrêter</Button>
							</div>
						{/if}
					</div>
					{#if open === t.id}<TaskThread task={t.id} />{/if}
				</li>
			{/each}
		</ul>
	</Card.Content>
</Card.Root>
