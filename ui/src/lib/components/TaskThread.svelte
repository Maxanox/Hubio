<script lang="ts">
	import TodoCard from './TodoCard.svelte';
	import ChoiceCard from './ChoiceCard.svelte';
	// Le fil d'une tâche : le protocole d’événements des agents (agent-events.ts), lu par
	// `task_stream` et replié par `applyEvent`. Relu chaque seconde tant que
	// la tâche n'est pas finie.
	import { untrack } from 'svelte';
	import { core, newThread, applyEvent, type HubioEvent, type Thread } from '#lib';

	let {
		task,
		suite = false
	}: {
		task: number;
		/** Un message écrit dans un thread : le fil du thread le montre déjà. */
		suite?: boolean;
	} = $props();

	let thread: Thread = $state(newThread());
	let error = $state('');

	const toolLabel = {
		done: 'done',
		error: 'error',
		denied: 'denied',
		indeterminate: 'unknown result'
	} as const;

	function describe(e: HubioEvent): string {
		switch (e.type) {
			case 'run_started':
				if (suite) return '';
				return `Task created${e.agent ? ` for ${e.agent}` : ''}: “${e.goal}”`;
			case 'run_suspended':
				return e.reason === 'paused'
					? 'Paused'
					: e.reason === 'budget'
						? `Budget used up (${e.dimension ?? '?'})`
						: 'Waiting for your approval';
			case 'run_resumed':
				return 'Resumed';
			case 'run_finished':
				return e.outcome === 'done' ? `Done: ${e.summary ?? ''}` : 'Stopped';
			case 'run_error':
				return `Failed: ${e.message}`;
			case 'step_started':
				return `Step ${e.step}`;
			case 'action_denied':
				return `Denied by policy: ${e.capability} (${e.reason})`;
			case 'action_reported':
				return `Report (${e.outcome}): ${e.detail}`;
			case 'custom':
				// La boucle a résumé l'ancienne partie de la conversation : la
				// fenêtre du modèle était presque pleine.
				if (e.name !== 'context_compacted') return '';
				return (e.value as { ok?: boolean })?.ok
					? 'Conversation summarized to fit in the model’s memory'
					: 'Summarizing the conversation failed';
			case 'raw':
				// Le renvoi à Hubio : le fil du thread le montre à sa façon.
				if (e.kind === 'thread_redirected' || e.kind === 'redirect_routed') return '';
				// Une suite reprend les étiquettes du thread : rien de nouveau.
				if (suite && e.kind === 'labels_added') return '';
				return `Event ${e.kind}`;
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
		// Seul `task` relance la lecture : `poll` lit et écrit `thread`, et
		// suivi ici, il relançait l'effet en boucle (un message écrit dans
		// un thread montait un fil de plus et bloquait l'interface).
		untrack(() => {
			thread = newThread();
			poll();
		});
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
				<span class="font-medium">{m.role === 'user' ? 'You' : 'Agent'}:</span>
				{m.text}{m.done ? '' : '…'}
			</li>
		{:else if item.item === 'tool_call'}
			{@const c = thread.toolCalls[item.id]}
			<li>
				<span class="font-mono">{c.tool}</span>
				<span class="text-muted-foreground break-all">{c.arguments}</span>
				→
				{#if c.running}running…{:else if c.status}{toolLabel[c.status]}{:else}pending{/if}
				{#if c.labels.private}<span class="text-muted-foreground">(private)</span>{/if}
			</li>
		{:else if item.item === 'todo'}
			<li class="list-none"><TodoCard items={item.items} frozen={!vivant || item !== derniereTodo} /></li>
		{:else if item.item === 'question'}
			{@const q = thread.state?.questions?.find((q) => q.request === item.request)}
			{#if q}<li class="list-none"><ChoiceCard question={q} frozen={!vivant} onanswered={poll} /></li>{/if}
		{:else if item.item === 'approval'}
			{@const a = thread.approvals[item.request]}
			<li>
				Request {a.request}: {a.capabilities[0]}
				{#if a.approved === undefined}
					<span class="font-medium">waiting for your approval</span>
				{:else}
					{a.approved
						? a.resolution === 'for_task'
							? 'granted for the task'
							: a.resolution === 'for_hub'
								? 'granted in the hub'
								: 'granted'
						: 'denied'}
				{/if}
			</li>
		{:else if describe(item.event)}
			<li class="text-muted-foreground">{describe(item.event)}</li>
		{/if}
	{/each}
	{#if error}<li class="text-destructive">{error}</li>{/if}
</ol>
