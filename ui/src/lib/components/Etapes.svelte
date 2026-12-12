<script lang="ts">
	// Ce que fait l'agent pour une demande, étape par étape, comme dans l'app
	// Claude : chaque outil (sur quoi, en cours ou fini), ce qu'il annonce
	// avant d'agir, ses réflexions, les accords demandés. Ouvert tant qu'il
	// travaille (on voit ce qu'on attend) ; replié en « N steps » une fois
	// fini, on le déplie d'un clic.
	import type { Etape } from '#lib/activite.js';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';

	let {
		steps,
		working,
		/** Un identifiant unique, pour le SVG (Servo n'affiche parfois qu'un SVG identique). */
		n
	}: { steps: Etape[]; working: boolean; n: number } = $props();

	/** Ouvert à la main (une fois fini) ; pendant le travail, toujours ouvert. */
	let deplie = $state(false);
	const ouvert = $derived(working || deplie);
	/** Pendant le travail, les dernières étapes seulement (le reste derrière « N earlier »). */
	const MAX = 6;
	let tout = $state(false);
	const vues = $derived(working && !tout && steps.length > MAX ? steps.slice(-MAX) : steps);
	const cachees = $derived(steps.length - vues.length);
	const outils = $derived(steps.filter((s) => s.sorte === 'tool').length);
</script>

{#if steps.length > 0}
	<section class="etapes" aria-label="What Hubio did">
		{#if !working}
			<button class="entete" onclick={() => (deplie = !deplie)} aria-expanded={ouvert}>
				<ChevronRightIcon class={ouvert ? 'chevron ouvert' : 'chevron'} data-n="etapes-{n}" />
				{steps.length}
				{steps.length === 1 ? 'step' : 'steps'}{#if outils > 0}&nbsp;· {outils} {outils === 1 ? 'action' : 'actions'}{/if}
			</button>
		{/if}
		{#if ouvert}
			<ol class="liste">
				{#if cachees > 0}
					<li class="plus"><button onclick={() => (tout = true)}>{cachees} earlier {cachees === 1 ? 'step' : 'steps'}</button></li>
				{/if}
				{#each vues as s (s.cle)}
					<li class={['etape', s.sorte, s.etat]}>
						<span class={['marque', s.etat === 'running' && 'hb-spin']} aria-hidden="true"></span>
						<span class="texte">
							<span class="quoi">{s.quoi}</span>
							{#if s.detail}<span class="detail">{s.detail}</span>{/if}
						</span>
					</li>
				{/each}
			</ol>
		{/if}
	</section>
{/if}

<style>
	.etapes {
		display: flex;
		flex-direction: column;
		gap: 0.375rem;
		align-self: stretch;
		min-width: 0;
	}
	.entete {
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
	.entete:hover {
		color: var(--hb-text-2);
		background: var(--hb-surface-hover);
	}
	.entete :global(.chevron) {
		width: 0.875rem;
		height: 0.875rem;
		transition: transform var(--hb-motion-1) var(--hb-ease-out);
	}
	.entete :global(.chevron.ouvert) {
		transform: rotate(90deg);
	}
	.liste {
		display: flex;
		flex-direction: column;
		gap: 0.3125rem;
		margin: 0;
		padding: 0 0 0 0.375rem;
		list-style: none;
		border-left: 1px solid var(--hb-line);
	}
	.etape {
		display: flex;
		align-items: flex-start;
		gap: 0.5rem;
		padding-left: 0.5rem;
		font-size: var(--hb-text-sm);
		line-height: 1.45;
		color: var(--hb-text-2);
	}
	.marque {
		flex: none;
		width: 0.4375rem;
		height: 0.4375rem;
		margin-top: 0.40625rem;
		border-radius: 50%;
		background: var(--hb-text-3);
	}
	.running .marque {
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
	.waiting .marque {
		background: var(--hb-warn);
	}
	.waiting .quoi {
		color: var(--hb-warn);
	}
	.error .marque {
		background: var(--hb-danger);
	}
	.texte {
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
	.note .quoi {
		color: var(--hb-text-2);
	}
	.plus button {
		margin-left: 0.5rem;
		padding: 0;
		border: 0;
		background: transparent;
		font: inherit;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
		cursor: pointer;
	}
	.plus button:hover {
		color: var(--hb-text-2);
	}
</style>
