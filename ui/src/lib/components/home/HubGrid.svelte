<script lang="ts">
	// Les hubs sur l'accueil : une carte par lieu de travail (un voyage, un
	// projet), avec ce qu'il contient, ce qui y tourne et ce qui y attend ton
	// accord. « Nouveau » en crée un sur place.
	import { resolve } from '$app/paths';
	import type { HubSummary } from '#lib/hubs.js';
	import HubIcon from '../hub/HubIcon.svelte';
	import { ink } from '#lib/palette.js';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import { n } from '../hub/Block.svelte';

	let {
		hubs,
		attente,
		oncreate
	}: {
		hubs: HubSummary[];
		/** Les accords en attente, par hub. */
		attente: Record<string, number>;
		/** Crée un hub ; rend un message d'erreur, ou rien. */
		oncreate: (name: string, description: string) => Promise<string | void>;
	} = $props();

	let creation = $state(false);
	let nom = $state('');
	let description = $state('');
	let erreur = $state('');
	let champ: HTMLInputElement | undefined = $state();

	function ouvrir() {
		creation = true;
		erreur = '';
		setTimeout(() => champ?.focus(), 0);
	}

	async function creer(event: SubmitEvent) {
		event.preventDefault();
		if (!nom.trim()) return;
		erreur = (await oncreate(nom.trim(), description.trim())) ?? '';
		if (!erreur) {
			creation = false;
			nom = '';
			description = '';
		}
	}

	const pluriel = (n: number, mot: string) => `${n} ${mot}${n > 1 ? 's' : ''}`;
</script>

<section class="flex flex-col gap-3" aria-label="Tes hubs">
	<header class="entete">
		<h2 class="hb-label">Tes hubs</h2>
		<button class="hb-btn quiet" onclick={ouvrir}>
			<PlusIcon class="size-3.5" color={ink.muted} data-n={n()} /> Nouveau
		</button>
	</header>

	{#if creation}
		<form class="hb-card creation" onsubmit={creer}>
			<label class="hb-field">
				<span class="hb-label">Nom du hub</span>
				<input
					bind:this={champ}
					bind:value={nom}
					class="hb-input"
					placeholder="Voyage à Lisbonne"
					maxlength="80"
					autocomplete="off"
				/>
			</label>
			<label class="hb-field">
				<span class="hb-label">En deux mots (facultatif)</span>
				<input
					bind:value={description}
					class="hb-input"
					placeholder="12 au 16 mars, budget 900 €"
					maxlength="500"
					autocomplete="off"
				/>
			</label>
			{#if erreur}<p class="hb-error">{erreur}</p>{/if}
			<div class="flex gap-2">
				<button type="submit" class="hb-btn primary" disabled={!nom.trim()}>Créer le hub</button>
				<button type="button" class="hb-btn quiet" onclick={() => (creation = false)}>Annuler</button>
			</div>
		</form>
	{/if}

	{#if hubs.length === 0 && !creation}
		<p class="vide">
			Un hub rassemble ce qui sert à une même chose : un voyage, un projet, un dossier. Ses fichiers,
			ses notes, ses apps et ses agents y vivent ensemble.
		</p>
	{/if}

	{#if hubs.length > 0}
		<div class="grille">
			{#each hubs as h (h.id)}
				<a class="carte" href={resolve('/hub') + '?id=' + encodeURIComponent(h.id)}>
					<span class="haut">
						<HubIcon id={h.id} name={h.name} />
						<span class="flex min-w-0 flex-1 flex-col">
							<span class="nom">{h.name}</span>
							{#if h.description}<span class="description">{h.description}</span>{/if}
						</span>
						{#if attente[h.id]}
							<span class="hb-chip warn accord"><span class="point"></span>{pluriel(attente[h.id], 'accord')}</span>
						{/if}
					</span>
					<span class="meta">
						{pluriel(h.members, 'ressource')}
						<span class="sep">·</span>
						{#if h.live_tasks > 0}
							{h.live_tasks} en cours
						{:else if h.tasks > 0}
							{pluriel(h.tasks, 'tâche')}, rien en cours
						{:else}
							aucune tâche
						{/if}
					</span>
				</a>
			{/each}
		</div>
	{/if}
</section>

<style>
	.entete {
		display: flex;
		align-items: center;
		justify-content: space-between;
	}
	.vide {
		font-size: var(--hb-text-sm);
		line-height: 1.55;
		color: var(--hb-text-3);
	}
	.creation {
		display: flex;
		flex-direction: column;
		gap: 0.75rem;
		padding: 1rem;
	}
	.grille {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(17rem, 1fr));
		gap: 0.75rem;
	}
	.carte {
		display: flex;
		flex-direction: column;
		gap: 1rem;
		padding: 1rem;
		border-radius: var(--hb-radius-lg);
		background: var(--hb-surface);
		border: 1px solid var(--hb-line);
		color: var(--hb-text);
		text-decoration: none;
		transition:
			background-color var(--hb-motion-1) var(--hb-ease-out),
			border-color var(--hb-motion-1) var(--hb-ease-out),
			transform var(--hb-move-1) var(--hb-ease-out);
	}
	.carte:active {
		transform: scale(0.98);
		transition-duration: 60ms;
	}
	.carte:hover,
	.carte:focus-visible {
		background: var(--hb-surface-hover);
		border-color: var(--hb-line-strong);
		outline: none;
	}
	.haut {
		display: flex;
		align-items: flex-start;
		gap: 0.75rem;
	}
	.nom {
		font-size: var(--hb-text-md);
		font-weight: 600;
		letter-spacing: -0.01em;
		line-height: 1.4;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.description {
		font-size: var(--hb-text-sm);
		line-height: 1.45;
		color: var(--hb-text-2);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.accord {
		gap: 0.35rem;
	}
	.point {
		width: 0.375rem;
		height: 0.375rem;
		border-radius: 999px;
		background: var(--hb-warn);
	}
	.meta {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.sep {
		margin: 0 0.25rem;
	}
</style>
