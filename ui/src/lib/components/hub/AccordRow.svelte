<script lang="ts">
	// Un accord attendu, montré sur place : sur la ressource que la demande
	// touche, en pointillés ambre (la seule couleur de « attend ton accord »).
	// Autoriser une fois, dans tout le hub, voir le thread, ou refuser.
	import type { PendingRequest, Resolution } from '#lib';
	import { proposal, type NameOf } from '#lib/hubs.js';
	import { ink } from '#lib/palette.js';
	import CheckIcon from '@lucide/svelte/icons/check';
	import { n } from './Block.svelte';

	let {
		request,
		agentName,
		label = 'accord',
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
	// « Dans ce hub » : refusé par le cœur pour un plan et un rattachement.
	const pourLeHub = $derived(
		inHub && request.tool !== 'plan_propose' && request.tool !== 'hub_attach_task'
	);
</script>

<div class="accord" role="group" aria-label="Accord attendu : {quoi}">
	<span class="mot">{label}</span>
	<span class="texte">
		<span class="quoi" title={request.reason}>{quoi}</span>
		<span class="qui">
			{agentName(request.component) ?? request.component}
			{#if request.labels?.untrusted}
				<span class="risque">· a lu du contenu non fiable</span>
			{/if}
		</span>
	</span>
	<span class="actions">
		<button class="hb-btn primary" onclick={() => onresolve(request.request, 'once')}>
			<CheckIcon class="size-3.5" color={ink.onLight} strokeWidth={2.25} data-n={n()} /> Autoriser
		</button>
		{#if pourLeHub}
			<button
				class="hb-btn"
				title="Autoriser aussi les demandes identiques de cet agent, dans tout ce hub"
				onclick={() => onresolve(request.request, 'for_hub')}>Dans ce hub</button
			>
		{/if}
		<button class="hb-btn quiet" onclick={() => onopen(request.task)}>Voir</button>
		<button class="hb-btn quiet" onclick={() => onresolve(request.request, 'deny')}>Refuser</button>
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
