<script lang="ts">
	// Un accord attendu, montré sur place : sur la ressource que la demande
	// touche, en pointillés ambre (la seule couleur de « attend ton accord »).
	// Autoriser une fois, dans tout le hub, voir le thread, ou refuser.
	import { neverAskForCloud } from '#lib/cloud-consent.js';
	import { canAlways, alwaysTitle, asksForCloud, isConnected, type PendingRequest, type Resolution } from '#lib';
	import { proposal, type NameOf } from '#lib/hubs.js';
	import { session } from '#lib/session.svelte.js';
	import HubMessageCard from './HubMessageCard.svelte';
	import { ink } from '#lib/palette.svelte.js';
	import CheckIcon from '@lucide/svelte/icons/check';
	import { n } from './Block.svelte';

	let {
		request,
		agentName,
		label = 'approval',
		inHub = true,
		hub,
		onresolve,
		onopen
	}: {
		request: PendingRequest;
		agentName: NameOf;
		/** Le petit mot à gauche : « ajout », « accord »… */
		label?: string;
		/** La tâche est dans le hub : « Dans ce hub » a un sens. */
		inHub?: boolean;
		/** That hub's name, where the card is read far from it. */
		hub?: string;
		onresolve: (request: number, decision: Resolution) => void;
		onopen: (task: number) => void;
	} = $props();

	const what = $derived(proposal(request, session.hubName));
	// « Dans ce hub » : refusé par le cœur pour un plan, un rattachement et
	// une carte posée par une étiquette (contenu non fiable…).
	const forTheHub = $derived(
		inHub && !request.label_card && request.tool !== 'plan_propose' && request.tool !== 'hub_attach_task' && request.capability !== 'agenda:routine:write'
	);
	// « Always » : une exception pour cet agent et cette action exacte.
	const always = $derived(canAlways(request));
	/** A thread started in a hub works with what that hub allows: say which. */
	const startsIn = $derived(
		request.tool === 'task_delegate' && typeof request.arguments?.hub === 'string' ? session.hubName(request.arguments.hub) : ''
	);
	// A message to another hub: the exact words, and between which hubs.
	const message = $derived(
		request.tool === 'hub_message' && typeof request.arguments?.message === 'string'
			? {
					text: request.arguments.message,
					// "Always" names the pair: not before we know both ends.
					known: session.tasks.some((t) => t.id === request.task),
					// A connected agent writes from its own work, in no hub.
					from: isConnected(request.component)
						? (agentName(request.component) ?? request.component)
						: session.hubName(session.tasks.find((t) => t.id === request.task)?.conversation),
					writer: isConnected(request.component) ? agentName(request.component) : undefined,
					to: String(request.arguments.hub)
				}
			: undefined
	);
</script>

{#if message}
	<HubMessageCard
		text={message.text}
		from={message.from}
		writer={message.writer}
		to={message.to}
		untrusted={request.labels?.untrusted}
		always={always && message.known}
		onanswer={(d) => onresolve(request.request, d)}
	/>
{:else}
<div class="approval" role="group" aria-label="Approval needed: {what}">
	<span class="word">{label}</span>
	<span class="text">
		<span class="what" title={request.reason}>{what}</span>
		<span class="who">
			{agentName(request.component) ?? request.component}{startsIn ? ` · a thread in ${startsIn}` : ''}
			{#if request.labels?.untrusted}
				<span class="risk">· read untrusted content</span>
			{/if}
		</span>
	</span>
	<span class="actions">
		<button class="hb-btn primary" onclick={() => onresolve(request.request, 'once')}>
			<CheckIcon class="size-3.5" color={ink.onLight} strokeWidth={2.25} data-n={n()} /> Allow
		</button>
		{#if forTheHub}
			<button
				class="hb-btn"
				title="Also allow identical requests from this agent, anywhere in {hub ?? 'this hub'}"
				onclick={() => onresolve(request.request, 'for_hub')}
				>In {hub ?? 'this hub'}</button
			>
		{/if}
		{#if always}
			<button
				class="hb-btn"
				title={alwaysTitle(request)}
				onclick={() => onresolve(request.request, 'always')}>{request.routine_card ? 'Always for this routine' : 'Always'}</button
			>
		{/if}
		{#if asksForCloud(request)}
			<button
				class="hb-btn"
				title="What Hubio reads in your files{request.labels?.untrusted ? ', and in what others wrote,' : ''} may go to the cloud model, without asking. What it may do doesn't change. Settings › Safety changes it back"
				onclick={() => neverAskForCloud(request)}>Never ask</button
			>
		{/if}
		<button class="hb-btn quiet" onclick={() => onopen(request.task)}>View</button>
		<button class="hb-btn quiet" onclick={() => onresolve(request.request, 'deny')}>Deny</button>
	</span>
</div>
{/if}

<style>
	.approval {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 0.5rem 0.75rem;
		padding: 0.5rem 0.625rem;
		border-radius: var(--hb-radius-sm);
		border: 1px dashed var(--hb-warn);
		background: var(--hb-warn-soft);
	}
	.text {
		display: flex;
		flex-direction: column;
		flex: 1 1 14rem;
		min-width: 0;
	}
	.word {
		flex: none;
		font-size: var(--hb-text-xs);
		color: var(--hb-warn);
	}
	.what {
		font-size: var(--hb-text-sm);
		font-weight: 500;
		color: var(--hb-text);
		/* Allow is given on this line: it says everything. */
		overflow-wrap: anywhere;
	}
	.who {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-2);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.risk {
		color: var(--hb-danger);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 0.25rem;
		margin-left: auto;
	}
	.actions :global(.hb-btn) {
		height: 1.625rem;
		padding: 0 0.4rem;
		font-size: var(--hb-text-xs);
	}
</style>
