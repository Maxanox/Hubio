<script lang="ts" module>
	export interface AppEntry {
		id: string;
		name: string;
		version: string;
		/** Une fenêtre de cette app est déjà ouverte. */
		open: boolean;
		/** App générée dont les droits attendent l'approbation de l'utilisateur. */
		pending?: boolean;
	}
</script>

<script lang="ts">
	// La grille des apps : des tuiles de taille fixe, alignées quelle que soit
	// la longueur du nom (deux lignes au plus).
	import AppIcon from './AppIcon.svelte';

	let { apps, onopen }: { apps: AppEntry[]; onopen: (app: AppEntry) => void } = $props();
</script>

<section class="flex flex-col gap-3">
	<h2 class="titre">Apps</h2>
	{#if apps.length === 0}
		<p class="text-sm text-white/50">Aucune app installée.</p>
	{:else}
		<ul class="grille">
			{#each apps as app (app.id)}
				<li>
					<button class="tuile" onclick={() => onopen(app)} title={app.id}>
						<AppIcon id={app.id} kind="app" />
						<span class="nom">{app.name}</span>
						{#if app.open}<span class="ouverte" title="Déjà ouverte"></span>{/if}
						{#if app.pending}<span class="a-approuver" title="Droits à approuver">à approuver</span>{/if}
					</button>
				</li>
			{/each}
		</ul>
	{/if}
</section>

<style>
	.titre {
		font-size: 0.75rem;
		font-weight: 600;
		letter-spacing: 0.08em;
		text-transform: uppercase;
		color: rgb(255 255 255 / 0.55);
	}
	.grille {
		display: grid;
		grid-template-columns: repeat(auto-fill, 7.25rem);
		gap: 0.75rem;
	}
	.tuile {
		position: relative;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: flex-start;
		gap: 0.6rem;
		width: 7.25rem;
		height: 7.75rem;
		padding: 0.9rem 0.5rem 0.5rem;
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
		font-size: 0.8125rem;
		font-weight: 500;
		line-height: 1.25;
		text-align: center;
		max-height: 2.5em;
		overflow: hidden;
	}
	.a-approuver {
		position: absolute;
		top: 0.4rem;
		left: 50%;
		transform: translateX(-50%);
		padding: 0 0.4rem;
		border-radius: 999px;
		font-size: 0.65rem;
		white-space: nowrap;
		color: rgb(30 20 0);
		background: rgb(253 224 71);
	}
	.ouverte {
		position: absolute;
		top: 0.55rem;
		right: 0.55rem;
		width: 0.45rem;
		height: 0.45rem;
		border-radius: 999px;
		background: rgb(134 239 172);
	}
</style>
