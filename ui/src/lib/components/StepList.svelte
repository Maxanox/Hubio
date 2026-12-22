<script lang="ts">
	// Ce que fait l'agent pour une demande, étape par étape, comme dans l'app
	// Claude : chaque outil (sur quoi, en cours ou fini), ce qu'il annonce
	// avant d'agir, ses réflexions, les accords demandés. Ouvert tant qu'il
	// travaille (on voit ce qu'on attend) ; replié en « N steps » une fois
	// fini, on le déplie d'un clic.
	import type { StepInfo } from '#lib/activity.js';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';

	let {
		steps,
		working,
		/** Un identifiant unique, pour le SVG (Servo n'affiche parfois qu'un SVG identique). */
		n
	}: { steps: StepInfo[]; working: boolean; n: number } = $props();

	/** Ouvert à la main (une fois fini) ; pendant le travail, toujours ouvert. */
	let expanded = $state(false);
	const open = $derived(working || expanded);
	/** Pendant le travail, les dernières étapes seulement (le reste derrière « N earlier »). */
	const MAX = 6;
	let all = $state(false);
	const views = $derived(working && !all && steps.length > MAX ? steps.slice(-MAX) : steps);
	const hiddenCount = $derived(steps.length - views.length);
	const tools = $derived(steps.filter((s) => s.kind === 'tool').length);
</script>

{#if steps.length > 0}
	<section class="steps" aria-label="What Hubio did">
		{#if !working}
			<button class="header" onclick={() => (expanded = !expanded)} aria-expanded={open}>
				<ChevronRightIcon class={open ? 'chevron open' : 'chevron'} data-n="steps-{n}" />
				{steps.length}
				{steps.length === 1 ? 'step' : 'steps'}{#if tools > 0}&nbsp;· {tools} {tools === 1 ? 'action' : 'actions'}{/if}
			</button>
		{/if}
		{#if open}
			<ol class="list">
				{#if hiddenCount > 0}
					<li class="more"><button onclick={() => (all = true)}>{hiddenCount} earlier {hiddenCount === 1 ? 'step' : 'steps'}</button></li>
				{/if}
				{#each views as s (s.key)}
					<li class={['step', s.kind, s.status]}>
						<span class={['mark', s.status === 'running' && 'hb-spin']} aria-hidden="true"></span>
						<span class="text">
							<span class="what">{s.what}</span>
							{#if s.detail}<span class="detail">{s.detail}</span>{/if}
						</span>
					</li>
				{/each}
			</ol>
		{/if}
	</section>
{/if}

<style>
	.steps {
		display: flex;
		flex-direction: column;
		gap: 0.375rem;
		align-self: stretch;
		min-width: 0;
	}
	.header {
		display: inline-flex;
		align-items: center;
		gap: 0.25rem;
		align-self: flex-start;
		padding: 0.125rem 0.375rem 0.125rem 0.125rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: transparent;
		font: inherit;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
		cursor: pointer;
	}
	.header:hover {
		color: var(--hb-text-2);
		background: var(--hb-surface-hover);
	}
	.header :global(.chevron) {
		width: 0.875rem;
		height: 0.875rem;
		transition: transform var(--hb-motion-1) var(--hb-ease-out);
	}
	.header :global(.chevron.open) {
		transform: rotate(90deg);
	}
	.list {
		display: flex;
		flex-direction: column;
		gap: 0.3125rem;
		margin: 0;
		padding: 0 0 0 0.375rem;
		list-style: none;
		border-left: 1px solid var(--hb-line);
	}
	.step {
		display: flex;
		align-items: flex-start;
		gap: 0.5rem;
		padding-left: 0.5rem;
		font-size: var(--hb-text-sm);
		line-height: 1.45;
		color: var(--hb-text-2);
	}
	.mark {
		flex: none;
		width: 0.4375rem;
		height: 0.4375rem;
		margin-top: 0.40625rem;
		border-radius: 50%;
		background: var(--hb-text-3);
	}
	.running .mark {
		width: 0.625rem;
		height: 0.625rem;
		margin-top: 0.3125rem;
		background: transparent;
		border: 1.5px solid var(--hb-line-strong);
		border-top-color: var(--hb-accent);
	}
	.running {
		color: var(--hb-text);
	}
	.waiting .mark {
		background: var(--hb-warn);
	}
	.waiting .what {
		color: var(--hb-warn);
	}
	.error .mark {
		background: var(--hb-danger);
	}
	.text {
		display: flex;
		flex-wrap: wrap;
		column-gap: 0.4375rem;
		min-width: 0;
	}
	.detail {
		min-width: 0;
		overflow-wrap: anywhere;
		color: var(--hb-text-3);
	}
	.thought .detail {
		font-style: italic;
	}
	.note .what {
		color: var(--hb-text-2);
	}
	.more button {
		margin-left: 0.5rem;
		padding: 0;
		border: 0;
		background: transparent;
		font: inherit;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
		cursor: pointer;
	}
	.more button:hover {
		color: var(--hb-text-2);
	}
</style>
