<script lang="ts">
	// Un accord attendu, montré sur place : sur la ressource que la demande
	// touche, en pointillés ambre (la seule couleur de « attend ton accord »).
	// Autoriser une fois, dans tout le hub, voir le thread, ou refuser.
	import { canAlways, type PendingRequest, type Resolution } from '#lib';
	import { proposal, type NameOf } from '#lib/hubs.js';
	import { ink } from '#lib/palette.js';
	import CheckIcon from '@lucide/svelte/icons/check';
	import { n } from './Block.svelte';

	let {
		request,
		agentName,
		label = 'approval',
		inHub = true,
		onresolve,
		onopen
	}: {
		request: PendingRequest;
		agentName: NameOf;
		/** Le petit mot à gauche : « ajout », « accord »… */
		label?: string;
		/** La tâche est dans le hub : « Dans ce hub » a un sens. */
		inHub?: boolean;
		onresolve: (request: number, decision: Resolution) => void;
		onopen: (task: number) => void;
	} = $props();

	const quoi = $derived(proposal(request));
	// « Dans ce hub » : refusé par le cœur pour un plan, un rattachement et
	// une carte posée par une étiquette (contenu non fiable…).
	const pourLeHub = $derived(
		inHub && !request.label_card && request.tool !== 'plan_propose' && request.tool !== 'hub_attach_task'
	);
	// « Always » : une exception pour cet agent et cette action exacte.
	const toujours = $derived(canAlways(request));
</script>

<div class="accord" role="group" aria-label="Approval needed: {quoi}">
	<span class="mot">{label}</span>
	<span class="texte">
		<span class="quoi" title={request.reason}>{quoi}</span>
		<span class="qui">
			{agentName(request.component) ?? request.component}
			{#if request.labels?.untrusted}
				<span class="risque">· read untrusted content</span>
			{/if}
		</span>
	</span>
	<span class="actions">
		<button class="hb-btn primary" onclick={() => onresolve(request.request, 'once')}>
			<CheckIcon class="size-3.5" color={ink.onLight} strokeWidth={2.25} data-n={n()} /> Allow
		</button>
		{#if pourLeHub}
			<button
				class="hb-btn"
				title="Also allow identical requests from this agent, anywhere in this hub"
				onclick={() => onresolve(request.request, 'for_hub')}>In this hub</button
			>
		{/if}
		{#if toujours}
			<button
				class="hb-btn"
				title="Always allow this exact action for this agent. Remove it any time in Settings › Safety › Exceptions"
				onclick={() => onresolve(request.request, 'always')}>Always</button
			>
		{/if}
		<button class="hb-btn quiet" onclick={() => onopen(request.task)}>View</button>
		<button class="hb-btn quiet" onclick={() => onresolve(request.request, 'deny')}>Deny</button>
	</span>
</div>

<style>
	.accord {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 0.5rem 0.75rem;
		padding: 0.5rem 0.625rem;
		border-radius: var(--hb-radius-sm);
		border: 1px dashed var(--hb-warn);
		background: var(--hb-warn-soft);
	}
	.texte {
		display: flex;
		flex-direction: column;
		flex: 1 1 10rem;
		min-width: 0;
	}
	.mot {
		flex: none;
		font-size: var(--hb-text-xs);
		color: var(--hb-warn);
	}
	.quoi {
		font-size: var(--hb-text-sm);
		font-weight: 500;
		color: var(--hb-text);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.qui {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-2);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.risque {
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
