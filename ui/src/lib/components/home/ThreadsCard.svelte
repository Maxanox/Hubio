<script lang="ts">
	// La carte des threads de la page Home : ce qui attend une réponse (l'accord
	// se donne sur place), ce qui tourne, ce qui attend son tour, et ce qui
	// s'est fini aujourd'hui. L'avancement se lit en clair : « 3/5 steps »,
	// tiré de la liste de tâches que l'agent publie (outil todo_write).
	import type { PendingRequest, Resolution, Task } from '#lib';
	import { enFile } from '#lib/session.svelte.js';
	import { vivante } from '#lib/vivante.js';
	import { ink } from '#lib/palette.js';
	import { n } from '../hub/Block.svelte';
	import CheckIcon from '@lucide/svelte/icons/check';
	import ClockIcon from '@lucide/svelte/icons/clock';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';

	let {
		threads,
		pending,
		hubName,
		onopen,
		onresolve,
		onall
	}: {
		threads: Task[];
		pending: PendingRequest[];
		hubName: (id?: string) => string | undefined;
		onopen: (id: number) => void;
		onresolve: (request: number, decision: Resolution) => void;
		onall: () => void;
	} = $props();

	const attente = $derived(threads.filter((t) => t.state === 'suspended' && t.suspended !== 'paused'));
	const enCours = $derived(threads.filter((t) => t.state === 'running' && !enFile(threads, t)));
	const enFileList = $derived(threads.filter((t) => t.state === 'running' && enFile(threads, t)));
	/** Les derniers finis (le cœur ne date pas les tâches : les plus récents par numéro). */
	const finis = $derived(threads.filter((t) => t.state === 'done').sort((a, b) => b.id - a.id));

	/** « n/N » : les étapes faites sur le total, s'il y a une liste. */
	function avancement(t: Task): [number, number] | null {
		const items = t.todo;
		if (!items || items.length === 0) return null;
		return [items.filter((i) => i.status === 'done').length, items.length];
	}

	/** L'étape en cours, telle que l'agent l'a écrite dans sa liste. */
	const enCoursDe = (t: Task) => t.todo?.find((i) => i.status === 'in_progress')?.title;

	const demandeDe = (t: Task) => pending.find((p) => p.task === (t.tour ?? t.id));
	const raison = (t: Task) =>
		t.suspended === 'budget'
			? 'Paused at its limit'
			: t.questions?.some((q) => q.choice === undefined)
				? 'Needs your answer'
				: 'Needs your approval';
</script>

<section id="threads" class="carte" use:vivante>
	<header class="entete">
		<h2>Threads</h2>
		<button class="tout" onclick={onall}>
			All <ChevronRightIcon class="size-3.5" color={ink.faint} data-n={n()} />
		</button>
	</header>

	{#if threads.length === 0}
		<p class="vide">No threads yet. Ask Hubio for something and it will show up here.</p>
	{/if}

	{#if attente.length > 0}
		<h3 class="groupe attente"><span class="point"></span>Waiting for you<span class="compte">{attente.length}</span></h3>
		{#each attente as t (t.id)}
			{@const p = demandeDe(t)}
			<article class="demande" data-vivant={t.id}>
				<button class="titre" onclick={() => onopen(t.id)}>{t.description}</button>
				<p class="detail">{p ? p.reason || p.capability : raison(t)}</p>
				{#if p}
					<div class="actions">
						<button class="hb-btn primary petit" onclick={() => onresolve(p.request, 'once')}>Allow</button>
						<button class="hb-btn petit" onclick={() => onresolve(p.request, 'deny')}>Deny</button>
					</div>
				{:else}
					<div class="actions">
						<button class="hb-btn petit" onclick={() => onopen(t.id)}>Open</button>
					</div>
				{/if}
			</article>
		{/each}
	{/if}

	{#if enCours.length > 0}
		<h3 class="groupe"><span class="point travail hb-breathe"></span>Working<span class="compte">{enCours.length}</span></h3>
		{#each enCours as t (t.id)}
			{@const a = avancement(t)}
			<button class="thread" data-vivant={t.id} onclick={() => onopen(t.id)}>
				<span class="ligne">
					<span class="nom">{t.description}</span>
					{#if a}<span class="nN"><b>{a[0]}</b>/{a[1]} steps</span>{/if}
				</span>
				{#if enCoursDe(t) || hubName(t.hub)}
					<span class="sous">{[enCoursDe(t), hubName(t.hub)].filter(Boolean).join(' · ')}</span>
				{/if}
				{#if a}
					<span class="jauge">
						{#each Array(a[1]) as _, i (i)}<i class={[i < a[0] && 'fait']}></i>{/each}
					</span>
				{/if}
			</button>
		{/each}
	{/if}

	{#if enFileList.length > 0}
		<h3 class="groupe"><ClockIcon class="size-3.5" color={ink.faint} data-n={n()} />Queued<span class="compte">{enFileList.length}</span></h3>
		{#each enFileList as t (t.id)}
			{@const a = avancement(t)}
			<button class="thread" data-vivant={t.id} onclick={() => onopen(t.id)}>
				<span class="ligne">
					<span class="nom">{t.description}</span>
					{#if a}<span class="nN"><b>{a[0]}</b>/{a[1]} steps</span>{/if}
				</span>
			</button>
		{/each}
	{/if}

	{#if finis.length > 0}
		<h3 class="groupe"><CheckIcon class="size-3.5" color={ink.ok} data-n={n()} />Done<span class="compte">{finis.length}</span></h3>
		{#each finis.slice(0, 4) as t (t.id)}
			{@const a = avancement(t)}
			<button class="thread fini" data-vivant={t.id} onclick={() => onopen(t.id)}>
				<span class="ligne">
					<span class="nom">{t.description}</span>
					{#if a}<span class="nN"><b>{a[0]}</b>/{a[1]}</span>{/if}
				</span>
			</button>
		{/each}
		{#if finis.length > 4}<p class="plus">{finis.length - 4} more done</p>{/if}
	{/if}
</section>

<style>
	.carte {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
		min-height: 0;
		overflow-y: auto;
		padding: 1.1rem 1.1rem 1rem;
		border: 1px solid var(--hb-line);
		border-radius: 1rem;
		background: var(--hb-panel);
	}
	.entete {
		display: flex;
		align-items: center;
		margin-bottom: 0.25rem;
	}
	h2 {
		flex: 1;
		margin: 0;
		font-size: var(--hb-text-md);
		font-weight: 600;
	}
	.tout {
		display: inline-flex;
		align-items: center;
		gap: 0.15rem;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
	.tout:hover {
		color: var(--hb-text-2);
	}
	.vide,
	.plus {
		margin: 0.5rem 0 0;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
	.groupe {
		display: flex;
		align-items: center;
		gap: 0.45rem;
		margin: 0.85rem 0 0.2rem;
		font-size: var(--hb-text-xs);
		font-weight: 500;
		color: var(--hb-text-3);
	}
	.groupe.attente {
		color: var(--hb-warn);
	}
	.compte {
		margin-left: auto;
		font-variant-numeric: tabular-nums;
	}
	.point {
		width: 0.4rem;
		height: 0.4rem;
		border-radius: 50%;
		background: var(--hb-warn);
	}
	.point.travail {
		background: var(--hb-accent);
	}
	.demande {
		display: flex;
		flex-direction: column;
		gap: 0.35rem;
		padding: 0.8rem 0.9rem;
		border: 1px solid rgb(238 184 92 / 0.35);
		border-radius: 0.75rem;
		background: var(--hb-warn-soft);
	}
	.demande .titre {
		text-align: left;
		font-size: var(--hb-text-md);
		color: var(--hb-text);
	}
	.detail {
		margin: 0;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.actions {
		display: flex;
		gap: 0.4rem;
		margin-top: 0.25rem;
	}
	.petit {
		height: 1.75rem;
		padding: 0 0.8rem;
	}
	.thread {
		display: flex;
		flex-direction: column;
		gap: 0.3rem;
		width: 100%;
		padding: 0.55rem 0.5rem;
		margin: 0 -0.5rem;
		box-sizing: content-box;
		border-radius: 0.6rem;
		text-align: left;
	}
	.thread:hover {
		background: var(--hb-surface);
	}
	.ligne {
		display: flex;
		align-items: baseline;
		gap: 0.75rem;
	}
	.nom {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-md);
		color: var(--hb-text);
	}
	.fini .nom {
		color: var(--hb-text-2);
	}
	.nN {
		flex: none;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
		font-variant-numeric: tabular-nums;
	}
	.nN b {
		font-weight: 600;
		color: var(--hb-text);
	}
	.sous {
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.jauge {
		display: flex;
		gap: 3px;
		height: 3px;
	}
	.jauge i {
		flex: 1;
		border-radius: 2px;
		background: var(--hb-surface-strong);
	}
	.jauge i.fait {
		background: var(--hb-accent);
	}
</style>
