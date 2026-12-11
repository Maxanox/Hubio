<script lang="ts">
	import TodoCard from './TodoCard.svelte';
	import ChoiceCard from './ChoiceCard.svelte';
	// Le fil d'une tâche : le protocole d’événements des agents (agent-events.ts), lu par
	// `task_stream` et replié par `applyEvent`. Relu chaque seconde tant que
	// la tâche n'est pas finie.
	import { core, newThread, applyEvent, type HubioEvent, type Thread } from '#lib';

	let { task }: { task: number } = $props();

	let thread: Thread = $state(newThread());
	let error = $state('');

	const toolLabel = {
		done: 'fait',
		error: 'erreur',
		denied: 'refusé',
		indeterminate: 'résultat inconnu'
	} as const;

	function describe(e: HubioEvent): string {
		switch (e.type) {
			case 'run_started':
				return `Tâche créée${e.agent ? ` pour ${e.agent}` : ''} : « ${e.goal} »`;
			case 'run_suspended':
				return e.reason === 'paused'
					? 'En pause'
					: e.reason === 'budget'
						? `Budget épuisé (${e.dimension ?? '?'})`
						: 'Attend ton accord';
			case 'run_resumed':
				return 'Reprise';
			case 'run_finished':
				return e.outcome === 'done' ? `Terminée : ${e.summary ?? ''}` : 'Arrêtée';
			case 'run_error':
				return `Échec : ${e.message}`;
			case 'step_started':
				return `Étape ${e.step}`;
			case 'action_denied':
				return `Refusé par la politique : ${e.capability} (${e.reason})`;
			case 'action_reported':
				return `Compte rendu (${e.outcome}) : ${e.detail}`;
			case 'custom':
				// La boucle a résumé l'ancienne partie de la conversation : la
				// fenêtre du modèle était presque pleine.
				if (e.name !== 'context_compacted') return '';
				return (e.value as { ok?: boolean })?.ok
					? 'Conversation résumée pour tenir dans la mémoire du modèle'
					: 'Le résumé de la conversation a échoué';
			case 'raw':
				return `Événement ${e.kind}`;
			default:
				return '';
		}
	}

	async function poll() {
		try {
			for (;;) {
				const page = await core.taskStream(task, thread.last);
				for (const e of page.events) applyEvent(thread, e);
				thread.last = page.last;
				if (page.events.length === 0) break;
			}
			error = '';
		} catch (e) {
			// Événement manqué ou état incohérent : tout relire.
			error = (e as Error).message;
			thread = newThread();
		}
	}

	$effect(() => {
		void task;
		thread = newThread();
		poll();
		const timer = setInterval(() => {
			const status = thread.state?.status;
			if (status !== 'done' && status !== 'cancelled' && status !== 'failed') poll();
		}, 1000);
		return () => clearInterval(timer);
	});

	const vivant = $derived(!['done', 'cancelled', 'failed'].includes(thread.state?.status ?? ''));
	const derniereTodo = $derived(thread.items.findLast((i) => i.item === 'todo'));
</script>

<ol class="border-border flex flex-col gap-1.5 border-l pl-3 text-xs leading-relaxed">
	{#each thread.items as item, i (i)}
		{#if item.item === 'message'}
			{@const m = thread.messages[item.id]}
			<li class={m.role === 'reasoning' ? 'text-muted-foreground italic' : ''}>
				<span class="font-medium">{m.role === 'user' ? 'Vous' : 'Agent'} :</span>
				{m.text}{m.done ? '' : '…'}
			</li>
		{:else if item.item === 'tool_call'}
			{@const c = thread.toolCalls[item.id]}
			<li>
				<span class="font-mono">{c.tool}</span>
				<span class="text-muted-foreground break-all">{c.arguments}</span>
				→
				{#if c.running}en cours…{:else if c.status}{toolLabel[c.status]}{:else}en attente{/if}
				{#if c.labels.private}<span class="text-muted-foreground">(privé)</span>{/if}
			</li>
		{:else if item.item === 'todo'}
			<li class="list-none"><TodoCard items={item.items} frozen={!vivant || item !== derniereTodo} /></li>
		{:else if item.item === 'question'}
			{@const q = thread.state?.questions?.find((q) => q.request === item.request)}
			{#if q}<li class="list-none"><ChoiceCard question={q} frozen={!vivant} onanswered={poll} /></li>{/if}
		{:else if item.item === 'approval'}
			{@const a = thread.approvals[item.request]}
			<li>
				Demande {a.request} : {a.capabilities[0]}
				{#if a.approved === undefined}
					<span class="font-medium">attend ton accord</span>
				{:else}
					{a.approved
						? a.resolution === 'for_task'
							? 'accordée pour la tâche'
							: a.resolution === 'for_hub'
								? 'accordée dans le hub'
								: 'accordée'
						: 'refusée'}
				{/if}
			</li>
		{:else if describe(item.event)}
			<li class="text-muted-foreground">{describe(item.event)}</li>
		{/if}
	{/each}
	{#if error}<li class="text-destructive">{error}</li>{/if}
</ol>
