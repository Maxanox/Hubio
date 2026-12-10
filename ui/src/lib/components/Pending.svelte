<script lang="ts">
	// Les demandes d'accord : ce qu'un agent ne peut pas faire sans toi. Une
	// carte par demande, comme sur l'accueil : la raison, le détail, puis les
	// réponses possibles.
	import { core, type PendingRequest } from '#lib';
	import { ink } from '#lib/palette.js';
	import CheckIcon from '@lucide/svelte/icons/check';
	import XIcon from '@lucide/svelte/icons/x';
	import CheckCheckIcon from '@lucide/svelte/icons/check-check';
	import type { PlanStep, Resolution } from '#lib/core.js';

	/** Une étape en clair : « de → vers » pour un déplacement, sinon les arguments. */
	function describe(step: PlanStep): string {
		const a = step.arguments;
		if (typeof a.from === 'string' && typeof a.to_dir === 'string') return `${a.from} → ${a.to_dir}`;
		if (typeof a.path === 'string') return a.path;
		return JSON.stringify(a);
	}

	let {
		pending,
		agentName = (id: string) => id,
		onchange
	}: {
		pending: PendingRequest[];
		/** Le nom affiché d'un composant ; son identifiant par défaut. */
		agentName?: (id: string) => string | undefined;
		onchange: () => void;
	} = $props();

	async function resolve(request: number, decision: Resolution) {
		await core.resolve(request, decision);
		onchange();
	}
</script>

<section class="flex flex-col gap-2">
	<h2 class="hb-label titre">
		{#if pending.length > 0}<span class="point"></span>{/if}
		À approuver
		{#if pending.length > 0}<span class="compte">{pending.length}</span>{/if}
	</h2>
	{#if pending.length === 0}
		<p class="hb-hint px-2">Rien ne t’attend.</p>
	{/if}
	{#each pending as p (p.request)}
		<article class="hb-card carte">
			<p class="hb-hint">{agentName(p.component) ?? p.component} demande ton accord</p>
			<p class="raison">{p.reason}</p>
			{#if p.labels?.untrusted}
				<p class="hb-error">
					Attention : cette tâche a lu du contenu non fiable ({p.untrusted_from ?? '?'}). Vérifie que
					l'action correspond bien à ce que tu as demandé.
				</p>
			{:else if p.labels?.private}
				<p class="hb-hint">Tâche privée : ses données ne sortent pas de la machine.</p>
			{/if}
			{#if p.tool === 'plan_propose' && Array.isArray(p.arguments?.steps)}
				<!-- Numéros écrits à la main : Servo affiche « 0. » à chaque ligne d'une liste numérotée. -->
				<ol class="etapes">
					{#each p.arguments.steps as PlanStep[] as step, i (i)}
						<li>
							<span class="numero">{i + 1}</span>
							<span class="min-w-0 break-words"><span class="outil">{step.tool}</span> {describe(step)}</span>
						</li>
					{/each}
				</ol>
				<p class="hb-hint">
					Approuver le plan autorise ces actions, à l'identique, une fois chacune. Toute autre action
					redemandera.
				</p>
			{:else}
				<p class="hb-hint hb-mono break-all">{p.capability}</p>
			{/if}
			<div class="flex flex-wrap gap-1.5 pt-1">
				<button class="hb-btn primary" onclick={() => resolve(p.request, 'once')}>
					<CheckIcon class="size-3.5" color={ink.onLight} strokeWidth={2.25} /> Autoriser
				</button>
				<button
					class="hb-btn"
					title="Autoriser aussi les demandes identiques jusqu'à la fin de la tâche"
					onclick={() => resolve(p.request, 'for_task')}
				>
					<CheckCheckIcon class="size-3.5" color={ink.text} /> Pour la tâche
				</button>
				<button class="hb-btn quiet" onclick={() => resolve(p.request, 'deny')}>
					<XIcon class="size-3.5" color={ink.muted} /> Refuser
				</button>
			</div>
		</article>
	{/each}
</section>

<style>
	.titre {
		display: flex;
		align-items: center;
		gap: 0.4rem;
		padding: 0 0.5rem 0.25rem;
	}
	.point {
		width: 0.375rem;
		height: 0.375rem;
		border-radius: 999px;
		background: var(--hb-warn);
	}
	.compte {
		font-weight: 400;
		color: var(--hb-text-3);
	}
	.carte {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
		padding: 0.75rem;
	}
	.carte :global(.hb-btn) {
		padding: 0 0.5rem;
	}
	.raison {
		font-size: var(--hb-text-sm);
		font-weight: 500;
		line-height: 1.5;
		color: var(--hb-text);
	}
	.etapes {
		display: flex;
		flex-direction: column;
		gap: 0.375rem;
		padding: 0.5rem 0;
		border-top: 1px solid var(--hb-line);
		border-bottom: 1px solid var(--hb-line);
		font-size: var(--hb-text-xs);
		line-height: 1.5;
		color: var(--hb-text-2);
	}
	.etapes li {
		display: flex;
		gap: 0.5rem;
	}
	.numero {
		flex: none;
		width: 1rem;
		text-align: right;
		color: var(--hb-text-3);
		font-variant-numeric: tabular-nums;
	}
	.outil {
		font-family: var(--hb-font-mono);
		color: var(--hb-text);
	}
</style>
