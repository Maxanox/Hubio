<script lang="ts">
	// Le basculeur : les apps ouvertes, en bas de l'accueil. Un clic ramène une
	// app devant, la croix lui demande de se fermer. Hors du compositeur Hubio
	// (en fenêtre sous WSL, par exemple), il n'y a pas de fenêtres à gérer.
	import type { WindowInfo } from '#lib';
	import AppIcon from './AppIcon.svelte';
	import XIcon from '@lucide/svelte/icons/x';

	let {
		available,
		windows,
		onfocus,
		onclose
	}: {
		available: boolean;
		windows: WindowInfo[];
		onfocus: (w: WindowInfo) => void;
		onclose: (w: WindowInfo) => void;
	} = $props();

	const apps = $derived(windows.filter((w) => !w.home));
</script>

<footer class="dock">
	{#if !available}
		<span class="text-white/55">Fenêtres gérées seulement dans le compositeur Hubio.</span>
	{:else if apps.length === 0}
		<span class="text-white/55">Aucune app ouverte. Lancez-en une ci-dessus.</span>
	{:else}
		<ul class="flex min-w-0 flex-1 gap-2 overflow-x-auto">
			{#each apps as w (w.id)}
				<li class="fenetre">
					<button class="corps" onclick={() => onfocus(w)} title="Afficher {w.title || w.app_id}">
						<AppIcon id={w.app_id} kind="app" size="sm" />
						<span class="truncate">{w.title || w.app_id || 'Sans titre'}</span>
					</button>
					<button class="fermer" onclick={() => onclose(w)} title="Fermer" aria-label="Fermer {w.title}">
						<XIcon class="size-3.5" color="rgb(220, 220, 230)" />
					</button>
				</li>
			{/each}
		</ul>
	{/if}
	<span class="raccourcis">
		<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>H</kbd> accueil · <kbd>Alt</kbd>+<kbd>Tab</kbd> app suivante
	</span>
</footer>

<style>
	.dock {
		display: flex;
		align-items: center;
		gap: 1rem;
		min-height: 3.5rem;
		padding: 0.5rem 0.75rem;
		font-size: 0.8125rem;
		color: rgb(255 255 255);
		background: rgb(10 10 18 / 0.55);
		border-top: 1px solid rgb(255 255 255 / 0.08);
	}
	.fenetre {
		display: flex;
		align-items: center;
		flex: none;
		max-width: 16rem;
		border-radius: 0.75rem;
		background: rgb(255 255 255 / 0.08);
		border: 1px solid rgb(255 255 255 / 0.1);
	}
	.corps {
		display: flex;
		align-items: center;
		gap: 0.55rem;
		min-width: 0;
		padding: 0.35rem 0.4rem 0.35rem 0.4rem;
		color: rgb(255 255 255);
		cursor: pointer;
	}
	.fermer {
		display: inline-flex;
		padding: 0.4rem;
		margin-right: 0.2rem;
		border-radius: 0.5rem;
		cursor: pointer;
	}
	.fermer:hover {
		background: rgb(239 68 68 / 0.5);
	}
	.raccourcis {
		margin-left: auto;
		flex: none;
		color: rgb(255 255 255 / 0.5);
	}
	kbd {
		font-family: inherit;
		font-size: 0.6875rem;
		padding: 0.05rem 0.3rem;
		border-radius: 0.3rem;
		border: 1px solid rgb(255 255 255 / 0.2);
		color: rgb(255 255 255 / 0.75);
	}
</style>
