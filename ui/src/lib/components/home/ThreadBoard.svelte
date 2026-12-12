<script lang="ts">
	// Les threads : les tâches menées par les agents (lancées par Hubio ou
	// par vous), rangées par état. Ceux qui vous attendent passent en premier,
	// avec l'accord à donner sur place.
	import type { PendingRequest, Resolution, Task } from '#lib';
	import AppIcon from './AppIcon.svelte';
	import Compteur from '../Compteur.svelte';
	import { vivante } from '#lib/vivante.js';
	import CheckIcon from '@lucide/svelte/icons/check';
	import XIcon from '@lucide/svelte/icons/x';
	import { ink } from '#lib/palette.js';

	let {
		threads,
		pending,
		agentName,
		hubName,
		onopen,
		onresolve
	}: {
		threads: Task[];
		pending: PendingRequest[];
		agentName: (id?: string) => string | undefined;
		/** Le nom du hub d'un thread (sur l'accueil, où les hubs se mêlent). */
		hubName?: (id?: string) => string | undefined;
		onopen: (id: number) => void;
		onresolve: (request: number, decision: Resolution) => void;
	} = $props();

	const attente = $derived(
		threads.filter((t) => t.state === 'suspended' && t.suspended !== 'paused')
	);
	const enCours = $derived(threads.filter((t) => t.state === 'running'));
	const inactifs = $derived(
		threads.filter((t) => t.state === 'suspended' && t.suspended === 'paused')
	);
	const resolus = $derived(
		threads
			.filter((t) => t.state === 'done' || t.state === 'cancelled' || t.state === 'failed')
			.sort((a, b) => b.id - a.id)
			.slice(0, 5)
	);

	const sections = $derived([
		{ cle: 'attente', titre: 'Waiting for you', items: attente, vide: 'Nothing is waiting for you.' },
		{ cle: 'encours', titre: 'Running', items: enCours, vide: '' },
		{ cle: 'inactifs', titre: 'Idle', items: inactifs, vide: '' },
		{ cle: 'resolus', titre: 'Resolved', items: resolus, vide: '' }
	]);

	const etat = (t: Task): string => {
		if (t.state === 'suspended')
			return t.suspended === 'budget'
				? 'paused at its limit'
				: t.suspended === 'paused'
					? 'paused'
					: t.questions?.some((q) => q.choice === undefined)
						? 'needs your answer'
						: 'needs your approval';
		return { running: 'running', done: 'done', cancelled: 'stopped', failed: 'failed' }[t.state];
	};

	// Un thread où l'on a écrit : l'accord attendu est celui de son dernier tour.
	const demandeDe = (t: Task) => pending.find((p) => p.task === (t.tour ?? t.id));
</script>

<section id="threads" class="threads" use:vivante>
	<header class="entete">
		<h2>Threads</h2>
		{#if threads.length > 0}<span class="total"><Compteur valeur={threads.length} /></span>{/if}
	</header>
	{#if threads.length === 0}
		<p class="vide">
			No threads yet. Ask Hubio for something: it will hand the work to the right agent.
		</p>
	{/if}
	{#each sections as s (s.cle)}
		{#if s.items.length > 0 || (s.cle === 'attente' && threads.length > 0)}
			<div class="groupe">
				<h3 class="titre">
					{#if s.cle === 'attente' && s.items.length > 0}<span class="point"></span>{/if}
					{#if s.cle === 'encours'}<span class="point travail hb-breathe"></span>{/if}
					{s.titre}
					{#if s.items.length > 0}<span class="compte"><Compteur valeur={s.items.length} /></span>{/if}
				</h3>
				{#if s.items.length === 0}
					<p class="rien">{s.vide}</p>
				{/if}
				{#each s.items as t (t.id)}
					{@const p = demandeDe(t)}
					<article data-vivant={t.id} class={['carte', s.cle === 'attente' && 'attente', s.cle === 'resolus' && 'fini']}>
						<button class="corps" onclick={() => onopen(t.id)} title="Open the thread's log">
							<AppIcon id={t.agent ?? ''} kind="agent" size="sm" />
							<span class="flex min-w-0 flex-1 flex-col text-left">
								<span class="description">{t.description}</span>
								<span class="meta">
									<span class="truncate">{agentName(t.agent) ?? 'no agent'}</span>
									<span class="sep">·</span>
									<span class={['flex-none', s.cle === 'attente' && 'chaud']}>{etat(t)}</span>
									{#if t.hub && hubName}
										<span class="hub" title="Hub {hubName(t.hub)}">{hubName(t.hub)}</span>
									{:else}
										<span class="budget">{t.used}/{t.budget || '∞'}</span>
									{/if}
								</span>
							</span>
						</button>
						{#if p}
							<div class="demande">
								<p title={p.reason}>{p.reason}</p>
								<div class="flex gap-2">
									<button class="bouton oui" onclick={() => onresolve(p.request, 'once')}>
										<CheckIcon class="size-3.5" color={ink.onLight} strokeWidth={2.25} /> Allow
									</button>
									<button class="bouton non" onclick={() => onresolve(p.request, 'deny')}>
										<XIcon class="size-3.5" color={ink.muted} /> Deny
									</button>
								</div>
							</div>
						{/if}
					</article>
				{/each}
			</div>
		{/if}
	{/each}
</section>

<style>
	.threads {
		display: flex;
		flex-direction: column;
		gap: 1.5rem;
	}
	.entete {
		display: flex;
		align-items: baseline;
		gap: 0.5rem;
	}
	.entete h2 {
		font-size: var(--hb-text-md);
		font-weight: 600;
		letter-spacing: -0.01em;
		color: var(--hb-text);
	}
	.total,
	.compte {
		font-size: var(--hb-text-xs);
		font-weight: 400;
		color: var(--hb-text-3);
		font-variant-numeric: tabular-nums;
	}
	.vide,
	.rien {
		font-size: var(--hb-text-sm);
		line-height: 1.55;
		color: var(--hb-text-3);
	}
	.rien {
		padding: 0 0.5rem;
	}
	.groupe {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
	}
	.titre {
		display: flex;
		align-items: center;
		gap: 0.4rem;
		padding: 0 0.5rem 0.25rem;
		font-size: var(--hb-text-xs);
		font-weight: 500;
		color: var(--hb-text-2);
	}
	.point {
		width: 0.375rem;
		height: 0.375rem;
		border-radius: 999px;
		background: var(--hb-warn);
	}
	.point.travail {
		background: var(--hb-accent);
	}
	.carte {
		display: flex;
		flex-direction: column;
		border-radius: var(--hb-radius-md);
		border: 1px solid transparent;
	}
	.carte:hover {
		background: var(--hb-surface);
	}
	.carte.attente {
		margin-bottom: 0.25rem;
		background: var(--hb-surface);
		border-color: var(--hb-line);
	}
	.carte.fini .description {
		color: var(--hb-text-2);
	}
	.corps {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		padding: 0.5rem;
		color: var(--hb-text);
		cursor: pointer;
		text-align: left;
		border-radius: var(--hb-radius-md);
	}
	.corps:focus-visible {
		outline: 1px solid var(--hb-accent);
	}
	.description {
		font-size: var(--hb-text-sm);
		font-weight: 500;
		line-height: 1.35;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.meta {
		display: flex;
		align-items: baseline;
		gap: 0.3rem;
		margin-top: 0.125rem;
		font-size: var(--hb-text-xs);
		line-height: 1.35;
		color: var(--hb-text-3);
	}
	.chaud {
		color: var(--hb-warn);
	}
	.hub {
		margin-left: auto;
		flex: none;
		max-width: 7rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--hb-text-3);
	}
	.budget {
		margin-left: auto;
		padding-left: 0.5rem;
		flex: none;
		font-variant-numeric: tabular-nums;
	}
	.demande {
		display: flex;
		flex-direction: column;
		gap: 0.625rem;
		margin: 0 0.5rem;
		padding: 0.625rem 0 0.5rem;
		border-top: 1px solid var(--hb-line);
		font-size: var(--hb-text-sm);
		line-height: 1.5;
		color: var(--hb-text-2);
	}
	/* Trois lignes au plus ; la raison entière est dans le fil du thread. */
	.demande p {
		max-height: 4.5em;
		overflow: hidden;
	}
	.bouton {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: 0.35rem;
		height: 1.875rem;
		padding: 0 0.75rem;
		border-radius: var(--hb-radius-sm);
		font-size: var(--hb-text-sm);
		font-weight: 500;
		cursor: pointer;
	}
	.oui {
		background: var(--hb-text);
		color: var(--hb-on-light);
	}
	.oui:hover {
		background: rgb(255 255 255);
	}
	.non {
		color: var(--hb-text-2);
		border: 1px solid var(--hb-line-strong);
	}
	.non:hover {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
</style>
