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
	<h2 class="title">Apps</h2>
	{#if apps.length === 0}
		<p class="empty">No apps installed.</p>
	{:else}
		<ul class="tile-grid">
			{#each apps as app (app.id)}
				<li>
					<button class="tile" onclick={() => onopen(app)} title={app.id}>
						<AppIcon id={app.id} kind="app" />
						<span class="name">{app.name}</span>
						{#if app.open}<span class="open" title="Already open"></span>{/if}
						{#if app.pending}<span class="to-approve" title="Rights to approve">to approve</span>{/if}
					</button>
				</li>
			{/each}
		</ul>
	{/if}
</section>

<style>
	.title {
		font-size: var(--hb-text-xs);
		font-weight: 500;
		color: var(--hb-text-2);
	}
	.empty {
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
	.tile-grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, 6.5rem);
		gap: 0.5rem;
	}
	.tile {
		position: relative;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: flex-start;
		gap: 0.625rem;
		width: 6.5rem;
		height: 6.75rem;
		padding: 0.875rem 0.5rem 0.5rem;
		border-radius: var(--hb-radius-lg);
		background: var(--hb-surface);
		color: var(--hb-text);
		cursor: pointer;
	}
	.tile:hover,
	.tile:focus-visible {
		background: var(--hb-surface-hover);
		outline: none;
	}
	.name {
		font-size: var(--hb-text-xs);
		font-weight: 500;
		line-height: 1.3;
		text-align: center;
		max-height: 2.6em;
		overflow: hidden;
		color: var(--hb-text-2);
	}
	.tile:hover .name {
		color: var(--hb-text);
	}
	.to-approve {
		position: absolute;
		top: 0.25rem;
		left: 50%;
		transform: translateX(-50%);
		padding: 0 0.4rem;
		border-radius: 999px;
		font-size: 0.6875rem;
		font-weight: 500;
		white-space: nowrap;
		color: var(--hb-warn);
		background: var(--hb-warn-soft);
	}
	.open {
		position: absolute;
		top: 0.625rem;
		right: 1.375rem;
		width: 0.5rem;
		height: 0.5rem;
		border-radius: 999px;
		background: var(--hb-ok);
		border: 2px solid var(--hb-bg);
		box-sizing: content-box;
	}
</style>
