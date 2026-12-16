<script lang="ts">
	// Le widget d'une app, dans un bloc du Home ou d'un hub. Deux formes :
	// une vue en briques (`view`, ou `views.S|M|L` pour une taille), que
	// Brick.svelte dessine ; sinon la carte simple (titre, valeur, légende,
	// barre, lignes), qui montre plus de lignes quand le bloc grandit. Un
	// clic ouvre l'app. Le widget ne reçoit que des données vérifiées par le
	// cœur : jamais de HTML ni de code.
	import type { PreviewCard } from '#lib/hubs.js';
	import Brick from './Brick.svelte';
	import { seconde, vivant, vuePour, type WidgetSize } from './widget.js';

	let {
		card,
		label,
		size,
		onopen
	}: {
		card: PreviewCard | null;
		/** Ce que montre le widget (table [widget] du manifeste). */
		label: string;
		size: WidgetSize;
		onopen: () => void;
	} = $props();

	const vue = $derived(vuePour(card, size));

	// L'heure vivante (comptes à rebours, « il y a 5 min ») avance sans
	// l'app : à la seconde pour un compte à rebours de moins d'une heure, à
	// la minute sinon ; pas d'horloge sans heure dans l'arbre.
	let now = $state(Date.now());
	// Relu à chaque tic : sous l'heure, le compte à rebours passe à la
	// seconde ; fini, il revient à la minute.
	const rapide = $derived(vivant(vue) && seconde(vue, now));
	$effect(() => {
		if (!vivant(vue)) return;
		const pas = rapide ? 1000 : 30000;
		const t = setInterval(() => (now = Date.now()), pas);
		return () => clearInterval(t);
	});

	// Sans padding à la racine, le cadre en donne un.
	const racine = $derived(vue && typeof vue.padding !== 'number' ? { ...vue, padding: 16 } : vue);
	const lignes = $derived(size === 'L' ? 6 : size === 'M' ? 3 : 2);
</script>

<button class={['widget', racine ? 'briques' : 'carte']} onclick={onopen} title="Open">
	{#if racine}
		<span class="racine"><Brick node={{ ...racine, width: 'fill', height: 'fill' }} {now} /></span>
	{:else}
		<span class="titre">{card?.title ?? label}</span>
		{#if !card}
			<span class="hb-hint">Nothing yet: the app shows it here once it has run.</span>
		{:else}
			{#if card.value}
				<span class="valeur">{card.value}</span>
			{/if}
			{#if card.caption}
				<span class="hb-hint">{card.caption}</span>
			{/if}
			{#if typeof card.progress === 'number'}
				<span class="barre"><span style="width: {Math.round(card.progress * 100)}%"></span></span>
			{/if}
			{#if (card.items ?? []).length > 0}
				<span class="lignes">
					{#each (card.items ?? []).slice(0, lignes) as l, i (i)}
						<span class="ligne">
							<span class="nom">{l.label}</span>
							{#if l.value}<span class="quand">{l.value}</span>{/if}
						</span>
					{/each}
					{#if (card.items ?? []).length > lignes}
						<span class="hb-hint">+{(card.items ?? []).length - lignes} more</span>
					{/if}
				</span>
			{/if}
		{/if}
	{/if}
</button>

<style>
	.widget {
		display: flex;
		flex-direction: column;
		flex: 1;
		width: 100%;
		min-width: 0;
		min-height: 0;
		margin: 0;
		padding: 0;
		border: 0;
		background: none;
		color: inherit;
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.carte {
		gap: 0.35rem;
	}
	.briques {
		height: 100%;
		border-radius: inherit;
		overflow: hidden;
	}
	.racine {
		display: flex;
		flex: 1;
		min-height: 0;
		border-radius: inherit;
	}
	.titre {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
		text-transform: uppercase;
		letter-spacing: 0.04em;
	}
	.valeur {
		font-size: 1.75rem;
		font-weight: 600;
		line-height: 1.1;
	}
	.barre {
		display: block;
		height: 0.35rem;
		border-radius: 9999px;
		background: var(--hb-surface-strong);
		overflow: hidden;
	}
	.barre span {
		display: block;
		height: 100%;
		border-radius: 9999px;
		background: var(--hb-accent);
	}
	.lignes {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
		margin-top: 0.15rem;
	}
	.ligne {
		display: flex;
		gap: 0.5rem;
		font-size: var(--hb-text-sm);
	}
	.nom {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
	}
	.quand {
		color: var(--hb-text-2);
		font-variant-numeric: tabular-nums;
	}
</style>
