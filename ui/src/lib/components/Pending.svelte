<script lang="ts">
	import { neverAskForCloud } from '#lib/cloud-consent.js';
	import { proposal } from '#lib/hubs.js';
	import { session } from '#lib/session.svelte.js';
	import { isRight } from '#lib/rights.js';
	// Les demandes d'accord : ce qu'un agent ne peut pas faire sans toi. Une
	// carte par demande, comme sur l'accueil : la raison, le détail, puis les
	// réponses possibles.
	import { resolve as path } from '$app/paths';
	import { canAlways, alwaysTitle, asksForCloud, core, safetyCell, type PendingRequest } from '#lib';
	import { ink } from '#lib/palette.svelte.js';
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
	<h2 class="hb-label title">
		{#if pending.length > 0}<span class="point"></span>{/if}
		Needs your approval
		{#if pending.length > 0}<span class="count">{pending.length}</span>{/if}
	</h2>
	{#if pending.length === 0}
		<p class="hb-hint px-2">Nothing is waiting for you.</p>
	{/if}
	{#each pending as p (p.request)}
		<article class="hb-card card">
			<p class="hb-hint">{agentName(p.component) ?? p.component} asks for your approval</p>
			<p class="reason">{proposal(p, session.hubName)}</p>
			{#if p.reason && !isRight(p.reason) && p.reason !== proposal(p, session.hubName)}<p class="hb-hint">{p.reason}</p>{/if}
			{#if safetyCell(p.why)}
				<a class="hb-hint setting" href={path('/settings') + '?section=safety&cell=' + safetyCell(p.why)}
					>Asked because of Settings › Safety. Change this rule</a
				>
			{/if}
			{#if p.labels?.untrusted}
				<p class="hb-error">
					Careful: this task read untrusted content ({p.untrusted_from ?? '?'}). Check that the
					action really matches what you asked for.
				</p>
			{:else if p.labels?.private}
				<p class="hb-hint">Private task: its data doesn't leave this machine.</p>
			{/if}
			{#if p.tool === 'plan_propose' && Array.isArray(p.arguments?.steps)}
				<!-- Numéros écrits à la main : Servo affiche « 0. » à chaque ligne d'une liste numérotée. -->
				<ol class="steps">
					{#each p.arguments.steps as PlanStep[] as step, i (i)}
						<li>
							<span class="number">{i + 1}</span>
							<span class="min-w-0 break-words"><span class="tool">{step.tool}</span> {describe(step)}</span>
						</li>
					{/each}
				</ol>
				<p class="hb-hint">
					Approving the plan allows exactly these actions, once each. Any other action will ask
					again.
				</p>
			{:else}
				<p class="hb-hint hb-mono break-all">{p.capability}</p>
			{/if}
			<div class="flex flex-wrap gap-1.5 pt-1">
				<button class="hb-btn primary" onclick={() => resolve(p.request, 'once')}>
					<CheckIcon class="size-3.5" color={ink.onLight} strokeWidth={2.25} /> Allow
				</button>
				<button
					class="hb-btn"
					title="Also allow identical requests until the task ends"
					onclick={() => resolve(p.request, 'for_task')}
				>
					<CheckCheckIcon class="size-3.5" color={ink.text} /> For the task
				</button>
				{#if canAlways(p)}
					<button
						class="hb-btn"
						title={alwaysTitle(p)}
						onclick={() => resolve(p.request, 'always')}>{p.routine_card ? 'Always for this routine' : 'Always'}</button
					>
				{/if}
				{#if asksForCloud(p)}
					<button
						class="hb-btn"
						title="What Hubio reads in your files{p.labels?.untrusted ? ', and in what others wrote,' : ''} may go to the cloud model, without asking. What it may do doesn't change. Settings › Safety changes it back"
						onclick={() => neverAskForCloud(p)}>Never ask</button
					>
				{/if}
				<button class="hb-btn quiet" onclick={() => resolve(p.request, 'deny')}>
					<XIcon class="size-3.5" color={ink.muted} /> Deny
				</button>
			</div>
		</article>
	{/each}
</section>

<style>
	.title {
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
	.count {
		font-weight: 400;
		color: var(--hb-text-3);
	}
	.card {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
		padding: 0.75rem;
	}
	.card :global(.hb-btn) {
		padding: 0 0.5rem;
	}
	.reason {
		font-size: var(--hb-text-sm);
		font-weight: 500;
		line-height: 1.5;
		color: var(--hb-text);
	}
	.steps {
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
	.steps li {
		display: flex;
		gap: 0.5rem;
	}
	.number {
		flex: none;
		width: 1rem;
		text-align: right;
		color: var(--hb-text-3);
		font-variant-numeric: tabular-nums;
	}
	.tool {
		font-family: var(--hb-font-mono);
		color: var(--hb-text);
	}
</style>
