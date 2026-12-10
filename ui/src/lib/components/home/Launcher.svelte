<script lang="ts" module>
	/** Une entrée du lanceur : une app, un agent, ou une page de l'accueil. */
	export interface Entry {
		id: string;
		name: string;
		kind: 'app' | 'agent' | 'system';
		/** Petite ligne sous le nom. */
		hint: string;
		/** Une fenêtre de cette app est déjà ouverte. */
		open?: boolean;
	}
</script>

<script lang="ts">
	// Le lanceur : un champ de recherche qui filtre les apps et les agents, et
	// la grille des entrées. Entrée lance la première ; si rien ne correspond, la
	// phrase tapée peut être confiée à un agent.
	import { onMount } from 'svelte';
	import AppIcon from './AppIcon.svelte';
	import SearchIcon from '@lucide/svelte/icons/search';
	import CornerDownLeftIcon from '@lucide/svelte/icons/corner-down-left';

	let {
		entries,
		onopen,
		ondelegate
	}: {
		entries: Entry[];
		onopen: (entry: Entry) => void;
		ondelegate: (text: string) => void;
	} = $props();

	let query = $state('');
	let champ: HTMLInputElement | undefined = $state();

	const sansAccents = (s: string) =>
		s.normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase();

	const trouvees = $derived.by(() => {
		const q = sansAccents(query.trim());
		if (!q) return entries;
		return entries.filter((e) => sansAccents(`${e.name} ${e.hint} ${e.id}`).includes(q));
	});

	const sections = $derived([
		{ titre: 'Apps', items: trouvees.filter((e) => e.kind !== 'agent') },
		{ titre: 'Agents', items: trouvees.filter((e) => e.kind === 'agent') }
	]);

	function valider(event: SubmitEvent) {
		event.preventDefault();
		const texte = query.trim();
		if (!texte) return;
		if (trouvees.length > 0) onopen(trouvees[0]);
		else ondelegate(texte);
		query = '';
	}

	onMount(() => champ?.focus());
</script>

<form class="recherche" onsubmit={valider}>
	<SearchIcon class="size-5" color="rgb(255, 255, 255)" />
	<input
		bind:this={champ}
		bind:value={query}
		placeholder="Rechercher une app, ou demander quelque chose à un agent…"
		aria-label="Rechercher"
		autocomplete="off"
	/>
	{#if query.trim()}
		<span class="touche"><CornerDownLeftIcon class="size-3.5" color="rgb(200, 200, 215)" /></span>
	{/if}
</form>

{#if query.trim() && trouvees.length === 0}
	<button class="confier" onclick={() => (ondelegate(query.trim()), (query = ''))}>
		<AppIcon id="hubio:confier" kind="system" size="sm" />
		<span class="min-w-0 flex-1 truncate text-left">
			Confier à un agent : <strong>« {query.trim()} »</strong>
		</span>
		<span class="text-white/50">Entrée</span>
	</button>
{/if}

{#each sections as section (section.titre)}
	{#if section.items.length > 0}
		<section class="flex flex-col gap-3">
			<h2 class="titre">{section.titre}</h2>
			<ul class="grille">
				{#each section.items as entry (entry.id)}
					<li>
						<button class="tuile" onclick={() => onopen(entry)} title={entry.id}>
							<AppIcon id={entry.id} kind={entry.kind} />
							<span class="nom">{entry.name}</span>
							<span class="indice">{entry.hint}</span>
							{#if entry.open}<span class="ouverte" title="Déjà ouverte"></span>{/if}
						</button>
					</li>
				{/each}
			</ul>
		</section>
	{/if}
{/each}

<style>
	.recherche {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		height: 3.25rem;
		padding: 0 1.1rem;
		border-radius: 1rem;
		background: rgb(255 255 255 / 0.1);
		border: 1px solid rgb(255 255 255 / 0.14);
		box-shadow: 0 20px 40px rgb(0 0 0 / 0.25);
	}
	.recherche:focus-within {
		border-color: rgb(165 180 252 / 0.7);
		background: rgb(255 255 255 / 0.13);
	}
	.recherche input {
		flex: 1;
		min-width: 0;
		background: transparent;
		border: 0;
		outline: none;
		color: rgb(255 255 255);
		font-size: 1.0625rem;
	}
	/* Servo sélectionne le texte indicatif d'un champ vide qui a le focus. */
	.recherche input:placeholder-shown::selection {
		background: transparent;
	}
	.recherche input::placeholder {
		color: rgb(255 255 255 / 0.5);
	}
	.touche {
		display: inline-flex;
		padding: 0.2rem 0.4rem;
		border-radius: 0.35rem;
		border: 1px solid rgb(255 255 255 / 0.2);
	}
	.confier {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		width: 100%;
		padding: 0.75rem 1rem;
		border-radius: 0.85rem;
		color: rgb(255 255 255);
		background: rgb(129 140 248 / 0.18);
		border: 1px solid rgb(165 180 252 / 0.35);
		font-size: 0.9375rem;
		cursor: pointer;
	}
	.titre {
		font-size: 0.75rem;
		font-weight: 600;
		letter-spacing: 0.08em;
		text-transform: uppercase;
		color: rgb(255 255 255 / 0.55);
	}
	.grille {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(8.5rem, 1fr));
		gap: 0.75rem;
	}
	.tuile {
		position: relative;
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.35rem;
		width: 100%;
		padding: 1.1rem 0.5rem 0.9rem;
		border-radius: 1rem;
		border: 1px solid transparent;
		background: rgb(255 255 255 / 0.04);
		color: rgb(255 255 255);
		cursor: pointer;
	}
	.tuile:hover,
	.tuile:focus-visible {
		background: rgb(255 255 255 / 0.1);
		border-color: rgb(255 255 255 / 0.14);
		outline: none;
	}
	.nom {
		margin-top: 0.4rem;
		font-size: 0.875rem;
		font-weight: 500;
	}
	.indice {
		font-size: 0.75rem;
		color: rgb(255 255 255 / 0.5);
	}
	.ouverte {
		position: absolute;
		top: 0.6rem;
		right: 0.6rem;
		width: 0.45rem;
		height: 0.45rem;
		border-radius: 999px;
		background: rgb(134 239 172);
	}
</style>
