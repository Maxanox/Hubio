<script lang="ts">
	// Les threads : les tâches menées par les agents (lancées par Hubio ou
	// par vous), rangées par état. Ceux qui vous attendent passent en premier,
	// avec l'accord à donner sur place.
	import type { PendingRequest, Resolution, Task } from '#lib';
	import AppIcon from './AppIcon.svelte';
	import CheckIcon from '@lucide/svelte/icons/check';
	import XIcon from '@lucide/svelte/icons/x';

	let {
		threads,
		pending,
		agentName,
		onopen,
		onresolve
	}: {
		threads: Task[];
		pending: PendingRequest[];
		agentName: (id?: string) => string | undefined;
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
		{ cle: 'attente', titre: "T'attendent", items: attente, vide: 'Rien ne t’attend.' },
		{ cle: 'encours', titre: 'En cours', items: enCours, vide: '' },
		{ cle: 'inactifs', titre: 'Inactifs', items: inactifs, vide: '' },
		{ cle: 'resolus', titre: 'Résolus', items: resolus, vide: '' }
	]);

	const etat = (t: Task): string => {
		if (t.state === 'suspended')
			return t.suspended === 'budget' ? 'budget épuisé' : t.suspended === 'paused' ? 'en pause' : 'attend ton accord';
		return { running: 'en cours', done: 'terminé', cancelled: 'arrêté', failed: 'en échec' }[t.state];
	};

	const demandeDe = (t: Task) => pending.find((p) => p.task === t.id);
</script>

<section id="threads" class="flex flex-col gap-5">
	<h2 class="text-lg font-medium">Threads</h2>
	{#if threads.length === 0}
		<p class="text-sm text-white/50">
			Aucun thread pour l'instant. Demande quelque chose à Hubio : il confiera le travail à l'agent qui
			convient.
		</p>
	{/if}
	{#each sections as s (s.cle)}
		{#if s.items.length > 0 || (s.cle === 'attente' && threads.length > 0)}
			<div class="flex flex-col gap-2">
				<h3 class={['titre', s.cle === 'attente' && s.items.length > 0 && 'chaud']}>
					{s.titre}
					{#if s.items.length > 0}<span class="compte">{s.items.length}</span>{/if}
				</h3>
				{#if s.items.length === 0}
					<p class="text-xs text-white/40">{s.vide}</p>
				{/if}
				{#each s.items as t (t.id)}
					{@const p = demandeDe(t)}
					<article class={['carte', s.cle === 'attente' && 'attente', s.cle === 'resolus' && 'fini']}>
						<button class="corps" onclick={() => onopen(t.id)} title="Ouvrir le fil du thread">
							<AppIcon id={t.agent ?? ''} kind="agent" size="sm" />
							<span class="flex min-w-0 flex-1 flex-col text-left">
								<span class="description">{t.description}</span>
								<span class="meta">
									{agentName(t.agent) ?? 'sans agent'} · {etat(t)} · {t.used}/{t.budget || '∞'}
								</span>
							</span>
						</button>
						{#if p}
							<div class="demande">
								<p class="min-w-0 flex-1 truncate" title={p.reason}>{p.reason}</p>
								<button class="oui" onclick={() => onresolve(p.request, 'once')}>
									<CheckIcon class="size-3.5" color="rgb(23, 23, 23)" /> Autoriser
								</button>
								<button class="non" onclick={() => onresolve(p.request, 'deny')} aria-label="Refuser">
									<XIcon class="size-3.5" color="rgb(255, 255, 255)" />
								</button>
							</div>
						{/if}
					</article>
				{/each}
			</div>
		{/if}
	{/each}
</section>

<style>
	.titre {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		font-size: 0.75rem;
		font-weight: 600;
		letter-spacing: 0.08em;
		text-transform: uppercase;
		color: rgb(255 255 255 / 0.55);
	}
	.titre.chaud {
		color: rgb(251 191 36);
	}
	.compte {
		padding: 0 0.4rem;
		border-radius: 999px;
		background: rgb(255 255 255 / 0.12);
		color: rgb(255 255 255);
		letter-spacing: 0;
	}
	.carte {
		display: flex;
		flex-direction: column;
		border-radius: 0.85rem;
		background: rgb(255 255 255 / 0.06);
		border: 1px solid rgb(255 255 255 / 0.09);
	}
	.carte.attente {
		border-color: rgb(251 191 36 / 0.55);
		background: rgb(251 191 36 / 0.08);
	}
	.carte.fini {
		opacity: 0.7;
	}
	.corps {
		display: flex;
		align-items: center;
		gap: 0.7rem;
		padding: 0.6rem 0.75rem;
		color: rgb(255 255 255);
		cursor: pointer;
		text-align: left;
	}
	.description {
		font-size: 0.875rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.meta {
		font-size: 0.75rem;
		color: rgb(255 255 255 / 0.5);
	}
	.demande {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		padding: 0.45rem 0.6rem 0.55rem 0.75rem;
		border-top: 1px solid rgb(251 191 36 / 0.25);
		font-size: 0.8125rem;
		color: rgb(255 255 255 / 0.85);
	}
	.oui,
	.non {
		display: inline-flex;
		align-items: center;
		gap: 0.3rem;
		height: 1.75rem;
		padding: 0 0.6rem;
		border-radius: 0.5rem;
		font-size: 0.8125rem;
		font-weight: 600;
		cursor: pointer;
		flex: none;
	}
	.oui {
		background: rgb(251 191 36);
		color: rgb(23 23 23);
	}
	.non {
		padding: 0 0.45rem;
		background: rgb(255 255 255 / 0.1);
	}
</style>
